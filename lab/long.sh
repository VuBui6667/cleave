#!/usr/bin/env bash
# One server, busy for a long time, whose machine divides again and again. MANY
# are connected at any moment; they come and go, none stays longer than a
# minute. Each round: the machine divides, for ten seconds whoever comes goes to
# one of the two, then `cleave drain` lets the copy run empty and removes it. In
# every fifth round the command is killed somewhere. Nobody may lose a
# connection or get a wrong answer, and after each round nothing may be left.
#
#   lab/long.sh NAME MINUTES
#
# With TO=1 the copy goes to another worker. OF is the server: sums (one of ours,
# with MANY=200), files (nginx, 60) or answers (llama-server of llama.cpp, 24).
# WITHOUT=1: the same clients, and nothing divides.
# REPLACE=1, on two workers and an ingress node: `cleave replace` instead, for clients who are outside. In each round the
# machine starts again with a new version, and the next begins when the copy has gone by itself.
set -uo pipefail
NAME=${1:?} MINUTES=${2:?} OF=${OF:-sums} BAD= HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/here.sh"
LABEL=cleave-lab=crowd PYTHON=docker.io/library/python:3-alpine STEPS=(journal ready held captured created fenced checked given understood far moved ended)
[ -z "${REPLACE:-}" ] || { TO=1 STEPS=(captured given direct checked moved held); }
R=$LAB/crowd/$NAME; rm -rf "$R"; mkdir -p "$R"
fail() { echo "$NAME: FAILED: $*"; BAD=1; }
id() { jq -r .id; }
WORKER=$(vx node list --json | jq -r '.members[] | select(.kind == "worker") | "\(.name) \(.at)"' |
    while read -r name at; do ! ip -o -4 addr | grep -qF " $at/" || echo "$name"; done)
OTHER=$(vx node list --json | jq -r --arg here "$WORKER" '[.members[] | select(.kind == "worker" and .name != $here) | .name][0] // empty')
[ -z "${TO:-}" ] || [ -n "$OTHER" ] || { echo "$NAME: NO TRIAL: there is no other worker"; exit 1; }
NET=$(ours crowd network | head -n 1); [ -n "$NET" ] || NET=$(vx network create --name crowd --label $LABEL --json | id)
machine() { # name, image, memory, and what runs in it, once there is /ready
    local disk name=$1 image=$2 memory=$3; shift 3
    disk=$(vx disk list --label $LABEL --json | jq -r --arg name "of $image" '[.disks[] | select(.name == $name)][0].id // empty')
    [ -n "$disk" ] || disk=$(vx disk from-image "$image" --name "of $image" --label $LABEL --json | id)
    vx disk wait "$disk" >/dev/null; disk=$(vx disk copy "$disk" --name "$name" --label $LABEL --json | id); vx disk wait "$disk" >/dev/null
    vx machine create "$disk" --name "$name" --label $LABEL --on "$WORKER" --cpus 1 --memory "$memory" --net "eth0=$NET" --wait --json --command sh -- -c "until [ -e /ready ]; do sleep 0.1; done; exec $*" | id
}
if [ -z "${REPLACE:-}" ]; then
    CLIENTS=$(machine "comers-$NAME" $PYTHON 512M sleep 1000000); there() { run "$CLIENTS" "$@"; }; there touch /ready
    bring() { give "$CLIENTS" "$1"; }
else # they live in a container, which there is once somebody knows by which door they come
    there() { docker exec crowd "$@"; }; bring() { docker exec -i crowd sh -c "cat >$1"; }
fi
case $OF in
sums)
    MANY=${MANY:-200} PORT=7000 SERVER=$(machine "box-$NAME" $PYTHON 512M 'python3 /split.py serve $(cat /version 2>/dev/null || hostname)')
    [ -z "${REPLACE:-}" ] || run "$SERVER" sh -c 'echo v1 >/version'
    for file in split.py repair.py; do give "$SERVER" /$file <"$HERE/../tests/$file"; done
    ready() { run "$SERVER" test -e /tmp/play; } ;;
files)
    MANY=${MANY:-60} PORT=80 SERVER=$(machine "box-$NAME" docker.io/library/nginx:alpine 512M "nginx -g 'daemon off;'")
    run "$SERVER" sh -c 'cd /usr/share/nginx/html && for n in 1 2 3 4 5 6 7 8; do head -c ${n}000000 /dev/urandom >file-$n; done; sha256sum file-*' >"$R/sums"
    ready() { run "$SERVER" wget -q --spider http://127.0.0.1/file-1; } ;;
answers)
    MANY=${MANY:-24} PORT=8080 FILE=SmolLM2-135M-Instruct-Q8_0.gguf
    [ -s "$LAB/$FILE" ] || curl -fsSL "https://huggingface.co/bartowski/SmolLM2-135M-Instruct-GGUF/resolve/main/$FILE" -o "$LAB/$FILE"
    # It keeps old answers in memory, up to 8 GiB of them unless it is told not to, and this machine has one: without
    # --cache-ram 0 it stands still after some minutes, whether it divides or not.
    SERVER=$(machine "box-$NAME" ghcr.io/ggml-org/llama.cpp:server 1G "/app/llama-server -m /model.gguf --host 0.0.0.0 --port 8080 --parallel $MANY --kv-unified -c $((MANY * 400)) -t 1 --cache-ram 0")
    give "$SERVER" /model.gguf <"$LAB/$FILE"
    ready() { run "$SERVER" curl -sf http://127.0.0.1:8080/health; } ;;
*) echo "what is $OF?" >&2; exit 1 ;;
esac
run "$SERVER" touch /ready
for _ in $(seq 120); do ready >/dev/null 2>&1 && break; sleep 0.5; done
ready >/dev/null 2>&1 || { fail "no server: $(vx machine logs "$SERVER" 2>&1 | tail -n 5)"; exit 1; }
ADDRESS=$(address "$SERVER"); [ -z "${REPLACE:-}" ] || ADDRESS=$("$HERE/outside.sh" "$SERVER" $PORT crowd $PYTHON 51 | tr ' ' :) || { fail "no way in from outside"; exit 1; }
for file in tests/split.py tests/repair.py lab/comers.py lab/crowd.py; do bring "/${file##*/}" <"$HERE/../$file"; done; [ $OF != files ] || bring /sums <"$R/sums"
there python3 -u /comers.py "$OF" "$ADDRESS" "$MINUTES" "$MANY" $([ $OF != files ] || echo /sums) & CROWD=$!
sleep 15

ROUNDS=0 KILLED=0 WENT=0 HELD=(); UNTIL=$((SECONDS + ${MINUTES%.*} * 60 - 60)); [ -z "${WITHOUT:-}" ] || UNTIL=0
left() { for k in machine disk point network; do vx $k list --json; done | grep -c '"name": "cleave-'; sudo sh -c 'ls /var/lib/cleave/*.json 2>/dev/null'; run "$SERVER" ls /var/lib/cleave; }
while [ $SECONDS -lt $UNTIL ] && kill -0 $CROWD 2>/dev/null; do
    ROUNDS=$((ROUNDS + 1)) DIE=; [ $((ROUNDS % 5)) != 0 ] || DIE=${STEPS[$(((ROUNDS / 5 - 1) % ${#STEPS[@]}))]}
    HOW=(split "$SERVER" --port $PORT ${TO:+--to "$OTHER"})
    [ -z "${REPLACE:-}" ] || HOW=(replace "${HOW[@]:1}" --edge "docker exec -i ingress-0" --new "echo v$((ROUNDS + 1)) >/version")
    CLEAVE_DIE_AT=$DIE as_root "${HOW[@]}" >"$R/$ROUNDS" 2>&1; CODE=$?
    if [ -n "$DIE" ]; then
        KILLED=$((KILLED + 1)); grep -q "^killed at: $DIE$" "$R/$ROUNDS" || fail "round $ROUNDS: it was not killed at $DIE"; as_root settle >>"$R/$ROUNDS" 2>&1
    elif [ $CODE != 0 ]; then fail "round $ROUNDS: ${HOW[0]} ended with $CODE: $(tail -n 2 "$R/$ROUNDS" | paste -sd' ')"; fi
    read -r MOVED MS <<<"$(sed -n 's/.*given to the copy .*: \([0-9]*\) conn.*held for \([0-9]*\) ms.*/\1 \2/p' "$R/$ROUNDS")"
    if [ -n "$MOVED" ]; then WENT=$((WENT + MOVED)); HELD+=("$MS"); fi
    sleep 10
    # None of them stays longer than a minute, and the copy goes with the last, when the new version has served for as long.
    [ -z "${REPLACE:-}" ] || for _ in $(seq 170); do sudo sh -c 'ls /var/lib/cleave/*.json' >/dev/null 2>&1 || break; sleep 1; done
    # Whoever comes after a killed command may take longer: a machine whose program does not end when it is asked to has ten seconds.
    [ -z "$DIE" ] || for _ in $(seq 40); do as_root settle >>"$R/$ROUNDS" 2>&1 && break; sleep 0.5; done
    for cut in $(sudo sh -c 'cd /var/lib/cleave && ls *.json 2>/dev/null' | tr -dc '0-9\n'); do as_root drain "$cut" >>"$R/$ROUNDS" 2>&1 || fail "round $ROUNDS: drain: $(tail -n 2 "$R/$ROUNDS" | paste -sd' ')"; done
    LEFT=$(left | paste -sd' '); [ "$LEFT" = 0 ] || fail "round $ROUNDS: left behind: $LEFT"
    echo "    round $ROUNDS: ${MOVED:-nobody} went on with the copy${MS:+, held for $MS ms}${DIE:+; the command was killed at \"$DIE\"}"
done
wait $CROWD || fail "somebody has lost something"
HELD=($(printf '%s\n' "${HELD[@]}" | sort -n))
[ $ROUNDS = 0 ] || echo "    $ROUNDS rounds, in $KILLED of them the command was killed; $WENT clients went on with a copy, held for ${HELD[0]:-} to ${HELD[${#HELD[@]} ? ${#HELD[@]} - 1 : 0]:-} ms, ${HELD[${#HELD[@]} / 2]:-} in the middle"
for one in "$SERVER" ${CLIENTS:-}; do vx machine stop "$one"; vx machine wait "$one" stopped; vx machine remove "$one" --disks all; done >/dev/null 2>&1
[ -n "$BAD" ] || echo "$NAME: OK"
