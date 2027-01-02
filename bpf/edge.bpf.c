// SPDX-License-Identifier: GPL-2.0-only
//
// The edge. It sits on the outside card of Virtax's ingress node, ahead of
// Virtax's own program, and knows who of those that come by a public port is
// with a copy. The copy has a public port of its own, which nobody is told of.
// Here the one is put in the place of the other, and back: so Virtax carries it
// to the copy by itself, wherever that is, and neither the original nor its
// worker has anything to do with it any more.
//
// And here it is decided whose a new connection is. If the original does not
// answer whoever begins one, or refuses him, he asks again, as TCP does, and is
// the copy's.
//
// The same is done on the tap of another machine of the cluster that is connected to
// the original, whoever of the two has begun that. For it the original's own address is
// what the public one is for those from outside, and each of the original's ports a
// door. There a frame also has the hardware address of the machine that it is for.

#include "segment.h"

// A public port.
struct door {
	__be32 address;
	__be16 port;
	__u16 pad;
};

// Somebody from outside, and the door by which he has come.
struct caller {
	__be32 address;
	__be16 port;
	__u16 pad;
	struct door door;
};

// The original has begun another one with him, by the port of this one. The copy has none there any
// more, or nobody has looked.
#define MAY_BE_OVER 1
#define IS_OVER 2

// He is with a copy, and this is its own door.
struct with {
	struct door copy;
	__be32 begun; // the number that he began with, if he did so here
	struct ending ending;
	__u8 young;   // he has begun, and not gone on yet
	__u8 here;    // he has begun here: the original never had him
	__u8 came;    // he has said something since he is known here
	__u8 again;   // one of these, if it has, with the number that is in begun
	__u32 answer; // while he is young: what the copy begins with, if it has answered
	__u64 last; // when he began, or said so again, and then when somebody spoke, once one has ended it
};

// Every door that a copy has another one for. New ones go to the original and to
// these copies in turn.
#define COPIES 7

struct share {
	__u32 alone; // the original is not there: they are the copies'
	__u32 copies;
	struct door doors[COPIES];
};

// Whoever has begun and was sent to the original.
struct first {
	__be32 begun;
	__u32 answered;
	__u64 at;
};

struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(map_flags, BPF_F_NO_PREALLOC);
	__uint(max_entries, 1 << 18);
	__type(key, struct caller);
	__type(value, struct with);
} EDGE_WITH SEC(".maps");

struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(max_entries, 1024);
	__type(key, struct door);
	__type(value, struct share);
} EDGE_SHARES SEC(".maps");

// From a copy's own door to the one that its clients know.
struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(map_flags, BPF_F_NO_PREALLOC);
	__uint(max_entries, 65536);
	__type(key, struct door);
	__type(value, struct door);
} EDGE_BACK SEC(".maps");

// The same for a connection that the machine has begun, by its other end and the copy's
// door: two of them may have the same port, and be known by different ones.
struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(map_flags, BPF_F_NO_PREALLOC);
	__uint(max_entries, 65536);
	__type(key, struct caller);
	__type(value, struct door);
} EDGE_OWN SEC(".maps");

struct {
	__uint(type, BPF_MAP_TYPE_LRU_HASH);
	__uint(max_entries, 1 << 16);
	__type(key, struct caller);
	__type(value, struct first);
} EDGE_FIRST SEC(".maps");

static __always_inline void ends(struct with *with)
{
	if (with->ending.over)
		with->last = bpf_ktime_get_ns();
}

// Somebody begins. Nothing: he is not a copy's, as far as this is decided here.
static __always_inline struct with *begun(struct headers *headers, struct caller *caller, int *decided)
{
	struct share *share = bpf_map_lookup_elem(&EDGE_SHARES, &caller->door);
	__u64 now = bpf_ktime_get_ns();
	struct with with = {.begun = headers->tcp.seq, .young = 1, .here = 1, .came = 1, .last = now};
	struct first *before, first = {.begun = headers->tcp.seq, .at = now};
	__u32 whose, copies;

	if (!share)
		return NULL;
	copies = share->copies;
	if (!copies || copies > COPIES) {
		bpf_map_update_elem(&EDGE_FIRST, caller, &first, BPF_ANY);
		return NULL;
	}
	whose = mixed(caller->address ^ ((__u32)caller->port << 16 | caller->port) ^ headers->tcp.seq);
	before = bpf_map_lookup_elem(&EDGE_FIRST, caller);
	if (before && before->begun != first.begun)
		before = NULL;
	// Whom the original has answered, and who asks again, has not heard it. But if all of
	// its clients have left it nobody is served there any more, and the answer may have been
	// the copy's: it said that by way of the original's worker until this was known here.
	if (before && before->answered && !share->alone)
		whose = 0;
	else if (before || share->alone)
		whose = whose % copies + 1;
	else
		whose = whose % (copies + 1);
	if (!whose) {
		*decided = 1;
		if (!before)
			bpf_map_update_elem(&EDGE_FIRST, caller, &first, BPF_ANY);
		return NULL;
	}
	whose--;
	barrier_var(whose); // the kernel wants to see that it is one of them
	if (whose >= COPIES)
		return NULL;
	with.copy = share->doors[whose];
	// If there is no room to remember it, it is the original's. So it is if he
	// whose address it bears goes on elsewhere just now, and it is forgotten.
	*decided = 1;
	if (bpf_map_update_elem(&EDGE_WITH, caller, &with, BPF_NOEXIST))
		return NULL;
	return bpf_map_lookup_elem(&EDGE_WITH, caller);
}

// Between two machines a frame has their hardware addresses, which Virtax makes from
// the others. On the card of an ingress node no frame has such a one.
static __always_inline void other_hardware(__u8 *at, __be32 from, __be32 to)
{
	__u8 is[ETH_ALEN] = {2}, wanted[ETH_ALEN] = {2};

	__builtin_memcpy(is + 2, &from, sizeof(from));
	__builtin_memcpy(wanted + 2, &to, sizeof(to));
	if (!__builtin_memcmp(at, is, ETH_ALEN))
		__builtin_memcpy(at, wanted, ETH_ALEN);
}

static __always_inline long other_door(struct __sk_buff *skb, __u32 address, __u32 port, struct door *from,
				       struct door *to)
{
	return (from->address != to->address && other_address(skb, address, from->address, to->address)) ||
	       (from->port != to->port && other_port(skb, port, from->port, to->port));
}

// The original refuses whoever begins: it runs, but nobody serves there yet, or
// any more. As long as a copy has new ones as well he is not told: he asks again
// and is the copy's, as if there had been no answer.
static __always_inline int refuses(struct headers *headers, struct first *first, struct door *door)
{
	struct share *share;

	if (!headers->tcp.rst || first->answered || bpf_ntohl(headers->tcp.ack_seq) != bpf_ntohl(first->begun) + 1)
		return 0;
	share = bpf_map_lookup_elem(&EDGE_SHARES, door);
	return share && share->copies;
}

// What comes from outside.
SEC("classifier")
int edge_in(struct __sk_buff *skb)
{
	struct headers *headers = segment(skb);
	struct caller caller = {};
	struct door copy;
	struct with *with;
	int decided = 0, breaks;
	__be16 flags;

	if (!headers)
		return TCX_NEXT;
	caller.address = headers->ip.saddr;
	caller.port = headers->tcp.source;
	caller.door.address = headers->ip.daddr;
	caller.door.port = headers->tcp.dest;
	with = bpf_map_lookup_elem(&EDGE_WITH, &caller);
	if (with && (is_another(headers, with->begun, with->ending.over) ||
		     (with->young && !begins(headers) && is_elsewhere(headers, with->begun, with->answer)))) {
		bpf_map_delete_elem(&EDGE_WITH, &caller);
		with = NULL;
	}
	// The original has begun another one by the port of one that is over, and this answers it.
	// Nobody may have seen the end of that one, but he who answers knows nothing of it.
	if (with && answers(headers) &&
	    (with->ending.over || (with->again && bpf_ntohl(headers->tcp.ack_seq) == bpf_ntohl(with->begun) + 1))) {
		bpf_map_delete_elem(&EDGE_WITH, &caller);
		with = NULL;
	}
	// Or he still knows that one, and only says how far he has heard it. Whoever has begun has to
	// hear this: he breaks it off, and begins again. The copy may still know it too, and be silent.
	// But he may say the same if the copy still has it, and then nobody is to break it off.
	if (with && with->again == IS_OVER && only_hears(headers))
		with = NULL;
	if (!with && begins(headers))
		with = begun(headers, &caller, &decided);
	if (!with) {
		// Only from here is it said that it has been decided.
		__be16 now = flags_of(headers), right = decided ? now | DECIDED : now & ~DECIDED;

		return now != right && other_port(skb, FLAGS, now, right) ? TCX_DROP : TCX_NEXT;
	}
	if (begins(headers))
		with->last = bpf_ktime_get_ns();
	else
		with->young = 0;
	with->came = 1;
	client_ends(&with->ending, headers);
	ends(with);
	copy = with->copy;
	breaks = headers->tcp.rst;
	flags = flags_of(headers);
	other_hardware(headers->ethernet.h_dest, caller.door.address, copy.address);
	return other_door(skb, offsetof(struct headers, ip.daddr), offsetof(struct headers, tcp.dest), &caller.door,
			  &copy) ||
			       (breaks && !(flags & DECIDED) && other_port(skb, FLAGS, flags, flags | DECIDED)) ?
		       TCX_DROP :
		       TCX_NEXT;
}

// What goes out.
SEC("classifier")
int edge_out(struct __sk_buff *skb)
{
	struct headers *headers = segment(skb);
	struct door from = {}, *known, *own;
	struct caller caller = {};
	struct first *first;
	struct with *with;

	if (!headers)
		return TCX_NEXT;
	from.address = headers->ip.saddr;
	from.port = headers->tcp.source;
	caller.address = headers->ip.daddr;
	caller.port = headers->tcp.dest;
	caller.door = from;
	known = bpf_map_lookup_elem(&EDGE_BACK, &from);
	if (known && (own = bpf_map_lookup_elem(&EDGE_OWN, &caller)))
		known = own;
	if (known)
		caller.door = *known;
	with = bpf_map_lookup_elem(&EDGE_WITH, &caller);
	if (known) {
		// He would not know who this is, and break it off. It is said again.
		if (!with || with->copy.address != from.address || with->copy.port != from.port)
			return TCX_DROP;
		if (headers->tcp.syn)
			with->answer = begins_with(headers);
		machine_ends(&with->ending, headers);
		ends(with);
		other_hardware(headers->ethernet.h_source, from.address, caller.door.address);
		return other_door(skb, offsetof(struct headers, ip.saddr), offsetof(struct headers, tcp.source), &from,
				  &caller.door) ?
			       TCX_DROP :
			       TCX_NEXT;
	}
	// The valve at its tap lets it do that only once the copy has none there any more, and says so.
	// Without that nobody has looked: Virtax may have started it where no valve is, or before one
	// was there again.
	if (with && !with->here && begins(headers) && headers->ip.id != THE_COPYS) {
		with->begun = headers->tcp.seq;
		with->again = headers->ip.id == NOBODY_ELSE ? IS_OVER : MAY_BE_OVER;
	}
	// The original answers after all, and it is too late. But as long as he only
	// seems to have begun he may wait for what it says.
	if (with && with->here && (!with->young || is_answer(headers)))
		return TCX_DROP;
	first = bpf_map_lookup_elem(&EDGE_FIRST, &caller);
	if (!first)
		return TCX_NEXT;
	if (refuses(headers, first, &caller.door))
		return TCX_DROP;
	first->answered = 1;
	return TCX_NEXT;
}

char LICENSE[] SEC("license") = "GPL";
