#!/usr/bin/env bash
# What a packet costs that passes Cleave. nginx as it is, in a machine with one processor, and 16 connections from outside
# the cluster that ask again as soon as they have an answer: of 128 bytes, and then of 64 MiB. First with nothing of Cleave
# there, then with the original that has started again behind the valve, and with its copy on the other worker, in turn, and
# at last when the copy has gone, and with the same machine moved to the other worker by vx. The kernel counts meanwhile how
# often each eBPF program ran, and for how long: ours, and those of Virtax.
#
#   lab/cost.sh NAME [SECONDS]      on a cluster with two workers and an ingress node, for SECONDS each
set -uo pipefail
NAME=${1:?} LONG=${2:-10} HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/here.sh"
LABEL=cleave-lab=crowd BAD= R=$LAB/cost/$NAME PORT=80; rm -rf "$R"; mkdir -p "$R"
fail() { echo "$NAME: FAILED: $*"; BAD=1; }
id() { jq -r .id; }
WORKER=$(vx node list --json | jq -r '[.members[] | select(.kind == "worker") | .name][0]')
OTHER=$(vx node list --json | jq -r '[.members[] | select(.kind == "worker") | .name][1] // empty')
[ -n "$OTHER" ] || { fail "there is no other worker"; exit 1; }
NET=$(ours crowd network | head -n 1); [ -n "$NET" ] || NET=$(vx network create --name crowd --label $LABEL --json | id)
DISK=$(vx disk from-image docker.io/library/nginx:alpine --name "of nginx $NAME" --label $LABEL --json | id); vx disk wait "$DISK" >/dev/null
SERVER=$(vx machine create "$DISK" --name "box-$NAME" --label $LABEL --on "$WORKER" --cpus 1 --memory 512M --net "eth0=$NET" --wait --json --command sh -- -c \
    'until [ -e /ready ]; do sleep 0.1; done; exec nginx -g "daemon off;"' | id)
# It writes nothing down, and hangs up on nobody.
run "$SERVER" sed -i 's/access_log .*/access_log off;/; s/keepalive_timeout .*/keepalive_timeout 3600s; keepalive_requests 1000000000;/' /etc/nginx/nginx.conf
run "$SERVER" sh -c 'cd /usr/share/nginx/html; head -c 128 /dev/zero >small; head -c 67108864 /dev/zero >big; sync; touch /ready'
ADDRESS=$("$HERE/outside.sh" "$SERVER" $PORT crowd docker.io/library/python:3-alpine 51 | tr ' ' :) || { fail "no way in from outside"; exit 1; }
docker cp -q "$HERE/cost.py" crowd:/
READY="wget -q --spider http://127.0.0.1/small"
for _ in $(seq 240); do run "$SERVER" sh -c "$READY" >/dev/null 2>&1 && break; sleep 0.5; done
run "$SERVER" sh -c "$READY" >/dev/null 2>&1 || { fail "no server: $(vx machine logs "$SERVER" 2>&1 | tail -n 5)"; exit 1; }

crowd() {
    rm -f "$R/asks" "$R/says"; mkfifo "$R/asks" "$R/says"
    docker exec -i crowd python3 /cost.py clients "$ADDRESS" "$LONG" <"$R/asks" >"$R/says" 2>&1 & CROWD=$!
    exec 3>"$R/asks" 4<"$R/says"; read -r -t 60 SAID <&4; [ "$SAID" = ready ] || fail "the clients: $SAID"
}
crowd; [ -z "$BAD" ] || exit 1
# If the other worker is a server of its own it has a kernel of its own, too.
sudo sysctl -qw kernel.bpf_stats_enabled=1; $SECOND sysctl -qw kernel.bpf_stats_enabled=1 </dev/null
APART=; [ "$($SECOND cat /proc/sys/kernel/random/boot_id </dev/null)" = "$(cat /proc/sys/kernel/random/boot_id)" ] || APART=1
counted() { { sudo python3 "$HERE/cost.py" programs; [ -z "$APART" ] || $SECOND python3 - programs <"$HERE/cost.py"; } | jq -cs 'to_entries | map(.key as $k | .value[] | ["\($k) \(.[0])", .[1], .[2], .[3]])'; }
measure() { # who (old or new), small or big, and what to call it
    counted >"$R/before"
    echo "$1 $2" >&3; read -r -t $((LONG + 60)) SAID <&4
    counted >"$R/after"
    jq -e .answers <<<"$SAID" >/dev/null 2>&1 || { fail "the clients: $SAID"; return; }
    jq -r --arg what "$3" --arg size "$2" '"    \($what), " + if $size == "small" then "\(.answers | round) answers of 128 bytes a second, half of them within \(.half | round) us, and 99 of 100 within \(.most | round) us" else "\(.bits / 1e8 | round / 10) Gbit/s" end' <<<"$SAID"
    jq -rn --slurpfile a "$R/before" --slurpfile b "$R/after" '($a[0] | map({(.[0]): .}) | add) as $a | $b[0][] | . as $one | ($a[.[0]] // [0, 0, 0, 0]) as $was
        | {name: .[1], runs: ($one[2] - $was[2]), ns: ($one[3] - $was[3])} | select(.runs > 200) | "        \(.name): \(.runs) packets, \(.ns / .runs | round) ns each"' | sort -t: -k2 -rn
}
both() { measure "$1" small "$2"; measure "$1" big "$2"; }
for n in 1 2 3; do both new "without Cleave"; done
as_root replace "$SERVER" --port $PORT --to "$OTHER" --edge "$INGRESS" --new "echo second >/version" --ready "$READY" 2>&1 | sed 's/^/    /'
[ "${PIPESTATUS[0]}" = 0 ] || fail "replace ended with an error"
for n in 1 2 3; do both new "the original, behind the valve"; both old "the copy, on the other worker"; done
CUT=$(sudo sh -c 'ls /var/lib/cleave/*.json' | tr -dc '0-9\n' | head -n 1)
exec 3>&-; wait "$CROWD"
as_root drain "$CUT" --within 0 2>&1 | sed 's/^/    /'
crowd
for n in 1 2 3; do both new "the original, once the copy has gone"; done
vx machine move "$SERVER" --to "$OTHER" --wait >/dev/null || fail "it did not move"
for n in 1 2 3; do both new "without Cleave, moved to the other worker by vx"; done
exec 3>&-
sudo sysctl -qw kernel.bpf_stats_enabled=0; $SECOND sysctl -qw kernel.bpf_stats_enabled=0 </dev/null
kept; vx machine stop "$SERVER" >/dev/null; vx machine wait "$SERVER" stopped >/dev/null; vx machine remove "$SERVER" --disks all >/dev/null
[ -n "$BAD" ] || echo "$NAME: OK"
