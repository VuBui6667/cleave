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
//
// Whoever comes from outside by a public port may also be led here directly, by
// the copy's own address (`edge.bpf.c`). He is told from those who mean the copy
// itself by a list. The copy answers everybody by the way he has come last: so
// he can be led from one to the other, and back, while he speaks.

#include "segment.h"

// Between whom the ways are.
struct ends {
	__be32 original;
	__be32 own;
	__u8 original_mac[ETH_ALEN];
	__u8 heard; // somebody has come
	__u8 pad;
	__u64 known; // by then every worker knows where the copy is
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

enum directly {
	NEVER = 0,
	MAY = 1,
	DOES = 2, // the last that he said has come so
};

// How a client is reached.
struct path {
	__be16 way;
	__u8 directly;
	__u8 pad;
	__u32 more;
	__u64 last; // when he came directly for the last time
};

// What has been on its way for so long comes no more. Until then something that he said before he was
// led here may still come by the way, and is no sign that he is led back: if the copy answered by that,
// nobody would hear it once the original's worker is gone.
#define TO_COME 1000000000ull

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
	__type(value, struct path);
} WAYS SEC(".maps");

// With whom the copy has begun something by its own address while not every worker knew where it
// is: the other end, and the copy's port.
struct {
	__uint(type, BPF_MAP_TYPE_LRU_HASH);
	__uint(max_entries, 4096);
	__type(key, struct client);
	__type(value, __u8);
} BEGUN SEC(".maps");

static __always_inline struct ends *ends(void)
{
	__u32 only = 0;

	return bpf_map_lookup_elem(&ENDS, &only);
}

// He has come by the way.
static __always_inline void led_back(struct path *path)
{
	if (path->directly == DOES && bpf_ktime_get_ns() - path->last > TO_COME)
		path->directly = MAY;
}

// From now on this way stands for this client, and for nobody before him.
static __always_inline void learn(__be16 way, struct client *client)
{
	struct client *before = bpf_map_lookup_elem(&CLIENTS, &way);
	struct path path = {.way = way}, *his = bpf_map_lookup_elem(&WAYS, client);

	// He says once more that he begins, and may have been let come directly since the first time.
	if (before && his && his->way == way && !__builtin_memcmp(before, client, sizeof(*client))) {
		led_back(his);
		return;
	}
	if (before) {
		struct client old = *before;

		his = bpf_map_lookup_elem(&WAYS, &old);
		if (his && his->way == way)
			bpf_map_delete_elem(&WAYS, &old);
	}
	bpf_map_update_elem(&CLIENTS, &way, client, BPF_ANY);
	bpf_map_update_elem(&WAYS, client, &path, BPF_ANY);
}

// He comes directly, and gets the address that the server knows him by.
static __always_inline int come_directly(struct __sk_buff *skb, struct headers *headers, struct ends *between)
{
	struct client is = {.address = headers->ip.saddr, .port = headers->tcp.source, .door = headers->tcp.dest};
	struct path *path = bpf_map_lookup_elem(&WAYS, &is);

	if (!path || path->directly == NEVER)
		return TCX_NEXT;
	// If the edge has forgotten everything he hears the copy by a port that he
	// does not know, and breaks that off. He does not mean his connection.
	if (headers->tcp.rst && !(flags_of(headers) & DECIDED))
		return TCX_DROP;
	path->directly = DOES;
	path->last = bpf_ktime_get_ns();
	between->heard = 1;
	return other_address(skb, offsetof(struct headers, ip.daddr), between->own, between->original) ? TCX_DROP :
													 TCX_NEXT;
}

// What comes for the copy.
SEC("classifier")
int far_in(struct __sk_buff *skb)
{
	struct ends *between = ends();
	struct headers *headers = start_of(skb, sizeof(*headers));
	struct client *client;
	struct client is;
	struct path *path;
	__be16 way;

	if (!between || !headers || headers->ethernet.h_proto != bpf_htons(ETH_P_IP) ||
	    headers->ip.daddr != between->own)
		return TCX_NEXT;
	if (headers->ip.saddr != between->original)
		return is_plain(&headers->ip, IPPROTO_TCP) ? come_directly(skb, headers, between) : TCX_NEXT;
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
			between->heard = 1;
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
	// The valve sends nobody here before it is decided that he is the copy's. By the same way
	// the original's kernel only says that it knows no such connection.
	if (!headers->tcp.rst)
		between->heard = 1;
	path = bpf_map_lookup_elem(&WAYS, &is);
	if (path)
		led_back(path);
	// Whoever comes directly does not say that by the way. It is the original's kernel, which has started
	// again and does not know what the copy still said to him by there.
	if (path && path->directly == DOES && headers->tcp.rst)
		return TCX_DROP;
	if (other_address(skb, offsetof(struct headers, ip.saddr), between->original, is.address) ||
	    other_address(skb, offsetof(struct headers, ip.daddr), between->own, between->original) ||
	    other_port(skb, offsetof(struct headers, tcp.source), way, is.port))
		return TCX_DROP;
	return TCX_NEXT;
}

// A worker does not know at once where a new machine is. Until it does, what somebody
// there answers takes another way, and comes by the worker's own address. The kernel has no
// connection with that one, says so, and thereby breaks off what the copy has just begun.
// So nothing of that kind is said at first by the copy's own address, and what has gone
// astray is said again.
//
// But to whom it has begun something itself it is said. He may believe that he has a connection by
// these very ports, with a machine that had the same address before and is gone: an earlier copy.
// Only when that is broken off he listens to who begins now.
static __always_inline int knows_nobody_yet(struct headers *headers, struct ends *between)
{
	struct client with = {.address = headers->ip.daddr, .port = headers->tcp.dest, .door = headers->tcp.source};
	__u8 has = 1;

	if (headers->ip.saddr != between->own || bpf_ktime_get_ns() >= between->known)
		return 0;
	if (begins(headers))
		bpf_map_update_elem(&BEGUN, &with, &has, BPF_ANY);
	return headers->tcp.rst && !headers->tcp.ack && !bpf_map_lookup_elem(&BEGUN, &with);
}

// The copy has this one until it is told of the ways, and that one looks after it as well.
SEC("classifier")
int young(struct __sk_buff *skb)
{
	struct ends *between = ends();
	struct headers *headers = segment(skb);

	return between && headers && knows_nobody_yet(headers, between) ? TCX_DROP : TCX_NEXT;
}

// What the copy says.
SEC("classifier")
int far_out(struct __sk_buff *skb)
{
	struct ends *between = ends();
	struct headers *headers = segment(skb);
	struct path *path;
	struct client is;
	__be16 way;

	if (!between || !headers)
		return TCX_NEXT;
	if (knows_nobody_yet(headers, between))
		return TCX_DROP;
	if (headers->ip.saddr != between->original)
		return TCX_NEXT;
	is.address = headers->ip.daddr;
	is.port = headers->tcp.dest;
	is.door = headers->tcp.source;
	path = bpf_map_lookup_elem(&WAYS, &is);
	if (!path)
		return TCX_NEXT;
	if (path->directly == DOES)
		return other_address(skb, offsetof(struct headers, ip.saddr), between->original, between->own) ?
			       TCX_DROP :
			       TCX_NEXT;
	way = path->way;
	__builtin_memcpy(headers->ethernet.h_dest, between->original_mac, ETH_ALEN);
	if (other_address(skb, offsetof(struct headers, ip.saddr), between->original, between->own) ||
	    other_address(skb, offsetof(struct headers, ip.daddr), is.address, between->original) ||
	    other_port(skb, offsetof(struct headers, tcp.dest), is.port, way))
		return TCX_DROP;
	return TCX_NEXT;
}

#define ECHO_REPLY 0
#define ECHO_REQUEST 8

// This one is on the original's card, from before the machine is copied: so the copy is
// born with it. It lets out what is said by the original's address, and that is all that
// the original says. A copy gets another one at once, and Virtax carries nothing that
// it says by the original's. So it is silent from its first moment, even if nobody is left
// who would put a fence around it. It is taken away once that is there. On another worker there
// is none: there it stays until the copy has everybody. What the copy says to those goes by
// `far_out`, which comes after this one, and it is the valve that lets it through or not.
SEC("classifier")
int hush(struct __sk_buff *skb)
{
	struct ends *between = ends();
	struct {
		struct iphdr ip;
		__u8 type;
	} says;

	if (!between || skb->protocol != bpf_htons(ETH_P_IP) || bpf_skb_load_bytes(skb, ETH_HLEN, &says, sizeof(says)) ||
	    says.ip.saddr == between->original || !says.ip.saddr)
		return TCX_NEXT;
	// Whoever asks whether it can be reached hears that.
	return is_plain(&says.ip, IPPROTO_ICMP) && says.type == ECHO_REPLY ? TCX_NEXT : TCX_DROP;
}

// The copy is about to go, and what its server has with others is being ended, or they would believe
// in it for hours. Its server may begin the same again at once, and nobody would hear the end of that.
SEC("classifier")
int last(struct __sk_buff *skb)
{
	struct headers *headers = segment(skb);

	return headers && begins(headers) ? TCX_DROP : TCX_NEXT;
}

// Beside `hush` from the same moment on. A copy on another worker is asked by the original's address
// whether it is reached. It has that address as well, so its kernel takes nothing that comes by
// it, and the answer is given here. Nobody asks the original so.
SEC("classifier")
int echo(struct __sk_buff *skb)
{
	struct ends *between = ends();
	struct {
		struct ethhdr ethernet;
		struct iphdr ip;
		__u8 type;
		__u8 code;
		__u16 check;
	} __attribute__((packed)) *asks = start_of(skb, sizeof(*asks));
	__u8 from[ETH_ALEN];
	__u32 check;

	if (!between || !asks || asks->ethernet.h_proto != bpf_htons(ETH_P_IP) || !is_plain(&asks->ip, IPPROTO_ICMP) ||
	    asks->type != ECHO_REQUEST || asks->ip.saddr != between->original)
		return TCX_NEXT;
	__builtin_memcpy(from, asks->ethernet.h_source, ETH_ALEN);
	__builtin_memcpy(asks->ethernet.h_source, asks->ethernet.h_dest, ETH_ALEN);
	__builtin_memcpy(asks->ethernet.h_dest, from, ETH_ALEN);
	asks->ip.saddr = asks->ip.daddr;
	asks->ip.daddr = between->original;
	asks->type = ECHO_REPLY;
	check = asks->check + bpf_htons(ECHO_REQUEST << 8);
	asks->check = check + (check >> 16);
	return bpf_redirect(skb->ifindex, 0);
}

char LICENSE[] SEC("license") = "GPL";
