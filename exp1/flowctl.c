// flowctl attach IFA IFB GUARD | own CLIENT_IP CLIENT_PORT GUEST_PORT A|B | stat | detach
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <net/if.h>
#include <arpa/inet.h>
#include <bpf/libbpf.h>
#include <bpf/bpf.h>
#define P "/sys/fs/bpf/cleave_"
struct flow { __u32 ip; __u16 port, gport; };
static void ck(int bad, const char *w) { if (bad) { perror(w); exit(1); } }
int main(int c, char **v)
{
  if (c == 5 && !strcmp(v[1], "attach")) {
    struct bpf_object *o = bpf_object__open_file("flow.bpf.o", NULL); ck(!o, "open");
    ck(bpf_object__load(o), "load");
    __u32 val[3] = { if_nametoindex(v[2]), if_nametoindex(v[3]), atoi(v[4]) };
    int cfg = bpf_object__find_map_fd_by_name(o, "cfg");
    for (__u32 i = 0; i < 3; i++) ck(bpf_map_update_elem(cfg, &i, &val[i], 0), "cfg");
    struct bpf_program *in = bpf_object__find_program_by_name(o, "from_guest"),
                       *out = bpf_object__find_program_by_name(o, "to_guest");
    struct { struct bpf_program *p; int i; const char *n; } a[] =
      {{out, val[0], P "l1"}, {in, val[0], P "l2"}, {in, val[1], P "l3"}};
    for (int i = 0; i < 3; i++) {
      struct bpf_link *l = bpf_program__attach_tcx(a[i].p, a[i].i, NULL); ck(!l, "attach");
      ck(bpf_link__pin(l, a[i].n), "pin link");
    }
    ck(bpf_map__pin(bpf_object__find_map_by_name(o, "owner"), P "owner"), "pin");
    ck(bpf_map__pin(bpf_object__find_map_by_name(o, "stat"), P "stat"), "pin");
  } else if (c == 6 && !strcmp(v[1], "own")) {
    struct flow f = { inet_addr(v[2]), htons(atoi(v[3])), htons(atoi(v[4])) };
    __u32 w = v[5][0] == 'B'; int fd = bpf_obj_get(P "owner"); ck(fd < 0, "map");
    ck(bpf_map_update_elem(fd, &f, &w, 0), "own");
  } else if (c == 2 && !strcmp(v[1], "stat")) {
    const char *n[] = {"to_A","to_B","from_A","from_B","nonowner_A","nonowner_B","nonowner_A_rst","nonowner_A_fin"};
    int fd = bpf_obj_get(P "stat"); ck(fd < 0, "map");
    printf("{"); for (__u32 i = 0; i < 8; i++) { __u64 x = 0; bpf_map_lookup_elem(fd, &i, &x);
      printf("%s\"%s\":%llu", i ? "," : "", n[i], x); } puts("}");
  } else if (c == 2 && !strcmp(v[1], "detach")) {
    const char *n[] = {"l1","l2","l3","owner","stat"}; char p[99];
    for (int i = 0; i < 5; i++) { snprintf(p, 99, P "%s", n[i]); unlink(p); }
  } else { fprintf(stderr, "usage\n"); return 2; }
}
