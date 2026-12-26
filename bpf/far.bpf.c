// SPDX-License-Identifier: GPL-2.0-only
//
// The far end of the ways by which the valve reaches a copy on another worker.
// It sits on the copy's own network card, inside the machine, and so it goes
// with it wherever it moves.
//
// Between two machines Virtax carries only what they say by their own addresses.
// So the valve gives each segment of a client's the original's address, and one
// of the original's ports, which stands for the client: the way. Here it gets
// back what it came with. The copy's answers go back the same way. No frame gets
// longer by it, and there is no other limit to its length than before.

#include "segment.h"

// Between whom the ways are.
struct ends {
	__be32 original;
	__be32 own;
	__u8 original_mac[ETH_ALEN];
	__u8 pad[2];
};

// What the valve has put one more header around. That is the first segment of a
// connection, whose way is not known here yet, and then the header bears the
// way's number; or what a router says about a connection. It has no way, and is
// longer than this.
struct within {
	struct iphdr ip;
	struct tcphdr tcp;
};

// Whom a way stands for, and the machine's port that he speaks to.
struct client {
	__be32 address;
	__be16 port;
	__be16 door;
};

struct {
	__uint(type, BPF_MAP_TYPE_ARRAY);
	__uint(max_entries, 1);
	__type(key, __u32);
	__type(value, struct ends);
} ENDS SEC(".maps");

struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(map_flags, BPF_F_NO_PREALLOC);
	__uint(max_entries, 65536);
	__type(key, __be16);
	__type(value, struct client);
} CLIENTS SEC(".maps");

struct {
	__uint(type, BPF_MAP_TYPE_HASH);
	__uint(map_flags, BPF_F_NO_PREALLOC);
	__uint(max_entries, 65536);
	__type(key, struct client);
	__type(value, __be16);
} WAYS SEC(".maps");

static __always_inline struct ends *ends(void)
{
	__u32 only = 0;

	return bpf_map_lookup_elem(&ENDS, &only);
}

// From now on this way stands for this client, and for nobody before him.
static __always_inline void learn(__be16 way, struct client *client)
{
	struct client *before = bpf_map_lookup_elem(&CLIENTS, &way);

	if (before) {
		struct client old = *before;
		__be16 *his = bpf_map_lookup_elem(&WAYS, &old);

		if (his && *his == way)
			bpf_map_delete_elem(&WAYS, &old);
	}
	bpf_map_update_elem(&CLIENTS, &way, client, BPF_ANY);
	bpf_map_update_elem(&WAYS, client, &way, BPF_ANY);
}

// What comes for the copy.
SEC("classifier")
int far_in(struct __sk_buff *skb)
{
	struct ends *between = ends();
	struct headers *headers = start_of(skb, sizeof(*headers));
	struct client *client;
	struct client is;
	__be16 way;

	if (!between || !headers || headers->ethernet.h_proto != bpf_htons(ETH_P_IP) ||
	    headers->ip.saddr != between->original || headers->ip.daddr != between->own)
		return TCX_NEXT;
	if (is_plain(&headers->ip, IPPROTO_IPIP)) {
		struct within within;

		if (bpf_skb_load_bytes(skb, sizeof(struct ethhdr) + sizeof(struct iphdr), &within, sizeof(within)) ||
		    within.ip.daddr != between->original)
			return TCX_NEXT;
		if (is_plain(&within.ip, IPPROTO_TCP)) {
			is.address = within.ip.saddr;
			is.port = within.tcp.source;
			is.door = within.tcp.dest;
			learn(headers->ip.id, &is);
		} else if (!is_plain(&within.ip, IPPROTO_ICMP)) {
			return TCX_NEXT;
		}
		if (bpf_skb_adjust_room(skb, -(int)sizeof(struct iphdr), BPF_ADJ_ROOM_MAC, 0))
			return TCX_DROP;
		return TCX_NEXT;
	}
	if (!is_plain(&headers->ip, IPPROTO_TCP))
		return TCX_NEXT;
	way = headers->tcp.source;
	client = bpf_map_lookup_elem(&CLIENTS, &way);
	if (!client || client->door != headers->tcp.dest)
		return TCX_NEXT;
	is = *client;
	if (other_address(skb, offsetof(struct headers, ip.saddr), between->original, is.address) ||
	    other_address(skb, offsetof(struct headers, ip.daddr), between->own, between->original) ||
	    other_port(skb, offsetof(struct headers, tcp.source), way, is.port))
		return TCX_DROP;
	return TCX_NEXT;
}

// What the copy says.
SEC("classifier")
int far_out(struct __sk_buff *skb)
{
	struct ends *between = ends();
	struct headers *headers = segment(skb);
	struct client is;
	__be16 *known, way;

	if (!between || !headers || headers->ip.saddr != between->original)
		return TCX_NEXT;
	is.address = headers->ip.daddr;
	is.port = headers->tcp.dest;
	is.door = headers->tcp.source;
	known = bpf_map_lookup_elem(&WAYS, &is);
	if (!known)
		return TCX_NEXT;
	way = *known;
	__builtin_memcpy(headers->ethernet.h_dest, between->original_mac, ETH_ALEN);
	if (other_address(skb, offsetof(struct headers, ip.saddr), between->original, between->own) ||
	    other_address(skb, offsetof(struct headers, ip.daddr), is.address, between->original) ||
	    other_port(skb, offsetof(struct headers, tcp.dest), is.port, way))
		return TCX_DROP;
	return TCX_NEXT;
}

char LICENSE[] SEC("license") = "GPL";
