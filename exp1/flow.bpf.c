// SPDX-License-Identifier: GPL-2.0-only
//
// Two TCX programs that give each TCP connection to the guest one owner:
// the original machine (A) or its copy (B). Both have the same MAC and IP.
// A flow is named by the client's address and port; no entry means A owns it.
#include <linux/bpf.h>
#include <linux/if_ether.h>
#include <linux/ip.h>
#include <linux/tcp.h>
#include <linux/in.h>
#include <bpf/bpf_helpers.h>
#include <bpf/bpf_endian.h>

struct flow { __u32 ip; __u16 port; __u16 gport; };
struct { __uint(type, BPF_MAP_TYPE_HASH); __uint(max_entries, 1024);
  __type(key, struct flow); __type(value, __u32); } owner SEC(".maps");   // 0=A 1=B
struct { __uint(type, BPF_MAP_TYPE_ARRAY); __uint(max_entries, 3);
  __type(key, __u32); __type(value, __u32); } cfg SEC(".maps");           // 0:ifA 1:ifB 2:guard on
enum { TO_A, TO_B, FROM_A, FROM_B, DROP_A, DROP_B, RST_A, FIN_A, NSTAT };
struct { __uint(type, BPF_MAP_TYPE_ARRAY); __uint(max_entries, NSTAT);
  __type(key, __u32); __type(value, __u64); } stat SEC(".maps");

static __always_inline void hit(__u32 i)
{ __u64 *v = bpf_map_lookup_elem(&stat, &i); if (v) __sync_fetch_and_add(v, 1); }
static __always_inline __u32 conf(__u32 i)
{ __u32 *v = bpf_map_lookup_elem(&cfg, &i); return v ? *v : 0; }

// 1 if TCP; fills the flow. from_guest says which end is the client.
static __always_inline int parse(struct __sk_buff *skb, int from_guest, struct flow *f, __u8 *flags)
{
  struct iphdr ip; __be16 port[2];
  if (skb->protocol != bpf_htons(ETH_P_IP)) return 0;
  if (bpf_skb_load_bytes(skb, ETH_HLEN, &ip, sizeof ip) || ip.protocol != IPPROTO_TCP) return 0;
  __u32 off = ETH_HLEN + ip.ihl * 4;
  if (bpf_skb_load_bytes(skb, off, port, 4) || bpf_skb_load_bytes(skb, off + 13, flags, 1)) return 0;
  f->ip = from_guest ? ip.daddr : ip.saddr;
  f->port = from_guest ? port[1] : port[0];
  f->gport = from_guest ? port[0] : port[1];
  return 1;
}

SEC("tcx/egress") int to_guest(struct __sk_buff *skb)          // on tapA, host -> guest
{
  struct flow f = {}; __u8 fl;
  if (!parse(skb, 0, &f, &fl)) return TCX_PASS;
  __u32 *o = bpf_map_lookup_elem(&owner, &f);
  if (o && *o == 1) { hit(TO_B); return bpf_redirect(conf(1), 0); }
  hit(TO_A); return TCX_PASS;
}

SEC("tcx/ingress") int from_guest(struct __sk_buff *skb)       // on tapA and tapB, guest -> host
{
  struct flow f = {}; __u8 fl = 0;
  int b = skb->ifindex == conf(1);
  if (!parse(skb, 1, &f, &fl)) return b ? TCX_DROP : TCX_PASS; // B's ARP etc. never gets out
  __u32 *o = bpf_map_lookup_elem(&owner, &f);
  int own = o ? *o : 0;
  if (own != b) {
    hit(b ? DROP_B : DROP_A);
    if (!b && (fl & 4)) hit(RST_A);
    if (!b && (fl & 1)) hit(FIN_A);
    if (conf(2)) return TCX_DROP;
  }
  hit(b ? FROM_B : FROM_A);
  return TCX_PASS;
}
char _license[] SEC("license") = "GPL";
