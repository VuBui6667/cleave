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
# With TO=1 the copy goes to another worker. MANY: 200.
set -uo pipefail
NAME=${1:?} MINUTES=${2:?} MANY=${MANY:-200} BAD= HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/here.sh"
LABEL=cleave-lab=crowd IMAGE=docker.io/library/python:3-alpine STEPS=(journal ready held captured created fenced checked given understood far moved ended)
R=$LAB/crowd/$NAME; rm -rf "$R"; mkdir -p "$R"
fail() { echo "$NAME: FAILED: $*"; BAD=1; }
id() { jq -r .id; }
WORKER=$(vx node list --json | jq -r '.members[] | select(.kind == "worker") | "\(.name) \(.at)"' |
    while read -r name at; do ! ip -o -4 addr | grep -qF " $at/" || echo "$name"; done)
OTHER=$(vx node list --json | jq -r --arg here "$WORKER" '[.members[] | select(.kind == "worker" and .name != $here) | .name][0] // empty')
[ -z "${TO:-}" ] || [ -n "$OTHER" ] || { echo "$NAME: NO TRIAL: there is no other worker"; exit 1; }
NET=$(ours crowd network | head -n 1); [ -n "$NET" ] || NET=$(vx network create --name crowd --label $LABEL --json | id)
DISK=$(vx disk list --label $LABEL --json | jq -r --arg name "of $IMAGE" '[.disks[] | select(.name == $name)][0].id // empty')
[ -n "$DISK" ] || DISK=$(vx disk from-image $IMAGE --name "of $IMAGE" --label $LABEL --json | id)
vx disk wait "$DISK" >/dev/null
machine() { # name, and what runs in it
    local disk name=$1; shift
    disk=$(vx disk copy "$DISK" --name "$name" --label $LABEL --json | id); vx disk wait "$disk" >/dev/null
    vx machine create "$disk" --name "$name" --label $LABEL --on "$WORKER" --cpus 1 --memory 512M --net "eth0=$NET" --wait --json --command sh -- -c "until [ -e /ready ]; do sleep 0.1; done; exec $*" | id
}
SERVER=$(machine "box-$NAME" 'python3 /split.py serve $(hostname)') CLIENTS=$(machine "comers-$NAME" sleep 1000000)
for one in "$SERVER" "$CLIENTS"; do
    for file in tests/split.py tests/repair.py lab/comers.py; do give "$one" "/${file##*/}" <"$HERE/../$file"; done; run "$one" touch /ready
done
for _ in $(seq 60); do run "$SERVER" test -e /tmp/play 2>/dev/null && break; sleep 0.5; done
run "$CLIENTS" python3 -u /comers.py "$(address "$SERVER")" "$MINUTES" "$MANY" & CROWD=$!
sleep 15

ROUNDS=0 KILLED=0 WENT=0 HELD=(); UNTIL=$((SECONDS + ${MINUTES%.*} * 60 - 60))
left() { for k in machine disk point network; do vx $k list --json; done | grep -c '"name": "cleave-'; sudo sh -c 'ls /var/lib/cleave/*.json 2>/dev/null'; run "$SERVER" ls /var/lib/cleave; }
while [ $SECONDS -lt $UNTIL ] && kill -0 $CROWD 2>/dev/null; do
    ROUNDS=$((ROUNDS + 1)) DIE=; [ $((ROUNDS % 5)) != 0 ] || DIE=${STEPS[$(((ROUNDS / 5 - 1) % ${#STEPS[@]}))]}
    CLEAVE_DIE_AT=$DIE as_root split "$SERVER" --port 7000 ${TO:+--to "$OTHER"} >"$R/$ROUNDS" 2>&1; CODE=$?
    if [ -n "$DIE" ]; then
        KILLED=$((KILLED + 1)); grep -q "^killed at: $DIE$" "$R/$ROUNDS" || fail "round $ROUNDS: it was not killed at $DIE"; as_root settle >>"$R/$ROUNDS" 2>&1
    elif [ $CODE != 0 ]; then fail "round $ROUNDS: split ended with $CODE: $(tail -n 2 "$R/$ROUNDS" | paste -sd' ')"; fi
    read -r MOVED MS <<<"$(sed -n 's/.*given to the copy .*: \([0-9]*\) conn.*held for \([0-9]*\) ms.*/\1 \2/p' "$R/$ROUNDS")"
    if [ -n "$MOVED" ]; then WENT=$((WENT + MOVED)); HELD+=("$MS"); fi
    sleep 10
    # Whoever comes after a killed command may take longer: a machine whose program does not end when it is asked to has ten seconds.
    [ -z "$DIE" ] || for _ in $(seq 40); do as_root settle >>"$R/$ROUNDS" 2>&1 && break; sleep 0.5; done
    for cut in $(sudo sh -c 'cd /var/lib/cleave && ls *.json 2>/dev/null' | tr -dc '0-9\n'); do as_root drain "$cut" >>"$R/$ROUNDS" 2>&1 || fail "round $ROUNDS: drain: $(tail -n 2 "$R/$ROUNDS" | paste -sd' ')"; done
    LEFT=$(left | paste -sd' '); [ "$LEFT" = 0 ] || fail "round $ROUNDS: left behind: $LEFT"
    echo "    round $ROUNDS: ${MOVED:-nobody} went on with the copy${MS:+, held for $MS ms}${DIE:+; the command was killed at \"$DIE\"}"
done
wait $CROWD || fail "somebody has lost something"
HELD=($(printf '%s\n' "${HELD[@]}" | sort -n))
echo "    $ROUNDS rounds, in $KILLED of them the command was killed; $WENT clients went on with a copy, held for ${HELD[0]:-} to ${HELD[-1]:-} ms, ${HELD[${#HELD[@]} / 2]:-} in the middle"
for one in "$SERVER" "$CLIENTS"; do vx machine stop "$one"; vx machine wait "$one" stopped; vx machine remove "$one" --disks all; done >/dev/null 2>&1
[ -n "$BAD" ] || echo "$NAME: OK"
