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

// He is with a copy, and this is its own door.
struct with {
	struct door copy;
	__be32 begun; // the number that he began with, if he did so here
	__u32 over;   // who has said that nothing more comes
	__u8 young;   // he has begun, and not gone on yet
	__u8 here;    // he has begun here: the original never had him
	__u8 came;    // he has said something since he is known here
	__u8 pad;
	__u32 answer; // while he is young: what the copy begins with, if it has answered
	__u64 last; // when he began, and then when somebody spoke after one has said so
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
	__uint(max_entries, 1024);
	__type(key, struct door);
	__type(value, struct door);
} EDGE_BACK SEC(".maps");

struct {
	__uint(type, BPF_MAP_TYPE_LRU_HASH);
	__uint(max_entries, 1 << 16);
	__type(key, struct caller);
	__type(value, struct first);
} EDGE_FIRST SEC(".maps");

static __always_inline void marks(struct with *with, struct headers *headers, __u32 who)
{
	with->over = still_over(with->over, headers, who);
	if (with->over)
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
	if (before && before->answered)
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
	if (with && (is_another(headers, with->begun, with->over) ||
		     (with->young && !begins(headers) && is_elsewhere(headers, with->begun, with->answer)))) {
		bpf_map_delete_elem(&EDGE_WITH, &caller);
		with = NULL;
	}
	if (!with && begins(headers))
		with = begun(headers, &caller, &decided);
	if (!with) {
		__be16 now = flags_of(headers);

		if (decided && !(now & DECIDED))
			return other_port(skb, FLAGS, now, now | DECIDED) ? TCX_DROP : TCX_NEXT;
		return TCX_NEXT;
	}
	if (!begins(headers))
		with->young = 0;
	with->came = 1;
	marks(with, headers, CLIENT_ENDS);
	copy = with->copy;
	breaks = headers->tcp.rst;
	flags = flags_of(headers);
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
	struct door from = {}, *known;
	struct caller caller = {};
	struct first *first;
	struct with *with;

	if (!headers)
		return TCX_NEXT;
	from.address = headers->ip.saddr;
	from.port = headers->tcp.source;
	caller.address = headers->ip.daddr;
	caller.port = headers->tcp.dest;
	known = bpf_map_lookup_elem(&EDGE_BACK, &from);
	caller.door = known ? *known : from;
	with = bpf_map_lookup_elem(&EDGE_WITH, &caller);
	if (known) {
		// He would not know who this is, and break it off. It is said again.
		if (!with || with->copy.address != from.address || with->copy.port != from.port)
			return TCX_DROP;
		if (headers->tcp.syn)
			with->answer = begins_with(headers);
		marks(with, headers, MACHINE_ENDS);
		return other_door(skb, offsetof(struct headers, ip.saddr), offsetof(struct headers, tcp.source), &from,
				  &caller.door) ?
			       TCX_DROP :
			       TCX_NEXT;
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
