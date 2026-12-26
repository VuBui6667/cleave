/* SPDX-License-Identifier: GPL-2.0-only */
/* What both the valve and the far end of a way do with a TCP segment. */
#pragma once

#include <stddef.h>

#include <linux/bpf.h>
#include <linux/if_ether.h>
#include <linux/in.h>
#include <linux/ip.h>
#include <linux/tcp.h>

#include <bpf/bpf_endian.h>
#include <bpf/bpf_helpers.h>

struct headers {
	struct ethhdr ethernet;
	struct iphdr ip;
	struct tcphdr tcp;
} __attribute__((packed));

// As many bytes of a frame from its start, or nothing.
static __always_inline void *start_of(struct __sk_buff *skb, __u32 length)
{
	void *start = (void *)(long)skb->data;

	if (start + length > (void *)(long)skb->data_end) {
		if (bpf_skb_pull_data(skb, length))
			return NULL;
		start = (void *)(long)skb->data;
		if (start + length > (void *)(long)skb->data_end)
			return NULL;
	}
	return start;
}

// Whether these are the headers of a whole packet of this protocol, without
// options.
static __always_inline int is_plain(void *headers, __u8 protocol)
{
	struct iphdr *ip = headers;

	return ip->ihl == 5 && ip->protocol == protocol && !(ip->frag_off & bpf_htons(0x3fff));
}

// The headers of a whole TCP segment over IPv4 without options, or nothing.
static __always_inline struct headers *segment(struct __sk_buff *skb)
{
	struct headers *headers = start_of(skb, sizeof(*headers));

	if (!headers || headers->ethernet.h_proto != bpf_htons(ETH_P_IP) || !is_plain(&headers->ip, IPPROTO_TCP))
		return NULL;
	return headers;
}

// Puts one address, or one port, in the place of another. After that nothing is
// known of where the headers are. Not nothing: it did not work.
static __always_inline long other_address(struct __sk_buff *skb, __u32 at, __be32 from, __be32 to)
{
	return bpf_l4_csum_replace(skb, offsetof(struct headers, tcp.check), from, to, BPF_F_PSEUDO_HDR | sizeof(to)) ||
	       bpf_l3_csum_replace(skb, offsetof(struct headers, ip.check), from, to, sizeof(to)) ||
	       bpf_skb_store_bytes(skb, at, &to, sizeof(to), 0);
}

static __always_inline long other_port(struct __sk_buff *skb, __u32 at, __be16 from, __be16 to)
{
	return bpf_l4_csum_replace(skb, offsetof(struct headers, tcp.check), from, to, sizeof(to)) ||
	       bpf_skb_store_bytes(skb, at, &to, sizeof(to), 0);
}
