#!/usr/bin/env bash
# A machine divides while its server is busy: half of those who are connected go
# on with a copy of it. Nobody may lose his connection, or a byte.
#
# lab/split.sh NAME KIND [STEP]: with a STEP the command is killed there. KIND is
# the server, each of them as it is, in a machine with one processor:
#   answers   llama-server of llama.cpp: a language model, which MANY ask at once
#   talks     the same server: MANY in each of PEOPLE machines ask, and ask again
#             about the answer, each time by a new connection. The server has to
#             remember them, so it divides with --together, unless SPLIT is empty
#   ollama    Ollama: the same as answers
#   notebooks Jupyter: one user in each of PEOPLE machines has a calculation
#             going on in a notebook, and one of them gets a machine of his own
#   shells    sshd: MANY work in a terminal, each with something that takes time
#   files     nginx: MANY fetch a big file. OF=httpd: Apache, OF=tomcat: Tomcat
#   secure    Caddy: the same over HTTPS, with HTTP/2
#   films     Apache and ffmpeg: MANY have a film converted, each for himself, by
#             a process of his own
#   sums      one of ours, that keeps a sum for each client: every answer is
#             checked. MANY and then LATER more
# SHARE: which part of a processor, in percent, each of these machines has. A
# lab at GitHub has one core with two threads: without a limit two machines get
# no more from it than one, and nobody can be served faster. With it all of them
# take turns on the last thread, and the rest is for others.
# WITHOUT=1 does the same without dividing. LIKE=NAME compares with that one.
# For answers and films also: NEXT: so many more ask when it is done. THREADS: with
# how many llama-server computes: 1. INSTEAD: what one can do without Cleave:
#   resize: its machine gets a second processor, and was made with room for it
#   move: its machine goes to the other worker
#   second: whoever comes next asks another server, which has stood ready there
#   again: the same, and half of those who are there hang up and ask it as well
# BOTH=1, with a STEP while everybody is held: the process that stays is killed as well, and nobody is left who could
# decide. The kernel does it.
# WATCH: no trial, but the page of watch.py, with these words for it.
# TO=1: the copy goes to another worker, if the cluster has one. THERE=1, with it: it is made there.
# TIMES: how often it divides. ONE=1: only one of the clients leaves.
# For sums also: OUTSIDE=1: they are on no network of Virtax, and come by a
# public port; only on our runner. THEN=pause: the copy is paused for five
# seconds. THEN=stop: it is stopped, and those whom it had have to hear of it.
# THEN=home, with TO=1: there is less to do again, and the copy comes back to the
# first worker while its clients are at it, goes away once more, and comes back.
# EDGE=1, with OUTSIDE=1 and TO=1: they come to the copy without the original's
# worker. THEN=off, with it: the original is stopped, and everything that Cleave
# has on its worker is taken away, as if that had started again. Whoever is with
# the copy goes on, and LATER more come.
# THEN=ingress, with it: the ingress node is started again in the midst of it, and
# knows nobody any more. Everybody goes on, and is led to the copy again. Does it
# take that as well when nothing is divided? INSTEAD=nothing.
# THEN=stray: for each connection come segments that its client has not sent: six
# that begin one, and one that breaks it off.
# REPLACE=1, with OUTSIDE=1, TO=1 and EDGE=1: `cleave replace`. The server starts again with something new on it, and
# then answers by another name. One comes after the other all the while. NEW: what is done then, WORDS: more for the
# command. A STEP is one of the process that stays, if AFTER is set. SICK=1: what is new does not serve, and the command
# has to say so; then it does, and gets whoever comes. AGAIN=1: once the copy has gone by itself it is replaced again.
# ASLEEP=1: five more have come whom the server accepts only once they are with the copy.
# MEMORY=4G: so much its machine has, and not 512M. FILL=3000: so many MiB of that are full of random bytes, and CHURN=100:
# so many MiB of them are written anew in each second.
# FRONT=1, with REPLACE=1: what is replaced is the load balancer, a HAProxy that knows nothing but TCP. Two of our servers are
# behind it, one on each worker, and it has a connection with one of them for each that a client has with it. It gets a newer
# version, from 3.0 to 3.2, by which whoever comes is led to a third server. ROOM: so many pages of 4 KiB its kernel may use for
# all of its TCP connections, and not a sixteenth of the memory or so.
# NARROW=1: they are in a network that takes packets of at most 1300 bytes.
# EGRESS: a rule for what the server may send to the outside, and so the copy.
set -uo pipefail
NAME=${1:?} KIND=${2:?} DIE=${3:-} HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/here.sh"
R=$LAB/crowd/$NAME; rm -rf "$R"; mkdir -p "$R"; BAD= LABEL=cleave-lab=crowd
fail() { echo "$NAME: FAILED: $*"; BAD=1; }
id() { jq -r .id; }
at() { run "${1:-$CLIENT}" cut -d' ' -f1 /proc/uptime; }
WORKER=$(vx node list --json | jq -r '.members[] | select(.kind == "worker") | "\(.name) \(.at)"' |
    while read -r name at; do ! ip -o -4 addr | grep -qF " $at/" || echo "$name"; done)
OTHER=$(vx node list --json | jq -r --arg here "$WORKER" '[.members[] | select(.kind == "worker" and .name != $here) | .name][0] // empty')
[ -z "${TO:-}" ] || [ -n "$OTHER" ] || { echo "$NAME: NO TRIAL: there is no other worker"; exit 1; }
FREE=$(df --output=avail -BG / | tail -1 | tr -dc 0-9)
[ ! -f "$HOME/virtax/env" ] || [ "$FREE" -ge 22 ] || { echo "$NAME: NO TRIAL: $FREE GiB free"; exit 1; } # with less than 20 Virtax keeps every write waiting

MOST=(); [ "${INSTEAD:-}" != resize ] || MOST=(--most-cpus 2)
machine() { # name, image, memory, and what runs in it
    local disk name=$1 image=$2 memory=$3 first=$4; shift 4
    disk=$(vx disk list --label $LABEL --json | jq -r --arg name "of $image" '[.disks[] | select(.name == $name)][0].id // empty')
    [ -n "$disk" ] || { disk=$(vx disk from-image "$image" --name "of $image" --label $LABEL --json | id); }
    vx disk wait "$disk" >/dev/null; disk=$(vx disk copy "$disk" --name "$name" --label $LABEL --json | id); vx disk wait "$disk" >/dev/null
    vx machine create "$disk" --name "$name" --label $LABEL --on "$WORKER" --cpus 1 "${MOST[@]}" --memory "$memory" --net "eth0=$NET" --wait --json --command "$first" -- "$@" | id
}
cached() { [ -s "$LAB/$1" ] || curl -fsSL "$2" -o "$LAB/$1"; }

# --- those who come, in a machine that stays

NET=$(ours crowd network | head -n 1); [ -n "$NET" ] || NET=$(vx network create --name crowd --label $LABEL --json | id)
clients() { # name: its machine
    local one; one=$(vx machine list --label $LABEL --json | jq -r --arg name "$1" '[.machines[] | select(.name == $name)][0].id // empty')
    if [ -z "$one" ]; then
        one=$(machine "$1" docker.io/library/python:3-alpine 256M sleep 1000000)
        run "$one" sh -c 'apk add -q openssh-client && mkdir -p /crowd /root/.ssh && ssh-keygen -q -t ed25519 -N "" -f /root/.ssh/id_ed25519' >"$R/client" 2>&1 || return
    fi
    [ $KIND != notebooks ] || run "$one" sh -c 'python3 -c "import websocket" 2>/dev/null || pip install -q --root-user-action ignore websocket-client' >&2 || return
    for file in lab/crowd.py tests/split.py tests/repair.py; do give "$one" "/crowd/${file##*/}" <"$HERE/../$file"; done
    echo "$one"
}
CLIENTS=(); case $KIND in talks) PEOPLE=${PEOPLE:-6} ;; notebooks) PEOPLE=${PEOPLE:-4} ;; *) PEOPLE=1 ;; esac
for one in clients $(seq -f 'clients-%.0f' 2 "$PEOPLE"); do
    CLIENTS+=("$(clients "$one")") || { fail "no clients: $(tail -n 3 "$R/client")"; exit 1; }
done
CLIENT=${CLIENTS[0]}

# --- the server, in a machine of its own for every trial

# Virtual processors, by thread. One that comes while SHARE is set gets its part
# of the last thread: a machine cannot limit itself, for its clock goes on while
# another one runs.
processors() { ps -eLo tid=,comm= | awk '$2 ~ /^virtax-cpu/ {print $1}'; }
share() {
    local at one up=/sys/fs/cgroup; at=$(cut -d: -f3 "/proc/$1/cgroup"); at=${at%/lab-share-*}
    # A worker in a container has a part of the tree in which nobody has wanted to share processors before.
    for one in ${at//\// }; do echo +cpu | sudo tee "$up/cgroup.subtree_control" >/dev/null; up+=/$one; done
    sudo sh -c "mkdir -p $up/lab-share-$1 && cd $up/lab-share-$1 && { [ \"\$(cat cgroup.type)\" = threaded ] || echo threaded >cgroup.type; } &&
        echo +cpu >../cgroup.subtree_control && echo $((SHARE * 200)) 20000 >cpu.max && echo $1 >cgroup.threads && taskset -pc $(($(nproc) - 1)) $1"
}
if [ -n "${SHARE:-}" ]; then
    OTHERS=$(processors | paste -sd' ')
    while sleep 0.05; do for one in $(processors); do [[ " $OTHERS " == *" $one "* ]] || { share "$one" && OTHERS+=" $one"; }; done; done >"$R/share" 2>&1 &
    trap 'kill %1 2>/dev/null; sudo find /sys/fs/cgroup -name "lab-share-*" -type d -delete 2>/dev/null' EXIT
fi

# What the machines of this trial have used of a processor: the kernel counts in hundredths of a second.
used() { for one in $(processors); do [[ " $OTHERS " == *" $one "* ]] || echo "$one $(sed 's/.*) //' "/proc/$one/stat" | awk '{print $12 + $13}')"; done; }

FIRST=${FIRST:-12} # how long they are there before it divides
case $KIND in
answers | talks)
    [ "$KIND" = answers ] || { MANY=${MANY:-2} EACH=${EACH:-80} SPLIT=${SPLIT---together}; }
    MANY=${MANY:-32} EACH=${EACH:-250} PORT=8080; ALL=$((MANY * PEOPLE))
    MODEL=${MODEL:-https://huggingface.co/bartowski/SmolLM2-135M-Instruct-GGUF/resolve/main/SmolLM2-135M-Instruct-Q8_0.gguf} FILE=${MODEL##*/}
    cached "$FILE" "$MODEL"; SLOTS=$((ALL + ${NEXT:-0}))
    llama() {
        local one; one=$(machine "$1" ghcr.io/ggml-org/llama.cpp:server 1G sh -c "until [ -e /ready ]; do sleep 0.1; done
            exec /app/llama-server -m /model.gguf --host 0.0.0.0 --port 8080 --parallel $SLOTS --kv-unified -c $((SLOTS * 400)) -t ${THREADS:-1}")
        give "$one" /model.gguf <"$LAB/$FILE"; run "$one" touch /ready; echo "$one"
    }
    SERVER=$(llama "box-$NAME"); SECOND=
    case ${INSTEAD:-} in second | again) SECOND=$(WORKER=$OTHER llama "second-$NAME") ;; esac
    ready() { for one in $SERVER $SECOND; do run "$one" curl -sf http://127.0.0.1:8080/health || return; done; } ;;
ollama)
    MANY=${MANY:-8} EACH=${EACH:-900} PORT=11434
    SERVER=$(machine box-$NAME docker.io/ollama/ollama:latest 2G env OLLAMA_NUM_PARALLEL=$MANY OLLAMA_CONTEXT_LENGTH=2048 OLLAMA_KEEP_ALIVE=1h OLLAMA_HOST=0.0.0.0 ollama serve)
    ready() { run "$SERVER" ollama show smollm2:135m || run "$SERVER" ollama pull smollm2:135m; } ;;
notebooks)
    MANY=1 EACH=${EACH:-60} PORT=8888
    SERVER=$(machine box-$NAME quay.io/jupyter/minimal-notebook:latest 2G start-notebook.py --IdentityProvider.token= --ServerApp.disable_check_xsrf=True)
    ready() { run "$SERVER" /opt/conda/bin/python3 -c 'import urllib.request; urllib.request.urlopen("http://127.0.0.1:8888/api")'; } ;;
shells)
    MANY=${MANY:-8} EACH=${EACH:-120} PORT=22
    SERVER=$(machine box-$NAME docker.io/library/python:3-alpine 512M sh -c 'apk add -q openssh-server && ssh-keygen -A && until [ -e /root/.ssh/authorized_keys ]; do sleep 0.1; done
        chmod 700 /root/.ssh; passwd -u root; exec /usr/sbin/sshd -D -e')
    run "$SERVER" mkdir -p /root/.ssh; run "$CLIENT" cat /root/.ssh/id_ed25519.pub | give "$SERVER" /root/.ssh/authorized_keys
    ready() { run "$SERVER" pgrep sshd; } ;;
files)
    MANY=${MANY:-12} PORT=80
    case ${OF:-nginx} in
    nginx) FILE=/usr/share/nginx/html/file SERVER=$(machine box-$NAME docker.io/library/nginx:alpine 512M nginx -g 'daemon off;') ;;
    httpd) FILE=/usr/local/apache2/htdocs/file SERVER=$(machine box-$NAME docker.io/library/httpd:alpine 512M sh -c 'exec httpd-foreground') ;;
    tomcat) PORT=8080 FILE=/usr/local/tomcat/webapps/ROOT/file SERVER=$(machine box-$NAME docker.io/library/tomcat:latest 1G catalina.sh run) ;;
    esac
    run "$SERVER" sh -c "mkdir -p ${FILE%/*}; head -c 200000000 /dev/urandom >$FILE"; EACH=$(run "$SERVER" sha256sum $FILE | cut -d' ' -f1)
    ready() { run "$CLIENT" wget -q -T 2 --spider "http://$(address "$SERVER"):$PORT/file"; } ;;
secure)
    MANY=${MANY:-8} PORT=443
    SERVER=$(machine box-$NAME docker.io/library/caddy:alpine 512M sh -c 'until [ -e /ready ]; do sleep 0.1; done; exec caddy run --config /Caddyfile')
    openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -subj /CN=box -days 2 -keyout "$R/key.pem" -out "$R/cert.pem" 2>/dev/null
    for file in key.pem cert.pem; do give "$SERVER" /$file <"$R/$file"; done
    printf ':443 {\n tls /cert.pem /key.pem\n root * /srv\n file_server\n}\n' | give "$SERVER" /Caddyfile
    run "$SERVER" sh -c 'head -c 200000000 /dev/urandom >/srv/file; touch /ready'; EACH=$(run "$SERVER" sha256sum /srv/file | cut -d' ' -f1)
    run "$CLIENT" sh -c 'command -v curl || apk add -q curl' >/dev/null
    ready() { run "$SERVER" nc -z 127.0.0.1 443; } ;;
films)
    # The trailer of Sintel, (c) Blender Foundation, durian.blender.org, CC BY 3.0. What comes of it is the same each time, byte for byte.
    MANY=${MANY:-16} PORT=80 FILE=sintel_trailer-480p.mp4
    cached $FILE https://download.blender.org/durian/trailer/$FILE
    studio() {
        local one; one=$(machine "$1" docker.io/library/httpd:alpine 1536M sh -c 'apk add -q ffmpeg && sed -i "s/#LoadModule cgid_module/LoadModule cgid_module/" /usr/local/apache2/conf/httpd.conf || exit
            until [ -e /ready ]; do sleep 0.1; done; exec httpd-foreground')
        give "$one" /film.mp4 <"$LAB/$FILE"; give "$one" /usr/local/apache2/cgi-bin/film <"$HERE/film.cgi"
        run "$one" sh -c 'chmod 755 /usr/local/apache2/cgi-bin/film && touch /ready'; echo "$one"
    }
    SERVER=$(studio "box-$NAME"); SECOND=
    case ${INSTEAD:-} in second | again) SECOND=$(WORKER=$OTHER studio "second-$NAME") ;; esac
    ready() { for one in $SERVER $SECOND; do run "$one" sh -c 'pidof httpd && which ffmpeg' || return; done; } ;;
sums)
    # Whoever begins at an ingress node that starts again soon after is lost to the copy.
    [ "${THEN:-}" != ingress ] || LATER=0
    [ -z "${REPLACE:-}" ] || EACH=${EACH:-120}
    MANY=${MANY:-200} LATER=${LATER:-60} PORT=7000; case ${THEN:-} in off | ingress) EACH=${EACH:-75} ;; *) EACH=${EACH:-30} ;; esac
    sums() { # name, memory, and who it says it is, or else the word that is in /version
        local one; one=$(machine "$1" docker.io/library/python:3-alpine "$2" sh -c "until [ -e /ready ]; do sleep 0.1; done; exec python3 /split.py serve ${3:-\$(cat /version 2>/dev/null || hostname)}")
        give "$one" /split.py <"$HERE/../tests/split.py"; give "$one" /repair.py <"$HERE/../tests/repair.py"; echo "$one"
    }
    BACKS=(); if [ -n "${FRONT:-}" ]; then
        BACKS=("$(sums "first-$NAME" 512M "box-$NAME")" "$(WORKER=$OTHER sums "other-$NAME" 512M "box-$NAME")" "$(WORKER=$OTHER sums "second-$NAME" 512M second)")
        for one in "${BACKS[@]}"; do run "$one" touch /ready; done
        SERVER=$(machine box-$NAME docker.io/library/python:3-alpine ${MEMORY:-512M} sh -c "$FRONTS") NEW="ln -sfn /haproxy-3.2 /front"
        fronts() { # version, and who is behind it
            { printf '%s\n' global ' maxconn 12000' defaults ' mode tcp' ' timeout connect 5s' ' timeout client 1d' ' timeout server 1d' 'listen all' " bind :$PORT" ' balance roundrobin'
                for one in "${@:2}"; do echo " server $one $(address "$one"):$PORT"; done; } | haproxy "$SERVER" "$1" || fail "no HAProxy $1"
        }
        [ -z "${ROOM:-}" ] || echo "$ROOM $ROOM $ROOM" | give "$SERVER" /tcp_mem
        fronts 3.0 "${BACKS[@]:0:2}"; fronts 3.2 "${BACKS[2]}"; run "$SERVER" ln -s /haproxy-3.0 /front
    else SERVER=$(sums "box-$NAME" "${MEMORY:-512M}"); fi
    [ -z "${FILL:-}" ] || {
        printf '%s\n' 'import os, sys, time' 'many, each, at = int(sys.argv[1]), int(sys.argv[2]), 0' 'all = [bytearray(os.urandom(1 << 20)) for _ in range(many)]' 'open("/full", "w").close()' \
            'while True:' '    begun = time.monotonic()' '    for _ in range(each):' '        all[at % many][:] = os.urandom(1 << 20); at += 1' '    time.sleep(max(0, 1 - time.monotonic() + begun))' | give "$SERVER" /fill.py
        run "$SERVER" sh -c "nohup python3 /fill.py $FILL ${CHURN:-0} >/dev/null 2>&1 &"
        for _ in $(seq 240); do ! run "$SERVER" test -e /full || break; sleep 0.5; done; run "$SERVER" test -e /full || fail "its memory is not full"
        echo "    its machine has $(run "$SERVER" awk '/MemTotal/ {t = $2} /MemAvailable/ {a = $2} END {printf "%d MiB of memory, and %d of them are in use", t / 1024, (t - a) / 1024}' /proc/meminfo), and ${CHURN:-0} MiB are written anew in each second"
    }
    run "$SERVER" touch /ready
    ready() { for one in "${BACKS[@]:-$SERVER}"; do run "$one" test -e /tmp/play || return; done; [ -z "${FRONT:-}" ] || run "$SERVER" nc -z 127.0.0.1 $PORT; }
    # How many connections the balancer has with each of those behind it.
    behind() { for one in "${BACKS[@]}"; do run "$one" cat /proc/net/tcp | awk -v at="$(printf %04X $PORT)" '$4 == "01" && $2 ~ ":" at "$"' | wc -l; done | paste -sd' ' | awk '{ print $1 ", " $2 " and " $3 }'; } ;;
*) echo "what is $KIND?" >&2; exit 1 ;;
esac
for _ in $(seq 240); do ready >/dev/null 2>&1 && break; sleep 0.5; done
ready >/dev/null 2>&1 || { fail "no server: $(vx machine logs "$SERVER" 2>&1 | tail -n 5)"; exit 1; }
[ "${INSTEAD:-}" != nothing ] || WITHOUT=1
[ -n "${WITHOUT:-}" ] || [ -z "${INSTEAD:-}" ] || { [[ $KIND = @(answers|films) ]] && [ -n "$OTHER" ] && WITHOUT=1; } || { fail "INSTEAD is for answers and films, and with two workers"; exit 1; }
[ $KIND != films ] || EACH=$(run "$SERVER" sh -c '/usr/local/apache2/cgi-bin/film | sed "1,2d" | sha256sum' | cut -d' ' -f1)

# --- how it comes together again, and is taken away

away() {
    [ -n "${WITHOUT:-}" ] || as_root settle 2>&1 | sed 's/^/    /'
    for cut in $(sudo sh -c 'cd /var/lib/cleave && ls *.json 2>/dev/null' | tr -dc '0-9\n'); do
        echo "\$ cleave drain $cut"; as_root drain "$cut" --within 5 2>&1 | sed 's/^/    /'
    done
    for _ in $(seq 60); do sudo sh -c 'ls /var/lib/cleave/*.json' >/dev/null 2>&1 || break; sleep 0.5; done
    KEPT=$(kept); [ -z "$KEPT" ] || { echo "$KEPT"; [ $KIND = shells ] || fail "the server writes nothing, and its copy was kept"; } # a shell writes down what was said to it
    LEFT=$(for k in machine disk point network; do vx $k list --json; done | grep -c '"name": "cleave-')
    [ "$LEFT" = 0 ] && ! sudo sh -c 'ls /var/lib/cleave/*.json' >/dev/null 2>&1 || fail "left behind: $LEFT, $(sudo sh -c 'cat /var/lib/cleave/*.log')"
    [ "${THEN:-}" = off ] || { LEFT=$(run "$SERVER" sh -c 'ls /var/lib/cleave'); [ -z "$LEFT" ] || fail "left behind in the machine: $LEFT"; }
    [ -z "${EDGE:-}" ] || { LEFT="$(sudo $INGRESS ls /sys/fs/bpf/cleave 2>/dev/null)$(vx port list --json | grep '"name": "cleave-')"; [ -z "$LEFT" ] || fail "left behind at the edge: $LEFT"; }
    for one in $SERVER ${BACKS[@]+"${BACKS[@]}"} ${SECOND:-}; do vx machine stop "$one"; vx machine wait "$one" stopped; vx machine remove "$one" --disks all; done >/dev/null 2>&1
    [ -n "$BAD" ] || echo "$NAME: OK"
}

ADDRESS=$(address "$SERVER"); W=/crowd/$NAME CROWD=()
if [ -n "${OUTSIDE:-}" ]; then
    ADDRESS=$("$HERE/outside.sh" "$SERVER" $PORT crowd docker.io/library/python:3-alpine 51 | tr ' ' :) || { fail "no way in from outside"; exit 1; }
    WHO=crowd; if [ -n "${NARROW:-}" ]; then # they are behind that one, which is their router and says what is too long
        WHO=narrow; docker inspect $WHO >/dev/null 2>&1 || {
            docker run -d --name $WHO --network none docker.io/library/python:3-alpine sleep 1000000 >/dev/null
            pid() { docker inspect -f '{{.State.Pid}}' "$1"; }
            within() { sudo nsenter -t "$(pid "$1")" -n "${@:2}"; }
            within crowd ip link add narrow mtu 1300 type veth peer name eth0 netns "$(pid $WHO)"
            within crowd ip addr add 192.168.78.1/24 dev narrow; within crowd ip link set narrow up
            within $WHO ip addr add 192.168.78.2/24 dev eth0; within $WHO ip link set eth0 up; within $WHO ip route add default via 192.168.78.1
            within crowd sh -c 'echo 1 >/proc/sys/net/ipv4/ip_forward'
            within crowd iptables -t nat -A POSTROUTING -s 192.168.78.0/24 -j MASQUERADE
        } || { fail "no narrow way"; exit 1; }
    fi
    for one in crowd $WHO; do for file in split.py repair.py; do docker cp -q "$HERE/../tests/$file" $one:/; done; done
fi
[ -z "${EGRESS:-}" ] || vx machine egress "$SERVER" eth0 --rule "$EGRESS" >/dev/null || fail "no such rule: $EGRESS"
copy() { vx machine list --json | jq -r '[.machines[] | select(.name | startswith("cleave-"))][0].id // empty'; }
sends() { vx machine get "$1" --json | jq -c '.shape.devices[] | select(.kind == "net") | .egress'; }
if [ -n "${WATCH:-}" ]; then
    trap : INT; read -ra WORDS <<<"$WATCH"
    python3 "$HERE/watch.py" "$SERVER" "$CLIENT" "$ADDRESS" "$MANY" "$EACH" "${WORDS[@]}" ${TO:+--to "$OTHER"}; away; exit
fi

narrow() { # machine: makes such a network within it, and says who is there. From then on its kernel counts connections,
    # and so small a machine has room for 2,048 of them. Whoever comes after that is dropped, so there has to be more.
    run "$1" sh -c '[ ! -e /narrow ] || exec cat /narrow; apk add -q iproute2 iptables util-linux-misc && { nohup unshare -n sleep 1000000 >/dev/null 2>&1 & echo $! >/narrow; sleep 0.5; } &&
        ip link add narrow mtu 1300 type veth peer name eth0 netns $(cat /narrow) && ip addr add 192.168.77.1/24 dev narrow && ip link set narrow up &&
        nsenter -t $(cat /narrow) -n sh -c "ip addr add 192.168.77.2/24 dev eth0; ip link set eth0 up; ip route add default via 192.168.77.1" &&
        echo 1 >/proc/sys/net/ipv4/ip_forward && iptables -t nat -A POSTROUTING -s 192.168.77.0/24 -j MASQUERADE && echo 65536 >/proc/sys/net/netfilter/nf_conntrack_max && cat /narrow'
}

# --- they come

for number in "${!CLIENTS[@]}"; do
    one=${CLIENTS[$number]}; run "$one" rm -rf "$W"; run "$one" mkdir -p "$W"
    LATE=$(bc <<<"$(at) - $(at "$one")")
    case $KIND in
    sums)
        BY=(run "$one" ${NARROW:+nsenter -t "$(narrow "$one")" -n} python3 /crowd/split.py); [ -z "${OUTSIDE:-}" ] || BY=(docker exec "$WHO" python3 /split.py)
        "${BY[@]}" crowd "$ADDRESS" "$MANY" "$EACH" "$LATER" $([ "${THEN:-}" != off ] || echo $((MANY / 2))) >"$R/crowd" 2>&1 & ;;
    *) run "$one" python3 /crowd/crowd.py "$KIND" "$ADDRESS${OF:+:$PORT}" "$W" "$MANY" "$EACH" $((number * MANY)) "$LATE" >>"$R/crowd" 2>&1 & ;;
    esac
    CROWD+=($!)
done
[ -z "${REPLACE:-}" ] || { docker exec crowd python3 /split.py comers "$ADDRESS" $((EACH - 5)) >"$R/comers" 2>&1 & CROWD+=($!); }
sleep "$FIRST"
if [ -n "${ASLEEP:-}" ]; then
    tell() { run "$1" touch "/tmp/play/order-box-$NAME-$2"; }
    tell "$SERVER" sleep; sleep 0.5; docker exec crowd python3 /split.py door "$ADDRESS" 5 >"$R/door" 2>&1 & CROWD+=($!)
    { until as_root show 2>/dev/null | grep -q "owned by the copy"; do sleep 0.2; done; sleep 1; tell "$(copy)" wake; tell "$SERVER" wake; } >/dev/null 2>&1 &
    sleep 2
fi

# --- it divides

if [ "$KIND" = notebooks ]; then
    # The other notebooks go on in the original, and this one in the copy: neither has to calculate for both. What the
    # copy does first everybody waits for. What the original does then has time, and may be done as Jupyter wants it.
    KERNEL=$(run "${CLIENTS[1]}" cat "$W/1.seen" | jq -r '.kernel? // empty' 2>/dev/null)
    WORDS=(--peer "$(address "${CLIENTS[1]}")" --apart
        --first "for one in \$(pgrep -f ipykernel); do grep -q $KERNEL /proc/\$one/cmdline || kill -KILL \$one; done"
        --then "curl -sf -X DELETE http://127.0.0.1:8888/api/kernels/$KERNEL")
fi
[ -z "${ONE:-}" ] || SPLIT="--peer $(address "$CLIENT"):$(run "$CLIENT" cat "$W/1.seen" | jq -r '.by? // empty' 2>/dev/null | head -n 1) ${SPLIT:-}"
BEGINS=$(at); [ -n "${WITHOUT:-}" ] || for time in $(seq "${TIMES:-1}"); do
    [ $KIND = notebooks ] || read -ra WORDS <<<"${SPLIT:-}"
    [ -z "${TO:-}" ] || WORDS+=(--to "$OTHER" ${THERE:+--there})
    [ -z "${EDGE:-}" ] || WORDS+=(--edge "$INGRESS")
    [ -z "${FRONT:-}" ] || { WORDS+=(--worker "$SECOND"); echo "    the three behind the balancer have $(behind) connections with it"; }
    HOW=split; [ -z "${REPLACE:-}" ] || { HOW=replace; WORDS+=(--new "${NEW:-echo second >/version}${SICK:+; rm -f /ready}" ${SICK:+--within 20}); }
    echo "\$ cleave $HOW box-$NAME --port $PORT ${WORDS[*]}"
    if [ -n "${AFTER:-}" ]; then
        # Whoever comes after that one begins its log anew, a second later or at once.
        export CLEAVE_DIE_AFTER=$DIE; DIE=; rm -f "$R/killed.over"
        sudo sh -c 'until [ -e "$1.over" ]; do grep -hsx "killed at: $2" /var/lib/cleave/*.log && break; sleep 0.002; done' sh "$R/killed" "$CLEAVE_DIE_AFTER" >"$R/killed" & KILLED=$!
    fi
    [ -z "${BOTH:-}" ] || { (until sudo pkill -KILL -f 'cleave settle --until-don[e]'; do sleep 0.02; done) & KILLED=$!; }
    CLEAVE_DIE_AT=$DIE as_root $HOW "$SERVER" --port $PORT "${WORDS[@]}" >"$R/split-$time" 2>&1; CODE=$?
    sed 's/^/    /' "$R/split-$time"
    [ -z "${AFTER:-}" ] || {
        : >"$R/killed.over"; wait $KILLED; grep -qx "killed at: $CLEAVE_DIE_AFTER" "$R/killed" && echo "    whoever stays with it was killed at: $CLEAVE_DIE_AFTER" || fail "nobody was killed at $CLEAVE_DIE_AFTER"
    }
    [ -n "$DIE" ] || [ $CODE = "${SICK:-0}" ] || fail "$HOW ended with $CODE"
    [ -z "${SICK:-}" ] || {
        grep -q "nobody serves there after 20 s" "$R/split-$time" || fail "it does not say that nobody serves"
        sleep 8; run "$SERVER" touch /ready; for _ in $(seq 60); do as_root settle 2>&1 | grep -q "ends when nobody" && break; sleep 0.5; done
        echo "    then somebody serves there: $(as_root settle 2>&1 | tail -n 1)"
    }
    [ -z "$DIE" ] || grep -q "^killed at: $DIE$" "$R/split-$time" || fail "it was not killed at $DIE: it did not come that far"
    [ -z "${BOTH:-}" ] || {
        SINCE=$(date +%s.%N); wait $KILLED; ! sudo pgrep -f 'cleave settl[e]' >/dev/null || fail "somebody still stays with it"
        for _ in $(seq 150); do OWNER=$(as_root show 2>/dev/null | grep -o "owned by .*"); [ "$OWNER" != "owned by nobody" ] && break; sleep 0.1; done
        echo "    both are killed, and $(bc <<<"$(date +%s.%N) - $SINCE" | cut -c1-4) s later the connections are $OWNER"
        [ "$OWNER" = "owned by the original" ] || fail "they do not go home"
        sleep 3; as_root settle 2>&1 | sed 's/^/    /'
    }
done
if [ -n "${INSTEAD:-}" ]; then
    case $INSTEAD in
    resize) vx machine resize "$SERVER" --cpus 2 && for _ in $(seq 100); do [ "$(run "$SERVER" nproc)" != 2 ] || break; sleep 0.1; done; [ "$(run "$SERVER" nproc)" = 2 ] ;;
    move) vx machine move "$SERVER" --to "$OTHER" --wait ;;
    second | nothing) ;;
    again) address "$SECOND" | give "$CLIENT" "$W/again" ;;
    esac >"$R/instead" 2>&1 || fail "$INSTEAD: $(tail -n 2 "$R/instead" | paste -sd' ')"
    echo "    $INSTEAD, and no Cleave: done after $(bc <<<"$(at) - $BEGINS") s"
fi
sleep 1; ENDS=$(at)
[ -z "${FRONT:-}" ] || echo "    now they have $(behind), and the balancer is HAProxy $(run "$SERVER" sh -c "chroot /front /usr/local/sbin/haproxy -v" | sed -n 's/^HAProxy version \([0-9.]*\).*/\1/p')"
if [ -n "${NEXT:-}" ]; then
    run "$CLIENT" python3 /crowd/crowd.py "$KIND" "$(address "${SECOND:-$SERVER}")" "$W" "$NEXT" "$EACH" "$MANY" 0 >>"$R/crowd" 2>&1 & CROWD+=($!)
fi
if [ -n "${SHARE:-}" ]; then
    used >"$R/used"; sleep 10; USED=$(used | join "$R/used" - | awk '{printf "%s%d%%", (NR > 1 ? " and " : ""), ($3 - $2) / 10}')
    echo "    of a processor its machines had $USED"
    for one in ${USED//[^0-9]/ }; do [ "$one" -le $((SHARE + 5)) ] || fail "more than the $SHARE% that it was to have"; done
fi
[ -z "${TO:-}${DIE:-}" ] || vx machine list --json | jq -r '.machines[] | select(.name | startswith("cleave-")) | "    the copy is on \(.on)"'
as_root show 2>/dev/null | sed -n 's/^\(cut .*\|.*new ones.*\)/    \1/p'
COPY=$(copy); case ${THEN:-} in
pause) vx machine pause "$COPY" >/dev/null; sleep 5; vx machine resume "$COPY" >/dev/null; echo "    the copy was paused for 5 s" ;;
home)
    for there in "$WORKER" "$OTHER" "$WORKER"; do
        sleep 3; BEGAN=$(date +%s.%N); vx machine move "$COPY" --to "$there" --wait >/dev/null 2>&1 || fail "it does not move to $there"
        echo "    the copy is on $(vx machine get "$COPY" --json | jq -r .on), after $(bc <<<"$(date +%s.%N) - $BEGAN" | cut -c1-4) s"
    done ;;
off)
    vx machine stop "$SERVER" >/dev/null; sudo pkill -KILL -f 'cleave settl[e]'; sudo sh -c 'rm /sys/fs/bpf/cleave/*'
    echo "    the original is stopped, and nothing of Cleave is left on its worker: $(sudo ls /sys/fs/bpf/cleave | wc -l) pins"
    sudo $INGRESS /var/lib/cleave/edge edge show | sed 's/^/    /' ;;
ingress)
    # A host has its network once Virtax has seen to it that it answers nothing for machines as it boots
    # (virtax-unanswered). A container has it before, and its kernel would break off whatever comes: nobody hears that.
    OUT_THERE=(sudo nsenter -t "$(docker inspect -f '{{.State.Pid}}' crowd)" -n iptables)
    hear() { "${OUT_THERE[@]}" "$1" INPUT -s 192.168.77.4 -p tcp -j DROP; }
    BEGAN=$(date +%s.%N); hear -I; docker restart -t 10 ingress-0 >/dev/null
    for _ in $(seq 60); do docker exec ingress-0 systemctl is-active -q virtax-ingress 2>/dev/null && break; sleep 0.5; done; sleep 2; hear -D
    since() { bc <<<"$(date +%s.%N) - $BEGAN" | cut -d. -f1; }
    echo "    the ingress node has started again, with $(docker exec ingress-0 sh -c 'ls /sys/fs/bpf/cleave 2>/dev/null' | wc -l) pins of Cleave's"
    [ -n "${WITHOUT:-}" ] || for _ in $(seq 90); do LED=$(docker exec ingress-0 /var/lib/cleave/edge edge show 2>/dev/null); [[ $LED != *" are led to"* ]] || break; sleep 0.5; done
    [ -n "${WITHOUT:-}" ] || { [[ $LED = *" are led to"* ]] && echo "    $LED, $(since) s after it was told to start again" || fail "nobody is led to the copy again"; } ;;
stray)
    # Whoever comes from outside is in a container of his own, and comes by a public port.
    THERE=(run "$CLIENT" python3 /crowd/split.py); [ -z "${OUTSIDE:-}" ] || THERE=(docker exec crowd python3 /split.py)
    WHERE=$ADDRESS; [[ $WHERE = *:* ]] || WHERE=$WHERE:$PORT
    "${THERE[@]}" stray "${WHERE%:*}" "${WHERE#*:}" 2>&1 | sed 's/^/    /' || fail "nothing was sent that its client has not sent" ;;
stop)
    vx machine stop "$COPY" >/dev/null; echo "    the copy is stopped"; wait "${CROWD[@]}"; CROWD=()
    CAME=$(sed -n 's/.*given to the copy .*: \([0-9]*\) conn.*/\1/p' "$R/split-1")
    grep -qE "(reset by peer|Broken pipe).* and $CAME in all" "$R/crowd" || fail "not the $CAME of the copy, and nobody else, hear that it is over" ;;
esac
for one in "${CROWD[@]}"; do wait "$one" || fail "the clients: $(tail -n 1 "$R/crowd")"; done
# Whether the kernel of a balancer had room for all of them.
[ -z "${FRONT:-}" ] || for one in $SERVER $COPY; do
    echo "    $([ "$one" = "$SERVER" ] && echo the balancer || echo its copy): tcp_mem $(run "$one" cat /proc/sys/net/ipv4/tcp_mem | tr '\t' ' '), $(run "$one" cat /proc/net/netstat /proc/net/snmp |
        awk '$1 != of { of = $1; split($0, name); next } { for (i = 2; i <= NF; i++) if ($i != 0 && name[i] ~ /MemoryPressures$|BacklogDrop|RcvQDrop|AbortOnMemory|PruneCalled|RcvCollapsed|ListenDrops|TCPTimeouts|ZeroWindowDrop|RetransSegs/) printf "%s %s ", name[i], $i }')"
done
if [ -n "$COPY" ] && [ "${THEN:-}" != stop ] && as_root show 2>/dev/null | grep -q "owned by the copy"; then # or it has been undone
    [ "$(sends "$COPY")" = "$(sends "$SERVER")" ] || fail "the copy may send $(sends "$COPY") to the outside"
    if [ "$KIND" = sums ]; then
        run "$COPY" python3 -c 'import socket; socket.create_connection(("1.1.1.1", 443), 5)' && echo "    the copy speaks to the outside" || fail "the copy does not reach the outside"
    fi
fi
[ ! -e "$R/door" ] || { sed 's/^/    /' "$R/door"; ! grep -q "^BAD" "$R/door" || fail "somebody at the door was not let in"; }
[ ! -e "$R/comers" ] || { sed 's/^/    /' "$R/comers"; 
    THEN_BY=", then by second"; case $DIE in journal | ready | held | created | captured | taught | checked) THEN_BY= ;; esac # nobody has left by then, and nobody does
    grep -q "were served by box-$NAME$THEN_BY$" "$R/comers" || fail "not first the old one, and then what is new"; }
if [ "$KIND" = sums ]; then sed 's/^/    /' "$R/crowd"; else
    mkdir "$R/seen"; for one in "${CLIENTS[@]}"; do run "$one" tar -C "$W" -c . | tar -C "$R/seen" -x; done
    python3 "$HERE/crowd.py" sum "$R/seen" "$BEGINS" "$ENDS" ${LIKE:+"$LAB/crowd/$LIKE/seen"} >"$R/sum" 2>&1 || fail "somebody has not got everything"
    sed 's/^/    /' "$R/sum"
fi
if [ -n "${AGAIN:-}" ]; then
    gone() { ! sudo sh -c 'ls /var/lib/cleave/*.json' >/dev/null 2>&1; }
    for _ in $(seq 120); do ! gone || break; sleep 1; done
    gone && echo "    the copy has gone by itself, $(bc <<<"$(at) - $BEGINS" | cut -d. -f1) s after it was begun" || fail "the copy does not go by itself"
    CROWD=(); docker exec crowd python3 /split.py crowd "$ADDRESS" "$MANY" 75 "$LATER" >"$R/crowd-2" 2>&1 & CROWD+=($!)
    docker exec crowd python3 /split.py comers "$ADDRESS" 70 >"$R/comers-2" 2>&1 & CROWD+=($!)
    sleep 12; echo "\$ cleave replace box-$NAME ... --new echo third >/version"
    as_root replace "$SERVER" --port $PORT --to "$OTHER" --edge "$INGRESS" --new "echo third >/version" >"$R/split-again" 2>&1 || fail "replace ended with $?"
    sed 's/^/    /' "$R/split-again"; for one in "${CROWD[@]}"; do wait "$one" || fail "the clients of the second time"; done
    sed 's/^/    /' "$R/comers-2" "$R/crowd-2"; grep -q "were served by second, then by third$" "$R/comers-2" || fail "not first the second, and then the third"
    ! grep -q "^BAD" "$R/comers-2" "$R/crowd-2" || fail "somebody has not got everything"
fi
away
