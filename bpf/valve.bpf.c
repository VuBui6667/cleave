// SPDX-License-Identifier: GPL-2.0-only
//
// The valve. It sits on the taps of a machine and of its copy, on the worker,
// ahead of Virtax's own program, and holds the one answer to the question who
// speaks on a connection. The answer lives here and not in the machines:
// memory that is copied cannot decide anything, the decision would be copied
// with it.

#include "segment.h"

// On a frame of ours, or of a copy, while it goes in at the original's tap. Only a redirect
// of ours sets it: a machine cannot.
#define OF_A_COPY 0xc1ea7e01u
// Whether a copy on another worker is reached: whoever is to know that says so here.
#define OF_A_PROBE 0xc1ea7e02u

enum owner {
	ORIGINAL = 0, // as if there were no valve
	NOBODY = 1,   // held: both directions are dropped, and TCP says it again
	COPY = 2,
};

// A connection, from the machine's side.
struct flow {
	__be32 machine;
	__be32 peer;
	__be16 machine_port;
	__be16 peer_port;
};

// How the copy is reached.
enum how {
	NEAR = 0, // by its tap, which is on this worker
	BOTH = 1, // by its tap, and it may answer by the far way
	FAR = 2,  // as one machine reaches another, wherever it is
};

struct cut {
	__u32 owner;
	__u32 original_tap;
	__u32 copy_tap;
	__u8 original_mac[ETH_ALEN];
	__u8 copy_mac[ETH_ALEN];
	__be32 copy_address;
	__u32 how;
	__u32 is;
	__u32 pad;
	__u64 until; // nobody owns it for no longer than that, by the clock of this node, or 0;
		     // and nobody new is let in for no longer while the copy is told of the ways
};

// What a cut is.
#define HAS_AN_EDGE 1 // whose somebody new is may have been decided there
#define IS_ANOTHER 2  // the original has started again since: what it had is gone

// What this program is asked from outside, as if it were a frame: who owns a cut
// from now on that nobody owns.
struct decision {
	struct ethhdr none;
	__u32 cut;
	__u32 owner;
	__u32 copy_tap;
	__u8 copy_mac[ETH_ALEN];
	__be32 copy_address;
} __attribute__((packed));

// The far way of a connection: the port of the original's that stands for the
// client between the two machines.
struct way {
	__be16 port;
};

struct far {
	__be32 machine;
	__be16 port;
	__u16 pad;
};

// Below those that a machine takes for connections of its own.
#define FIRST_WAY 1024
#define ALL_WAYS (32768 - FIRST_WAY)

// Who has a connection, and how far it is.
struct has {
	__u32 cut;
	__be32 begun;  // the number that a client who came by a share began with
	struct ending ending;
	__u32 said;    // where the machine was in what it says, while nobody owned it, or as it began
	__u8 served;   // the copy has said something new
	__u8 young;    // the client has begun by a share, and not gone on yet
	__u8 hop[ETH_ALEN]; // through whom the client is reached
	__u64 last;    // when he has begun, or said so again, and then when somebody spoke, once one has ended it
	__be16 goes_by; // the other port by which the other end knows the machine's, or 0
	__u16 pad[3];
};

// Where new connections of the original go to it and to its copies in turn.
#define COPIES 7

struct door {
	__be32 machine;
	__be16 port;
	__u16 pad;
};

struct share {
	__u32 together; // all that come from one address go to the same: a cut that wants it so
	__u32 alone;    // everybody goes to the copy of this cut, whoever else there is
	__u32 copies;
	__u32 cuts[COPIES];
};

// Somebody whose connections stay together: where the next one goes.
struct home {
	__be32 machine;
	__be32 peer;
	__be16 port;
	__u16 pad;
};

enum what {
	ORIGINAL_SAID,  // passed, the original owns the connection
	ORIGINAL_HEARD,
	HELD_SAID,      // dropped while nobody owns it
	HELD_HEARD,
	LATE_SAID,      // the original, after the connection had left: dropped
	COPY_SAID,
	COPY_HEARD,
	FENCED,         // the copy, on anything it does not own: dropped
};

struct seen_key {
	__u32 where; // the cut, or the tap for FENCED
	__u32 what;
};

struct seen {
	__u64 frames;
	__u64 bytes;
	__u64 first; // CLOCK_MONOTONIC, in nanoseconds
	__u64 last;
};

struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(max_entries, 65536);
	__type(key, struct flow);
	__type(value, struct has);
} FLOWS SEC(".maps");

struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(max_entries, 1024);
	__type(key, struct door);
	__type(value, struct share);
} SHARES SEC(".maps");

// The value is a cut, or 0 for the original. Whoever has not come for the
// longest time is forgotten first.
struct {
	__uint(type, BPF_MAP_TYPE_LRU_HASH);
	__uint(max_entries, 65536);
	__type(key, struct home);
	__type(value, __u32);
} HOMES SEC(".maps");

struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(map_flags, BPF_F_NO_PREALLOC);
	__uint(max_entries, 65536);
	__type(key, struct flow);
	__type(value, struct way);
} WAYS SEC(".maps");

// The same from the other end: whose way it is.
struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(map_flags, BPF_F_NO_PREALLOC);
	__uint(max_entries, 65536);
	__type(key, struct far);
	__type(value, struct flow);
} FARS SEC(".maps");

// Until when, by the clock of this node, nobody may ask the machine anything by
// this door: what it has been asked before comes to its end.
struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(max_entries, 1024);
	__type(key, struct door);
	__type(value, __u64);
} LATER SEC(".maps");

// The machines that are listened to, and until when: who speaks last on each of
// their connections. The clock of a machine's own kernel is too coarse for that.
struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(max_entries, 1024);
	__type(key, __be32);
	__type(value, __u64);
} LISTENS SEC(".maps");

enum speaker {
	MACHINE_SPOKE = 1,
	PEER_SPOKE,
};

// How far each end is in what it says, and who was the last to say something
// new. What is said again is nothing new. Whether an end has nothing more to say.
struct spoken {
	__u32 said;
	__u32 heard;
	__u32 last;
	__u32 over;
};

struct {
	__uint(type, BPF_MAP_TYPE_LRU_HASH);
	__uint(max_entries, 65536);
	__type(key, struct flow);
	__type(value, struct spoken);
} SPOKEN SEC(".maps");

// The tap of an original that leaves as a whole, and the cut with which it does.
// From when that is held it says nothing by itself any more: what it was doing for
// somebody goes on in the copy, and would be done twice.
struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(max_entries, 1024);
	__type(key, __u32);
	__type(value, __u32);
} LEAVES SEC(".maps");

// The other doors of such a machine, and the same cut: whoever comes by one of them was
// not to leave, and is still served there.
struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(max_entries, 4096);
	__type(key, struct door);
	__type(value, __u32);
} BESIDE SEC(".maps");

// An original that has started again begins connections of its own. If one has both
// ends of one that has gone with the copy, the other machine would take it for that.
// So it goes out by another port: from its own, and back. That is so for as long as it
// runs, and it has this tap. Whoever has its address later may have the same ports, and
// has begun what he has without this.
struct other {
	__be16 port;
	__u16 pad;
	__u32 tap;
};

struct {
	__uint(type, BPF_MAP_TYPE_LRU_HASH);
	__uint(max_entries, 65536);
	__type(key, struct flow);
	__type(value, struct other);
} OTHERS SEC(".maps");

struct {
	__uint(type, BPF_MAP_TYPE_LRU_HASH);
	__uint(max_entries, 65536);
	__type(key, struct flow);
	__type(value, struct other);
} OWNS SEC(".maps");

// The taps of originals that have started again, each once the valve there has been told what
// every copy of it has with others.
struct {
	__uint(type, BPF_MAP_TYPE_LRU_HASH);
	__uint(max_entries, 1024);
	__type(key, __u32);
	__type(value, __u32);
} KNOWS SEC(".maps");

// The taps of copies that are machines of their own by now, and their addresses.
struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(max_entries, 1024);
	__type(key, __u32);
	__type(value, __be32);
} OWN SEC(".maps");

struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(max_entries, 1024);
	__type(key, __u32);
	__type(value, struct cut);
} CUTS SEC(".maps");

struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(max_entries, 8192);
	__type(key, struct seen_key);
	__type(value, struct seen);
} SEEN SEC(".maps");

static __always_inline void saw(struct __sk_buff *skb, __u32 where, __u32 what)
{
	struct seen_key key = {.where = where, .what = what};
	__u64 now = bpf_ktime_get_ns();
	struct seen *seen = bpf_map_lookup_elem(&SEEN, &key);

	if (!seen) {
		struct seen first = {.first = now};

		bpf_map_update_elem(&SEEN, &key, &first, BPF_NOEXIST);
		seen = bpf_map_lookup_elem(&SEEN, &key);
		if (!seen)
			return;
	}
	__sync_fetch_and_add(&seen->frames, 1);
	__sync_fetch_and_add(&seen->bytes, skb->len);
	seen->last = now;
}

static __always_inline void ends(struct has *has)
{
	if (has->ending.over)
		has->last = bpf_ktime_get_ns();
}

// Where a segment ends in what its sender says, or 0 if it says nothing.
static __always_inline __u32 end_of(struct headers *headers)
{
	__u32 end = next_after(headers) - headers->tcp.syn - headers->tcp.fin;

	return end != bpf_ntohl(headers->tcp.seq) ? end : 0;
}

// Somebody says something on a connection that is the machine's.
static __always_inline void listen(struct headers *headers, struct flow *flow, __u32 who)
{
	__u64 *until = bpf_map_lookup_elem(&LISTENS, &flow->machine);
	struct spoken *spoken, first = {.last = who};
	__u32 end = end_of(headers);

	if (!until || bpf_ktime_get_ns() > *until)
		return;
	if (headers->tcp.syn) {
		bpf_map_delete_elem(&SPOKEN, flow);
		return;
	}
	spoken = bpf_map_lookup_elem(&SPOKEN, flow);
	if (spoken && (headers->tcp.fin || headers->tcp.rst))
		spoken->over = 1;
	if (!end)
		return;
	if (!spoken) {
		first.over = headers->tcp.fin;
		if (who == MACHINE_SPOKE)
			first.said = end;
		else
			first.heard = end;
		bpf_map_update_elem(&SPOKEN, flow, &first, BPF_ANY);
	} else if (who == MACHINE_SPOKE && (!spoken->said || (__s32)(end - spoken->said) > 0)) {
		spoken->said = end;
		spoken->last = who;
	} else if (who == PEER_SPOKE && (!spoken->heard || (__s32)(end - spoken->heard) > 0)) {
		spoken->heard = end;
		spoken->last = who;
	}
}

static __always_inline void listen_out(struct headers *headers)
{
	struct flow flow = {
		.machine = headers->ip.saddr,
		.peer = headers->ip.daddr,
		.machine_port = headers->tcp.source,
		.peer_port = headers->tcp.dest,
	};

	listen(headers, &flow, MACHINE_SPOKE);
}

// Whether somebody asks the machine something, and has to wait with it. He may
// begin a connection, hear what is said to him, and leave. If he has the last word
// already he is waited for, and may say the rest: without it there is no answer.
static __always_inline int asks_too_early(struct headers *headers, struct flow *flow)
{
	struct door door = {.machine = flow->machine, .port = flow->machine_port};
	__u64 *until = bpf_map_lookup_elem(&LATER, &door);
	struct spoken *spoken;

	if (!until || bpf_ktime_get_ns() >= *until || !end_of(headers))
		return 0;
	spoken = bpf_map_lookup_elem(&SPOKEN, flow);
	return !spoken || spoken->last != PEER_SPOKE;
}

// The machine or its copy says something on a connection that nobody owns.
static __always_inline void says_in_vain(struct has *has, struct headers *headers)
{
	__u32 end = end_of(headers);

	if (end && (!has->said || (__s32)(end - has->said) > 0))
		has->said = end;
}

// The copy says something on a connection that it has. At first its kernel says
// again what nobody has heard. Only what comes then is from the server.
static __always_inline void serves(struct has *has, struct __sk_buff *skb, struct headers *headers)
{
	__u32 end = end_of(headers);

	machine_ends(&has->ending, headers);
	ends(has);
	if (headers->tcp.syn)
		has->said = begins_with(headers);
	if (end && (!has->said || (__s32)(end - has->said) > 0))
		has->served = 1;
	saw(skb, has->cut, COPY_SAID);
}

// A cut as it is just now. If nobody has decided in time the connections are the
// original's again, whatever has become of those who were to decide. Whoever
// changes the owner first has decided it: that is one instruction, here and in
// decide().
static __always_inline struct cut *cut_of(__u32 *id)
{
	struct cut *cut = bpf_map_lookup_elem(&CUTS, id);

	if (cut && cut->owner == NOBODY && cut->until && bpf_ktime_get_ns() > cut->until)
		__sync_val_compare_and_swap(&cut->owner, NOBODY, ORIGINAL);
	return cut;
}

static __always_inline struct cut *said_on(struct headers *headers, __u32 *id, struct has **has)
{
	struct flow flow = {
		.machine = headers->ip.saddr,
		.peer = headers->ip.daddr,
		.machine_port = headers->tcp.source,
		.peer_port = headers->tcp.dest,
	};

	*has = bpf_map_lookup_elem(&FLOWS, &flow);
	if (!*has)
		return NULL;
	__builtin_memcpy((*has)->hop, headers->ethernet.h_dest, ETH_ALEN);
	*id = (*has)->cut;
	return cut_of(id);
}

// What the kernel says if somebody else has written it down before.
#define IS_THERE (-17)

// A way for a connection, or not nothing if there is none. It may have one already: what begins it
// has come twice, and is looked at on another processor just now.
static __always_inline long make_way(struct flow *flow)
{
	struct far far = {.machine = flow->machine};
	struct way way = {};
	long failed;

	for (int tries = 0; tries < 16; tries++) {
		far.port = bpf_htons(FIRST_WAY + bpf_get_prandom_u32() % ALL_WAYS);
		if (bpf_map_update_elem(&FARS, &far, flow, BPF_NOEXIST))
			continue;
		way.port = far.port;
		failed = bpf_map_update_elem(&WAYS, flow, &way, BPF_NOEXIST);
		if (!failed)
			return 0;
		bpf_map_delete_elem(&FARS, &far);
		return failed != IS_THERE;
	}
	return 1;
}

static __always_inline void leave_way(struct flow *flow)
{
	struct far far = {.machine = flow->machine};
	struct way *way = bpf_map_lookup_elem(&WAYS, flow);

	if (!way)
		return;
	far.port = way->port;
	bpf_map_delete_elem(&FARS, &far);
	bpf_map_delete_elem(&WAYS, flow);
}

// Somebody begins a connection: whose it is follows from where the others from
// his address are, if they stay together, or else from what he says, so that it
// is the same when he says it again.
static __always_inline struct cut *begun(struct headers *headers, struct flow *flow, __u32 *id)
{
	struct home home = {.machine = flow->machine, .peer = flow->peer, .port = flow->machine_port};
	struct door door = {.machine = flow->machine, .port = flow->machine_port};
	struct has has = {.begun = headers->tcp.seq, .young = 1, .last = bpf_ktime_get_ns()};
	__u32 *known = bpf_map_lookup_elem(&HOMES, &home);
	struct share *share = bpf_map_lookup_elem(&SHARES, &door);
	struct has *other;
	struct cut *cut;
	__u32 what, whose, alone = share ? share->alone : 0;
	long failed;

	// If everybody goes to a copy nobody decides otherwise, and whoever says so has not
	// come by the edge.
	if (flags_of(headers) & DECIDED && !alone)
		return NULL;
	if (known) {
		*id = *known;
	} else {
		if (!share)
			return NULL;
		what = flow->peer;
		if (!share->together)
			what ^= ((__u32)flow->peer_port << 16 | flow->peer_port) ^ headers->tcp.seq;
		whose = mixed(what) % (share->copies + 1);
		*id = whose && whose <= COPIES ? share->cuts[whose - 1] : 0;
		if (alone)
			*id = alone;
		if (share->together)
			bpf_map_update_elem(&HOMES, &home, id, BPF_NOEXIST);
	}
	if (!*id)
		return NULL;
	cut = cut_of(id);
	if (!cut || cut->owner == ORIGINAL)
		return NULL;
	// While it is not decided where his others go, he has to say it again.
	if (cut->owner == NOBODY)
		return cut;
	// Nor while the copy is told of the ways that there are: this would be one
	// that it does not know. If that takes too long whoever tells it is gone, or
	// does it once more: until then this one comes by the copy's tap.
	if (cut->how == BOTH && bpf_ktime_get_ns() <= cut->until)
		return cut;
	// If there is no room to remember it, it is the original's. Not if that is to stop, and
	// has nothing to say any more: then he has to say it again, until there is room.
	if (cut->how == FAR && make_way(flow))
		return alone ? cut : NULL;
	has.cut = *id;
	__builtin_memcpy(has.hop, headers->ethernet.h_source, ETH_ALEN);
	failed = bpf_map_update_elem(&FLOWS, flow, &has, BPF_NOEXIST);
	if (failed == IS_THERE) {
		// What he says has come twice, and another processor has just written it down. Or a copy
		// has one with the same two ends, which is known here by another port.
		other = bpf_map_lookup_elem(&FLOWS, flow);
		return alone || (other && other->cut == *id && !other->goes_by) ? cut : NULL;
	}
	if (failed) {
		leave_way(flow);
		return alone ? cut : NULL;
	}
	return cut;
}

// One that an original had by another port, and that is a cut's now. From here on it is
// known by the port that the machine knows.
static __always_inline struct has *by_its_own_port(struct flow *flow)
{
	struct other *own = bpf_map_lookup_elem(&OWNS, flow);
	__be16 port = flow->machine_port;
	struct has *has;

	if (!own)
		return NULL;
	flow->machine_port = own->port;
	has = bpf_map_lookup_elem(&FLOWS, flow);
	if (has && has->goes_by == port)
		return has;
	flow->machine_port = port;
	return NULL;
}

static __always_inline struct cut *heard_on(struct headers *headers, struct flow *flow, __u32 *id)
{
	struct has *has;
	struct cut *cut;

	flow->machine = headers->ip.daddr;
	flow->peer = headers->ip.saddr;
	flow->machine_port = headers->tcp.dest;
	flow->peer_port = headers->tcp.source;
	has = bpf_map_lookup_elem(&FLOWS, flow);
	// The copy's is known here by another port. By this one the original has begun one
	// since it has started again.
	if (has && has->goes_by && has->goes_by != flow->machine_port)
		has = NULL;
	if (!has)
		has = by_its_own_port(flow);
	if (!has)
		return begins(headers) ? begun(headers, flow, id) : NULL;
	__builtin_memcpy(has->hop, headers->ethernet.h_source, ETH_ALEN);
	*id = has->cut;
	cut = cut_of(id);
	// If it was said at the edge that he is new, his end was there as well.
	if (cut && cut->owner == COPY &&
	    (is_another(headers, has->begun, has->ending.over) ||
	     (begins(headers) && flags_of(headers) & DECIDED && cut->is & HAS_AN_EDGE))) {
		bpf_map_delete_elem(&FLOWS, flow);
		leave_way(flow);
		return begun(headers, flow, id);
	}
	if (cut && cut->owner == COPY && has->young && !begins(headers)) {
		if (is_elsewhere(headers, has->begun, has->said)) {
			bpf_map_delete_elem(&FLOWS, flow);
			leave_way(flow);
			return NULL;
		}
		has->young = 0;
	}
	if (cut && cut->owner == COPY) {
		if (begins(headers))
			has->last = bpf_ktime_get_ns();
		client_ends(&has->ending, headers);
		ends(has);
	}
	return cut;
}

// A frame goes in at the original's tap, as if the original had sent it.
static __always_inline int as_the_original(struct __sk_buff *skb, __u32 original_tap)
{
	skb->mark = OF_A_COPY;
	return bpf_redirect(original_tap, BPF_F_INGRESS);
}

// The sum over a header that is not in the frame yet, with a sum of zero in it.
static __always_inline __sum16 check(void *header, __u32 length)
{
	__s64 sum = bpf_csum_diff(NULL, 0, header, length, 0);

	sum = (sum & 0xffff) + (sum >> 16);
	sum = (sum & 0xffff) + (sum >> 16);
	return ~sum;
}

// "That host cannot be reached", or "that is too long for the way from here on":
// an ICMP header, and what it is about.
#define UNREACHABLE 3
#define HOST 1
#define TOO_LONG 4

struct unreachable {
	__u8 type;
	__u8 code;
	__sum16 check;
	__be32 unused;
	struct iphdr dropped;
	__be16 source; // where the segment begins
	__be16 dest;
	__be32 number;
};

// Answers a segment that is dropped because nobody owns the connection: "that
// host cannot be reached just now". Without it TCP asks again after ever longer
// times, and most of these would be over long after the connection is given. With
// it TCP does not double the time (RFC 6069), and asks four or five times a
// second. For a connection that stands this is no error. One that is only being
// made would end by it: whoever begins gets no answer. Nor does what only says that
// something has been heard, for that is not said again: the kernel remembers this
// answer, and a program that asks it whether its new connection has come about would
// be told that there is no way.
static __always_inline int not_now(struct __sk_buff *skb, struct headers *headers)
{
	struct ethhdr ethernet;
	struct {
		struct iphdr ip;
		struct unreachable says;
	} answer = {
		.ip = {.version = 4, .ihl = 5, .ttl = 64, .protocol = IPPROTO_ICMP, .tot_len = bpf_htons(sizeof(answer))},
		.says = {.type = UNREACHABLE, .code = HOST},
	};
	const __u32 ahead = sizeof(struct iphdr) + sizeof(struct tcphdr);

	if (headers->tcp.syn || headers->tcp.rst || next_after(headers) == bpf_ntohl(headers->tcp.seq))
		return 0;
	__builtin_memcpy(ethernet.h_source, headers->ethernet.h_dest, ETH_ALEN);
	__builtin_memcpy(ethernet.h_dest, headers->ethernet.h_source, ETH_ALEN);
	ethernet.h_proto = bpf_htons(ETH_P_IP);
	answer.ip.saddr = headers->ip.daddr;
	answer.ip.daddr = headers->ip.saddr;
	answer.ip.check = check(&answer.ip, sizeof(answer.ip));
	__builtin_memcpy(&answer.says.dropped, &headers->ip, sizeof(answer.says.dropped));
	answer.says.source = headers->tcp.source;
	answer.says.dest = headers->tcp.dest;
	answer.says.number = headers->tcp.seq;
	answer.says.check = check(&answer.says, sizeof(answer.says));
	// The card may still have to fill in the sum of the segment. It must not do
	// so in the answer. The kernel forgets that when the place is cut off, and
	// something is written then.
	return !bpf_skb_change_tail(skb, ETH_HLEN + ahead + sizeof(answer), 0) &&
	       !bpf_skb_adjust_room(skb, -(__s32)ahead, BPF_ADJ_ROOM_MAC, 0) &&
	       !bpf_skb_store_bytes(skb, 0, &ethernet, sizeof(ethernet), BPF_F_RECOMPUTE_CSUM) &&
	       !bpf_skb_store_bytes(skb, ETH_HLEN, &answer, sizeof(answer), BPF_F_RECOMPUTE_CSUM);
}

// The same to a machine, by its own tap.
static __always_inline int not_now_here(struct __sk_buff *skb, struct headers *headers)
{
	return not_now(skb, headers) ? bpf_redirect(skb->ifindex, 0) : TCX_DROP;
}

// One more header around something short. If it is the first segment of a
// connection, the far end learns from it whom its way stands for: that is the
// header's number.
static __always_inline long wrap(struct __sk_buff *skb, __be32 from, __be32 to, __be16 way)
{
	struct iphdr outer = {
		.version = 4,
		.ihl = 5,
		.id = way,
		.ttl = 64,
		.protocol = IPPROTO_IPIP,
		.saddr = from,
		.daddr = to,
	};

	outer.tot_len = bpf_htons(skb->len - ETH_HLEN + sizeof(outer));
	outer.check = check(&outer, sizeof(outer));
	return bpf_skb_adjust_room(skb, sizeof(outer), BPF_ADJ_ROOM_MAC, BPF_F_ADJ_ROOM_ENCAP_L3_IPV4) ||
	       bpf_skb_store_bytes(skb, ETH_HLEN, &outer, sizeof(outer), 0);
}

// To the copy, wherever it is. Virtax carries it there as something that the
// original says to it.
static __always_inline int by_the_far_way(struct __sk_buff *skb, struct headers *headers, struct flow *flow,
					  struct cut *cut, __be16 way)
{
	__u32 original_tap = cut->original_tap;
	long failed;

	__builtin_memcpy(headers->ethernet.h_source, cut->original_mac, ETH_ALEN);
	__builtin_memcpy(headers->ethernet.h_dest, cut->copy_mac, ETH_ALEN);
	if (begins(headers))
		failed = wrap(skb, flow->machine, cut->copy_address, way);
	else
		failed = other_address(skb, offsetof(struct headers, ip.saddr), flow->peer, flow->machine) ||
			 other_address(skb, offsetof(struct headers, ip.daddr), flow->machine, cut->copy_address) ||
			 other_port(skb, offsetof(struct headers, tcp.source), flow->peer_port, way);
	return failed ? TCX_DROP : as_the_original(skb, original_tap);
}

// A router between the machine and a client says that a packet was too long for
// what comes after it. It says so to the address that the packet came from, but
// it is for whoever has the connection.
static __always_inline int too_long(struct __sk_buff *skb)
{
	struct {
		struct iphdr ip;
		struct unreachable says;
	} heard;
	struct flow flow = {};
	__u32 original_tap;
	struct has *has;
	struct cut *cut;

	if (skb->protocol != bpf_htons(ETH_P_IP) || bpf_skb_load_bytes(skb, ETH_HLEN, &heard, sizeof(heard)) ||
	    !is_plain(&heard.ip, IPPROTO_ICMP) || heard.says.type != UNREACHABLE || heard.says.code != TOO_LONG ||
	    !is_plain(&heard.says.dropped, IPPROTO_TCP))
		return TCX_NEXT;
	flow.machine = heard.says.dropped.saddr;
	flow.peer = heard.says.dropped.daddr;
	flow.machine_port = heard.says.source;
	flow.peer_port = heard.says.dest;
	has = bpf_map_lookup_elem(&FLOWS, &flow);
	cut = has ? bpf_map_lookup_elem(&CUTS, &has->cut) : NULL;
	if (!cut || cut->owner != COPY)
		return TCX_NEXT;
	original_tap = cut->original_tap;
	if (bpf_skb_store_bytes(skb, offsetof(struct ethhdr, h_dest), cut->copy_mac, ETH_ALEN, 0))
		return TCX_DROP;
	if (cut->how != FAR)
		return bpf_redirect(cut->copy_tap, 0);
	// What it is about bears the addresses that the client and the copy know,
	// and is right as it is.
	if (bpf_skb_store_bytes(skb, offsetof(struct ethhdr, h_source), cut->original_mac, ETH_ALEN, 0) ||
	    wrap(skb, flow.machine, cut->copy_address, 0))
		return TCX_DROP;
	return as_the_original(skb, original_tap);
}

// Whether a copy says this to one of the original's clients, by the far way, and
// to whom.
static __always_inline struct has *is_from_far(struct headers *headers, struct flow *flow)
{
	struct far far = {.machine = headers->ip.daddr, .port = headers->tcp.dest};
	struct flow *whose = bpf_map_lookup_elem(&FARS, &far);
	struct has *has;
	struct cut *cut;

	if (!whose)
		return NULL;
	*flow = *whose;
	has = bpf_map_lookup_elem(&FLOWS, flow);
	if (!has)
		return NULL;
	cut = bpf_map_lookup_elem(&CUTS, &has->cut);
	if (!cut || cut->owner != COPY || cut->how == NEAR || headers->ip.saddr != cut->copy_address ||
	    headers->tcp.source != flow->machine_port)
		return NULL;
	return has;
}

// A copy that is made on another worker knows the ways before it is decided whose the
// connections are, and says something once more to whoever has not heard it. That is not true
// yet, and nothing for the original, which would answer that it has no such connection.
static __always_inline int is_too_early(struct headers *headers)
{
	struct far far = {.machine = headers->ip.daddr, .port = headers->tcp.dest};
	struct flow *whose = bpf_map_lookup_elem(&FARS, &far);
	struct flow flow;
	struct has *has;
	struct cut *cut;

	if (!whose)
		return 0;
	flow = *whose;
	has = bpf_map_lookup_elem(&FLOWS, &flow);
	cut = has ? bpf_map_lookup_elem(&CUTS, &has->cut) : NULL;
	return cut && cut->owner != COPY && cut->how == FAR && headers->ip.saddr == cut->copy_address;
}

static __always_inline long other_number(struct __sk_buff *skb, __be16 was, __be16 is)
{
	return bpf_l3_csum_replace(skb, offsetof(struct headers, ip.check), was, is, sizeof(is)) ||
	       bpf_skb_store_bytes(skb, offsetof(struct headers, ip.id), &is, sizeof(is), 0);
}

// The original knows nothing of it. It goes out from there with the addresses
// that the client knows.
static __always_inline int from_far(struct __sk_buff *skb, struct headers *headers, struct flow *flow, struct has *has)
{
	struct cut *cut = bpf_map_lookup_elem(&CUTS, &has->cut);
	__be16 port, goes_by = has->goes_by, number = headers->ip.id;
	int is_first = begins(headers);
	__u32 original_tap;
	__be32 copy;

	if (!cut)
		return TCX_DROP;
	original_tap = cut->original_tap;
	copy = headers->ip.saddr;
	port = headers->tcp.dest;
	serves(has, skb, headers);
	__builtin_memcpy(headers->ethernet.h_source, cut->original_mac, ETH_ALEN);
	__builtin_memcpy(headers->ethernet.h_dest, has->hop, ETH_ALEN);
	if (other_address(skb, offsetof(struct headers, ip.saddr), copy, flow->machine) ||
	    other_address(skb, offsetof(struct headers, ip.daddr), flow->machine, flow->peer) ||
	    other_port(skb, offsetof(struct headers, tcp.dest), port, flow->peer_port) ||
	    (goes_by && other_port(skb, offsetof(struct headers, tcp.source), flow->machine_port, goes_by)) ||
	    (is_first && other_number(skb, number, THE_COPYS)))
		return TCX_DROP;
	return as_the_original(skb, original_tap);
}

// Whether the original has nothing to say, whoever it is to: it leaves as a whole,
// or has left. Those excepted who are still served there, by a door. As long as that is
// not decided it may be the one again that says this.
#define NOT_NOW 1
#define NO_MORE 2

static __always_inline int says_nothing(struct __sk_buff *skb, struct headers *headers)
{
	struct door door = {};
	__u32 id = skb->ifindex, *with = bpf_map_lookup_elem(&LEAVES, &id), owner;
	struct cut *cut;

	if (!with || skb->protocol == bpf_htons(ETH_P_ARP))
		return 0;
	id = *with;
	cut = cut_of(&id);
	owner = cut ? cut->owner : ORIGINAL;
	if (owner == ORIGINAL)
		return 0;
	if (headers) {
		door.machine = headers->ip.saddr;
		door.port = headers->tcp.source;
		if (bpf_map_lookup_elem(&SHARES, &door) || bpf_map_lookup_elem(&BESIDE, &door))
			return 0;
	}
	saw(skb, id, owner == NOBODY ? HELD_SAID : LATE_SAID);
	return owner == NOBODY ? NOT_NOW : NO_MORE;
}

// The original says something that is nobody else's. If it begins with that, and the valve would
// know of a copy's connection with the same two ends, this is written there.
static __always_inline int as_its_own(struct __sk_buff *skb, struct headers *headers)
{
	__be16 was = headers->ip.id, is = NOBODY_ELSE;
	__u32 tap = skb->ifindex;

	if (!begins(headers))
		return TCX_NEXT;
	// Or its kernel has just this number there by chance, and nobody knows yet.
	if (!bpf_map_lookup_elem(&KNOWS, &tap))
		is = was == NOBODY_ELSE ? 0 : was;
	if (was == is)
		return TCX_NEXT;
	return other_number(skb, was, is) ? TCX_DROP : TCX_NEXT;
}

// The original has started again, and says something on a connection of its own. If
// that has both ends of one of the copy's it goes by another port from its first
// segment on, and stays there when the copy's is over.
static __always_inline int by_another_port(struct __sk_buff *skb, struct headers *headers, int is_new)
{
	struct flow flow = {
		.machine = headers->ip.saddr,
		.peer = headers->ip.daddr,
		.machine_port = headers->tcp.source,
		.peer_port = headers->tcp.dest,
	};
	struct other *known = bpf_map_lookup_elem(&OTHERS, &flow), other = {.tap = skb->ifindex};
	struct other own = {.port = flow.machine_port, .tap = skb->ifindex};
	struct flow there = flow;

	if (known && known->tap == other.tap) {
		other = *known;
	} else {
		if (!is_new)
			return as_its_own(skb, headers);
		if (!begins(headers))
			return TCX_DROP;
		for (int tries = 0; tries < 16 && !other.port; tries++) {
			there.machine_port = bpf_htons(FIRST_WAY + bpf_get_prandom_u32() % ALL_WAYS);
			if (!bpf_map_update_elem(&OWNS, &there, &own, BPF_NOEXIST))
				other.port = there.machine_port;
		}
		if (!other.port || bpf_map_update_elem(&OTHERS, &flow, &other, BPF_ANY))
			return TCX_DROP;
	}
	return other_port(skb, offsetof(struct headers, tcp.source), own.port, other.port) ? TCX_DROP : TCX_NEXT;
}

// What the original sends.
SEC("classifier")
int original_out(struct __sk_buff *skb)
{
	struct headers *headers;
	struct cut *cut;
	struct has *has;
	__u32 id = 0;

	if (skb->mark == OF_A_COPY) {
		skb->mark = 0;
		return TCX_NEXT;
	}
	headers = segment(skb);
	if (!headers)
		return says_nothing(skb, NULL) ? TCX_DROP : TCX_NEXT;
	cut = said_on(headers, &id, &has);
	// If it has started again since then this is another connection, and its own.
	if (!cut || cut->owner == ORIGINAL || cut->is & IS_ANOTHER) {
		int what;

		listen_out(headers);
		// It may leave with a later copy by now, whoever else has the same two ends.
		what = says_nothing(skb, headers);
		if (what)
			return what == NOT_NOW ? not_now_here(skb, headers) : TCX_DROP;
	}
	if (!cut)
		return by_another_port(skb, headers, 0);
	switch (cut->owner) {
	case ORIGINAL:
		saw(skb, id, ORIGINAL_SAID);
		return by_another_port(skb, headers, 0);
	case NOBODY:
		says_in_vain(has, headers);
		saw(skb, id, HELD_SAID);
		return not_now_here(skb, headers);
	default:
		// As long as he only seems to have begun he may wait for this.
		if (has->young && !is_answer(headers))
			return TCX_NEXT;
		// If the copy's goes by another port itself, this one is free.
		if (cut->is & IS_ANOTHER)
			return has->goes_by ? TCX_NEXT : by_another_port(skb, headers, 1);
		saw(skb, id, LATE_SAID);
		return TCX_DROP;
	}
}

// What is for the original.
SEC("classifier")
int original_in(struct __sk_buff *skb)
{
	struct headers *headers = segment(skb);
	struct flow flow = {}, own;
	struct has *has;
	struct way *way;
	struct cut *cut;
	struct other *other;
	__u32 id = 0, owner;
	__be16 port, flags;

	if (skb->mark == OF_A_PROBE)
		return as_the_original(skb, skb->ifindex);
	if (!headers)
		return too_long(skb);
	port = headers->tcp.dest;
	has = is_from_far(headers, &flow);
	if (has)
		return from_far(skb, headers, &flow, has);
	if (is_too_early(headers))
		return TCX_DROP;
	cut = heard_on(headers, &flow, &id);
	owner = cut ? cut->owner : ORIGINAL;
	own = flow;
	// What goes out by another port is known by its own here.
	if (!cut && (other = bpf_map_lookup_elem(&OWNS, &flow)) && other->tap == skb->ifindex)
		own.machine_port = other->port;
	if (owner == ORIGINAL) {
		if (asks_too_early(headers, &flow)) {
			id = skb->ifindex;
			return not_now(skb, headers) ? as_the_original(skb, id) : TCX_DROP;
		}
		listen(headers, &own, PEER_SPOKE);
	}
	if (cut && owner == NOBODY) {
		saw(skb, id, HELD_HEARD);
		id = cut->original_tap;
		return not_now(skb, headers) ? as_the_original(skb, id) : TCX_DROP;
	}
	flags = flags_of(headers);
	// That it was decided at the edge is nothing for a machine to see.
	if (begins(headers) && flags & DECIDED) {
		if (other_port(skb, FLAGS, flags, flags & ~DECIDED))
			return TCX_DROP;
		headers = segment(skb);
		if (!headers)
			return TCX_DROP;
	}
	// And whoever hears it gets it by that.
	if (own.machine_port != port) {
		if (other_port(skb, offsetof(struct headers, tcp.dest), port, own.machine_port))
			return TCX_DROP;
		headers = segment(skb);
		if (!headers)
			return TCX_DROP;
	}
	if (!cut)
		return TCX_NEXT;
	if (owner == ORIGINAL) {
		saw(skb, id, ORIGINAL_HEARD);
		return TCX_NEXT;
	}
	if (cut->how == FAR) {
		way = bpf_map_lookup_elem(&WAYS, &flow);
		if (!way) {
			saw(skb, id, HELD_HEARD);
			return TCX_DROP;
		}
		saw(skb, id, COPY_HEARD);
		return by_the_far_way(skb, headers, &flow, cut, way->port);
	}
	// He begins, and is not remembered: not yet, or there is no room. If the copy heard of it
	// now nobody would hear its answer.
	if (!bpf_map_lookup_elem(&FLOWS, &flow)) {
		saw(skb, id, HELD_HEARD);
		return TCX_DROP;
	}
	__builtin_memcpy(headers->ethernet.h_dest, cut->copy_mac, ETH_ALEN);
	saw(skb, id, COPY_HEARD);
	return bpf_redirect(cut->copy_tap, 0);
}

// What a copy sends: a fence. Out go the connections it owns, by the
// original's tap, where Virtax judges and carries them as the original's. Not
// once it is reached by the far way: of whom it speaks to by its tap even then
// it was not told, and what he answers would be that of a stranger. He says
// again that he begins, and so it learns his way. And if it stays, what it says
// by the address that Virtax has given it.
SEC("classifier")
int copy_out(struct __sk_buff *skb)
{
	struct headers *headers;
	struct cut *cut;
	struct has *has;
	__u32 id = 0;
	__be32 *own;

	// Virtax answers these itself, on the same tap. Nothing leaves.
	if (skb->protocol == bpf_htons(ETH_P_ARP))
		return TCX_NEXT;
	headers = segment(skb);
	if (headers) {
		cut = said_on(headers, &id, &has);
		if (cut && cut->owner == COPY && cut->copy_tap == skb->ifindex && cut->how != FAR) {
			serves(has, skb, headers);
			__builtin_memcpy(headers->ethernet.h_source, cut->original_mac, ETH_ALEN);
			if (has->goes_by && other_port(skb, offsetof(struct headers, tcp.source), headers->tcp.source, has->goes_by))
				return TCX_DROP;
			return as_the_original(skb, cut->original_tap);
		}
		if (cut && cut->owner == NOBODY) {
			says_in_vain(has, headers);
			saw(skb, skb->ifindex, FENCED);
			return not_now_here(skb, headers);
		}
	}
	id = skb->ifindex;
	own = bpf_map_lookup_elem(&OWN, &id);
	if (own && skb->protocol == bpf_htons(ETH_P_IP)) {
		__be32 from;

		if (!bpf_skb_load_bytes(skb, ETH_HLEN + offsetof(struct iphdr, saddr), &from, sizeof(from)) &&
		    from == *own)
			return TCX_NEXT;
	}
	saw(skb, id, FENCED);
	return TCX_DROP;
}

// The decision. Nothing goes by here: this is run once, from outside, with what
// is asked. Not nothing: somebody owns the cut already, or it is not there.
SEC("classifier")
int decide(struct __sk_buff *skb)
{
	struct decision *asked = start_of(skb, sizeof(*asked));
	struct cut *cut;
	__u32 id;

	if (!asked)
		return 1;
	id = asked->cut;
	cut = cut_of(&id);
	if (!cut || cut->owner != NOBODY)
		return 1;
	// Nobody is led by these before the copy is the owner. For a copy on another worker the address is
	// there already, so that nothing it says too early gets any further.
	cut->copy_tap = asked->copy_tap;
	__builtin_memcpy(cut->copy_mac, asked->copy_mac, ETH_ALEN);
	cut->copy_address = asked->copy_address;
	return __sync_val_compare_and_swap(&cut->owner, NOBODY, asked->owner) != NOBODY;
}

char LICENSE[] SEC("license") = "GPL";
