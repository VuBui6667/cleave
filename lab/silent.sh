#!/usr/bin/env bash
# What the change to Virtax in patches/ does, with vx alone and without Cleave:
# a machine tells its neighbour something two hundred times a second, and is
# copied in the middle of it. Does the neighbour hear the copy?
#
#   lab/silent.sh NAME      with `--egress eth0=none`, which Virtax has, he does;
#                           with `--egress eth0=silent` not a word, until it may
#
# With TO=1 the neighbour is on another worker.
set -uo pipefail
NAME=${1:?}; NEEDS="vx jq bc" . "$(dirname "$0")/here.sh"
LABEL=cleave-lab=crowd BAD=
fail() { echo "$NAME: FAILED: $*"; BAD=1; }
id() { jq -r .id; }
WORKERS=($(vx node list --json | jq -r '.members[] | select(.kind == "worker") | .name'))
HERE=${WORKERS[0]} THERE=${WORKERS[${TO:-0}]}
NET=$(vx network create --name silent --label $LABEL --json | id); trap 'end >/dev/null 2>&1' EXIT
MADE=() DISKS=() POINT=
end() {
    for one in "${MADE[@]}"; do vx machine stop "$one"; vx machine wait "$one" stopped; vx machine remove "$one" --disks all; done
    [ -z "$POINT" ] || vx point remove "$POINT"
    for one in "${DISKS[@]}"; do vx disk remove "$one"; done
    vx network remove "$NET"
}
IMAGE=$(vx disk from-image docker.io/library/python:3-alpine --name "silent's image" --label $LABEL --json | id); DISKS+=("$IMAGE"); vx disk wait "$IMAGE" >/dev/null
machine() { # name, worker, program: its id is in MACHINE
    local disk; disk=$(vx disk copy "$IMAGE" --name "$1" --label $LABEL --json | id); vx disk wait "$disk" >/dev/null
    MACHINE=$(vx machine create "$disk" --name "$1" --label $LABEL --on "$2" --cpus 1 --memory 256M --net "eth0=$NET" --wait --json --command python3 -- -uc "$3" | id); MADE+=("$MACHINE")
}
machine neighbour "$THERE" '
import socket, time
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.bind(("", 7))
heard = open("/heard", "w", buffering=1)
while True:
    said, (who, _) = s.recvfrom(100); print(f"{time.time():.4f}", who, file=heard)'
NEIGHBOUR=$MACHINE
machine talker "$HERE" "
import socket, time
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
while True:
    time.sleep(0.005)
    try:
        s.sendto(b'I am here', ('$(address "$NEIGHBOUR")', 7))
    except OSError:  # for a moment a copy has no address, until it has its own
        pass"
TALKER=$MACHINE
heard() { run "$NEIGHBOUR" grep -c " $1\$" /heard; } # from this address
sleep 1; echo "    the neighbour has heard the machine $(heard "$(address "$TALKER")") times"
POINT=$(vx machine capture "$TALKER" --name silent --json | id); vx point wait "$POINT" >/dev/null
copy() { # what it may send: a copy, in COPY and at ADDRESS
    local disk; disk=$(vx disk copy "$(vx point get "$POINT" --json | jq -r '.disks[] | select(.name == "boot") | .disk')" --name "copy-$1" --label $LABEL --json | id); vx disk wait "$disk" >/dev/null
    COPY=$(vx machine create "$disk" --point "$POINT" --name "copy-$1" --label $LABEL --on "$HERE" --net "eth0=$NET" --egress "eth0=$1" --wait --json | id); MADE+=("$COPY")
    ADDRESS=$(address "$COPY"); sleep 2
}
copy none; HEARD=$(heard "$ADDRESS")
echo "    a copy with --egress eth0=none: he has heard it $HEARD times"
[ "$HEARD" -gt 0 ] || fail "then there would be nothing to do"
copy silent; HEARD=$(heard "$ADDRESS") SAID=$(run "$COPY" awk 'NR > 2 && $1 == "eth0:" {print $11}' /proc/net/dev)
echo "    a copy with --egress eth0=silent: it has said $SAID things, and he has heard $HEARD of them ($(vx machine get "$COPY" --json | jq -c '.shape.devices[] | select(.kind == "net") | .egress'))"
[ "$HEARD" = 0 ] && [ "$SAID" -gt 100 ] || fail "it is not silent"
SINCE=$(run "$NEIGHBOUR" python3 -c 'import time; print(time.time())')
vx machine egress "$COPY" eth0 --none >/dev/null; TOLD=$(run "$NEIGHBOUR" python3 -c 'import time; print(time.time())'); sleep 1
FIRST=$(run "$NEIGHBOUR" grep -m 1 " $ADDRESS\$" /heard | cut -d' ' -f1)
[ -n "$FIRST" ] && echo "    and after vx machine egress --none he hears it: $(heard "$ADDRESS") times in a second, the first $(bc <<<"($FIRST - $SINCE) * 1000 / 1") ms after the command began, which with a look at the clock took $(bc <<<"($TOLD - $SINCE) * 1000 / 1") ms" || fail "it does not speak"
[ -n "$BAD" ] || echo "$NAME: OK the copy is silent until it may speak"
