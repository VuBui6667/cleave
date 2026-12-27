#!/usr/bin/env bash
# The two halves of an off, without Virtax.
#
# Two network namespaces play the original and its copy. Each has a bridge and
# two containers, a database that leaves and an app that stays: a namespace, a
# cgroup, and a program that answers and says in which half it runs. What a
# copy of the memory would bring over is set up twice.
#
#     sudo tests/halves.sh [PROGRAM [WORLD]]
#
# Every world is one thing that may happen, and they run at the same time.
set -euo pipefail
cd "$(dirname "$0")/.."
CLEAVE=$(realpath "${1:-target/x86_64-unknown-linux-musl/release/cleave}")
W=halves$$ BAD=0 T=/nonexistent
DB=$(printf 'd%.0s' {1..64}) APP=$(printf 'a%.0s' {1..64})
GROUPS_=$(awk '$3 == "cgroup2" {print $2; exit}' /proc/mounts)/$W

is() { # what, what it is, what it shall be
    if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "BAD  $1: '$2', not '$3'"; BAD=1; fi
}
has() { # what, a text, what is in it
    if [[ "$2" == *"$3"* ]]; then echo "ok   $1"; else echo "BAD  $1: no '$3' in '$2'"; BAD=1; fi
}
half() { # half, order: speaks to a half
    local n=$1; shift
    PATH=$T/bin:$PATH CLEAVE_MEMORY=$T/$n.mem nsenter --net="/run/netns/$W-$n" "$CLEAVE" half "$T/$n/${CUT:-half}" "$@"
}
die() { fuser -k "$T/$1/half/lock" >/dev/null 2>&1; sleep 0.1; }
frozen() { awk '/frozen/ {printf "%s", $2}' "$GROUPS_/$1/$2/cgroup.events"; }
still() { frozen "$1" "$DB"; frozen "$1" "$APP"; }
ask() { # half or app, how often, for how long: says something to the database, prints what comes back
    ip netns exec "$W-$1" python3 -c "
import socket, time
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.settimeout($3)
for i in range($2): s.sendto(b'%d' % i, ('172.30.0.2', 7)); time.sleep(0.05)
try:
    while True: print(s.recv(99).decode(), end=' ', flush=True)
except TimeoutError: pass"
}
page() { # half, how often it was carried on, version of the page
    python3 -c "
import struct
with open('$T/$1.mem', 'wb') as f: f.seek(0xd0000); f.write(b'virtaxcb' + struct.pack('<IIQ', ${3:-1}, 0, $2))"
}
machine() { # half
    local n=$1 c=2 id
    mkdir -p "$T/$n"; ip netns add "$W-$n"; ip -n "$W-$n" link set lo up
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
    ip netns add "$W-$n-4"; ip -n "$W-$n" link add port4 type veth peer name eth0 netns "$W-$n-4" # its door, for afterwards
    ip -n "$W-$n" link set port4 master br0 up; ip -n "$W-$n-4" link set eth0 up
    ip netns exec "$W-$n-4" sleep 1000 >/dev/null 2>&1 & echo $! >"$T/$n.door"; disown
    page "$n" 0
}
pid() { # half, container
    if [ -n "${PID:-}" ] && [ "$2" = "$APP" ]; then echo "$PID"; return; fi # it has ended
    until head -1 "$GROUPS_/$1/$2/cgroup.procs" | grep .; do sleep 0.05; done
}
prepare() { # half, patience
    mkdir -p "$T/$1/${CUT:-half}"
    local one='{"id":"%s","name":"%s","process":%s,"policy":"%s","programs":[],"volumes":[],"address":null,"known_as":"","ports":[]}'
    printf '{"word":"%s","address":"10.9.0.2","card":"eth0","tunnel":4711,"patience":%s,"leave":['"$one"'],"stay":['"$one"'],"asleep":[],"network":"shop","taken":[]}' \
        "${WORD:-w}" "$2" "$DB" db "$(pid "$1" "$DB")" always "$APP" app "$(pid "$1" "$APP")" no >"$T/$1/${CUT:-half}/facts"
    half "$1" prepare
}
plug() { ip link set "w$1$$" master "$W"; }
twin() { half b still >/dev/null; page b 1; } # the second machine becomes the first's copy, standing still
address() { ip -n "$W-$1" addr flush dev eth0; ip -n "$W-$1" addr add "$2/24" dev eth0; }
arrives() { plug b; address b 10.9.0.3; }
both() { # patience: a copy is made, and the rest goes on
    machine b; prepare a "$1"; prepare b "$1"; twin; half a still >/dev/null; half a thaw >/dev/null
}
decide() { # the copy comes, and the original's decision is in $T/stands
    half a "wait ${COPY:-10.9.0.3}" >"$T/stands" & WAIT=$!
    arrives; wait $WAIT
}
stands() { cut -d' ' -f1 "$T/stands"; }
awake() { for _ in $(seq 100); do [ "$(still b)" = 01 ] && break; sleep 0.02; done; }
over() { for order in "keep other" join; do half a "$order" >/dev/null; half b "$order" >/dev/null; done; }
ends() { # half, container: its processes die, and Docker takes its cgroup away
    local half=${1:?} one=${2:?}
    xargs -r kill -9 <"$GROUPS_/$half/$one/cgroup.procs"
    until rmdir "${GROUPS_:?}/${half:?}/${one:?}" 2>/dev/null; do sleep 0.02; done
}
clean() {
    fsfreeze -u "$T/mnt"; umount "$T/mnt"
    for g in "$GROUPS_"/*/*/; do echo 0 >"$g/cgroup.freeze"; xargs -r kill -9 <"$g/cgroup.procs"; done
    for n in $(ip netns | awk -v w="$W-" 'index($1, w) == 1 {print $1}'); do ip netns pids "$n" | xargs -r kill -9; done; xargs kill <<<"$(cat "$T"/*.door)"; sleep 0.1
    find "${GROUPS_:?}" -depth -type d -exec rmdir {} +
    for n in a b c; do ip link del "w$n$$"; done
    ip netns | awk -v w="$W-" 'index($1, w) == 1 {print $1}' | xargs -rn1 ip netns del
    ip link del "$W"; rm -rf "${T:?}"
} >/dev/null 2>&1
begin() { # what it is about
    echo "== $1"
    T=$(mktemp -d); mkdir "$T/bin" "$GROUPS_"
    cat >"$T/bin/docker" <<D
#!/bin/sh
n=\${CLEAVE_MEMORY%.mem} n=\${n##*/} # who asks
case "\$1" in
    inspect) [ "\$2" != -f ] || cat $T/\$n.door; exit;;
    ps) exit;;
    info) echo ID; exit;;
esac
echo "\$@" >>$T/docker
[ "\$1" != pause ] || echo "\$2: \$(for one in \$(cat $GROUPS_/\$n/\$2/cgroup.procs); do cut -d' ' -f3 /proc/\$one/stat; done | sort -u)" >$T/paused
[ ! -e $T/broken ]
D
    chmod +x "$T/bin/docker"
    ip link add "$W" type bridge; ip link set "$W" up
    machine a; plug a
}

world_moves() {
    begin "it moves"
    machine b; prepare a 10; prepare b 10
    is "the database answers" "$(ask a-3 1 0.3)" "a:0 "
    is "it has no policy while it is away" "$(head -1 "$T/docker")" "update --restart=no $DB"
    twin; half a still >/dev/null; is "all stand still" "$(still a)$(still b)" 1111
    half a thaw >/dev/null; is "the rest goes on" "$(still a)" 10
    ask a-3 4 1.5 >"$T/kept" & KEPT=$!; sleep 0.5
    decide; is "the decision" "$(stands)" moved-10.9.0.3
    awake; is "awake in the copy alone" "$(still a)$(still b)" 1001
    wait $KEPT; is "what was said meanwhile has waited" "$(cat "$T/kept")" "b:0 b:1 b:2 b:3 "
    is "the copy answers" "$(ask a-3 1 0.5)" "b:0 "
    is "the machine itself reaches it" "$(ask a 1 0.5)" "b:0 "
    is "it stands" "$(half a home | cut -d' ' -f1)" moved-10.9.0.3
    die a; is "another half knows it" "$(half a home | cut -d' ' -f1)" moved-10.9.0.3
    is "the copy itself does not reach it yet" "$(ask b 1 0.3 2>/dev/null)" ""
    half a "keep b" >/dev/null; is "Docker is told" "$(tail -1 "$T/docker")" "pause $DB"
    is "who runs no instruction until then" "$(cat "$T/paused")" "$DB: T"
    half b "keep a" >/dev/null; is "the policy is back" "$(tail -2 "$T/docker" | head -1)" "update --restart=always $DB"
    is "the app is asleep in the copy" "$(tail -1 "$T/docker") $(still b)" "pause $APP 01"
    is "the copy reaches it, by an address of its own" "$(ask b 1 0.5)" "b:0 "
    is "and the app still does" "$(ask a-3 1 0.5)" "b:0 "
    half a join >/dev/null; half b join >/dev/null
    is "the halves have only the tunnel left" "$(tunnels)" "cleave-1267 cleave-1267"
    is "the app reaches it" "$(ask a-3 1 0.5)" "b:0 "
    is "the doors' cables are pulled" "$(door a) $(door b)" "disabled disabled"
    die a; is "another half knows that they are joined" "$(half a who)" "original 10.9.0.3"
    is "another one may begin" "$(CUT=next prepare a 5 2>&1; ls "$T/a" | xargs)" "half next"
    is "it gives nobody an address that somebody has on the other side" "$(python3 -c "
import json; given = [one for off in ('half', 'next') for one in json.load(open(f'$T/a/{off}/places'))['given']]
print(len(set(given + ['172.30.0.1', '172.30.0.2', '172.30.0.3'])))")" 9
    CUT=next half a home >/dev/null; CUT=next half a end >/dev/null
    local still; still=$(ip -n "$W-a" -o -4 addr show dev br0 | awk '{print $4}'); still=${still%.*}.$((254 - 4711 % 128)) # the first that is chosen
    [ "$(jq -r '.given[0]' "$T/a/half/places")" = "$still" ] || is "the first that is chosen" "$(jq -r '.given[0]' "$T/a/half/places")" "$still"
    ip -n "$W-a" addr add "$still/32" dev br0; mv "$T/a/half" "$T/other"; CUT=next prepare a 5; mv "$T/other" "$T/a/half"
    is "nor one that somebody still comes from" "$(jq -r '.given[]' "$T/a/next/places" | grep -cx "$still") $(jq -r '.network[0]' "$T/a/next/places")" "0 172.30.0.1"
    ip -n "$W-a" addr del "$still/32" dev br0; CUT=next half a home >/dev/null; CUT=next half a end >/dev/null
    is "nobody can take it back" "$(half a home | cut -d' ' -f1) $(half a still 2>&1)" "moved-10.9.0.3 Error: not now: still"
}
tunnels() { for n in a b; do ip -n "$W-$n" -br link | grep -o '^cleave-[0-9a-f]*'; done | xargs; }
door() { bridge -n "$W-$1" link show dev port4 | grep -o 'state [a-z]*' | cut -d' ' -f2; }
way() { ip -n "$W-$1" -o -4 addr show dev br0 | awk '{print $4}' | xargs; ip netns exec "$W-$1" nft list ruleset | grep -c "snat to 172.30.0.\|SNAT"; }

world_parts() {
    begin "the two part"
    both 10; decide; awake; over; ask a-3 1 0.5 >/dev/null
    is "who comes from outside comes from the copy's own address" "$(way b | xargs)" "$(jq -r '.given[1]' "$T/b/half/places")/24 1"
    is "nobody is told to do it who is only asked" "$(half b who) $(half b open)" "copy 10.9.0.2 "
    is "the copy" "$(half b part)" parted
    is "nothing is left of its half" "$(ls "$T/b")" ""
    is "Docker starts the stand-in of whom somebody may need" "$(tail -1 "$T/docker")" "kill $APP"
    is "the network is its own again" "$(way b | xargs)" "172.30.0.1/24 0"
    is "its door is open" "$(door b)" forwarding
    is "the original still has its half" "$(half a who) $(tunnels)" "original 10.9.0.3 cleave-1267"
    is "the original" "$(half a part)" parted
    is "nothing is left of that" "$(ls "$T/a")$(tunnels)" ""
    is "Docker starts nobody anew who has no stand-in" "$(tail -1 "$T/docker")" "kill $DB"
    is "it stays parted, whoever asks" "$(half a part) $(half a wake)" "home home"
    is "the network has not changed there" "$(way a | xargs) $(door a)" "172.30.0.1/24 0 forwarding"
    is "whom the app knew there it has to look for" "$(ip -n "$W-a-3" neigh show 172.30.0.2 | grep -c lladdr)" 0
}
fits() { for n in a b; do ip netns exec "$W-$n" cat /sys/class/net/br0/mtu; done | xargs; } # the largest packet
world_large_packets() {
    begin "not every packet fits into a tunnel"
    both 10; is "as long as there is none" "$(fits)" "1500 1500"
    decide; awake; over; is "who comes from outside is told what does" "$(fits)" "1450 1450"
    CUT=next prepare a 5; is "what is right without a tunnel is known to the next off too" "$(jq .mtu "$T/a/next/places")" 1500
    CUT=next half a home >/dev/null; CUT=next half a end >/dev/null; ip -n "$W-a" link add cleave-2 type veth peer name other; ip -n "$W-a" link set cleave-2 master br0
    half a part >/dev/null; half b part >/dev/null
    is "it is so until the last one is gone" "$(fits)" "1450 1500"
}
world_parts_without_docker() {
    begin "Docker does not answer when the two part"
    both 10; decide; awake; over; sed -i 's/info) echo ID/info) [ -e ${0%\/bin*}\/broken ] || echo ID/' "$T/bin/docker"; touch "$T/broken"
    # Up to version 28 `docker info` does not fail then.
    has "it is said" "$(half b part 2>&1)" "Docker does not answer"
    is "the tunnel has gone, and the half has not" "$(tunnels) $(half b who)" "cleave-1267 copy 10.9.0.2"
    rm "$T/broken"; for _ in $(seq 30); do [ -n "$(ls "$T/b")" ] || break; sleep 0.1; done
    is "it does the rest by itself" "$(ls "$T/b") $(door b)" " forwarding"
}
world_waits_for_the_next() {
    begin "it is time to part, and another one is on its way in the machine"
    both 10; decide; awake; over; CUT=next prepare a 10
    xargs kill -9 <"$GROUPS_/a/$DB/cgroup.procs"; sleep 0.1 # Docker has started it anew
    (echo $BASHPID >"$GROUPS_/a/$DB/cgroup.procs"; exec sleep 1000) >/dev/null 2>&1 & disown; sleep 2.5
    is "the two stay joined" "$(half a who)" "original 10.9.0.3"
    CUT=next half a home >/dev/null; CUT=next half a end >/dev/null
    for _ in $(seq 40); do [ -e "$T/a/half" ] || break; sleep 0.1; done; is "and part when it is over" "$(ls "$T/a")" ""
}
world_joined_is_copied() {
    begin "somebody copies a machine that is joined to another"
    both 10; decide; awake; over; page b 2; sleep 1.5
    is "as long as it has the same address it may have hibernated" "$(half b who) $(ask a-3 1 0.5)" "copy 10.9.0.2 b:0 "
    ip -n "$W-b" addr flush dev eth0; sleep 1.2; is "it may be about to get another one" "$(half b who)" "copy 10.9.0.2"
    mkdir "$T/b/next"; touch "$T/b/next/places"; ip -n "$W-b" addr add 10.9.0.4/24 dev eth0; sleep 1.5
    is "if it was the next off, that one is not disturbed" "$(ls "$T/b" | xargs) $(tunnels)" "half next cleave-1267 cleave-1267"
    touch "$T/b/next/joined"; sleep 1.5; rm -r "$T/b/next"
    is "the copy's own copy is joined to nobody" "$(ls "$T/b")" ""
    is "and leaves alone what is there, but for its end of the tunnel" "$(tail -1 "$T/docker") $(door b) $(tunnels)" "pause $APP disabled cleave-1267"
}
world_joined_starts_anew() {
    begin "a machine starts again that is joined to another"
    both 10; decide; awake; over; anew a
    is "whoever asks hears how it went" "$(half a home | cut -d' ' -f1)" moved-10.9.0.3
    is "and nothing is left" "$(ls "$T/a")" ""
    anew b; machine c; mkdir "$T/b/next"; CUT=next prepare b 5 >/dev/null 2>&1 || :
    is "the next one takes away what the other has left" "$(ls "$T/b" | grep -c half)" 0
}

world_nobody_comes() {
    begin "nobody comes, and nobody is there to say so"
    prepare a 1; ask a-3 1 0.3 >/dev/null; half a still >/dev/null
    is "all stand still" "$(still a)" 11
    sleep 1.2; is "the original goes on by itself" "$(still a)" 00
    is "it stands" "$(half a wait | cut -d' ' -f1)" home
    is "the policy is back" "$(tail -1 "$T/docker")" "update --restart=always $DB"
    is "the database answers" "$(ask a-3 1 0.5)" "a:0 "
}

world_no_address() {
    begin "a copy that has to wait for its address"
    prepare a 1; half a still >/dev/null; page a 1
    sleep 2; is "does not take itself for the original" "$(still a)" 11
}

world_no_page() {
    begin "nobody comes, in a machine that does not know how often it was carried on"
    prepare a 1; ask a-3 1 0.3 >/dev/null; rm "$T/a.mem"; half a still >/dev/null
    sleep 1.5; is "all stand still" "$(still a)" 11
    half a thaw >/dev/null; ask a-3 4 1.5 >"$T/kept"
    is "told that it is the original, it goes on" "$(still a)" 00
    is "what was said meanwhile has waited" "$(cat "$T/kept")" "a:0 a:1 a:2 a:3 "
}
world_another_page() {
    begin "nobody comes, in a machine whose page is of a version that is not known"
    page a 0 2; prepare a 1; half a still >/dev/null; sleep 1.5; is "all stand still" "$(still a)" 11
    half a thaw >/dev/null; for _ in $(seq 100); do [ "$(still a)" = 00 ] && break; sleep 0.02; done
    is "told that it is the original, it goes on" "$(still a)" 00
}

says_no() { # why: the copy finds something that should not be
    local since=$SECONDS; decide
    is "all go on in the original, at once" "$(stands)$(still a)$((SECONDS - since < 10))" home001
    has "and it is said why" "$(cat "$T/stands")" "$1"
    is "the database answers" "$(ask a-3 1 0.5)" "a:0 "
}
world_unknown() {
    begin "the copy finds a container that nobody knew"
    both 60; mkdir "$GROUPS_/b/$(printf 'c%.0s' {1..64})"; says_no "a container has come meanwhile: cccc"
    is "none runs in the copy" "$(still b)" 11
}
world_something_runs() {
    begin "the copy finds that not everything stands still there"
    both 60; echo 0 >"$GROUPS_/b/$APP/cgroup.freeze"; says_no "something runs in the copy"
}

world_somebody_else() {
    begin "somebody has copied the machine for himself, just then"
    both 1; COPY=10.9.0.9 decide
    is "nothing has changed" "$(stands)$(still a)$(still b)" home0011
    is "the database answers" "$(ask a-3 1 0.5)" "a:0 "
}

world_another_copy() {
    begin "somebody else has a copy of the very same moment"
    both 10; machine c; prepare c 10; half c still >/dev/null; page c 1; decide; awake
    plug c; address c 10.9.0.4; sleep 0.5
    is "it asks for them too, and does not get them" "$(still a)$(still b)$(still c)" 100111
    is "and cannot be woken by anybody" "$(half c wake 2>&1)" "Error: not now: wake"
    is "the app goes on with the first" "$(ask a-3 2 0.5)" "b:0 b:1 "
}

world_another_hand_over() {
    begin "whoever comes is of another hand-over"
    machine b; prepare a 1; WORD=v prepare b 1; twin; half a still >/dev/null; half a thaw >/dev/null
    decide; is "nobody hears it" "$(stands)" home
    is "all go on in the original" "$(still a)" 00
    is "and none in the other machine" "$(still b)" 11
}
world_nobody_says_which() {
    begin "nobody is there to say which copy it is"
    both 10; arrives; sleep 1.5
    is "it is the one that asks" "$(half a home | cut -d' ' -f1)$(still a)$(still b)" moved-10.9.0.31001
}

asks() { for n in a a-3 b b-2; do ip netns exec "$W-$n" cat /proc/sys/net/ipv4/neigh/eth0/mcast_solicit; done | xargs; }
world_long() {
    begin "it takes longer than a kernel asks who has an address"
    both 20; is "so it asks for longer" "$(asks)" "60 60 60 60"
    ask a-3 2 6 >"$T/kept" & KEPT=$!; sleep 3.5; decide; wait $KEPT
    is "what is said to one who was never spoken to before has waited" "$(cat "$T/kept")" "b:0 b:1 "
    over; is "in the end the kernel asks as before" "$(asks)" "3 3 3 3"
}

world_nobody_thaws() {
    begin "the copy comes, and nobody has said that the rest may go on"
    machine b; prepare a 10; prepare b 10; twin; half a still >/dev/null; decide; awake
    is "it goes on when it is decided" "$(stands)$(still a)$(still b)" moved-10.9.0.31001
    is "and has the database" "$(ask a-3 2 0.5)" "b:0 b:1 "
}

world_disk_is_full() {
    begin "the disk takes nothing any more when it is to be decided"
    (trap '' XFSZ; both 10) # whoever writes gets an error, and is not killed
    prlimit --fsize=0 --pid "$(fuser "$T/a/half/lock" 2>/dev/null | tr -d ' ')"; decide
    is "nothing has changed" "$(stands)$(still a)$(still b)" home0011
    is "the database answers" "$(ask a-3 1 0.5)" "a:0 "
}

world_disk() {
    begin "a half lives, and what it decides is on the disk before anybody hears of it"
    prepare a 10; local half file; half=$(fuser "$T/a/half/lock" 2>/dev/null | tr -d ' ')
    file=$(find "/proc/$half/fd" -lname '*/decision' -printf '%f')
    is "whatever else has to go when there is no memory left, the half does not" "$(cat "/proc/$half/oom_score_adj")" \
        "$(sh -c 'echo -1000 >/proc/self/oom_score_adj; cat /proc/self/oom_score_adj' 2>/dev/null)" # not everybody may say so
    is "the file is open for that" "$(($(awk '/flags/ {print $2}' "/proc/$half/fdinfo/$file") & 010000))" $((010000)) # O_DSYNC
}

anew() { die "$1"; sed -i 's/"boot":"[^"]*"/"boot":"another"/' "$T/$1/half/places"; } # the machine has started again
world_starts_anew_at_home() {
    begin "the original starts again while all stand still"
    prepare a 60; half a still >/dev/null; anew a
    is "they are at home" "$(half a home | cut -d' ' -f1)" home
    is "Docker has to start the one that had no policy" "$(tail -2 "$T/docker" | xargs)" "update --restart=always $DB start $DB"
}
world_both_start_anew() {
    begin "both start again after the decision"
    both 10; decide; awake; anew a; anew b
    is "the copy is told again" "$(half b wake)" awake
    is "and starts them" "$(tail -1 "$T/docker")" "start $DB"
    half a "keep b" >/dev/null; is "whoever is behind stays stopped in the original" "$(tail -1 "$T/docker")" "stop -t 0 $DB"
    half b "keep a" >/dev/null; is "and in the copy" "$(tail -1 "$T/docker")" "stop -t 0 $APP"
}

world_half_dies() {
    begin "the half dies while all stand still"
    prepare a 60; half a still >/dev/null; die a; is "all stand still" "$(still a)" 11
    is "another one goes on" "$(half a home | cut -d' ' -f1)$(still a)" home00
    is "the database answers" "$(ask a-3 1 0.5)" "a:0 "
}
world_half_dies_over_there() {
    begin "the half dies in the copy, when what left runs there"
    both 10; decide; awake; is "the database answers" "$(ask a-3 1 0.5)" "b:0 "
    die b; is "another one is told again" "$(half b wake)" awake
    is "the tunnel is still plugged" "$(ask a-3 1 0.5)" "b:0 "
}

clone() { # of whom, whose cable is pulled there: what a copy of its memory brings along, but for its address
    machine c; address c 10.9.0.4; ip -n "$W-c-3" neigh add 172.30.0.2 lladdr 02:00:00:00:00:02 dev eth0 # the memory knows it
    ip -n "$W-$1" -d link show cleave-1267 >"$T/tunnel" 2>/dev/null
    # shellcheck disable=SC2046
    ip -n "$W-c" link add dev cleave-1267 type vxlan id 4711 dstport 14789 \
        $(grep -oE '(remote|local) [0-9.]+|nolearning' "$T/tunnel") 2>/dev/null
    ip -n "$W-c" link set dev cleave-1267 master br0 up; bridge -n "$W-c" link set dev "$2" state 0; plug c
}
world_clone_of_the_copy() {
    begin "somebody copies the copy later, on the same network"
    both 10; decide; awake; over; clone b port3
    is "the app asks the database" "$(ask a-3 2 0.4)" "b:0 b:1 "
    ip netns exec "$W-c-2" python3 -c "
import socket; s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.sendto(b'an answer that was on its way', ('172.30.0.3', 9))"
    is "and after that one has said something too" "$(ask a-3 2 0.4)" "b:0 b:1 "
}
world_clone_of_the_original() {
    begin "somebody copies the original later"
    both 10; decide; awake; over; clone a port2
    has "it knows the way to the copy as the original does" "$(cat "$T/tunnel")" "remote 10.9.0.3 local 10.9.0.2"
    ip netns exec "$W-b-2" nft 'add table ip x; add chain ip x in { type filter hook input priority 0; }; add rule ip x in udp dport 7 counter'
    is "the app there does not reach the database" "$(ask c-3 2 0.4)" ""
    has "which hears nothing of it" "$(ip netns exec "$W-b-2" nft list chain ip x in)" "counter packets 0 "
    is "the app here does" "$(ask a-3 2 0.4)" "b:0 b:1 "
}

world_stray() {
    begin "somebody else says something into the tunnel, in the name of who has left"
    both 10; decide; awake; over; machine c; address c 10.9.0.4; plug c
    ask a-3 1 0.3 >/dev/null # so that nobody has to ask where it is
    ip netns exec "$W-c" python3 -c "
import socket; s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
s.sendto(b'\\x08\\0\\0\\0' + (4711 << 8).to_bytes(4) + b'\\xff' * 6 + bytes([2, 0, 0, 0, 0, 2]) + b'\\x88\\xb5' + bytes(46), ('10.9.0.2', 14789))"
    is "the app does not look for it there" "$(ask a-3 2 0.5)" "b:0 b:1 "
}

world_firewall() {
    begin "a firewall is between the two"
    machine b; prepare a 1; prepare b 1; twin
    ip netns exec "$W-a" nft 'add table ip f; add chain ip f in { type filter hook input priority 0; policy drop; }; add rule ip f in ct state established,related accept; add rule ip f in iif lo accept; add rule ip f in tcp dport 22 accept'
    half a still >/dev/null; half a thaw >/dev/null; decide
    is "nothing has changed" "$(stands)$(still a)$(still b)" home0011
    is "the database answers" "$(ask a-3 1 0.5)" "a:0 "
}

world_address_twice() {
    begin "the machine has its address a second time, where a lift has left it"
    ip -n "$W-a" addr add 10.9.0.2/32 dev lo; machine b; ip -n "$W-b" addr add 10.9.0.2/32 dev lo
    prepare a 5; prepare b 5; twin; half a still >/dev/null; half a thaw >/dev/null; decide; awake
    is "it moves" "$(stands)$(still a)$(still b)" moved-10.9.0.31001
    is "the copy does not keep it" "$(ip -n "$W-b" -o -4 addr show dev lo | awk '{print $4}' | xargs)" "127.0.0.1/8"
}

world_not_told() {
    begin "the copy's half dies before it has heard that they are its"
    both 10
    # In a frame of ours behind Ethernet, IP, UDP and VXLAN: "w yours"
    ip netns exec "$W-b" nft 'add table netdev x; add chain netdev x in { type filter hook ingress device eth0 priority 0; }; add rule netdev x in udp dport 14789 @ih,176,56 0x7720796f757273 counter drop'
    decide; sleep 0.2
    is "nobody runs the database yet" "$(stands)$(still a)$(still b)" moved-10.9.0.31011
    die b; ip netns exec "$W-b" nft flush ruleset
    is "somebody else tells it" "$(half b wake)$(still b)" awake01
    is "and the app reaches it" "$(ask a-3 2 0.5)" "b:0 b:1 "
    die b; is "it can be told again" "$(half b wake)$(still b)" awake01
    is "and is reached still" "$(ask a-3 2 0.5)" "b:0 b:1 "
}

world_no_docker() {
    begin "Docker does not answer when all go on"
    prepare a 10; half a still >/dev/null; touch "$T/broken"
    is "all go on" "$(half a home | cut -d' ' -f1)$(still a)" home00
    is "but it is not over" "$(half a end 2>&1 | grep -c 'Error: going on: docker update')" 1
    rm "$T/broken" "$T/docker"; sleep 2; is "Docker is asked again, by itself" "$(cat "$T/docker")" "update --restart=always $DB"
    half a end >/dev/null; is "and then it is over" "$(ls "$T/a")" ""
}

world_second_half() {
    begin "a half is started beside the one that works"
    prepare a 60; half a still >/dev/null; half a serve & sleep 0.5; is "it goes at once" "$(jobs -r)" ""
    is "the first one works" "$(half a home | cut -d' ' -f1)$(still a)" home00
}

world_not_still() {
    begin "something does not stand still"
    prepare a 60; truncate -s 4M "$T/disk"; mkfs.ext4 -qO ^has_journal "$T/disk"; mkdir "$T/mnt"; mount -o loop "$T/disk" "$T/mnt"; fsfreeze -f "$T/mnt"
    (echo $BASHPID >"$GROUPS_/a/$APP/cgroup.procs"; exec touch "$T/mnt/waits for its disk") & sleep 0.3
    is "nobody leaves" "$(half a still 2>&1)" "Error: not everything stands still"
    is "all go on" "$(still a)$(ask a-3 1 0.5)" "00a:0 "
}

world_two_at_once() {
    begin "one more, while one is not over"
    both 10; decide; awake
    is "is refused" "$(CUT=other prepare a 5 2>&1 | grep -o 'another one is not over in this machine, half')" "another one is not over in this machine, half"
    is "and nothing has changed" "$(still a)$(still b)$(ask a-3 1 0.5)" "1001b:0 "
}

world_forgets_by_itself() {
    begin "the kernel forgets hardware addresses just when everything is to stand still"
    ip -n "$W-a-2" link add many type veth peer name more; ip -n "$W-a-2" link set more up; ip -n "$W-a-2" link set many up; ip -n "$W-a-2" addr add 10.7.0.1/16 dev many
    python3 -c "
def all(what, of, last=''):
    for one in range(2, 102): print(f'neigh {what} 10.7.{of}.{one} {last} dev many', file=open('$T/batch' + str(of), 'a'))
for of in range(1, 7): all('replace', of, 'lladdr 02:00:00:00:00:01 nud reachable')
for of in range(1, 4): all('del', of)" # some come and go, and the others make it take longer
    for one in 4 5 6; do ip -n "$W-a-2" -batch "$T/batch$one"; done
    for one in 1 2 3; do (while [ -e "$T/batch$one" ]; do cat "$T/batch$one"; done 2>/dev/null | ip -n "$W-a-2" -force -batch - >/dev/null 2>&1) & disown; done
    for _ in $(seq 30); do prepare a 10; half a still >>"$T/said" 2>&1 || :; half a home >/dev/null; half a end >/dev/null; done
    rm "$T"/batch?; is "it does not matter" "$(sort "$T/said" | uniq -c | paste -sd" ")" "     30 still"
}

world_one_ends() {
    begin "a container that stays ends before the others stand still"
    prepare a 10; ends a "$APP"
    is "it does not matter" "$(half a still)$(half a home | cut -d' ' -f1)" stillhome
    is "the database goes on" "$(frozen a "$DB")$(ask a 1 0.5)" "0a:0 "
    half a end >/dev/null; is "it is over" "$(ls "$T/a")" ""
}
world_one_ends_later() {
    begin "a container that stays ends while all stand still"
    prepare a 10; half a still >/dev/null; ends a "$APP"
    is "the database goes on" "$(half a home | cut -d' ' -f1)$(frozen a "$DB")$(ask a 1 0.5)" "home0a:0 "
    half a end >/dev/null; is "it is over" "$(ls "$T/a")" ""
}
world_ends_early() {
    begin "a container that stays ends before anything has begun"
    PID=$(pid a "$APP"); ends a "$APP"; prepare a 10
    is "it does not matter" "$(half a still)$(half a home | cut -d' ' -f1)" stillhome
    is "the database goes on" "$(frozen a "$DB")$(ask a 1 0.5)" "0a:0 "
}
world_the_one_ends() {
    begin "the one that is to leave ends"
    prepare a 10; ends a "$DB"
    is "nobody leaves" "$(half a still 2>&1)" "Error: db has ended or started anew"
    is "the rest goes on" "$(frozen a "$APP")" 0
    half a end >/dev/null; is "it is over" "$(ls "$T/a")" ""
}

if [ -n "${2:-}" ]; then
    trap 'clean || true' EXIT
    "world_$2"
    exit $BAD
fi
SAID=$(mktemp -d); trap 'rm -rf "${SAID:?}"' EXIT
declare -F | sed -n 's/^declare -f world_//p' |
    xargs -P "$(($(nproc) * 2))" -I{} sh -c '"$0" "$1" {} >"$2/{}" 2>&1 || echo "BAD  {} ended with $?" >>"$2/{}"' "$0" "$CLEAVE" "$SAID"
cat "$SAID"/*
! grep -q '^BAD' "$SAID"/* && echo "all well"
