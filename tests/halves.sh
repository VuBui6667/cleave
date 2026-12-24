#!/usr/bin/env bash
# The two halves of an off, without Virtax.
#
# Two network namespaces play the original and its copy. Each has a bridge and
# two containers, a database that leaves and an app that stays: a namespace, a
# cgroup, and a program that answers and says in which half it runs. What a
# copy of the memory would bring over is set up twice.
#
#     sudo tests/halves.sh [PROGRAM]
set -euo pipefail
cd "$(dirname "$0")/.."
CLEAVE=$(realpath "${1:-target/x86_64-unknown-linux-musl/release/cleave}")
W=halves$$ BAD=0 T=/nonexistent
DB=$(printf 'd%.0s' {1..64}) APP=$(printf 'a%.0s' {1..64})
GROUPS_=$(awk '$3 == "cgroup2" {print $2; exit}' /proc/mounts)/$W

is() { # what, what it is, what it shall be
    if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "BAD  $1: '$2', not '$3'"; BAD=1; fi
}
half() { # half, order: speaks to a half
    local n=$1; shift
    PATH=$T/bin:$PATH CLEAVE_MEMORY=$T/$n.mem nsenter --net="/run/netns/$W-$n" "$CLEAVE" half "$T/$n" "$@"
}
die() { fuser -k "$T/$1/lock" >/dev/null 2>&1; sleep 0.1; }
still() { cat "$GROUPS_/$1/$DB/cgroup.events" "$GROUPS_/$1/$APP/cgroup.events" | awk '/frozen/ {printf "%s", $2}'; }
ask() { # half or app, how often, for how long: says something to the database, prints what comes back
    ip netns exec "$W-$1" python3 -c "
import socket, time
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.settimeout($3)
for i in range($2): s.sendto(b'%d' % i, ('172.30.0.2', 7)); time.sleep(0.05)
try:
    while True: print(s.recv(99).decode(), end=' ', flush=True)
except TimeoutError: pass"
}
page() { # half, how often it was carried on
    python3 -c "
import struct
with open('$T/$1.mem', 'wb') as f: f.seek(0xd0000); f.write(b'virtaxcb' + struct.pack('<IIQ', 1, 0, $2))"
}
machine() { # half
    local n=$1 c=2 id
    ip netns add "$W-$n"; ip -n "$W-$n" link set lo up
    ip link add "w$n$$" type veth peer name eth0 netns "$W-$n"; ip link set "w$n$$" up
    ip -n "$W-$n" addr add 10.9.0.2/24 dev eth0; ip -n "$W-$n" link set eth0 up
    ip -n "$W-$n" link add br0 type bridge
    ip -n "$W-$n" addr add 172.30.0.1/24 dev br0; ip -n "$W-$n" link set br0 address 02:00:00:00:00:01 up
    mkdir "$GROUPS_/$n"
    for id in "$DB" "$APP"; do
        ip netns add "$W-$n-$c"; ip -n "$W-$n" link add "port$c" type veth peer name eth0 netns "$W-$n-$c"
        ip -n "$W-$n" link set "port$c" master br0 up
        ip -n "$W-$n-$c" link set lo up; ip -n "$W-$n-$c" link set eth0 address "02:00:00:00:00:0$c" up
        ip -n "$W-$n-$c" addr add "172.30.0.$c/24" dev eth0; ip -n "$W-$n-$c" route add default via 172.30.0.1
        mkdir "$GROUPS_/$n/$id"
        (
            echo $BASHPID >"$GROUPS_/$n/$id/cgroup.procs"
            exec ip netns exec "$W-$n-$c" python3 -c "
import socket
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.bind(('', 7))
while True: said, who = s.recvfrom(99); s.sendto(b'$n:' + said, who)"
        ) >/dev/null 2>&1 & disown
        c=$((c + 1))
    done
    page "$n" 0
}
pid() { until head -1 "$GROUPS_/$1/$2/cgroup.procs" | grep .; do sleep 0.05; done; }
prepare() { # half, patience
    mkdir "$T/$1"
    local one='{"id":"%s","process":%s,"policy":"%s"}'
    printf '{"word":"w","address":"10.9.0.2","card":"eth0","tunnel":4711,"patience":%s,"leave":['"$one"'],"stay":['"$one"'],"asleep":[]}' \
        "$2" "$DB" "$(pid "$1" "$DB")" always "$APP" "$(pid "$1" "$APP")" no >"$T/$1/facts"
    half "$1" prepare
}
plug() { ip link set "w$1$$" master "$W"; }
twin() { # the second machine becomes the first's copy: with the same port, and standing still
    die b; sed -i "s/\"port\":[0-9]*/$(grep -o '"port":[0-9]*' "$T/a/places")/" "$T/b/places"
    half b still >/dev/null; page b 1
}
arrives() { plug b; ip -n "$W-b" addr del 10.9.0.2/24 dev eth0; ip -n "$W-b" addr add 10.9.0.3/24 dev eth0; }
clean() {
    for g in "$GROUPS_"/*/*/; do echo 0 >"$g/cgroup.freeze"; xargs -r kill -9 <"$g/cgroup.procs"; done
    die a; die b
    find "$GROUPS_" -depth -type d -exec rmdir {} +
    ip link del "wa$$"; ip link del "wb$$"
    ip netns | awk -v w="$W-" 'index($1, w) == 1 {print $1}' | xargs -rn1 ip netns del
    ip link del "$W"; rm -rf "$T"
} 2>/dev/null
world() { # what it is about
    clean || true
    echo "== $1"
    T=$(mktemp -d); mkdir "$T/bin" "$GROUPS_"
    printf '#!/bin/sh\necho "$@" >>%s/docker\n' "$T" >"$T/bin/docker"; chmod +x "$T/bin/docker"
    ip link add "$W" type bridge; ip link set "$W" up
    machine a; plug a
}
trap 'clean || true' EXIT

world "it moves"
machine b; prepare a 10; prepare b 10
is "the database answers" "$(ask a-3 1 0.3)" "a:0 "
is "it has no policy while it is away" "$(head -1 "$T/docker")" "update --restart=no $DB"
twin; half a still >/dev/null; is "all stand still" "$(still a)$(still b)" 1111
half a thaw >/dev/null; is "the rest goes on" "$(still a)" 10
ask a-3 4 1.5 >"$T/kept" & KEPT=$!; sleep 0.5
half a wait >"$T/stands" & WAIT=$!
arrives; wait $WAIT; is "the decision" "$(cut -d' ' -f1 "$T/stands")" moved-10.9.0.3
for _ in $(seq 100); do [ "$(still b)" = 01 ] && break; sleep 0.02; done
is "awake in the copy alone" "$(still a)$(still b)" 1001
wait $KEPT; is "what was said meanwhile has waited" "$(cat "$T/kept")" "b:0 b:1 b:2 b:3 "
is "the copy answers" "$(ask a-3 1 0.5)" "b:0 "
is "the machine itself reaches it" "$(ask a 1 0.5)" "b:0 "
is "it stands" "$(half a home | cut -d' ' -f1)" moved-10.9.0.3
die a; is "another half knows it" "$(half a home | cut -d' ' -f1)" moved-10.9.0.3
half a part >/dev/null; is "Docker is told" "$(tail -1 "$T/docker")" "pause $DB"
half b part >/dev/null; is "the policy is back" "$(tail -2 "$T/docker" | head -1)" "update --restart=always $DB"
is "the app is asleep in the copy" "$(tail -1 "$T/docker") $(still b)" "pause $APP 01"
half a end >/dev/null; half b end >/dev/null; is "nothing is left" "$(ls -d "$T"/[ab] 2>/dev/null)" ""

world "nobody comes, and nobody is there to say so"
prepare a 1; ask a-3 1 0.3 >/dev/null; half a still >/dev/null
is "all stand still" "$(still a)" 11
sleep 1.2; is "the original goes on by itself" "$(still a)" 00
is "it stands" "$(half a wait | cut -d' ' -f1)" home
is "the policy is back" "$(tail -1 "$T/docker")" "update --restart=always $DB"
is "the database answers" "$(ask a-3 1 0.5)" "a:0 "

world "a copy that has to wait for its address"
prepare a 1; half a still >/dev/null; page a 1
sleep 2; is "does not take itself for the original" "$(still a)" 11

world "nobody comes, in a machine that does not know how often it was carried on"
prepare a 1; ask a-3 1 0.3 >/dev/null; rm "$T/a.mem"; half a still >/dev/null
sleep 1.5; is "all stand still" "$(still a)" 11
half a thaw >/dev/null; ask a-3 4 1.5 >"$T/kept"
is "told that it is the original, it goes on" "$(still a)" 00
is "what was said meanwhile has waited" "$(cat "$T/kept")" "a:0 a:1 a:2 a:3 "

world "the copy finds a container that nobody knew"
machine b; prepare a 60; prepare b 60; twin; half a still >/dev/null; half a thaw >/dev/null
mkdir "$GROUPS_/b/$(printf 'c%.0s' {1..64})"
half a wait >"$T/stands" & WAIT=$!
arrives; wait $WAIT
is "all go on in the original, at once" "$(cut -d' ' -f1 "$T/stands")$(still a)" home00
is "and it is said why" "$(cut -d' ' -f3-7 "$T/stands")" "a container has come meanwhile:"
is "none in the copy" "$(still b)" 11

world "the half dies while all stand still"
prepare a 60; half a still >/dev/null; die a; is "all stand still" "$(still a)" 11
is "another one goes on" "$(half a home | cut -d' ' -f1)$(still a)" home00
is "the database answers" "$(ask a-3 1 0.5)" "a:0 "

[ $BAD = 0 ] && echo "all well"
exit $BAD
