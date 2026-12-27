#!/usr/bin/env bash
# `cleave off`, all of it, with a real Docker and without Virtax.
#
# Two sets of namespaces play a machine and its copy. In each a Docker of its
# own runs the same shop: a database that leaves, an app that stays, and a
# report that is paused. Memory cannot be copied here, so the second machine is
# a twin from the start: what is done in the first is done in it too, until
# the copy is made. That open connections live on is shown in lab/, where
# there is a Virtax.
#
#     sudo tests/off.sh [PROGRAM [WORLD]]
#
# Every world is one thing that may happen, and they run at the same time.
set -euo pipefail
ME=$(realpath "$0") HERE=$(dirname "$(realpath "$0")")
CLEAVE=$(realpath "${1:-$HERE/../target/x86_64-unknown-linux-musl/release/cleave}")

is() { # what, what it is, what it shall be
    if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "BAD  $1: '$2', not '$3'"; BAD=1; fi
}
has() { # what, a text, what is in it
    if [[ "$2" == *"$3"* ]]; then echo "ok   $1"; else echo "BAD  $1: no '$3' in '$2'"; BAD=1; fi
}
inside() { # a or b, command
    local n=$1; shift
    nsenter --target "$(cat "$T/$n.init")" --mount --net --cgroup --pid -- env CLEAVE_MEMORY=/mnt/memory "$@"
}
compose() { local n=$1; shift; inside "$n" docker compose -f /mnt/shop/compose.yaml "$@"; }
page() { # a or b, how often it was carried on
    python3 -c "
import struct, sys
sys.stdout.buffer.write(bytes(0xd0000) + b'virtaxcb' + struct.pack('<IIQ', 1, 0, $2))" | inside "$1" sh -c 'cat >/mnt/memory'
}
address() { ip -n "$1" addr flush dev eth0; ip -n "$1" addr add "$2/24" dev eth0; ip -n "$1" route replace default via 10.9.0.1; }

# --- what the played vx wants of the machines: the first is a, its copy is b

twin() { # an order for a, for b too: only the numbers of its processes are others
    local order=("$@") ids
    if [[ "${*: -1}" == '{"word":'* ]]; then
        ids=$(inside b docker ps -q --no-trunc)
        # shellcheck disable=SC2086
        order[-1]=$(inside b docker inspect -f '{"{{.Id}}": {{.State.Pid}}}' $ids | jq -cs --argjson facts "${*: -1}" \
            'add as $pids | $facts | (.leave[], .stay[], .asleep[]) |= (.process = ($pids[.id] // 1))')
    fi
    inside b "${order[@]}" <"$PLAY_INPUT" >"$PLAY/twin" 2>&1 || :
}
play() {
    local what=$1 id=$2; shift 2
    case $what:$id in
    exec:mch_0)
        [ -e "$PLAY/made" ] || twin "$@" &
        case ${*: -1} in
        still) touch "$PLAY/still"; for one in "$PLAY"/then-*; do [ ! -e "$one" ] || mv "$one" "$PLAY/${one##*/then-}"; done ;;
        home) rm -f "$PLAY/still" ;;
        esac
        local ended=0; inside a "$@" <"$PLAY_INPUT" || ended=$?
        wait; return $ended ;;
    exec:*) inside b "$@" <"$PLAY_INPUT" ;;
    capture:*) [ ! -e "$PLAY/still" ] || { touch "$PLAY/made"; page b 1; } ;; # from here on b is another one
    create:*) address b "$1"; ip link set tob master wire; touch "$PLAY/created" ;;
    remove:mch_*) ip link set tob nomaster ;;
    remove:pnt_*) # a copy that never came to be is a twin again
        if [ -e "$PLAY/made" ] && [ ! -e "$PLAY/created" ]; then
            inside b sh -c 'for half in /var/lib/cleave/*/cleave; do "$half" half "${half%/*}" home; "$half" half "${half%/*}" end; done'
            page b 0; rm -f "$PLAY/made" "$PLAY/still"
        fi ;;
    esac
}
if [ "${1:-}" = play ]; then shift; play "$@"; exit; fi

# --- the machines

machine() { # a or b, what its Docker begins with
    local n=$1
    mkdir -p "$T/$n/docker" "$T/$n/cleave" "$GROUPS_/$n"; [ -z "${2:-}" ] || cp -a "$2/." "$T/$n/docker/"
    ip netns add "$n"; ip -n "$n" link set lo up
    ip link add "to$n" type veth peer name eth0 netns "$n"; ip link set "to$n" up; ip -n "$n" link set eth0 up
    address "$n" 10.9.0.2
    boot "$n"
}
boot() { # a or b
    local n=$1 outer
    mkdir -p "$GROUPS_/$n/init"
    # Its first process takes care of those that nobody waits for.
    # shellcheck disable=SC2016
    sh -c 'echo $$ >"$0/cgroup.procs"; exec nsenter --net="$1" unshare --mount --cgroup --pid --fork --mount-proc --propagation private \
        bash -c "while :; do sleep 1000 & wait \$!; done"' "$GROUPS_/$n" "/run/netns/$n" 2>/dev/null &
    outer=$!
    until pgrep -P "$(pgrep -P $outer | head -1)" -x sleep >/dev/null 2>&1; do sleep 0.01; done
    pgrep -P $outer >"$T/$n.init"; for one in $outer "$(cat "$T/$n.init")"; do echo "$one" >"$GROUPS_/$n/init/cgroup.procs"; done
    # shellcheck disable=SC2016
    inside "$n" sh -c '
        cat /proc/sys/kernel/random/uuid >"$0/boot"; mount --bind "$0/boot" /proc/sys/kernel/random/boot_id
        mount -t tmpfs none /run; mkdir /run/lock
        umount -l /sys/fs/cgroup; mount -t sysfs none /sys; mount -t cgroup2 none /sys/fs/cgroup
        mkdir -p /var/lib/docker; mount --bind "$0/docker" /var/lib/docker; mount --bind "$0/cleave" /var/lib/cleave
        mount -t tmpfs none /mnt; mkdir /mnt/shop; cat >/mnt/shop/compose.yaml; echo "$1" >/mnt/which
        mkdir /mnt/files; sed -i "$2" /mnt/shop/compose.yaml
        echo 1 >/proc/sys/net/ipv4/ip_forward' "$T/$n" "$n" "${EDIT:-}" <<'Y'
name: shop
services:
  db:
    image: base
    stop_grace_period: 0s
    command: |
      sh -c 'echo started >>/data/log; exec nc -ll -p 5432 -e sh -c "read x; echo \"$$(cat /which) $$(wc -l </data/log)\""'
    restart: always
    ports: ["5432:5432"]
    volumes: ["data:/data", "/mnt/which:/which:ro"]
    networks: {default: {ipv4_address: 172.30.0.2, mac_address: "02:00:00:00:00:02"}}
  app:
    image: base
    stop_grace_period: 0s
    command: sleep 100000
    restart: always
    depends_on: [db]
    networks: {default: {ipv4_address: 172.30.0.3, mac_address: "02:00:00:00:00:03"}}
  report:
    image: base
    stop_grace_period: 0s
    command: sleep 100000
    restart: unless-stopped
    networks: {default: {ipv4_address: 172.30.0.4, mac_address: "02:00:00:00:00:04"}}
volumes: {data: {}}
networks: {default: {ipam: {config: [{subnet: 172.30.0.0/24}]}}}
Y
    page "$n" "${2:-0}"
    dockerd "$n"
}
crash() { # a or b: everything in it ends at once, and its kernel forgets all but its card
    local init one; init=$(cat "$T/$1.init"); kill -9 "$init"
    while [ -e "/proc/$init" ]; do sleep 0.05; done
    for one in $(ip -n "$1" -br link | sed 's/[@ ].*//' | grep -vxE 'lo|eth0'); do ip -n "$1" link del "$one" 2>/dev/null || :; done
    ip netns exec "$1" sh -c 'iptables-save | sed -n "s/^\*//p"' | while read -r one; do
        ip netns exec "$1" sh -c "iptables -t $one -F; iptables -t $one -X"; done
    ip netns exec "$1" sh -c 'for one in /proc/sys/net/bridge/bridge-nf-call-*tables; do [ ! -e "$one" ] || echo 1 >"$one"; done'
    # Whoever had waited for the first process is in a group as well, and ends a moment after it.
    for _ in $(seq 100); do
        find "$GROUPS_/$1" -mindepth 1 -depth -type d -exec rmdir {} + 2>/dev/null && return; sleep 0.05
    done
    find "$GROUPS_/$1" -mindepth 1 -depth -type d -exec rmdir {} +
}
dockerd() { # a or b, and more words for it
    { # It goes into its group from here: whoever is inside may not cross the border.
        echo $BASHPID >"$GROUPS_/$1/init/cgroup.procs"
        inside "$1" setsid dockerd "${@:2}" ${DOCKERD:-} --exec-opt native.cgroupdriver=cgroupfs --pidfile /run/docker.pid --shutdown-timeout 1
    } >>"$T/$1.dockerd" 2>&1 &
    for _ in $(seq 150); do inside "$1" docker info >/dev/null 2>&1 && return; sleep 0.1; done
    tail -20 "$T/$1.dockerd"; return 1
}
no_dockerd() { # a or b
    # shellcheck disable=SC2016
    inside "$1" sh -c 'kill $(cat /run/docker.pid); while [ -e /run/docker.pid ]; do sleep 0.1; done'
}
after() { # those who come after the commands of this world
    for one in $(pgrep -f 'settle --until-done'); do ! grep -qsz "^PLAY=$PLAY$" "/proc/$one/environ" || echo "$one"; done
}
clean() {
    set +e
    for _ in 1 2 3; do
        find "$GROUPS_" -name cgroup.freeze | while read -r at; do echo 0 >"$at"; done
        find "$GROUPS_" -name cgroup.procs -exec cat {} + | xargs -r kill -9; sleep 0.2
    done
    fuser -k "$T"/?/cleave/*/lock; kill -9 $OUTSIDE $(jobs -p) $(after)
    find "$GROUPS_" -depth -type d -exec rmdir {} +
    rm -rf "${T:?}"
} >/dev/null 2>&1

# --- one world: it has its own mounts and network, and nothing of it stays

if [ "${3:-}" != "" ]; then # it is inside
    BASE=$3 BAD=0; T=$(mktemp -d "$BASE/world.XXXXXX")
    GROUPS_=$(awk '$3 == "cgroup2" {print $2; exit}' /proc/mounts)/cleave-$$; mkdir "$GROUPS_"
    export T PLAY=$T/play PLAY_TEST=$ME CLEAVE_VX=$HERE/vx.py; mkdir "$PLAY"
    unset XDG_RUNTIME_DIR # Docker would use it, and it is not there: each machine has a /run of its own
    trap clean EXIT
    ip link set lo up; mkdir -p /run/netns /var/lib/cleave; mount -t tmpfs none /run/netns; mount -t tmpfs none /var/lib/cleave
    ip link add wire type bridge; ip link set wire up; ip addr add 10.9.0.1/24 dev wire
    python3 -c "
import socket
at = socket.create_server(('10.9.0.1', 7000))
while True:
    who, (address, _) = at.accept()
    who.sendall(f'{address}\n'.encode()); who.close()" 2>/dev/null &
    OUTSIDE=$!; disown # no wait is for this one
fi

ask() { # the app of a or b, the database by its name or address
    inside "$1" docker exec shop-app-1 sh -c "echo | nc -w 2 ${2:-db} 5432" 2>&1 | head -1 || :
}
visit() { echo | timeout 3 busybox nc -w 2 "$1" 5432 2>&1 | head -1 || :; } # an address, from outside
much() { # the same with more than fits into one packet, and into many
    { head -c 300000 /dev/zero | tr '\0' x; echo; } | timeout 6 busybox nc -w 5 "$1" 5432 2>&1 | head -1 || :
}
of() { # a or b: its containers, how they are, and what happens to them should they end
    inside "$1" docker ps -a --filter name=shop- --format '{{.Names}}' | sort | while read -r one; do
        inside "$1" docker inspect -f '{{.Name}} {{.State.Status}} {{.HostConfig.RestartPolicy.Name}}' "$one"
    done | sed 's|/shop-||; s|-1 | |' | xargs
}
vx() { "$HERE/vx.py" "$@"; }
made() { # what there is of a kind, by name, without what was there before
    vx "$1" list --json | jq -r '.[][] | select(.id != "mch_other") | .name' | sort | xargs
}
shop() { # two twins with a shop that runs; what is different in its compose file, for sed
    EDIT=${1:-}
    echo '{"made": 0, "machine": {'"${NAMESAKE:-}"'"mch_0": {"name": "shop", "address": "10.9.0.2", "on": "worker-0", "phase": "running"}}, "disk": {}, "point": {}, "network": {}}' >"$PLAY/state"
    local from=$BASE/template
    if [ -n "$EDIT" ]; then # its containers have the same number in both, so another machine makes them
        (machine c "$from"); compose c create >"$T/c.up" 2>&1; no_dockerd c; from=$T/c/docker
    fi
    machine a "$from" & machine b "$from" & wait
    ip link set toa master wire
    # One after the other: without fixed addresses each gets the next that is free.
    for n in a b; do (for one in db app report; do compose $n up -d $one; done; compose $n pause report) >"$T/$n.up" 2>&1 & done; wait
    WHOLE="app running always db running always report paused unless-stopped"
}
off() { # into $T/said
    { "$CLEAVE" off shop db "$@" >"$T/said" 2>&1; } 2>/dev/null # and no word of the shell's when it is killed
}
settled() { # nobody is at it any more, and nothing is left of it
    for _ in $(seq 600); do compgen -G "/var/lib/cleave/*.json" >/dev/null || break; sleep 0.1; done
    cat /var/lib/cleave/*.log 2>/dev/null || :
    is "nothing is left of it" "$(ls /var/lib/cleave | grep -v '\.lock$')$(places a | grep -v joined)$(made point)$(made network)" ""
}
places() { # a or b: what its halves have there
    for one in "$T/$1"/cleave/*; do [ ! -e "$one" ] || { [ -e "$one/joined" ] && echo joined || echo "${one##*/}"; }; done
}
reached() { # how often the database has started
    is "the app reaches the database, ${2:-which was not started again}" "$(ask a)" "b $1"
    is "so does who comes to the original" "$(visit 10.9.0.2)" "b $1"
    is "or to the copy" "$(visit 10.9.0.3)" "b $1"
    is "also who has much to say, to the original" "$(much 10.9.0.2)" "b $1"
    is "or to the copy" "$(much 10.9.0.3)" "b $1"
}
gone() { # the database is in b, everything else in a, and a tunnel is between them
    is "there are two machines" "$(made machine)" "shop shop-db"
    is "they are joined" "$(places a) $(places b)" "joined joined"
    reached "${1:-1}"
    is "the original keeps a name" "$(of a)" "app running always db paused always report paused unless-stopped"
    is "the copy keeps the others'" "$(of b)" "app paused always db running always report paused unless-stopped"
}
parted() { # how often the database has started, and how the report is in a
    local n
    for _ in $(seq 100); do [ -n "$(places a)$(places b)" ] || break; sleep 0.1; done
    # One that started again has not tidied up.
    { "$CLEAVE" part shop && "$CLEAVE" part shop-db; } >"$T/said" 2>&1 || { cat "$T/said"; return 1; }
    is "they are not joined" "$(xargs <"$T/said")" "shop is joined to no other machine shop-db is joined to no other machine"
    is "nothing of the two halves is left" "$(places a)$(places b)" ""
    is "nor a tunnel" "$(for n in a b; do ip -n $n -br link | grep '^cleave-'; done)" ""
    reached "$1" "with no tunnel"
    is "the original has a stand-in" "$(of a)" "app running always db running always report ${2:-paused} unless-stopped"
    is "so has the copy" "$(of b)" "app running always db running always report running unless-stopped"
    is "each has a door" "$(for n in a b; do inside $n docker ps --filter name=cleave-door --format '{{.Names}}'; done | xargs)" "cleave-door-14789 cleave-door-14789"
    is "each has the network that it had" "$(network b)" "$(network a)"
    is "and lets packets in that are as large as before" "$(widest a) $(widest b)" "1500 1500"
    is "the database goes out from its own machine" "$(outside b db)" 10.9.0.3
    is "and the app from its own" "$(outside a app)" 10.9.0.2
}
widest() { # a or b: the largest packet on the shop's network that comes from or goes to the machine
    ip -n "$1" -o link show type bridge | sed -n 's/^[0-9]*: br-[^ ]*: .*mtu \([0-9]*\).*/\1/p'
}
network() { # a or b: its bridge's address, what it changes on the way out, and what is filtered
    ip -n "$1" -o -4 addr show | sed -n 's/.* \(br-[^ ]*\) .*inet \([^ ]*\).*/\1 \2/p'
    inside "$1" iptables -t nat -S POSTROUTING | sort
    inside "$1" sh -c 'cat /proc/sys/net/bridge/bridge-nf-call-iptables 2>/dev/null || :'
}
outside() { # a or b, a container: from where it speaks to the outside
    inside "$1" docker exec "shop-$2-1" sh -c "echo | nc -w 2 10.9.0.1 7000" 2>&1 | head -1 || :
}

world_whole() {
    echo "== it leaves"; shop
    is "the app reaches the database" "$(ask a) $(ask b)" "a 1 b 1"
    off; has "it is said how the tunnel ends" "$(cat "$T/said")" "or you say \`cleave part shop\`"
    has "and how the copy speaks to the outside" "$(cat "$T/said")" "vx machine egress mch_5 eth0 --all"
    is "the original was told which copy is its" "$(grep -c " wait 10.9.0.3$" "$PLAY/calls")" 1
    settled; gone
    is "with its disks" "$(made disk)" "shop-db shop-db"
    is "on the same network" "$(vx machine get mch_5 --json 2>/dev/null | jq -r '.shape.devices[0].network')" net_0
    is "the database still goes out through the original" "$(outside b db)" 10.9.0.2

    echo "== somebody works with the containers meanwhile"
    inside a docker unpause shop-report-1 >/dev/null
    fails "up" "cannot start a paused container" compose a up -d
    compose a up -d --no-deps --force-recreate app >/dev/null 2>&1
    is "a new app reaches the only one" "$(ask a)" "b 1"
    has "where its data was it says where it is" "$(inside a cat /var/lib/docker/volumes/shop_data/_data)" "$LEFT"
    is "nothing is lost of what it had" "$(inside a cat /var/lib/docker/volumes/shop_data/_data.left/log)" started
    echo "== somebody starts it again where it no longer lives: the two part"
    compose a restart -t 0 db >"$T/said" 2>&1 || cat "$T/said"
    parted 1 running
    has "the stand-in says who it is" "$(inside a docker logs shop-db-1 2>&1)" "shop-db-1 $LEFT New connections are led there."
    echo "== the compose file is right in both as it is"
    for n in a b; do
        compose $n up -d >"$T/said" 2>&1 || { cat "$T/said"; BAD=1; }
        is "in $n nobody is started anew" "$(grep -c Running "$T/said")" 3
    done
    is "nor was the database" "$(ask a)" "b 1"
    compose a down -t 0 >/dev/null 2>&1
    fails "down and up in the original" "/shop_data/_data: not a directory" compose a up -d
    is "nothing is lost of what it had" "$(inside a cat /var/lib/docker/volumes/shop_data/_data.left/log)" started
    compose b down -t 0 >/dev/null 2>&1; compose b up -d db >"$T/said" 2>&1 || cat "$T/said"; sleep 0.5
    is "down and up in the copy: it has its data" "$(visit 10.9.0.3)" "b 2"
}
LEFT="is not here: with cleave it left for the machine shop-db, 10.9.0.3, and runs there."
fails() { # what, what it says, command
    if "${@:3}" >"$T/said" 2>&1; then echo "BAD  $1 does not fail"; BAD=1; fi
    has "$1: it fails, and says so" "$(cat "$T/said")" "$2"
}
world_no_volume() {
    echo "== one leaves that has no volume"; shop
    for n in a b; do inside $n docker exec -d shop-app-1 nc -ll -p 8080 -e echo hello; done # and nobody has told Docker
    "$CLEAVE" off shop app --name other >"$T/said" 2>&1 || cat "$T/said"; settled
    is "it runs in the copy" "$(of b)" "app running always db paused always report paused unless-stopped"
    is "and reaches the database" "$(ask b)" "a 1"
    is "whoever comes to the copy reaches the database too" "$(visit 10.9.0.3)" "a 1"
    is "also who has much to say" "$(much 10.9.0.3)" "a 1"
    is "here it only has a name" "$(of a)" "app paused always db running always report paused unless-stopped"
    echo "== they part"
    "$CLEAVE" part other >"$T/said" 2>&1 || cat "$T/said"
    has "it is said" "$(cat "$T/said")" "other and shop have parted"
    is "it still reaches the database, which stayed" "$(ask b)" "a 1"
    is "and whoever stayed reaches it" "$(inside a docker exec shop-db-1 sh -c 'nc -w 2 app 8080 </dev/null' 2>&1)" hello
    is "nothing of the two halves is left" "$(places a)$(places b)" ""
    has "the stand-in says who it is" "$(inside a docker logs shop-app-1 2>&1)" "shop-app-1 ${LEFT/shop-db,/other,}"
}

sessions() { # that the database in b has open
    inside b docker exec shop-db-1 sh -c 'cat /proc/[0-9]*/cmdline' | tr '\0' '\n' | grep -c '^read x' | sed 's/$/ - 1/' | bc
}
world_part() {
    echo "== the two part while something is open"; shop; off; settled; gone
    inside a docker exec shop-app-1 sh -c 'sleep 100 | { nc db 5432; echo ended; }' >"$T/app" 2>&1 & APP=$!
    inside b docker exec shop-db-1 sh -c 'sleep 100 | nc 10.9.0.1 7000' >/dev/null 2>&1 & # is over at once
    sleep 100 | { busybox nc 10.9.0.2 5432; echo ended; } >"$T/visitor" 2>&1 & VISITOR=$!
    sleep 1
    fails "without a word" "shop-db still has connections open through the tunnel, with" "$CLEAVE" part shop
    has "it is said whose" "$(cat "$T/said")" "shop-app-1 (1)"
    has "also from outside" "$(cat "$T/said")" "10.9.0.1 (1)"
    is "nothing has changed" "$(places a) $(places b) $(ask a)" "joined joined b 1"
    is "both are still open" "$(cat "$T/app" "$T/visitor") $(sessions)" " 2"
    "$CLEAVE" part shop --cut >"$T/said" 2>&1 || cat "$T/said"
    has "it is said when they have parted" "$(cat "$T/said")" "shop and shop-db have parted"
    is "by then it is over" "$(places a)$(places b)" ""
    sleep 0.5; is "both ends of both have heard of it" "$(cat "$T/app" "$T/visitor" | xargs) $(sessions)" "ended ended 0"
    kill $APP $VISITOR 2>/dev/null || :
    parted 1
    "$CLEAVE" part shop >"$T/said" 2>&1; is "it is over" "$(cat "$T/said")" "shop is joined to no other machine"
    fails "off, once more" "shop-db-1 $LEFT" "$CLEAVE" off shop db --name third
    is "nothing has changed" "$(made machine) $(ask a) $(of a)" "shop shop-db b 1 app running always db running always report paused unless-stopped"
    echo "== nobody comes in without the word"
    is "the door does not answer" "$({ echo "guess shop-db-1 5432"; sleep 0.5; } | timeout 3 busybox nc 10.9.0.3 14789)" ""
}
world_part_killed() {
    echo "== the command is killed when one of the two has parted"
    DOCKERD="--default-ulimit nofile=64:4096" # many Dockers allow a container a thousand, unless it asks for more
    shop; off; settled
    CLEAVE_DIE_AT=one-parted "$CLEAVE" part shop >"$T/said" 2>&1 || :; has "it is killed" "$(cat "$T/said")" "killed at: one-parted"
    is "the original has not" "$(places a)$(places b)" joined
    parted 1
    echo "== many come, stay long and say nothing meanwhile"
    is "each of them has an answer" "$(python3 -c "
import socket, time
all = []
for _ in range(120): # one after the other: only two can wait at this database's door
    all.append(socket.create_connection(('10.9.0.2', 5432), 20)); time.sleep(0.02)
time.sleep(11)
for one in all: one.sendall(b'\n')
print({one.recv(99) for one in all})")" "{b'b 1\\n'}"
}
world_part_alone() {
    echo "== the copy is no more"; shop; off; settled
    vx machine stop mch_5; vx machine remove mch_5
    "$CLEAVE" part shop >"$T/said" 2>&1 || cat "$T/said"
    has "the original parts from it" "$(cat "$T/said")" "shop and the machine at 10.9.0.3, which does not run have parted"
    is "and has a stand-in" "$(of a) $(places a)" "app running always db running always report paused unless-stopped "
    is "which leads nowhere" "$(ask a)" ""
}

world_reboot() {
    echo "== the original starts again"; shop; off; settled; gone
    crash a; boot a; sleep 1
    parted 1 running
    echo "== and the copy after it"
    crash b; boot b 1; sleep 1
    reached 2 "which has begun anew, on its own data"
    is "nobody else has begun anew there" "$(of b)" "app running always db running always report running unless-stopped"
}
world_reboot_copy() {
    echo "== the copy starts again"; shop; off; settled; gone
    inside a docker exec shop-app-1 sh -c 'sleep 100 | { nc db 5432; echo ended; }' >"$T/app" 2>&1 & APP=$!
    sleep 0.5; crash b; boot b 1; sleep 1
    parted 2
    is "who had something open there has heard of it" "$(cat "$T/app")" ended; kill $APP 2>/dev/null || :
}

world_restart() {
    echo "== Docker alone starts again, in the original"; shop
    off; settled; no_dockerd a; dockerd a; sleep 1
    parted 1 running
    compose a up -d >"$T/said" 2>&1 || cat "$T/said"
    is "up starts nobody anew" "$(ask a)" "b 1"
}
world_restart_one() {
    echo "== only the one that has left starts again, in the original"; shop
    off; settled; inside a docker restart -t 0 shop-db-1 >"$T/said" 2>&1 || cat "$T/said"
    parted 1
}
world_restart_copy() {
    echo "== Docker alone starts again, in the copy"; shop
    off; settled; no_dockerd b; dockerd b; sleep 1
    parted 2
}

its_own() { ip -n b -o -4 addr show | grep -c 172.30.0.1/ || :; } # how often the copy has the network's own address
world_live_restore() {
    echo "== Docker starts again, and its containers run on meanwhile"; shop
    for n in a b; do no_dockerd $n; dockerd $n --live-restore; done; sleep 1
    off || cat "$T/said"; settled; no_dockerd a
    is "without it the database is reached" "$(visit 10.9.0.2)" "b 2"
    dockerd a --live-restore; sleep 1; is "and afterwards by its name" "$(ask a)" "b 2"
    is "the two are still joined" "$(places a) $(places b)" "joined joined"
    is "it still is not started" "$(of a)" "app running always db paused always report running unless-stopped"
    echo "== the same in the copy, where it takes an address that is the original's"
    no_dockerd b
    # As Docker does when it starts, and then it looks for it.
    local bridge; bridge=$(ip -n b -br link | grep -o '^br-[^ ]*')
    ip -n b addr add 172.30.0.1/24 dev "$bridge"; sleep 1.5
    is "it keeps it as long as it does not answer yet" "$(its_own)" 1
    local one ears=()
    for one in $(cat "$GROUPS_"/b/docker/*/cgroup.procs); do
        nsenter --target "$one" --net ip neigh flush all
        nsenter --target "$one" --net ip monitor neigh >>"$T/forgotten" & ears+=($!)
    done
    is "and whoever asks for it meanwhile finds the original" "$(visit 10.9.0.2)" "b 2"
    dockerd b --live-restore
    for _ in $(seq 50); do [ "$(its_own)" != 0 ] || break; sleep 0.1; done
    is "the network's own address is the original's alone" "$(its_own)" 0
    is "and the copy says again where its own is" "$(ip netns exec b cat "/proc/sys/net/ipv4/conf/$bridge/arp_ignore")" 0
    for _ in $(seq 20); do ! grep -qs "^Deleted 172.30.0.1 " "$T/forgotten" || break; sleep 0.1; done
    is "and who was there forgets where it was meanwhile" "$(grep -c "^Deleted 172.30.0.1 " "$T/forgotten")" 1
    kill "${ears[@]}"
    is "the two are still joined" "$(places a) $(places b)" "joined joined"
    reached 2; is "the app goes out from the original" "$(for _ in 1 2 3; do outside a app; done | xargs)" "10.9.0.2 10.9.0.2 10.9.0.2"
}

world_killed_before() {
    echo "== the command is killed before the decision"; shop
    for step in journal prepared ready still captured; do
        CLEAVE_DIE_AT=$step off || :; has "killed at $step" "$(cat "$T/said")" "killed at: $step"
        settled
        is "all go on in the original" "$(of a) $(ask a)" "$WHOLE a 1"
        is "and there is no other" "$(made machine)$(made disk)" "shop"
    done
    echo "== after all that it leaves as if nothing had been"
    off || cat "$T/said"; settled; gone
}
world_killed_created() {
    echo "== the command is killed as soon as the copy is made"; shop
    CLEAVE_DIE_AT=created off || :; settled
    is "whoever comes after it gives up: all go on in the original" "$(of a) $(ask a)" "$WHOLE a 1"
    is "and there is no other" "$(made machine)$(made disk)" "shop"
}
world_alone() {
    echo "== so is the one who comes after it: the two halves are alone"; shop
    CLEAVE_DIE_AT=created off & OFF=$!; local one=
    until [ -n "$one" ]; do one=$(after); done
    kill -9 "$one"; wait $OFF 2>/dev/null || :
    for _ in $(seq 50); do [ "$(visit 10.9.0.2)" != "b 1" ] || break; done
    is "they agree that it has left" "$(visit 10.9.0.2) $(ask a)" "b 1 b 1"
    has "and nobody has tidied up" "$(made machine)" "cleave-1-"
    "$CLEAVE" settle >"$T/said" 2>&1 || cat "$T/said"; settled; gone
}
killed() { # at a step after the decision
    echo "== the command is killed at: $1"; shop
    CLEAVE_DIE_AT=$1 off || :; has "it is killed" "$(cat "$T/said")" "killed at: $1"
    settled; gone
}
world_killed_decided() { killed decided; }
world_killed_awake() { killed awake; }
world_killed_named() { # and there is another machine of the name that the copy gets
    NAMESAKE='"mch_other": {"name": "shop-db", "address": "10.9.0.1", "on": "worker-0", "phase": "running"}, '
    killed named
    is "the other machine of that name is left alone" "$(grep -c "machine .*mch_other" "$PLAY/calls") $(vx machine list --json | jq -r '.machines[] | select(.id == "mch_other") | .name')" "$(grep -c "machine get mch_other" "$PLAY/calls") shop-db"
}
world_killed_joined() { killed joined; }
world_refused() {
    echo "== something does not work"; shop
    for step in point-wait disk-copy machine-create; do
        touch "$PLAY/fail-vx"; mv "$PLAY/fail-vx" "$PLAY/fail-$step"
        off && is "$step fails" "and it goes on" "and it gives up"
        has "$step: it is said" "$(cat "$T/said")" "Error: nothing has changed: everything runs where it was"
        settled; is "and is so" "$(of a) $(ask a)" "$WHOLE a 1"
    done
    echo "== the next one, when the first is over"
    off || cat "$T/said"; settled; echo 1 >"$PLAY/slow-point-wait"; touch "$PLAY/fail-disk-copy"
    "$CLEAVE" off shop app --name third >"$T/second" 2>&1 & FIRST=$!
    doors() { inside a sh -c 'cat /var/lib/cleave/*/places' | jq .door | sort | xargs; }
    until [ "$(places a | wc -l)" = 2 ]; do sleep 0.05; done; for _ in 1 2 3 4 5 6 7 8; do [ "$(doors)" = 14789 ] || break; sleep 0.1; done
    is "has a door of its own" "$(doors)" "14789 14790"
    wait $FIRST && is "it gives up" "it does not" "it does"
    settled; is "the first two are joined as before" "$(places a) $(places b) $(ask a)" "joined joined b 1"
}
world_second() {
    echo "== a second one, while the first is not over"; shop
    echo 2 >"$PLAY/slow-point-wait"; off & FIRST=$!
    until grep -qs "point wait" "$PLAY/calls" && [ ! -e "$PLAY/slow-point-wait" ]; do sleep 0.05; done
    "$CLEAVE" off shop app >"$T/second" 2>&1 && is "it is refused" "it is not" "it is"
    has "and says why" "$(cat "$T/second")" "another one is not over in this machine"
    "$CLEAVE" settle >"$T/second" 2>&1 && is "nobody settles what goes on" "somebody does" "nobody does"
    has "nobody settles what goes on" "$(cat "$T/second")" "somebody is at it"
    wait $FIRST || cat "$T/said"; settled
    # The program of the one that was refused is in the copy if that was made just then. Nothing has begun there.
    for one in "$T/b"/cleave/*; do [ -e "$one/places" ] || rm -r "$one"; done
    gone
}

world_slow() {
    echo "== the copy takes longer than everything may stand still"; shop
    echo 3 >"$PLAY/then-slow-point-wait"
    off --patience 2 && is "it gives up" "it does not" "it does"
    has "and says why" "$(cat "$T/said")" "making the copy took longer than 2 s"
    is "no machine is made of what runs again" "$(grep -c "machine create" "$PLAY/calls")" 0
    settled; is "all go on in the original" "$(of a) $(ask a)" "$WHOLE a 1"
}

stays() { # what, why
    "$CLEAVE" off shop "$1" >"$T/said" 2>&1 && is "$1 stays" "it does not" "it does"
    has "$1 stays, and it is said why" "$(cat "$T/said")" "$2"
}
world_not_every() {
    echo "== not every container may leave"; shop
    run() { local name=$1; shift; inside a docker run -d --name "$name" "$@" base sleep 100000 >/dev/null; }
    stays nobody "no container is called nobody"
    stays report "report is paused"
    run host --network host; stays host "host shares the machine's network"
    run pid --network shop_default --pid host; stays pid "pid shares the machine's processes"
    run agent --network shop_default -v /run/docker.sock:/var/run/docker.sock; stays agent "agent talks to the machine's Docker"
    run two --network shop_default; inside a docker network create other >/dev/null; inside a docker network connect other two
    stays two "what leaves has to be on one network, and is on 2: other, shop_default"
    run none --network none; stays none "the network none is not a bridge but null"
    run plain -p 7777:7777; stays plain "the network bridge is Docker's default one, where nobody is found by name"
    inside a docker network create --internal inner >/dev/null; run hidden --network inner
    stays hidden "the network inner is internal: once the two machines have parted nobody on it would reach the other one"
    run reader --network shop_default -v shop_data:/data:ro
    stays db "shop-db-1 and reader share files, /var/lib/docker/volumes/shop_data/_data: they can only leave together"
    inside a docker rm -f host pid agent two none reader plain hidden >/dev/null; for n in a b; do inside $n docker start near >/dev/null; done
    stays db "shop-db-1 and near share a network, processes or memory: they can only leave together"
    is "nobody has touched the machine" "$(ls "$T/a/cleave")$(grep -c " capture " "$PLAY/calls")" 0
    echo "== together they may"
    for n in a b; do inside $n docker exec -d near nc -ll -p 8081 -e echo hello; done
    near() { inside a docker exec shop-app-1 sh -c 'nc -w 2 db 8081 </dev/null' 2>&1; }
    "$CLEAVE" off shop db near --name shop-db >"$T/said" 2>&1 || cat "$T/said"; settled; gone
    is "the other one too" "$(for n in a b; do inside $n docker inspect -f '{{.State.Status}}' near; done | xargs)" "paused running"
    is "which is reached by the name of the one whose network it uses" "$(near)" hello
    "$CLEAVE" part shop >"$T/said" 2>&1 || cat "$T/said"; is "also when they have parted" "$(near)" hello
}

world_shared_volume() {
    echo "== one that is paused has the same volume"; shop
    for n in a b; do inside $n sh -c 'docker start archive && docker pause archive' >/dev/null; done
    off || cat "$T/said"; settled; gone
    inside a docker unpause archive >/dev/null; is "it has its files when it goes on" "$(inside a docker exec archive cat /data/log)" started
    inside a docker restart -t 0 archive >"$T/said" 2>&1 || cat "$T/said"
    is "and when it starts anew" "$(inside a docker exec archive cat /data/log 2>&1)" started
}

world_slow_copy() {
    echo "== the point is there, and it takes a while until a machine is made of it"; shop
    echo 3 >"$PLAY/then-slow-machine-create"; off & OFF=$!
    until grep -qs "machine create" "$PLAY/calls"; do sleep 0.05; done; sleep 0.5
    is "the rest goes on meanwhile" "$(inside a timeout 1 docker exec shop-app-1 sh -c "echo it does")" "it does"
    wait $OFF || cat "$T/said"; settled; gone
}

world_read_only() {
    echo "== one that may not write its own files, with its data in a directory of the machine"
    shop 's|"data:/data"|"/mnt/files:/data"|; s|^    ports:|    read_only: true\n&|'
    is "before" "$(ask a) $(ask b) $(inside a docker exec shop-db-1 touch /file 2>&1 | head -1)" "a 1 b 1 touch: /file: Read-only file system"
    off || cat "$T/said"; is "nothing is to be said" "$(grep -c "^in " "$T/said")" 0; settled; gone
    echo "== they part"
    "$CLEAVE" part shop >"$T/said" 2>&1 || cat "$T/said"; parted 1
    is "it has not started where its old data is" "$(inside a cat /mnt/files/log)" started
    echo "== the original starts again"
    crash a; boot a; sleep 1
    is "nor does it then" "$(ask a) $(visit 10.9.0.2) $(inside a ls /mnt/files)" "b 1 b 1 "
}
world_unknown_port() {
    echo "== one that Docker does not start again, and listens at a port of which it does not know"
    shop 's/restart: .*/restart: "no"/'
    for n in a b; do inside $n docker exec -d shop-app-1 nc -ll -p 8080 -e echo hello; done
    asks() { inside a docker exec shop-db-1 sh -c 'nc -w 2 app 8080 </dev/null' 2>&1; }
    "$CLEAVE" off shop app --name other >"$T/said" 2>&1 || cat "$T/said"; settled
    is "it is reached" "$(asks)" hello
    "$CLEAVE" part shop >"$T/said" 2>&1 || cat "$T/said"
    is "so it is when they have parted" "$(asks)" hello
    inside a docker stop -t 5 shop-app-1 >/dev/null; is "the stand-in ends when it is told to" "$(inside a docker inspect -f '{{.State.ExitCode}}' shop-app-1)" 0
    inside a docker start shop-app-1 >/dev/null
    is "whom nobody can need has ended" "$(of a) - $(of b)" "app running no db running no report paused no - app running no db running no report exited no"
}
world_any_address() {
    echo "== nobody has said which addresses the network has, as in most compose files"
    shop 's/ipv4_address: [0-9.]*, //; s/^networks: .*//'
    off || cat "$T/said"; settled; gone
    "$CLEAVE" part shop >"$T/said" 2>&1 || cat "$T/said"; parted 1
    is "nothing is in the way" "$(inside a docker logs cleave-door-14789 2>&1)" ""
}
world_direct() {
    echo "== somebody has come to the new machine itself when the two part"; shop; off; settled
    # Who comes speaks when he is told to, and a visit to the database ends with its answer.
    comes() { { until [ -e "$T/speak$2" ]; do sleep 0.1; done; echo; sleep 3; } | busybox nc "$1" "${3:-5432}" >"$T/came$2" 2>&1 & }
    ways() { ip -n b -o -4 addr show | sed -n 's/.* \(br-[^ ]*\) .*inet \([^ ]*\).*/\2/p' | xargs; }
    comes 10.9.0.3 1; comes 10.9.0.3 2; sleep 1
    "$CLEAVE" part shop >"$T/said" 2>&1 || cat "$T/said"
    is "nothing is left of the two halves" "$(places a)$(places b)" ""
    is "the network has its address, and for a while the old one" "$(ways)" "172.30.0.1/24 $(ways | sed 's/.* //')"
    has "which is one alone" "$(ways)" /32
    touch "$T/speak1"; sleep 1; is "who had come goes on as if nothing had been" "$(cat "$T/came1")" "b 1"
    echo "== also when the original starts again meanwhile"
    crash a; boot a; sleep 1; touch "$T/speak2"; sleep 1; is "so does the other" "$(cat "$T/came2")" "b 1"
    for _ in $(seq 100); do [[ $(ways) == */32 ]] || break; sleep 0.1; done
    parted 1 running
}
world_direct_to_the_other() {
    echo "== somebody has come to the new machine, and wants one that stayed"
    shop 's|^    networks: {default: {ipv4_address: 172.30.0.3|    ports: ["8080:8080"]\n&|'
    for n in a b; do inside $n docker exec -d shop-app-1 nc -ll -p 8080 -e cat; done
    off || cat "$T/said"; settled
    sleep 100 | { busybox nc 10.9.0.3 8080; echo ended; } >"$T/visitor" 2>&1 & VISITOR=$!
    sleep 0.5; fails "to part without a word" "shop still has connections open through the tunnel, with who came to 10.9.0.3 (1)." "$CLEAVE" part shop-db
    "$CLEAVE" part shop-db --cut >"$T/said" 2>&1 || cat "$T/said"
    sleep 0.5; is "who had come has heard of it" "$(cat "$T/visitor")" ended; kill $VISITOR 2>/dev/null || :
    is "and comes again" "$(echo hello | timeout 3 busybox nc -w 2 10.9.0.3 8080)" hello
}

world_mount_in_a_volume() {
    echo "== something is mounted in the volume of one that leaves"
    shop 's|"data:/data"|&, "/mnt/files:/data/more"|'
    off || cat "$T/said"; settled
    has "it is said that nobody can stand in for it" "$(cat "$T/said")" "in shop: nothing can stand in for shop-db-1, and Docker cannot start it there any more: something is mounted in its volume, at /data"
    is "it has left" "$(ask a)" "b 1"
    "$CLEAVE" part shop >"$T/said" 2>&1 || cat "$T/said"
    is "it runs only where it lives" "$(of a) - $(of b)" "app running always db exited no report paused unless-stopped - app running always db running always report running unless-stopped"
    fails "to start it here" "" compose a up -d
    is "what it had is still there" "$(inside a cat /var/lib/docker/volumes/shop_data/_data.left/log)" started
}

world_not_its_own() {
    echo "== the program of one that leaves is not in its own files"; shop
    for n in a b; do inside $n sh -c 'mkdir /mnt/tools; cp "$(command -v busybox)" /mnt/tools/sleep; docker start tool' >/dev/null; done
    "$CLEAVE" off shop tool >"$T/said" 2>&1 || cat "$T/said"; settled
    has "it is said that nobody can stand in for it" "$(cat "$T/said")" "in shop: nothing can stand in for tool, and Docker cannot start it there any more: /tools/sleep is not in the container's own files"
    is "and nothing is changed there" "$(inside a cmp /mnt/tools/sleep "$(command -v busybox)" && inside a ls -A /mnt/tools)" sleep
    is "it has left" "$(for n in a b; do inside $n docker inspect -f '{{.State.Status}}' tool; done | xargs)" "paused running"
    echo "== they part"
    "$CLEAVE" part shop >"$T/said" 2>&1 || cat "$T/said"
    is "and nobody tries to start it here" "$(grep 'in shop:' "$T/said")" ""
    is "it runs only where it lives" "$(for n in a b; do inside $n docker inspect -f '{{.State.Status}}' tool; done | xargs)" "exited running"
    fails "to start it here" 'filesystem "proc" must be mounted on ordinary directory' inside a docker start tool
    crash a; boot a; sleep 1; is "nor does Docker" "$(inside a docker inspect -f '{{.State.Status}}' tool)" exited
}

world_job() {
    echo "== other containers come to their end meanwhile"; shop
    for n in a b; do inside $n docker run -d --rm --name job --network shop_default base sleep 3 >/dev/null; done
    for n in a b; do inside $n docker run -d --name task --network shop_default base sleep 3 >/dev/null; done
    echo 4 >"$PLAY/slow-point-wait"
    off || cat "$T/said"; settled; gone
}

world_outage() {
    echo "== Virtax does not answer for a while, just after the decision"; shop
    "$CLEAVE" off shop db >"$T/said" 2>&1 & OFF=$!
    until grep -qs wake "$PLAY/calls"; do sleep 0.01; done; touch "$PLAY/outage"
    sleep 2; kill -9 $OFF; sleep 3; mv "$PLAY/outage" "$PLAY/was-outage"
    settled; gone
}

# --- all worlds

world_template() { # a Docker that knows the shop, and has not started it
    local root=$T/root tool
    mkdir -p "$root/bin" "$root/etc" "$root/proc" "$root/tmp"; cp "$(command -v busybox)" "$root/bin/"
    mkdir "$root/data" # as in every image that says where its data is
    for tool in sh nc cat wc sleep touch; do ln -s busybox "$root/bin/$tool"; done
    machine a; tar -C "$root" -c . | inside a docker import - base; compose a create
    # What takes part in a move has the same number in both machines, so it is made here.
    inside a docker create --name near --network container:shop-db-1 base sleep 100000
    inside a docker create --name archive --network shop_default -v shop_data:/data base sleep 100000
    inside a docker create --name tool --restart always --network shop_default -v /mnt/tools:/tools base /tools/sleep 100000
    no_dockerd a; cp -a "$T/a/docker" "$BASE/template"
}
if [ -n "${3:-}" ]; then "world_$2"; exit $BAD; fi
# So that a firewall sees what stays within a bridge: not every Docker asks for it any more. That is not for the
# bridges of the machine on which this runs, and whatever is tried there next finds it as it was.
OURS=
if [ ! -e /proc/sys/net/bridge ] && modprobe -q br_netfilter; then
    OURS=1
    for one in /proc/sys/net/bridge/bridge-nf-call-*tables; do echo 0 >"$one"; done
fi
BASE=$(mktemp -d "${TMPDIR:-/var/tmp}/cleave-off.XXXXXX")
trap 'rm -rf "${BASE:?}"; [ -z "$OURS" ] || modprobe -q -r br_netfilter || :' EXIT
world() { unshare --net --mount --propagation private "$ME" "$CLEAVE" "$1" "$BASE"; }
world template >"$BASE/said" 2>&1 || { cat "$BASE/said"; exit 1; }
if [ -n "${2:-}" ]; then world "$2"; exit; fi
mkdir "$BASE/all"
declare -F | sed -n 's/^declare -f world_//p' | grep -v template |
    xargs -P "$(nproc)" -I{} sh -c 'unshare --net --mount --propagation private "$0" "$1" {} "$2" >"$2/all/{}" 2>&1 || echo "BAD  {} ended with $?" >>"$2/all/{}"' \
        "$ME" "$CLEAVE" "$BASE"
cat "$BASE"/all/*
! grep -q '^BAD' "$BASE"/all/* && echo "all well"
