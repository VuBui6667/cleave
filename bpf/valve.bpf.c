// SPDX-License-Identifier: GPL-2.0-only
//
// The valve. It sits on the taps of a machine and of its copy, on the worker,
// ahead of Virtax's own program, and holds the one answer to the question who
// speaks on a connection. The answer lives here and not in the machines:
// memory that is copied cannot decide anything, the decision would be copied
// with it.

#include <stddef.h>

#include <linux/bpf.h>
#include <linux/if_ether.h>
#include <linux/in.h>
#include <linux/ip.h>
#include <linux/tcp.h>

#include <bpf/bpf_endian.h>
#include <bpf/bpf_helpers.h>

// On a frame of a copy while it goes in at the original's tap. Only a redirect
// of ours sets it: a machine cannot.
#define OF_A_COPY 0xc1ea7e01u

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

struct cut {
	__u32 owner;
	__u32 original_tap;
	__u32 copy_tap;
	__u8 original_mac[ETH_ALEN];
	__u8 copy_mac[ETH_ALEN];
};

// Who has a connection, and how far it is.
struct has {
	__u32 cut;
	__be32 begun;  // the number that a client who came by a share began with
	__u32 over;    // who has said that nothing more comes
	__u32 pad;
	__u64 last;    // when somebody spoke, once one has said so
};

#define CLIENT_ENDS 1
#define MACHINE_ENDS 2

// Where new connections of the original go to it and to its copies in turn.
#define COPIES 7

struct door {
	__be32 machine;
	__be16 port;
	__u16 pad;
};

struct share {
	__u32 together; // all that come from one address go to the same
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

struct headers {
	struct ethhdr ethernet;
	struct iphdr ip;
	struct tcphdr tcp;
} __attribute__((packed));

// The headers of a whole TCP segment over IPv4 without options, or nothing.
static __always_inline struct headers *segment(struct __sk_buff *skb)
{
	struct headers *headers = (void *)(long)skb->data;

	if ((void *)(headers + 1) > (void *)(long)skb->data_end) {
		if (bpf_skb_pull_data(skb, sizeof(*headers)))
			return NULL;
		headers = (void *)(long)skb->data;
		if ((void *)(headers + 1) > (void *)(long)skb->data_end)
			return NULL;
	}
	if (headers->ethernet.h_proto != bpf_htons(ETH_P_IP) || headers->ip.ihl != 5 ||
	    headers->ip.protocol != IPPROTO_TCP || headers->ip.frag_off & bpf_htons(0x3fff))
		return NULL;
	return headers;
}

// Whoever has said all, or breaks off, has nothing more to say. Not before both
// have, and some time after, is a connection over: something may have been lost.
static __always_inline void marks(struct has *has, struct headers *headers, __u32 who)
{
	if (headers->tcp.rst)
		has->over = CLIENT_ENDS | MACHINE_ENDS;
	else if (headers->tcp.fin)
		has->over |= who;
	if (has->over)
		has->last = bpf_ktime_get_ns();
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
	*id = (*has)->cut;
	return bpf_map_lookup_elem(&CUTS, id);
}

// Somebody begins a connection: whose it is follows from where the others from
// his address are, if they stay together, or else from what he says, so that it
// is the same when he says it again.
static __always_inline struct cut *begun(struct headers *headers, struct flow *flow, __u32 *id)
{
	struct home home = {.machine = flow->machine, .peer = flow->peer, .port = flow->machine_port};
	struct door door = {.machine = flow->machine, .port = flow->machine_port};
	struct has has = {.begun = headers->tcp.seq};
	__u32 *known = bpf_map_lookup_elem(&HOMES, &home);
	struct share *share;
	struct cut *cut;
	__u32 mixed, whose;

	if (known) {
		*id = *known;
	} else {
		share = bpf_map_lookup_elem(&SHARES, &door);
		if (!share)
			return NULL;
		mixed = flow->peer;
		if (!share->together)
			mixed ^= ((__u32)flow->peer_port << 16 | flow->peer_port) ^ headers->tcp.seq;
		mixed = (mixed ^ mixed >> 16) * 0x45d9f3bu;
		mixed = (mixed ^ mixed >> 16) * 0x45d9f3bu;
		whose = (mixed ^ mixed >> 16) % (share->copies + 1);
		*id = whose && whose <= COPIES ? share->cuts[whose - 1] : 0;
		if (share->together)
			bpf_map_update_elem(&HOMES, &home, id, BPF_NOEXIST);
	}
	if (!*id)
		return NULL;
	cut = bpf_map_lookup_elem(&CUTS, id);
	if (!cut || cut->owner == ORIGINAL)
		return NULL;
	// While it is not decided where his others go, he has to say it again.
	if (cut->owner == NOBODY)
		return cut;
	// If there is no room to remember it, it is the original's.
	has.cut = *id;
	if (bpf_map_update_elem(&FLOWS, flow, &has, BPF_NOEXIST))
		return NULL;
	return cut;
}

static __always_inline struct cut *heard_on(struct headers *headers, __u32 *id)
{
	struct flow flow = {
		.machine = headers->ip.daddr,
		.peer = headers->ip.saddr,
		.machine_port = headers->tcp.dest,
		.peer_port = headers->tcp.source,
	};
	struct has *has = bpf_map_lookup_elem(&FLOWS, &flow);
	int begins = headers->tcp.syn && !headers->tcp.ack;
	struct cut *cut;

	if (!has)
		return begins ? begun(headers, &flow, id) : NULL;
	*id = has->cut;
	cut = bpf_map_lookup_elem(&CUTS, id);
	// Somebody begins a connection by the port of one that the copy had: that
	// one is over, and whoever is new comes to the original.
	if (cut && cut->owner == COPY && begins && headers->tcp.seq != has->begun) {
		bpf_map_delete_elem(&FLOWS, &flow);
		return begun(headers, &flow, id);
	}
	if (cut && cut->owner == COPY)
		marks(has, headers, CLIENT_ENDS);
	return cut;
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
		return TCX_NEXT;
	cut = said_on(headers, &id, &has);
	if (!cut)
		return TCX_NEXT;
	switch (cut->owner) {
	case ORIGINAL:
		saw(skb, id, ORIGINAL_SAID);
		return TCX_NEXT;
	case NOBODY:
		saw(skb, id, HELD_SAID);
		return TCX_DROP;
	default:
		saw(skb, id, LATE_SAID);
		return TCX_DROP;
	}
}

// What is for the original.
SEC("classifier")
int original_in(struct __sk_buff *skb)
{
	struct headers *headers = segment(skb);
	struct cut *cut;
	__u32 id = 0;

	if (!headers)
		return TCX_NEXT;
	cut = heard_on(headers, &id);
	if (!cut)
		return TCX_NEXT;
	switch (cut->owner) {
	case ORIGINAL:
		saw(skb, id, ORIGINAL_HEARD);
		return TCX_NEXT;
	case NOBODY:
		saw(skb, id, HELD_HEARD);
		return TCX_DROP;
	default:
		__builtin_memcpy(headers->ethernet.h_dest, cut->copy_mac, ETH_ALEN);
		saw(skb, id, COPY_HEARD);
		return bpf_redirect(cut->copy_tap, 0);
	}
}

// What a copy sends: a fence. Out go the connections it owns, by the
// original's tap, where Virtax judges and carries them as the original's. And
// if it stays, what it says by the address that Virtax has given it.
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
		if (cut && cut->owner == COPY && cut->copy_tap == skb->ifindex) {
			marks(has, headers, MACHINE_ENDS);
			__builtin_memcpy(headers->ethernet.h_source, cut->original_mac, ETH_ALEN);
			saw(skb, id, COPY_SAID);
			skb->mark = OF_A_COPY;
			return bpf_redirect(cut->original_tap, BPF_F_INGRESS);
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

char LICENSE[] SEC("license") = "GPL";
