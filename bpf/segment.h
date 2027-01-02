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

static __always_inline int begins(struct headers *headers)
{
	return headers->tcp.syn && !headers->tcp.ack;
}

// Who has said that nothing more comes.
#define CLIENT_ENDS 1
#define MACHINE_ENDS 2
#define BOTH_END (CLIENT_ENDS | MACHINE_ENDS)
#define CLIENT_BREAKS 4

// How a connection that a copy has comes to its end. Whoever has said all, or
// breaks off, has nothing more to say. Not before both have, and some time after,
// is it over: something may have been lost.
struct ending {
	__u32 over;
	__u32 heard; // so much has the copy heard of the client, as it says itself, or 0
	__u32 last;  // the number after the client's last word, if he has said that it is, or 0
};

// Where the next segment of whoever has said this begins.
static __always_inline __u32 next_after(struct headers *headers)
{
	__u32 around = headers->ip.ihl * 4 + headers->tcp.doff * 4, all = bpf_ntohs(headers->ip.tot_len);

	return bpf_ntohl(headers->tcp.seq) + (all > around ? all - around : 0) + headers->tcp.syn + headers->tcp.fin;
}

// What the client says may be a stray segment that he has not sent. That nothing
// more comes is so once the copy says that it has heard it. That he breaks off a
// kernel believes only if it is said exactly where it has heard him last, and
// says nothing of it: so it is believed here if that is so. If it is more than was
// known here the copy has to be asked, which is done now and then.
static __always_inline void client_ends(struct ending *ending, struct headers *headers)
{
	if (headers->tcp.rst) {
		if (ending->heard && bpf_ntohl(headers->tcp.seq) == ending->heard)
			ending->over |= CLIENT_BREAKS;
		return;
	}
	ending->over &= ~CLIENT_BREAKS;
	if (headers->tcp.fin)
		ending->last = next_after(headers);
}

static __always_inline void machine_ends(struct ending *ending, struct headers *headers)
{
	if (headers->tcp.ack)
		ending->heard = bpf_ntohl(headers->tcp.ack_seq);
	if (ending->last && ending->heard == ending->last)
		ending->over |= CLIENT_ENDS;
	if (headers->tcp.rst)
		ending->over |= BOTH_END;
	else if (headers->tcp.fin)
		ending->over |= MACHINE_ENDS;
}

// Somebody begins a connection by the port of one that a copy had, and that is
// over, as far as it can be seen here: he is new. If it is not over the copy
// hears it, and answers as TCP does: it is a stray one, or the client knows
// nothing of the old one any more and breaks it off, and then begins again.
static __always_inline int is_another(struct headers *headers, __be32 begun, __u32 over)
{
	return begins(headers) && headers->tcp.seq != begun && ((over & BOTH_END) == BOTH_END || over & CLIENT_BREAKS);
}

// So near to the number that he has begun with is what a client says first.
#define FIRST_WORDS (1 << 16)

// The first number of what a machine says to somebody whom it answers that he
// may begin: he goes on by saying that he has heard as much.
static __always_inline __u32 begins_with(struct headers *headers)
{
	return bpf_ntohl(headers->tcp.seq) + 1;
}

// Somebody seemed to begin, and goes on somewhere else in what he says, or has
// heard something else than the copy's answer: he is connected to the original,
// and what was sent to the copy was a stray one.
static __always_inline int is_elsewhere(struct headers *headers, __be32 begun, __u32 answer)
{
	return bpf_ntohl(headers->tcp.seq) - bpf_ntohl(begun) - 1 >= FIRST_WORDS ||
	       (headers->tcp.ack && bpf_ntohl(headers->tcp.ack_seq) != answer);
}

// Whether the original may say this to somebody because he begins. Anything else
// it says to somebody who is connected to it.
static __always_inline int is_answer(struct headers *headers)
{
	return headers->tcp.syn || headers->tcp.rst;
}

// Somebody answers one who begins: he may, or nobody is there. He who breaks off
// what he has heard of names the number after it, which is not 0.
static __always_inline int answers(struct headers *headers)
{
	return headers->tcp.ack && (headers->tcp.syn || (headers->tcp.rst && !headers->tcp.seq));
}

// It says how far its sender has heard the other end, and nothing else.
static __always_inline int only_hears(struct headers *headers)
{
	return headers->tcp.ack && !headers->tcp.syn && !headers->tcp.rst &&
	       next_after(headers) == bpf_ntohl(headers->tcp.seq);
}

// An original that has started again begins something, and no copy has a connection of the same
// two ends: so says the valve, which knows them all, to whoever leads the other end's answers. It
// says so by the number of the IP header. Nobody asks for that in a segment so short.
#define NOBODY_ELSE bpf_htons(0xc1ea)
// The same place: it is the copy that says once more, by way of the original's worker, that it begins.
#define THE_COPYS bpf_htons(0xc1eb)

// Something that looks like chance, and is the same when it is said again.
static __always_inline __u32 mixed(__u32 what)
{
	what = (what ^ what >> 16) * 0x45d9f3bu;
	what = (what ^ what >> 16) * 0x45d9f3bu;
	return what ^ what >> 16;
}

// Of the word of a TCP header that has the flags: a bit that nobody uses. On a
// segment that begins a connection it says that whose this one is has been
// decided at the edge, and is not decided again: it is the original's. On one
// that breaks a connection off, and comes to a copy directly, it says that it has
// come by the edge.
#define DECIDED bpf_htons(0x0800)
#define FLAGS (offsetof(struct headers, tcp.ack_seq) + sizeof(__be32))

static __always_inline __be16 flags_of(struct headers *headers)
{
	return *(__be16 *)((void *)headers + FLAGS);
}
