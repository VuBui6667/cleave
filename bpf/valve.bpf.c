// SPDX-License-Identifier: GPL-2.0-only
//
// The valve. It sits on the taps of a machine and of its copy, on the worker,
// ahead of Virtax's own program, and holds the one answer to the question who
// speaks on a connection. The answer lives here and not in the machines:
// memory that is copied cannot decide anything, the decision would be copied
// with it.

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
	__type(value, __u32);
} FLOWS SEC(".maps");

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

static __always_inline struct cut *said_on(struct headers *headers, __u32 *id)
{
	struct flow flow = {
		.machine = headers->ip.saddr,
		.peer = headers->ip.daddr,
		.machine_port = headers->tcp.source,
		.peer_port = headers->tcp.dest,
	};
	__u32 *cut = bpf_map_lookup_elem(&FLOWS, &flow);

	if (!cut)
		return NULL;
	*id = *cut;
	return bpf_map_lookup_elem(&CUTS, id);
}

static __always_inline struct cut *heard_on(struct headers *headers, __u32 *id)
{
	struct flow flow = {
		.machine = headers->ip.daddr,
		.peer = headers->ip.saddr,
		.machine_port = headers->tcp.dest,
		.peer_port = headers->tcp.source,
	};
	__u32 *of = bpf_map_lookup_elem(&FLOWS, &flow);
	struct cut *cut;

	if (!of)
		return NULL;
	*id = *of;
	cut = bpf_map_lookup_elem(&CUTS, id);
	// Somebody begins a connection by the port of one that the copy had: that
	// one is over, and whoever is new comes to the original.
	if (cut && cut->owner == COPY && headers->tcp.syn && !headers->tcp.ack) {
		bpf_map_delete_elem(&FLOWS, &flow);
		return NULL;
	}
	return cut;
}

// What the original sends.
SEC("classifier")
int original_out(struct __sk_buff *skb)
{
	struct headers *headers;
	struct cut *cut;
	__u32 id = 0;

	if (skb->mark == OF_A_COPY) {
		skb->mark = 0;
		return TCX_NEXT;
	}
	headers = segment(skb);
	if (!headers)
		return TCX_NEXT;
	cut = said_on(headers, &id);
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
// original's tap, where Virtax judges and carries them as the original's.
SEC("classifier")
int copy_out(struct __sk_buff *skb)
{
	struct headers *headers;
	struct cut *cut;
	__u32 id = 0;

	// Virtax answers these itself, on the same tap. Nothing leaves.
	if (skb->protocol == bpf_htons(ETH_P_ARP))
		return TCX_NEXT;
	headers = segment(skb);
	if (headers) {
		cut = said_on(headers, &id);
		if (cut && cut->owner == COPY && cut->copy_tap == skb->ifindex) {
			__builtin_memcpy(headers->ethernet.h_source, cut->original_mac, ETH_ALEN);
			saw(skb, id, COPY_SAID);
			skb->mark = OF_A_COPY;
			return bpf_redirect(cut->original_tap, BPF_F_INGRESS);
		}
	}
	saw(skb, skb->ifindex, FENCED);
	return TCX_DROP;
}

char LICENSE[] SEC("license") = "GPL";
