#!/usr/bin/env bash
# A machine divides while its server is busy: half of those who are connected go
# on with a copy of it. Nobody may lose his connection, or a byte.
#
# lab/split.sh NAME KIND [STEP]: with a STEP the command is killed there. KIND is
# the server, each of them as it is, in a machine with one processor:
#   answers   llama-server of llama.cpp: a language model, which MANY ask at once
#   shells    sshd: MANY work in a terminal, each with something that takes time
#   files     nginx: MANY fetch a big file
#   sums      one of ours, that keeps a sum for each client: every answer is
#             checked. MANY and then LATER more
# WITHOUT=1 does the same without dividing, to compare.
set -uo pipefail
NAME=${1:?} KIND=${2:?} DIE=${3:-} HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/here.sh"
R=$LAB/crowd/$NAME; rm -rf "$R"; mkdir -p "$R"; BAD= LABEL=cleave-lab=crowd
fail() { echo "$NAME: FAILED: $*"; BAD=1; }
id() { jq -r .id; }
at() { run "$CLIENT" cut -d' ' -f1 /proc/uptime; }
WORKER=$(vx node list --json | jq -r '.members[] | select(.kind == "worker") | "\(.name) \(.at)"' |
    while read -r name at; do ! ip -o -4 addr | grep -qF " $at/" || echo "$name"; done)
FREE=$(df --output=avail -BG / | tail -1 | tr -dc 0-9)
[ ! -f "$HOME/virtax/env" ] || [ "$FREE" -ge 22 ] || { echo "$NAME: NO TRIAL: $FREE GiB free"; exit 1; } # see common.sh

machine() { # name, image, memory, and what runs in it
    local disk name=$1 image=$2 memory=$3; shift 3
    disk=$(vx disk list --label $LABEL --json | jq -r --arg name "of $image" '[.disks[] | select(.name == $name)][0].id // empty')
    [ -n "$disk" ] || { disk=$(vx disk from-image "$image" --name "of $image" --label $LABEL --json | id); }
    vx disk wait "$disk" >/dev/null; disk=$(vx disk copy "$disk" --name "$name" --label $LABEL --json | id); vx disk wait "$disk" >/dev/null
    vx machine create "$disk" --name "$name" --label $LABEL --on "$WORKER" --cpus 1 --memory "$memory" --net "eth0=$NET" --wait --json -- "$@" | id
}
cached() { [ -s "$LAB/$1" ] || curl -fsSL "$2" -o "$LAB/$1"; }

# --- those who come, in a machine that stays

NET=$(ours crowd network | head -n 1); [ -n "$NET" ] || NET=$(vx network create --name crowd --label $LABEL --json | id)
CLIENT=$(vx machine list --label $LABEL --json | jq -r '[.machines[] | select(.name == "clients")][0].id // empty')
if [ -z "$CLIENT" ]; then
    CLIENT=$(machine clients docker.io/library/python:3-alpine 512M sleep 1000000)
    run "$CLIENT" sh -c 'apk add -q openssh-client && mkdir -p /crowd /root/.ssh && ssh-keygen -q -t ed25519 -N "" -f /root/.ssh/id_ed25519' >"$R/client" 2>&1 ||
        { fail "no clients: $(tail -n 3 "$R/client")"; exit 1; }
fi
give "$CLIENT" /crowd/crowd.py <"$HERE/crowd.py"; give "$CLIENT" /crowd/split.py <"$HERE/../tests/split.py"; give "$CLIENT" /crowd/repair.py <"$HERE/../tests/repair.py"

# --- the server, in a machine of its own for every trial

FIRST=${FIRST:-12} # how long they are there before it divides
case $KIND in
answers)
    MANY=${MANY:-24} EACH=${EACH:-220} PORT=8080
    cached model.gguf "${MODEL:-https://huggingface.co/bartowski/SmolLM2-360M-Instruct-GGUF/resolve/main/SmolLM2-360M-Instruct-Q4_K_M.gguf}"
    SERVER=$(machine box-$NAME ghcr.io/ggml-org/llama.cpp:server 2G sh -c "until [ -e /ready ]; do sleep 0.1; done
        exec /app/llama-server -m /model.gguf --host 0.0.0.0 --port 8080 --parallel $MANY --kv-unified -c $((MANY * 320)) -t 1")
    give "$SERVER" /model.gguf <"$LAB/model.gguf"; run "$SERVER" touch /ready
    ready() { run "$SERVER" curl -sf http://127.0.0.1:8080/health; } ;;
shells)
    MANY=${MANY:-8} EACH=${EACH:-120} PORT=22
    SERVER=$(machine box-$NAME docker.io/library/python:3-alpine 512M sh -c 'apk add -q openssh-server && ssh-keygen -A && until [ -e /root/.ssh/authorized_keys ]; do sleep 0.1; done
        chmod 700 /root/.ssh; passwd -u root; exec /usr/sbin/sshd -D -e')
    run "$SERVER" mkdir -p /root/.ssh; run "$CLIENT" cat /root/.ssh/id_ed25519.pub | give "$SERVER" /root/.ssh/authorized_keys
    ready() { run "$SERVER" pgrep sshd; } ;;
files)
    MANY=${MANY:-12} PORT=80
    SERVER=$(machine box-$NAME docker.io/library/nginx:alpine 512M nginx -g 'daemon off;')
    run "$SERVER" sh -c 'head -c 200000000 /dev/urandom >/usr/share/nginx/html/file; sed -i "s/^}/  limit_rate 5m;\n}/" /etc/nginx/conf.d/default.conf; nginx -t 2>&1 && nginx -s reload' >"$R/nginx" 2>&1
    EACH=$(run "$SERVER" sha256sum /usr/share/nginx/html/file | cut -d' ' -f1)
    ready() { run "$SERVER" grep -q limit_rate /etc/nginx/conf.d/default.conf; } ;;
sums)
    MANY=${MANY:-200} LATER=${LATER:-60} EACH=30 PORT=7000
    SERVER=$(machine box-$NAME docker.io/library/python:3-alpine 512M sh -c 'until [ -e /ready ]; do sleep 0.1; done; exec python3 /split.py serve $(hostname)')
    give "$SERVER" /split.py <"$HERE/../tests/split.py"; give "$SERVER" /repair.py <"$HERE/../tests/repair.py"; run "$SERVER" touch /ready
    ready() { run "$SERVER" test -e /tmp/play; } ;;
*) echo "what is $KIND?" >&2; exit 1 ;;
esac
for _ in $(seq 240); do ready >/dev/null 2>&1 && break; sleep 0.5; done
ready >/dev/null 2>&1 || { fail "no server: $(vx machine logs "$SERVER" 2>&1 | tail -n 5)"; exit 1; }
ADDRESS=$(address "$SERVER"); W=/crowd/$NAME

run "$CLIENT" rm -rf "$W"; run "$CLIENT" mkdir -p "$W"
case $KIND in
sums) run "$CLIENT" python3 /crowd/split.py crowd "$ADDRESS" "$MANY" "$EACH" "$LATER" >"$R/crowd" 2>&1 & ;;
*) run "$CLIENT" python3 /crowd/crowd.py "$KIND" "$ADDRESS" "$W" "$MANY" "$EACH" >"$R/crowd" 2>&1 & ;;
esac
CROWD=$!; sleep "$FIRST"

# --- it divides

BEGINS=$(at); CODE=0
if [ -z "${WITHOUT:-}" ]; then
    echo "\$ cleave split box-$NAME --port $PORT ${SPLIT:-}"
    CLEAVE_DIE_AT=$DIE as_root split "$SERVER" --port $PORT ${SPLIT:-} >"$R/split" 2>&1; CODE=$?
    sed 's/^/    /' "$R/split"
    [ -n "$DIE" ] || [ $CODE = 0 ] || fail "split ended with $CODE"
    [ -z "$DIE" ] || grep -q "^killed at: $DIE$" "$R/split" || fail "it was not killed at $DIE: it did not come that far"
fi
sleep 1; ENDS=$(at)
CUT=$(sudo sh -c 'ls /var/lib/cleave/*.json 2>/dev/null' | tr -dc '0-9\n' | tail -n 1)
as_root show 2>/dev/null | sed -n 's/^\(cut .*\|.*new ones.*\)/    \1/p'
wait $CROWD || fail "the clients: $(tail -n 3 "$R/crowd")"
if [ "$KIND" = sums ]; then sed 's/^/    /' "$R/crowd"; else
    mkdir "$R/seen"; run "$CLIENT" tar -C "$W" -c . | tar -C "$R/seen" -x
    python3 "$HERE/crowd.py" sum "$R/seen" "$BEGINS" "$ENDS" ${LIKE:+"$LAB/crowd/$LIKE/seen"} >"$R/sum" 2>&1 || fail "somebody has not got everything"
    sed 's/^/    /' "$R/sum"
fi

# --- and comes together again

if [ -n "$CUT" ]; then
    as_root settle "$CUT" 2>&1 | sed 's/^/    /'
    echo "\$ cleave drain $CUT"; as_root drain "$CUT" --within 5 2>&1 | sed 's/^/    /'
fi
for _ in $(seq 60); do sudo sh -c 'ls /var/lib/cleave/*.json' >/dev/null 2>&1 || break; sleep 0.5; done
LEFT=$(for k in machine disk point network; do vx $k list --json; done | grep -c '"name": "cleave-')
[ "$LEFT" = 0 ] && ! sudo sh -c 'ls /var/lib/cleave/*.json' >/dev/null 2>&1 || fail "left behind: $LEFT, $(sudo sh -c 'cat /var/lib/cleave/*.log')"
LEFT=$(run "$SERVER" sh -c 'ls /var/lib/cleave'); [ -z "$LEFT" ] || fail "left behind in the machine: $LEFT"
{ vx machine stop "$SERVER"; vx machine wait "$SERVER" stopped; vx machine remove "$SERVER" --disks all; } >/dev/null 2>&1
[ -n "$BAD" ] || echo "$NAME: OK"
