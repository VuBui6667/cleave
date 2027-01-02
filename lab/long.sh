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
# OF=rows, with REPLACE=1: PostgREST (16), which writes into a PostgreSQL in another machine, with APART=1 on the other
# worker. One version of it and another take turns. As soon as the new one serves the copy is told to end when nobody is
# there any more. In five of six rounds a part of Cleave is killed, or all of it: at any moment of the first 30 s, or of
# the first 1.5 s, in which it is decided who goes on, or of the 0.8 s after that, a third of the times each. If all of
# it was killed nobody comes to help for 12 s, or HELP. At the end each row is there that somebody was told of, and once.
# AIM=hold: in every second round all of it is killed, in the half second after it has said that it is ready to hold, and
# in the others nothing. So nobody is left to decide while the clients are held, as often as that can be. AIM=given: the
# same in the 0.3 s after it has said that the copy has them. AIM="hold given": in turn.
# INSIDE=1: the clients are a machine of the cluster, on the same worker as the database. FEW=1: the server's machine has
# only a hundred ports for what it begins itself, so what has started again wants one that the copy has nearly every time,
# and gets another one on the way.
# YOUNG=1: none of its connections to the database gets older than a second, or than so many, so it begins one at nearly any
# moment, also in the one between the question what it has and the copy.
# FRONT=1: what is replaced is not that server but the load balancer in front of it, a HAProxy that gets the other of two
# versions each time, 3.0 and 3.2. Two PostgREST are behind it, one on each worker. Each client has a connection of his own
# through it, and who answers him says by which version of the balancer he came.
# LOOK=1: as soon as somebody has lost his connection everything is written down that there is to see, and that is the end. The
# last segments are kept for that on each of the three nodes. LOOK_FOR=WORD: only if that is in what he was told.
# LATE=1: a small server of ours takes the place of PostgREST (late.py). It does its work first, and only then connects to the
# database, anew for each row. So nobody sees by its connections that it is at work when its machine is copied.
# EVERY=1: Cleave is not killed at any moment but at each of its steps in turn, there the command or whoever comes after it,
# and in the next round everything that belongs to Cleave. EVERY=15 begins with the fifteenth step.
# DIES=1, with OF=rows REPLACE=1: the server's machine is on the other worker, and Cleave runs there. In each round that whole
# worker is ended as if by the loss of its power, at any moment from when nobody needs the original any more until somebody
# serves there again. When it is back systemd starts `cleave settle` there, as docs/commands.md has it, and nobody else says anything.
# The database, the clients and the ingress node are elsewhere. DIES=early: at any moment before that, in which the original dies
# with it, and the copy too as long as it has not moved. Then clients are lost, as they are with any machine, and are counted.
# BADLY=1: whatever goes from one of the three nodes to another comes some milliseconds late, each time by another while, so
# that one packet overtakes the other. One of 200 does not come at all, and one of 500 twice. And about every half minute one
# of the nodes hears nothing of the others for up to three seconds, nor they of it. If the command gives up then, and leaves
# everything as it was, that is right too, and is counted. SILENT=20: it hears nothing for three seconds up to so many. Then
# a client may give up, and nobody at the copy ever hears that he has. So the copy is removed after five minutes at the latest.
# OVER=2: the next round begins as soon as what is new serves, though up to so many older copies are there still, each with those who
# came by its version. They go by themselves when these have left. If what is to be handed over has the same two ends as something
# that an older copy still has, the command changes nothing and says so, and that is counted too.
# BIG=2560: the server's machine has so many MiB of memory, and most of it is full of what cannot be made smaller. With more
# than 2048 the copy is made beside the original, and moves to the other worker as soon as everybody is with it.
set -uo pipefail
NAME=${1:?} MINUTES=${2:?} OF=${OF:-sums} BAD= HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/here.sh"
LABEL=cleave-lab=crowd PYTHON=docker.io/library/python:3-alpine STEPS=(journal ready held captured created fenced checked given understood far moved ended)
[ -z "${REPLACE:-}" ] || { TO=1 STEPS=(captured given direct checked moved held); }
[ $OF != rows ] || [ -n "${REPLACE:-}" ] || { echo "$NAME: NO TRIAL: rows needs REPLACE=1"; exit 1; }
R=$LAB/crowd/$NAME; rm -rf "$R"; mkdir -p "$R"
# What Virtax says of the machine then, what whoever stays with it has said, and what still goes on.
stuck() { { vx machine get "$SERVER"; vx cluster pool; df -h /; home 'tail -n 20 /var/lib/cleave/*.log; ps -eo pid,etimes,args | grep "[c]leave\|[v]x machine"'; } 2>&1 | cut -c1-300 | sed 's/^/      > /'; }
# A round that has not come to its end after ten minutes does not do so at all: who waits for what then?
watch_rounds() {
    local last= since=$SECONDS now
    while sleep 10; do
        now=$(cat "$R/round"); [ "$now" = "$last" ] || { last=$now; since=$SECONDS; }
        [ $((SECONDS - since)) -lt 600 ] || { echo "$NAME: FAILED: round $now does not end"; stuck; tail -n 30 "$R/$now" | sed 's/^/      | /'; pstree -alT $$ | cut -c1-200 | sed 's/^/      > /'; kill $$; return; }
    done
}
fail() { echo "$NAME: FAILED: $*"; BAD=1; [ ! -s "$R/${ROUNDS:-}" ] || tail -n 25 "$R/$ROUNDS" | sed 's/^/      | /'; }
id() { jq -r .id; }
WORKER=$(vx node list --json | jq -r '.members[] | select(.kind == "worker") | "\(.name) \(.at)"' |
    while read -r name at; do ! ip -o -4 addr | grep -qF " $at/" || echo "$name"; done)
OTHER=$(vx node list --json | jq -r --arg here "$WORKER" '[.members[] | select(.kind == "worker" and .name != $here) | .name][0] // empty')
[ -z "${TO:-}" ] || [ -n "$OTHER" ] || { echo "$NAME: NO TRIAL: there is no other worker"; exit 1; }
NET=$(ours crowd network | head -n 1); [ -n "$NET" ] || NET=$(vx network create --name crowd --label $LABEL --json | id)
HERE_IS=$WORKER HOME_IS=$WORKER BESIDE=$SECOND
ORDER='sudo sh -c "$1"' # what runs something as root on the worker of the original
if [ -n "${DIES:-}" ]; then
    HOME_IS=$OTHER OTHER=$WORKER BESIDE="ssh ${THIS:-virtax-lab} sudo"
    # As root it has to get to the other two, and to Virtax.
    there_is() { $SECOND tee "$1" >/dev/null; $SECOND chmod "$2" "$1"; }
    there_is /usr/local/bin/cleave 755 <"$(command -v cleave)"; there_is /usr/local/bin/vx 755 <"$(command -v vx)"
    $SECOND mkdir -p /root/.ssh; there_is /root/.ssh/lab 600 <~/.ssh/lab
    sed 's|IdentityFile .*|IdentityFile /root/.ssh/lab|' ~/.ssh/config | there_is /root/.ssh/config 600
    printf '%s\n' "VIRTAX_API=$VIRTAX_API" "VIRTAX_API_KEY=$VIRTAX_API_KEY" CLEAVE_VX=/usr/local/bin/vx | there_is /root/cleave-env 600
    sed -n '/^\[Unit\]/,/^WantedBy/p' "$HERE/../docs/commands.md" | there_is /etc/systemd/system/cleave.service 644
    $SECOND systemctl enable --quiet cleave; $SECOND sync
    INGRESS="ssh virtax-ingress-0 sudo" EDGES=(--edge "ssh virtax-ingress-0 sudo") APART=1
    ORDER='printf "%s\n" "$1" | $SECOND sh'
    as_root() { { echo 'set -a; . /root/cleave-env'; printf 'exec cleave'; printf ' %q' "$@"; echo ' </dev/null'; } | $SECOND bash; }
    # Without a word to anybody, and it comes back as after a loss of power.
    ENDS=${ENDS:-docker kill -s KILL worker-1; docker start worker-1}
fi
home() { eval "$ORDER"; }
[ -z "$(home 'ls /var/lib/cleave/*.json 2>/dev/null')" ] || { echo "$NAME: NO TRIAL: something of another one is still open"; exit 1; }
machine() { # name, image, memory, and what runs in it, once there is /ready
    local disk name=$1 image=$2 memory=$3; shift 3
    disk=$(vx disk list --label $LABEL --json | jq -r --arg name "of $image" '[.disks[] | select(.name == $name)][0].id // empty')
    [ -n "$disk" ] || disk=$(vx disk from-image "$image" --name "of $image" --label $LABEL --json | id)
    vx disk wait "$disk" >/dev/null; disk=$(vx disk copy "$disk" --name "$name" --label $LABEL --json | id); vx disk wait "$disk" >/dev/null
    vx machine create "$disk" --name "$name" --label $LABEL --on "${ON:-$WORKER}" --cpus 1 --memory "$memory" --net "eth0=$NET" --wait --json --command sh -- -c "until [ -e /ready ]; do sleep 0.1; done; exec $*" | id
}
if [ -z "${REPLACE:-}" ] || [ -n "${INSIDE:-}" ]; then
    CLIENTS=$(WORKER=${APART:+$OTHER} && WORKER=${WORKER:-$HERE_IS} && machine "comers-$NAME" $PYTHON 512M sleep 1000000); there() { run "$CLIENTS" "$@"; }; there touch /ready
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
rows)
    MANY=${MANY:-16} PORT=3000 WHO=(command second all command all ""); [ -z "${AIM:-}" ] || WHO=(all "")
    # What the command does, and what is done when everybody is with the copy, which is not the command's any more.
    FIRST=(journal ready silent held captured created taught checked given speaks led direct) THEN=(left stopped started guarded new up)
    # A Virtax before 0.1.28 cannot bring a point to another worker beforehand, so there the copy is made here, and moves.
    vx point pin --help >/dev/null 2>&1 && [ "${BIG:-0}" -le 2048 ] || FIRST=(journal ready silent held captured created fenced checked given understands understood far led moved direct)
    [ -z "${ONLY:-}" ] || FIRST=($ONLY) THEN=()
    FROM=https://github.com/PostgREST/postgrest/releases/download; ANY=(16.8 18.0)
    # The database has room for a hundred connections if nobody says otherwise, and a server of ours takes up to twenty. A server
    # that dies with its worker leaves them behind there, and it believes in them for two hours: then it asks after half a minute
    # whether anybody is there.
    LASTS="-c max_connections=${ROOM:-300} ${DIES:+-c tcp_keepalives_idle=30 -c tcp_keepalives_interval=10 -c tcp_keepalives_count=3}"
    BEHIND=$(ON=${APART:+$OTHER} machine "behind-$NAME" docker.io/library/postgres:17-alpine 512M "env POSTGRES_HOST_AUTH_METHOD=trust docker-entrypoint.sh postgres $LASTS")
    run "$BEHIND" touch /ready; sql() { run "$BEHIND" psql -U postgres -h 127.0.0.1 -Atc "$1"; }
    for _ in $(seq 120); do sql 'select 1' >/dev/null 2>&1 && break; sleep 0.5; done
    VERSION="current_setting('app.settings.version')"; [ -z "${FRONT:-}" ] || VERSION="current_setting('request.headers')::json->>'x-front'" APART=1
    sql "create table rows(who int, number int, by int default pg_backend_pid(), port int default inet_client_port(), version text default $VERSION); create role anon; grant insert, select on rows to anon;
        create function put(who int, number int, takes float) returns text language plpgsql volatile as
        \$\$ begin perform pg_sleep(takes); insert into rows(who, number) values (who, number); return $VERSION; end \$\$;" >/dev/null || fail "no database"
    server() { # the machine's name, and the worker
        local it one FILE
        it=$(ON=$2 machine "$1" $PYTHON "${BIG:-512}M" "${BIG:+python3 /full.py $((BIG * 7 / 10)) }${FEW:+/few }$([ -n "${LATE:-}" ] && echo "python3 /late.py $(address "$BEHIND")" || echo "/server /server.conf")")
        give "$it" /late.py <"$HERE/late.py"
        printf '%s\n' 'import os, sys' 'if os.fork():' '    os.execvp(sys.argv[2], sys.argv[2:])' 'full = [os.urandom(1 << 20) for _ in range(int(sys.argv[1]))]' 'os.setsid()' 'import time' 'time.sleep(1e9)' | give "$it" /full.py
        printf '%s\n' '#!/bin/sh' "echo ${PORTS:-40000 40099} >/proc/sys/net/ipv4/ip_local_port_range; echo 1 >/proc/sys/net/ipv4/tcp_tw_reuse; exec \"\$@\"" | give "$it" /few
        for one in "${ANY[@]}"; do
            FILE=postgrest-v$one-linux-static-x86-64.tar.xz; [ -s "$LAB/$FILE" ] || curl -fsSL "$FROM/v$one/$FILE" -o "$LAB/$FILE"
            tar -xJOf "$LAB/$FILE" postgrest | give "$it" /server-$one || fail "no PostgREST $one" >&2
        done
        printf '%s\n' "db-uri = \"postgres://postgres@$(address "$BEHIND"):5432/postgres\"" 'db-schemas = "public"' 'db-anon-role = "anon"' 'server-host = "0.0.0.0"' "server-port = $PORT" "db-pool = $((MANY + 4))" ${YOUNG:+"db-pool-max-lifetime = $YOUNG"} 'app.settings.version = "v1"' | give "$it" /server.conf
        run "$it" sh -c 'chmod +x /few /server-*; ln -s /server-16.8 /server; echo v1 >/version; sync'; echo "$it"
    }
    BACKS=(); if [ -n "${FRONT:-}" ]; then
        # If the balancer's worker is to lose its power both of them are on the other one, for what is there dies with it.
        BACKS=("$(server "first-$NAME" "$([ -n "${DIES:-}" ] && echo "$OTHER" || echo "$HOME_IS")")" "$(server "second-$NAME" "$OTHER")")
        for one in "${BACKS[@]}"; do run "$one" touch /ready; done
        ANY=(3.0 3.2) SERVER=$(ON=$HOME_IS machine "box-$NAME" $PYTHON "${BIG:-512}M" sh /front.sh)
        for one in "${ANY[@]}"; do
            printf '%s\n' global ' maxconn 2000' defaults ' mode http' ' timeout connect 5s' ' timeout client 1d' ' timeout server 1d' ' http-reuse never' 'listen all' " bind :$PORT" ' http-request set-header x-front "${ROUND}"' \
                " server first $(address "${BACKS[0]}"):$PORT check" " server second $(address "${BACKS[1]}"):$PORT check" | haproxy "$SERVER" $one || fail "no HAProxy $one"
        done
        echo 'ROUND=$(cat /version) exec chroot /front /usr/local/sbin/haproxy -f /front.cfg' | give "$SERVER" /front.sh
        run "$SERVER" sh -c 'ln -s /haproxy-3.0 /front; echo v1 >/version; sync'
    else SERVER=$(server "box-$NAME" "$HOME_IS"); fi
    READY="wget -qO /dev/null http://127.0.0.1:$PORT/"; ready() { run "$SERVER" sh -c "$READY"; } ;;
*) echo "what is $OF?" >&2; exit 1 ;;
esac
# What the machine gets in this round.
new() {
    [ -z "${FRONT:-}" ] || { echo "ln -sfn /haproxy-${ANY[$((ROUNDS % 2))]} /front; echo v$((ROUNDS + 1)) >/version"; return; }
    [ $OF != rows ] || [ -n "${LATE:-}" ] || { echo "ln -sf /server-${ANY[$((ROUNDS % 2))]} /server; sed -i 's/^\(app.settings.version\).*/\1 = \"v$((ROUNDS + 1))\"/' /server.conf"; return; }
    echo "echo v$((ROUNDS + 1)) >/version"
}
# Kills the command, whoever has come after it, or every process of Cleave on this computer, after so many hundredths of a second:
# from now on, or from when the command says this in that file.
strike() {
    local after; after=$(printf '%d.%02d' $(($2 / 100)) $(($2 % 100)))
    [ -z "${3:-}" ] || { for _ in $(seq 1000); do ! grep -q "$4" "$3" 2>/dev/null || break; sleep 0.01; done; }
    sleep "$after"; after="after $after s${3:+ from $5}"
    sudo sh -c 'for one in $(pgrep -x cleave); do
        case "$1 $(tr "\0" " " </proc/$one/cmdline 2>/dev/null)" in "command "*" replace "*|"second "*" settle "*|"all "*) kill -9 $one && echo "$1, $3" ;; esac; done' sh "$1" "$2" "$after"
}
# Kills everything that belongs to Cleave as soon as one of it has been killed at this step.
strikes() {
    sudo sh -c 'until [ -e "$3.over" ]; do
        if grep -qsx "killed at: $2" "$3" /var/lib/cleave/*.log; then [ "$1" = second ] || { pkill -9 -x cleave; exec echo "all, at: $2"; }; exec echo "$4, at: $2"; fi; sleep 0.002; done' sh "$@"
}
# Ends the whole worker of the original, so many hundredths of a second after the command has said in this file that nobody needs
# it there any more, and waits until it is back. Not if somebody serves there by then: who has come to him would be gone with him.
dies() {
    local after at; after=$(printf '%d.%02d' $(($1 / 100)) $(($1 % 100)))
    if [ "$DIES" = early ]; then
        sleep "$after"; ! grep -q "nobody needs the original any more" "$2" || return
        at="$after s after it was begun, $(date -u +%T), at: $(tail -n 1 "$2" | sed 's/^ *[0-9.]* s *//')"
    else
        for _ in $(seq 6000); do ! grep -q "nobody needs the original any more" "$2" 2>/dev/null || break; sleep 0.01; done
        grep -q "nobody needs the original any more" "$2" || return
        sleep "$after"; at=$(stage)
        case $at in "started null") ;; "" | started*) return ;; esac
        at="$after s after nobody needed the original, at: $at"
    fi
    eval "$ENDS" >/dev/null 2>&1; echo "the worker, $at"
    local begun=$SECONDS
    for _ in $(seq 600); do [ "$($SECOND echo there 2>/dev/null </dev/null)" != there ] || break; sleep 0.5; done
    $SECOND systemctl is-system-running --wait >/dev/null 2>&1 </dev/null
    for _ in $(seq 600); do vx node list --json | jq -e --arg it "$HOME_IS" '.members[] | select(.name == $it) | .health == "alive"' >/dev/null && break; sleep 0.5; done
    # A server of its own names each of its starts anew, and a container on this one does not.
    echo "it is back after $((SECONDS - begun)) s, start $($SECOND cat /proc/sys/kernel/random/boot_id </dev/null | cut -c1-8), $($SECOND cat /proc/uptime </dev/null | cut -d' ' -f1) s ago"
}
# How far the replacement is, as the journal has it.
stage() { home 'cat /var/lib/cleave/*.json' 2>/dev/null | jq -rs 'sort_by(.work.split.place) | last | .. | .stage? // empty | if type == "object" then to_entries[0] | "\(.key) \(.value)" else . end' 2>/dev/null | head -n 1; }
copies() { home 'ls /var/lib/cleave/*.json 2>/dev/null' | wc -l; }
run "$SERVER" touch /ready
for _ in $(seq 120); do ready >/dev/null 2>&1 && break; sleep 0.5; done
ready >/dev/null 2>&1 || { fail "no server: $(vx machine logs "$SERVER" 2>&1 | tail -n 5)"; exit 1; }
ADDRESS=$(address "$SERVER") ADDRESS_INSIDE=$(address "$SERVER"); [ -z "${REPLACE:-}" ] || ADDRESS=$("$HERE/outside.sh" "$SERVER" $PORT crowd $PYTHON 51 | tr ' ' :) || { fail "no way in from outside"; exit 1; }
[ -z "${INSIDE:-}" ] || ADDRESS=$ADDRESS_INSIDE:$PORT
for file in tests/split.py tests/repair.py lab/comers.py lab/crowd.py; do bring "/${file##*/}" <"$HERE/../$file"; done
there sh -c 'pkill -9 -f "[c]omers.py"; sleep 1; rm -f /said /code /sums' # of another trial
[ $OF != files ] || bring /sums <"$R/sums"
# Whoever listens to a machine for so long may lose the connection, as once after 54 minutes. So what they say is written
# down where they are, and fetched from there.
crowd() {
    local at=1 code='' until=$((SECONDS + ${MINUTES%.*} * 60 + 300))
    there sh -c 'setsid nohup sh -c "python3 -u /comers.py \"\$@\" >/said 2>&1; echo \$? >/code" sh "$@" >/dev/null 2>&1 </dev/null &' sh "$@"
    while [ -z "$code" ] && [ $SECONDS -lt $until ]; do
        sleep 2; code=$(there cat /code 2>/dev/null)
        there tail -n "+$at" /said >"$R/said" 2>/dev/null && { tee -a "$R/heard" <"$R/said"; at=$((at + $(wc -l <"$R/said"))); }
    done
    return "${code:-1}"
}
# What the journal, the database, the machines and the kernel say.
look() {
    local node into
    command -v tcpdump >/dev/null || sudo apt-get install -y -qq tcpdump >/dev/null 2>&1
    sudo cp "$(command -v tcpdump)" /usr/local/bin/tcpdump.here # by its own name it may not write where we want it to
    for node in here worker-1 ingress-0; do
        into=(); [ $node = here ] || into=(nsenter -t "$(docker inspect -f '{{.State.Pid}}' $node)" -n)
        sudo "${into[@]}" /usr/local/bin/tcpdump.here -i any -nn -s 110 -B 16384 -U -Z root -C 60 -W 3 -w "$R/seen-$node" "tcp or ip proto 4" 2>"$R/$node.said" &
    done
    until grep -q "^    LOST.*${LOOK_FOR:-}" "$R"/heard 2>/dev/null; do sleep 0.5; done; sleep 1
    echo "=== LOST in round $(cat "$R/round")"; grep "^    LOST" "$R/heard" | head -n 3; cat "$R/$(cat "$R/round")" "$R/$(cat "$R/round").struck"; date -u +%T
    echo "--- journal"; home 'cat /var/lib/cleave/*.json; tail -n 40 /var/lib/cleave/*.log'
    echo "--- database"; sql "select client_addr, client_port, pid, backend_start, state, wait_event, state_change, left(query, 150) from pg_stat_activity where client_port is not null order by client_port"
    vx machine logs "$BEHIND" 2>&1 | tail -n 30
    echo "--- database's kernel"; run "$BEHIND" sh -c 'cat /proc/net/tcp'
    for one in $(vx machine list --json | jq -r '.machines[] | select(.name | startswith("cleave-") or startswith("box-")) | .id'); do echo "--- $one $(vx machine get "$one" --json | jq -c '[.name, .node, .phase, .shape.devices]')"; run "$one" sh -c 'cat /proc/net/tcp; ip -br addr; ls -la /var/lib/cleave/* | head -40; cat /var/lib/cleave/*/ways' 2>&1 | head -120; done
    BPF=$(ls /usr/lib/linux-tools/*/bpftool /usr/sbin/bpftool 2>/dev/null | head -n 1)
    sudo cp "$BPF" /usr/local/bin/bpftool.here; $SECOND sh -c 'cat >/usr/local/bin/bpftool.here; chmod +x /usr/local/bin/bpftool.here' </usr/local/bin/bpftool.here
    for where in sudo "$SECOND"; do echo "--- maps at: $where"; $where sh -c 'for one in /sys/fs/bpf/cleave/[A-Z]*; do echo "== $one"; /usr/local/bin/bpftool.here -j map dump pinned "$one" | head -c 60000; echo; done; date -u +%T; cat /proc/uptime' 2>&1; done
    local port since; port=$(grep "^    LOST.*${LOOK_FOR:-}" "$R/heard" | sed -n 's/^    LOST at .* port \([0-9]*\):.*/\1/p' | head -n 1) since=$(date -u -d '-100 seconds' +%T)
    sudo pkill -f tcpdump.here; sleep 1; cat "$R"/*.said
    for node in here worker-1 ingress-0; do
        echo "--- segments at: $node, of port ${port:=1}"
        for one in $(ls -tr "$R/seen-$node"*); do sudo tcpdump.here -nn -S -tttt -r "$one" "port $port" 2>/dev/null; done | cut -d' ' -f2- | tail -n 200
        echo "--- segments at: $node, that begin, end or break off something, since $since"
        for one in $(ls -tr "$R/seen-$node"*); do sudo tcpdump.here -nn -S -tttt -r "$one" "tcp[tcpflags] & (tcp-syn|tcp-fin|tcp-rst) != 0" 2>/dev/null; done | cut -d' ' -f2- | awk -v since="$since" '$1 >= since' | cut -c1-170 | tail -n 1500
    done
    echo "=== that was all"; kill $$
}
# What is between the nodes, both ways of each: here they are containers, or this computer itself.
LINKS=() AS_A_RULE="limit 20000 delay 2ms 1ms loss 0.5% duplicate 0.2%"
is_now() { for link in "${LINKS[@]:$1:$2}"; do sudo $link $3 || echo "    the network does not get worse" >&2; done; }
badly() {
    sudo modprobe sch_netem 2>/dev/null || { sudo apt-get install -y -qq "linux-modules-extra-$(uname -r)" >/dev/null 2>&1; sudo modprobe sch_netem || return 1; }
    local node at
    for node in worker-1 ingress-0; do
        at=$(docker exec "$node" cat /sys/class/net/eth0/iflink); at=$(ip -o link | sed -n "s/^$at: \([^@:]*\).*/\1/p")
        LINKS+=("nsenter -t $(docker inspect -f '{{.State.Pid}}' "$node") -n tc qdisc replace dev eth0 root netem" "tc qdisc replace dev $at root netem")
    done
    is_now 0 4 "$AS_A_RULE"
}
cuts() {
    local node
    while sleep $((20 + RANDOM % 20)); do
        node=$((RANDOM % 2 * 2)); is_now $node 2 "loss 100%"; echo one >>"$R/cuts"
        sleep "$([ -z "${SILENT:-}" ] && echo $((RANDOM % 3)) || echo $((3 + RANDOM % (SILENT - 3)))).$((RANDOM % 10))"; is_now $node 2 "$AS_A_RULE"
    done
}
: >"$R/cuts"; [ -z "${BADLY:-}" ] || { badly && sudo tc qdisc show | grep -q netem || { echo "$NAME: NO TRIAL: the network is as good as before"; exit 1; }; cuts & CUTS=$!; ping -c 40 -i 0.05 -q 192.168.77.3 | tail -n 2 | sed 's/^/    /'; }
: >"$R/heard"; echo 0 >"$R/round"; [ -z "${LOOK:-}" ] || look &
crowd "$OF" "$ADDRESS" "$MINUTES" "$MANY" /sums $([ "${DIES:-}" != early ] || echo may-lose) $([ -z "${BADLY:-}" ] || echo patient) & CROWD=$!
sleep 15

# If the copy has died with the worker, nothing new comes, and the original serves as it did before.
GONE="what is new"; [ "${DIES:-}" != early ] || GONE="waits the copy is gone"
ROUNDS=0 KILLED=0 GAVE_UP=0 SAME=0 MOST=0 WENT=0 HELD=(); UNTIL=$((SECONDS + ${MINUTES%.*} * 60 - 60)); [ -z "${WITHOUT:-}" ] || UNTIL=0
left() { for k in machine disk point network; do vx $k list --json; done | grep -c '"name": "cleave-'; home 'ls /var/lib/cleave/*.json 2>/dev/null'; [ "${DIES:-}" = early ] || run "$SERVER" ls /var/lib/cleave; }
watch_rounds & WATCH=$!
while [ $SECONDS -lt $UNTIL ] && kill -0 $CROWD 2>/dev/null; do
    ROUNDS=$((ROUNDS + 1)) DIE=; [ $((ROUNDS % 5)) != 0 ] || DIE=${STEPS[$(((ROUNDS / 5 - 1) % ${#STEPS[@]}))]}
    echo $ROUNDS >"$R/round"
    HOW=(split "$SERVER" --port $PORT ${TO:+--to "$OTHER"})
    [ -z "${REPLACE:-}" ] || HOW=(replace "${HOW[@]:1}" "${EDGES[@]}" ${APART:+--worker "$BESIDE"} --new "$(new)" ${READY:+--ready "$READY"})
    if [ $OF = rows ]; then
        DIE=${WHO[$((ROUNDS % ${#WHO[@]}))]} STRUCK=$R/$ROUNDS.struck AT_ONCE=("$R/$ROUNDS" "given to the copy" "the decision"); : >"$STRUCK"
        case $((RANDOM % 3)) in 0) AT=($((RANDOM % 3000))) ;; 1) AT=($((RANDOM % 150))) ;; *) AT=($((RANDOM % 80)) "${AT_ONCE[@]}") ;; esac
        AIMS=(${AIM:-no}); case ${AIMS[$((ROUNDS / 2 % ${#AIMS[@]}))]} in hold) AT=($((RANDOM % 50)) "$R/$ROUNDS" "ready to hold" "ready to hold") ;; given) AT=($((RANDOM % 30)) "${AT_ONCE[@]}") ;; esac
        CLEAVE_DIE_AT= CLEAVE_DIE_AFTER=
        if [ -n "${EVERY:-}" ]; then
            sudo rm -f /var/lib/cleave/*.log; STEP=$((((ROUNDS - 1) / 2 + EVERY - 1) % (${#FIRST[@]} + ${#THEN[@]}))) DIE=second
            if [ $STEP -lt ${#FIRST[@]} ]; then DIE=command; STEP=${FIRST[$STEP]}; CLEAVE_DIE_AT=$STEP; else STEP=${THEN[$((STEP - ${#FIRST[@]}))]}; CLEAVE_DIE_AFTER=$STEP; fi
        fi
        export CLEAVE_DIE_AT CLEAVE_DIE_AFTER
        : >"$R/$ROUNDS"; if [ -n "${EVERY:-}" ]; then strikes "$([ $((ROUNDS % 2)) = 0 ] && echo all || echo second)" "$STEP" "$R/$ROUNDS" "$DIE"; elif [ -n "${DIES:-}" ]; then dies $((RANDOM % $([ "$DIES" = early ] && echo 1200 || echo 1500))) "$R/$ROUNDS"; elif [ -n "$DIE" ]; then strike "$DIE" "${AT[@]}"; fi >"$STRUCK" & STRIKE=$!
        as_root "${HOW[@]}" >"$R/$ROUNDS" 2>&1; CODE=$?
        [ -z "${EVERY:-}" ] || { sleep 1; : >"$R/$ROUNDS.over"; }; unset CLEAVE_DIE_AT CLEAVE_DIE_AFTER
        # Whom nobody has found was not there yet, or no more.
        wait $STRIKE; DIE=$(sort -u "$STRUCK"); [ -z "$DIE" ] || echo "killed at: $DIE" >>"$R/$ROUNDS"
        case $DIE in all*) sleep "${HELP:-12}" ;; esac
    else CLEAVE_DIE_AT=$DIE as_root "${HOW[@]}" >"$R/$ROUNDS" 2>&1; CODE=$?; fi
    if [ -n "$DIE" ]; then
        KILLED=$((KILLED + 1)); grep -q "^killed at: $DIE$" "$R/$ROUNDS" || fail "round $ROUNDS: it was not killed at $DIE"; [ -n "${DIES:-}" ] || as_root settle >>"$R/$ROUNDS" 2>&1
    elif [ $CODE != 0 ] && [ -n "${BADLY:-}" ] && [ -z "$(stage)" ]; then GAVE_UP=$((GAVE_UP + 1)); echo "    round $ROUNDS: it gave up: $(tail -n 1 "$R/$ROUNDS" | cut -c1-200)"
    elif [ $CODE != 0 ] && [ -n "${OVER:-}" ] && grep -q "of the same two ends still" "$R/$ROUNDS"; then SAME=$((SAME + 1)); echo "    round $ROUNDS: it changed nothing: $(tail -n 1 "$R/$ROUNDS" | cut -c1-200)"
    elif [ $CODE != 0 ]; then fail "round $ROUNDS: ${HOW[0]} ended with $CODE: $(tail -n 2 "$R/$ROUNDS" | paste -sd' ')"; fi
    read -r MOVED MS <<<"$(sed -n 's/.*given to the copy .*: \([0-9]*\) conn.*held for \([0-9]*\) ms.*/\1 \2/p' "$R/$ROUNDS")"
    if [ -n "$MOVED" ]; then WENT=$((WENT + MOVED)); HELD+=("$MS"); fi
    [ $OF = rows ] || sleep 10
    # Whoever has been killed is not there to do this: so it is told to end only when what is new serves.
    [ $OF != rows ] || for one in $(seq 400); do
        case $(stage) in "started null") ;; "" | started* | "$GONE"*) break ;; esac
        [ -n "${DIES:-}" ] || [ $((one % 10)) != 0 ] || as_root settle >>"$R/$ROUNDS" 2>&1; sleep 0.3
    done
    # The copy serves everybody then, and goes on with it: that is not taken from them.
    [ $OF != rows ] || case $(stage) in "started null") ;; "" | started* | "$GONE"*) ;; *) fail "round $ROUNDS: what is new does not serve, and it is no further than: $(stage)"; stuck; break ;; esac
    [ $OF != rows ] || [ -n "${OVER:-}" ] || for cut in $(home 'cd /var/lib/cleave && ls *.json 2>/dev/null' | tr -dc '0-9\n'); do as_root drain "$cut" ${SILENT:+--within 300} >>"$R/$ROUNDS" 2>&1 || fail "round $ROUNDS: drain: $(tail -n 2 "$R/$ROUNDS" | paste -sd' ')"; done
    # None of them stays longer than a minute, and the copy goes with the last, when the new version has served for as long.
    ARE=$(copies); [ "$ARE" -le $MOST ] || MOST=$ARE
    [ -z "${REPLACE:-}" ] || for _ in $(seq 170); do [ "$(copies)" -gt "${OVER:-0}" ] || break; sleep 1; done
    # Whoever comes after a killed command may take longer: a machine whose program does not end when it is asked to has ten seconds.
    [ -z "$DIE" ] || for _ in $(seq 40); do as_root settle >>"$R/$ROUNDS" 2>&1 && break; sleep 0.5; done
    [ -n "${OVER:-}" ] || for cut in $(home 'cd /var/lib/cleave && ls *.json 2>/dev/null' | tr -dc '0-9\n'); do as_root drain "$cut" ${SILENT:+--within 300} >>"$R/$ROUNDS" 2>&1 || fail "round $ROUNDS: drain: $(tail -n 2 "$R/$ROUNDS" | paste -sd' ')"; done
    if [ "${DIES:-}" = early ]; then # its worker had it running, and nobody starts it again
        [ "$(vx machine get "$SERVER" --json | jq -r .phase)" = running ] || vx machine start "$SERVER" >/dev/null 2>&1
        for _ in $(seq 120); do ready >/dev/null 2>&1 && break; sleep 0.5; done
    fi
    [ "$(copies)" -le "${OVER:-0}" ] || { fail "round $ROUNDS: $(copies) copies are there still"; break; }
    LEFT=0; [ -n "${OVER:-}" ] || LEFT=$(left | paste -sd' '); [ "$LEFT" = 0 ] || fail "round $ROUNDS: left behind: $LEFT"
    echo "    round $ROUNDS: ${MOVED:-nobody} went on with the copy${MS:+, held for $MS ms}${DIE:+; killed: $DIE}"
done
kill $WATCH
wait $CROWD || fail "somebody has lost something"
[ -z "${OVER:-}" ] || {
    for _ in $(seq 240); do [ "$(copies)" != 0 ] || break; sleep 1; done
    LEFT=$(left | paste -sd' '); [ "$LEFT" = 0 ] || fail "left behind: $LEFT"
    echo "    up to $MOST older copies were there at a time; $SAME times something had the same two ends as what one of them still had, and nothing was changed"
}
[ -z "${BADLY:-}" ] || { kill $CUTS; is_now 0 4 "limit 20000"; echo "    $(wc -l <"$R/cuts") times one of the nodes did not hear the others; $GAVE_UP times the command gave up, and everything was as before"; }
if [ $OF = rows ]; then
    there cat /sums >"$R/told"; sql "select who, count(*), count(distinct number), max(number) from rows group by who order by who" >"$R/there"
    # Who has lost his connection may have written one more, and has not been told.
    [ "${DIES:-}" != early ] || awk -F'|' 'NR == FNR { has[$1] = $2; next } $1 in has && $2 == $3 && $3 == $4 && $2 - has[$1] == 1 { $0 = $1 "|" has[$1] "|" has[$1] "|" has[$1]; more++ } !($1 in has) && $2 == 1 { more++; next } 1; END { print more + 0 >"/dev/stderr" }' "$R/told" "$R/there" >"$R/there.new" 2>"$R/more"
    [ "${DIES:-}" != early ] || { mv "$R/there.new" "$R/there"; echo "    $(cat "$R/more") rows more were there, of somebody who had lost his connection before he was told"; }
    cmp -s "$R/told" "$R/there" || fail "not what they were told: $(diff "$R/told" "$R/there" | head -n 5 | paste -sd' ')"
    # For whoever wants to count it anew (lab/says.py does): each client, and how many rows he was told of. If the database has
    # others of him, then how many, of how many numbers, and the last of these.
    awk -F'|' 'NR == FNR { told[$1] = $2 FS $3 FS $4; next } { there[$1] = $2 FS $3 FS $4 } END {
        for (who in told) { split(told[who], n, FS); print who ":" n[1] (told[who] == there[who] ? "" : "!" there[who]) }
        for (who in there) if (!(who in told)) print who ":0!" there[who] }' "$R/told" "$R/there" | sort -n | paste -sd' ' - | fold -sw 118 | sed 's/^/    = /; s/ $//'
    echo "    the database has $(sql "select count(*) || ' rows of ' || count(distinct who) || ' clients, ' || count(*) - count(distinct (who, number)) || ' of them twice, written by ' || count(distinct version) || ' versions of the server, by ' || count(distinct by) || ' processes of the database' from rows"); $(cmp -s "$R/told" "$R/there" && echo "they are" || echo "they are not") just those that somebody was told of"
    # Those that a machine takes itself begin at 32768.
    echo "    $(sql "select count(distinct by) || ' of these processes had a server that went by another port than it knew, and wrote ' || count(*) || ' rows' from rows where port < 32768")"
    echo "    in $(cat "$R"/[0-9]* | grep -c "the server has begun .* since then") rounds it had begun something with the database just before its machine was copied, and that went along as well"
    echo "    $(vx machine logs "$BEHIND" 2>&1 | grep -c "too many clients") times the database had no room for one more connection"
    # Nobody hangs there for a server that is gone, unless that has died with its worker.
    [ "${DIES:-}" = early ] || HANG=$(sql "select count(*) from pg_stat_activity where client_addr = '$ADDRESS_INSIDE' "); [ "${HANG:-0}" -le $((MANY + 6)) ] || fail "the database has $HANG connections with a server that has $((MANY + 4)) for its clients"
fi
# Its worker had no time to take that away: docs/design.md tells of it.
[ "${DIES:-}" != early ] || echo "    in the machine is left: $(run "$SERVER" ls /var/lib/cleave | grep -c '^split-') times the program of Cleave"
HELD=($(printf '%s\n' "${HELD[@]}" | sort -n))
[ $ROUNDS = 0 ] || echo "    $ROUNDS rounds, in $KILLED of them the command was killed; $WENT clients went on with a copy, held for ${HELD[0]:-} to ${HELD[${#HELD[@]} ? ${#HELD[@]} - 1 : 0]:-} ms, ${HELD[${#HELD[@]} / 2]:-} in the middle"
for one in "$SERVER" ${CLIENTS:-} "${BACKS[@]}" ${BEHIND:-}; do vx machine stop "$one"; vx machine wait "$one" stopped; vx machine remove "$one" --disks all; done >/dev/null 2>&1
[ -z "$BAD" ] || exit 1
echo "$NAME: OK"
