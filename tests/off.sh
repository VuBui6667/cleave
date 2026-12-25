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
    nsenter --target "$(cat "$T/$n.init")" --mount --net --cgroup -- env CLEAVE_MEMORY=/mnt/memory "$@"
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
        case ${*: -1} in still) touch "$PLAY/still" ;; home) rm -f "$PLAY/still" ;; esac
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
    mkdir -p "$T/$n/docker" "$T/$n/cleave" "$GROUPS_/$n/init"; [ -z "${2:-}" ] || cp -a "$2/." "$T/$n/docker/"
    ip netns add "$n"; ip -n "$n" link set lo up
    ip link add "to$n" type veth peer name eth0 netns "$n"; ip link set "to$n" up; ip -n "$n" link set eth0 up
    address "$n" 10.9.0.2
    # shellcheck disable=SC2016
    sh -c 'echo $$ >"$0/cgroup.procs"; exec nsenter --net="$1" unshare --mount --cgroup --propagation private sleep infinity' \
        "$GROUPS_/$n" "/run/netns/$n" &
    until [ "$(cat "/proc/$!/comm")" = sleep ]; do sleep 0.01; done
    echo $! >"$T/$n.init"; echo $! >"$GROUPS_/$n/init/cgroup.procs"
    # shellcheck disable=SC2016
    inside "$n" sh -c '
        mount -t tmpfs none /run; mkdir /run/lock
        umount -l /sys/fs/cgroup; mount -t sysfs none /sys; mount -t cgroup2 none /sys/fs/cgroup
        mkdir -p /var/lib/docker; mount --bind "$0/docker" /var/lib/docker; mount --bind "$0/cleave" /var/lib/cleave
        mount -t tmpfs none /mnt; mkdir /mnt/shop; cat >/mnt/shop/compose.yaml; echo "$1" >/mnt/which
        echo 1 >/proc/sys/net/ipv4/ip_forward' "$T/$n" "$n" <<'Y'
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
    page "$n" 0
    dockerd "$n"
}
dockerd() { # a or b
    # shellcheck disable=SC2016
    inside "$1" sh -c '
        echo $$ >/sys/fs/cgroup/init/cgroup.procs
        exec setsid dockerd --exec-opt native.cgroupdriver=cgroupfs --pidfile /run/docker.pid --shutdown-timeout 1' >>"$T/$1.dockerd" 2>&1 &
    for _ in $(seq 150); do inside "$1" docker info >/dev/null 2>&1 && return; sleep 0.1; done
    tail -20 "$T/$1.dockerd"; return 1
}
no_dockerd() { # a or b
    # shellcheck disable=SC2016
    inside "$1" sh -c 'kill $(cat /run/docker.pid); while [ -e /run/docker.pid ]; do sleep 0.1; done'
}
clean() {
    set +e
    for _ in 1 2 3; do
        find "$GROUPS_" -name cgroup.freeze | while read -r at; do echo 0 >"$at"; done
        find "$GROUPS_" -name cgroup.procs -exec cat {} + | xargs -r kill -9; sleep 0.2
    done
    fuser -k "$T"/?/cleave/*/lock; kill -9 $(jobs -p)
    find "$GROUPS_" -depth -type d -exec rmdir {} +
    rm -rf "${T:?}"
} >/dev/null 2>&1

# --- one world: it has its own mounts and network, and nothing of it stays

if [ "${3:-}" != "" ]; then # it is inside
    BASE=$3 BAD=0; T=$(mktemp -d "$BASE/world.XXXXXX")
    GROUPS_=$(awk '$3 == "cgroup2" {print $2; exit}' /proc/mounts)/cleave-$$; mkdir "$GROUPS_"
    export T PLAY=$T/play PLAY_TEST=$ME CLEAVE_VX=$HERE/vx.py; mkdir "$PLAY"
    trap clean EXIT
    ip link set lo up; mount -t tmpfs none /run/netns; mkdir -p /var/lib/cleave; mount -t tmpfs none /var/lib/cleave
    ip link add wire type bridge; ip link set wire up; ip addr add 10.9.0.1/24 dev wire
fi

ask() { # the app of a or b, the database by its name or address
    inside "$1" docker exec shop-app-1 sh -c "echo | nc -w 2 ${2:-db} 5432" 2>&1 | head -1 || :
}
visit() { echo | timeout 3 busybox nc -w 2 "$1" 5432 2>&1 | head -1 || :; } # an address, from outside
of() { # a or b: its containers, how they are, and what happens to them should they end
    inside "$1" docker ps -a --filter name=shop- --format '{{.Names}}' | sort | while read -r one; do
        inside "$1" docker inspect -f '{{.Name}} {{.State.Status}} {{.HostConfig.RestartPolicy.Name}}' "$one"
    done | sed 's|/shop-||; s|-1 | |' | xargs
}
vx() { "$HERE/vx.py" "$@"; }
made() { # what there is of a kind, by name
    vx "$1" list --json | jq -r '.[][].name' | sort | xargs
}
shop() { # two twins with a shop that runs
    echo '{"made": 0, "machine": {"mch_0": {"name": "shop", "address": "10.9.0.2", "on": "worker-0", "phase": "running"}}, "disk": {}, "point": {}, "network": {}}' >"$PLAY/state"
    machine a "$BASE/template" & machine b "$BASE/template" & wait
    ip link set toa master wire
    for n in a b; do (compose $n up -d && compose $n pause report) >"$T/$n.up" 2>&1 & done; wait
    WHOLE="app running always db running always report paused unless-stopped"
}
off() { # into $T/said
    { "$CLEAVE" off shop db "$@" >"$T/said" 2>&1; } 2>/dev/null # and no word of the shell's when it is killed
}
settled() { # nobody is at it any more, and nothing is left of it
    for _ in $(seq 300); do ls /var/lib/cleave/*.json >/dev/null 2>&1 || break; sleep 0.1; done
    is "nothing is left of it" "$(ls /var/lib/cleave | grep -v '\.lock$')$(ls "$T/a/cleave")$(made point)$(made network)" ""
}
gone() { # it is parted: the database is in b, and everything else in a
    is "there are two machines" "$(made machine)" "shop shop-db"
    is "the app reaches the database, which was not started again" "$(ask a)" "b 1"
    is "so does who comes to the original" "$(visit 10.9.0.2)" "b 1"
    is "or to the copy" "$(visit 10.9.0.3)" "b 1"
    is "the original keeps a name" "$(of a)" "app running always db paused no report paused unless-stopped"
    is "the copy keeps the others'" "$(of b)" "app paused no db running always report paused no"
}

world_whole() {
    echo "== it leaves"; shop
    is "the app reaches the database" "$(ask a) $(ask b)" "a 1 b 1"
    off; has "it is said what is left to do" "$(cat "$T/said")" "take db out of /mnt/shop/compose.yaml in shop, and everything else out of it in shop-db"
    settled; is "nor in the copy" "$(ls "$T/b/cleave")" ""
    gone
    is "with its disk" "$(made disk)" "shop-db"

    echo "== somebody starts it where it no longer lives"
    inside a docker unpause shop-report-1 >/dev/null
    fails "up" "cannot start a paused container" compose a up -d
    is "the app still reaches the only one" "$(ask a)" "b 1"
    fails "restart" "/shop_data/_data: no such file or directory" compose a restart -t 0 db
    has "where its data was it says where it is" "$(inside a readlink /var/lib/docker/volumes/shop_data/_data)" "$LEFT"
    is "connections stay where they are, but Docker forgets the name" "$(ask a 172.30.0.2)" "b 1"
    compose a down -t 0 >/dev/null 2>&1
    fails "down and up" "/shop_data/_data: no such file or directory" compose a up -d
    is "nothing is lost of what it had" "$(inside a cat /var/lib/docker/volumes/shop_data/_data.left/log)" started
    fails "up in the copy" "cannot start a paused container" compose b up -d
    is "which runs nobody else" "$(inside b docker ps --filter status=running --format '{{.Names}}' | xargs) $(visit 10.9.0.3)" "shop-db-1 b 1"
}
LEFT="is not here: with cleave it left for the machine shop-db, 10.9.0.3, and runs there."
fails() { # what, what it says, command
    if "${@:3}" >"$T/said" 2>&1; then echo "BAD  $1 does not fail"; BAD=1; fi
    has "$1: it fails, and says so" "$(cat "$T/said")" "$2"
}
world_no_volume() {
    echo "== one leaves that has no volume"; shop
    "$CLEAVE" off shop app --name other >"$T/said" 2>&1 || cat "$T/said"; settled
    is "it runs in the copy" "$(of b)" "app running always db paused no report paused no"
    is "and reaches the database" "$(ask b)" "a 1"
    is "here it only has a name" "$(of a)" "app paused no db running always report paused unless-stopped"
    compose a restart -t 0 app >/dev/null 2>&1; sleep 0.5
    is "somebody starts it: it ends" "$(of a)" "app exited no db running always report paused unless-stopped"
    has "and says why" "$(inside a docker logs shop-app-1 2>&1)" "shop-app-1 ${LEFT/shop-db,/other,}"
    fails "nobody reaches it" "is not running" inside a docker exec shop-app-1 true
}

world_restart() {
    echo "== Docker starts again afterwards, in the original"; shop
    off; settled; no_dockerd a; dockerd a; sleep 1
    is "the database is not started" "$(of a)" "app running always db exited no report running unless-stopped"
    is "the app reaches it by its address, and no longer by its name" "$(ask a 172.30.0.2) $(ask a)" "b 1 nc: timed out"
    echo "== and in the copy"
    no_dockerd b; dockerd b; sleep 1
    is "the database runs, and nobody else" "$(of b)" "app exited no db running always report exited no"
    is "it has begun anew, on its own data" "$(visit 10.9.0.3)" "b 2"
    is "and the app reaches it" "$(ask a 172.30.0.2)" "b 2"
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
    until [ -n "$one" ]; do
        for one in $(pgrep -f 'cleave settle --until-done') ''; do grep -qsz "^PLAY=$PLAY$" "/proc/$one/environ" && break; done
    done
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
world_killed_named() { killed named; }
world_refused() {
    echo "== something does not work"; shop
    for step in point-wait disk-copy machine-create; do
        touch "$PLAY/fail-vx"; mv "$PLAY/fail-vx" "$PLAY/fail-$step"
        off && is "$step fails" "and it goes on" "and it gives up"
        has "$step: it is said" "$(cat "$T/said")" "Error: nothing has changed: everything runs where it was"
        settled; is "and is so" "$(of a) $(ask a)" "$WHOLE a 1"
    done
    echo "== a second one, while the first is not over"
    echo 2 >"$PLAY/slow-point-wait"; off & FIRST=$!
    until grep -qs "point wait" "$PLAY/calls" && [ ! -e "$PLAY/slow-point-wait" ]; do sleep 0.05; done
    "$CLEAVE" off shop app >"$T/second" 2>&1 && is "it is refused" "it is not" "it is"
    has "and says why" "$(cat "$T/second")" "another one is not over in this machine"
    "$CLEAVE" settle >"$T/second" 2>&1 && is "nobody settles what goes on" "somebody does" "nobody does"
    has "nobody settles what goes on" "$(cat "$T/second")" "somebody is at it"
    wait $FIRST || cat "$T/said"; settled; gone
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
    for tool in sh nc cat wc sleep; do ln -s busybox "$root/bin/$tool"; done
    machine a; tar -C "$root" -c . | inside a docker import - base; compose a create
    no_dockerd a; cp -a "$T/a/docker" "$BASE/template"
}
if [ -n "${3:-}" ]; then "world_$2"; exit $BAD; fi
BASE=$(mktemp -d "${TMPDIR:-/var/tmp}/cleave-off.XXXXXX"); trap 'rm -rf "${BASE:?}"' EXIT
world() { unshare --net --mount --propagation private "$ME" "$CLEAVE" "$1" "$BASE"; }
world template >"$BASE/said" 2>&1 || { cat "$BASE/said"; exit 1; }
if [ -n "${2:-}" ]; then world "$2"; exit; fi
mkdir "$BASE/all"
declare -F | sed -n 's/^declare -f world_//p' | grep -v template |
    xargs -P "$(nproc)" -I{} sh -c 'unshare --net --mount --propagation private "$0" "$1" {} "$2" >"$2/all/{}" 2>&1 || echo "BAD  {} ended with $?" >>"$2/all/{}"' \
        "$ME" "$CLEAVE" "$BASE"
cat "$BASE"/all/*
! grep -q '^BAD' "$BASE"/all/* && echo "all well"
