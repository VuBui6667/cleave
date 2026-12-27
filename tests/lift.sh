#!/usr/bin/env bash
# `cleave lift`, all of it, with a real PostgreSQL and without Virtax.
#
# A set of namespaces plays the machine, and PostgreSQL runs in it. Memory
# cannot be copied here: a copy is a tap and an address, and says of the session
# what the test wants to hear. What it would do in earnest is asked in
# backend.sh; that a connection goes on is shown in valve.py, and in lab/, where
# there is a Virtax.
#
#     sudo tests/lift.sh [PROGRAM [WORLD]]
#
# Every world is one thing that may happen, and they run at the same time.
set -euo pipefail
ME=$(realpath "$0") HERE=$(dirname "$(realpath "$0")")
[ "${1:-}" = play ] || CLEAVE=$(realpath "${1:-$HERE/../target/x86_64-unknown-linux-musl/release/cleave}")
BIN=${PGBIN:-$(printf "%s\n" /usr/lib/postgresql/*/bin | sort -V | tail -n 1)}

is() { # what, what it is, what it shall be
    if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "BAD  $1: '$2', not '$3'"; BAD=1; fi
}
has() { # what, a text, what is in it
    if [[ "$2" == *"$3"* ]]; then echo "ok   $1"; else echo "BAD  $1: no '$3' in '$2'"; BAD=1; fi
}
inside() { # the machine, a command
    nsenter --target "$(cat "$PLAY/machine")" --mount --net -- env PGHOST="$T" "$@"
}

# --- what the played vx wants of the machines: mch_0 is the one that there is

play() {
    local what=$1 id=$2 tap; shift 2
    case $what:$id in
    exec:mch_0) inside "$@" <"$PLAY_INPUT" ;;
    exec:*)
        case " $* " in
        *" receive "*)
            [ ! -e "$PLAY/not-received" ] || { cat "$PLAY/not-received" >&2; return 1; }
            if [ -e "$PLAY/another-tap" ]; then # of the same name
                rm "$PLAY/another-tap"; tap=$("$CLEAVE" tap "$id")
                ip link del "$tap"; ip link add "$tap" type veth peer name peer; ip link set "$tap" master wire up
            fi
            begins received ;;
        *" has "*) # the connections that nobody has hung up
            if [ -e "$PLAY/says-nothing" ]; then rm "$PLAY/says-nothing"; return; fi
            until [ "$1" = has ]; do shift; done
            one=$(for one in "${@:2}"; do [ -e "$PLAY/hung-up" ] || [ -e "$PLAY/hung-up-$one" ] || echo "$one"; done | xargs)
            echo "${one:-none}" ;;
        esac ;;
    capture:*) # at the second one the connection is held
        [ ! -e "$PLAY/captured" ] || begins held
        touch "$PLAY/captured" ;;
    create:*)
        tap=$("$CLEAVE" tap "$id")
        ip netns add "$id"; ip netns exec "$id" sh -c 'cd /proc/sys/net/ipv6/conf/default && echo 1 >disable_ipv6' 2>/dev/null || :
        ip -n "$id" link add eth0 type veth peer name "$tap" netns "/proc/$$/ns/net" # and it says nothing by itself
        ip link set "$tap" master wire up; ip -n "$id" link set eth0 up
        if [ -s "$PLAY/speaks" ]; then # before there is a fence
            sed -i 1d "$PLAY/speaks"; ip -n "$id" addr add "$1/24" dev eth0; ip netns exec "$id" bash -c ': </dev/tcp/10.9.0.1/9' 2>/dev/null || :
        fi ;;
    remove:mch_*) ip netns del "$id" 2>/dev/null || : ;; # it may never have come to be
    esac
}
begins() { # from now on what is called so disturbs the played vx
    for one in "$PLAY/$1"-*; do [ ! -e "$one" ] || mv "$one" "$PLAY/${one##*/"$1"-}"; done
}
if [ "${1:-}" = play ]; then shift; play "$@"; exit; fi

# --- the machine, and who comes to it

server() {
    export PLAY=$T/play PLAY_TEST=$ME CLEAVE_VX=$HERE/vx.py CLEAVE; mkdir "$PLAY"
    echo '{"made": 0, "machine": {"mch_0": {"name": "db", "address": "10.9.0.2", "on": "worker-0", "phase": "running"}},
        "disk": {}, "point": {}, "network": {}}' >"$PLAY/state"
    ip link add wire type bridge; ip link set wire up; ip addr add 10.9.0.1/24 dev wire
    unshare --net --mount --propagation private sh -c 'mount -t tmpfs none /var/lib/cleave; exec sleep infinity' &
    until [ "$(cat "/proc/$!/comm")" = sleep ]; do sleep 0.01; done; echo $! >"$PLAY/machine"
    ip link add "$("$CLEAVE" tap mch_0)" type veth peer name eth0 netns $!
    ip link set "$("$CLEAVE" tap mch_0)" master wire up
    inside ip link set lo up; inside ip link set eth0 address 02:00:0a:09:00:02 up; inside ip addr add 10.9.0.2/24 dev eth0
    inside sh -c 'echo 1 >/proc/sys/net/ipv4/conf/all/arp_announce'
    chmod 755 "$T"; cp -a "$BASE/data" "$T/data"; chown postgres "$T"
    inside runuser -u postgres -- "$BIN/pg_ctl" -D "$T/data" -l "$T/log" -w -o "-k $T -c listen_addresses=*" start >/dev/null
}
sql() { psql -h "$T" -U postgres -XAtqc "$1" 2>&1; } # beside the machine's network
of() { sql "select $2 from pg_stat_activity where application_name = '$1'"; }
client() { # its name, and the server's: from outside unless $FROM says otherwise, and spoken to with `ask`
    mkfifo "$T/$1.in"; touch "$T/$1.out"
    PGAPPNAME=$1 ${FROM:-} psql -h "${2:-10.9.0.2}" -U postgres -XAtq -v VERBOSITY=terse <"$T/$1.in" >>"$T/$1.out" 2>&1 &
    eval "exec {TO_$1}>'$T/$1.in'"
    ask "$1" "select" >/dev/null
}
ask() { # a client, a statement
    local to=TO_$1 before; before=$(wc -l <"$T/$1.out")
    cat <<<"$2;"$'\n\\echo --' >&"${!to}" # at once: psql may end after the first line
    for _ in $(seq 400); do
        ! tail -n "+$((before + 1))" "$T/$1.out" | grep -q -e '^--$' -e 'to server was lost$' || break
        sleep 0.05
    done
    tail -n "+$((before + 1))" "$T/$1.out" | sed '/^--$/d' | xargs
}
READS="begin read only; select count(*) from orders"
MORE="select count(*) from orders"
lift() { "$CLEAVE" lift db "$@"; }
said() { # waits until it is
    for _ in $(seq 1000); do ! grep -qs "$1" "$T/said" || return 0; sleep 0.02; done
    echo "BAD  it does not say '$1', but: $(cat "$T/said")"; exit 1
}

vx() { "$HERE/vx.py" "$@"; }
made() { vx "$1" list --json | jq -r '.[][].name' | sort | xargs; } # what there is of a kind, by name
settled() { # nobody is at it any more, and nothing is left of it
    for _ in $(seq 600); do compgen -G "/var/lib/cleave/*.json" >/dev/null || break; sleep 0.1; done
    cat /var/lib/cleave/*.log 2>/dev/null || :
    is "nothing is left of it" "$(ls /var/lib/cleave | grep -v '\.lock$')$(made machine)$(made disk)$(made point)$(made network)$("$CLEAVE" show 2>/dev/null | grep ^cut)" db
    is "nor in the machine" "$(inside ls /var/lib/cleave) $(inside ip -o -4 addr show lo | grep -c inet) $(inside cat /proc/sys/net/ipv4/conf/all/arp_announce)" " 1 1"
}

running() { # name: a client that is in the middle of a transaction
    client "$1"; ask "$1" "$READS" >/dev/null
}
leaves() { # name, further words: until the connection is given
    lift --app "$@" >"$T/said" 2>&1 & LIFT=$!
    said "given to the copy"
}
stays() { # name, why
    has "$1: nothing has changed" "$(cat "$T/said")" "Error: nothing has changed: the session stays where it was"
    has "and it is said why" "$(cat "$T/said")" "$2"
    is "it goes on" "$(ask "$1" "$MORE")" 3
}

world_whole() {
    echo "== it leaves"; server; client dump
    is "it reads, and a statement waits for it" "$(ask dump "$READS")" 3
    sql "alter table orders add note text" >"$T/alter" & ALTER=$!
    until [ "$(sql "select count(*) from pg_locks where not granted")" = 1 ]; do sleep 0.05; done
    local pid port; pid=$(of dump pid) port=$(of dump client_port)
    leaves dump; said "its locks are free"; wait $ALTER
    is "the statement is done" "$(sql "select count(note) from orders")" 0
    is "the original's run of the session has ended" "$(of dump pid)" ""
    is "the connection is the copy's" "$("$CLEAVE" show | head -2 | xargs)" "cut 1: owned by the copy 10.9.0.2:5432=10.9.0.1:$port"
    has "which was asked for this very session" "$(grep " receive " "$PLAY/calls" | sed 's/--patience [0-9]*/--patience N/')" "receive --user postgres --data $T/data --address 10.9.0.3 --patience N $pid,"
    is "which is on a network where nobody else is" "$(vx machine list --json | jq -r '.machines[] | .network // "the first"' | sed 's/_.*//' | xargs)" "the first net"
    is "and not on the first" "$(grep "machine create" "$PLAY/calls" | grep -c net_0)" 0
    "$CLEAVE" settle >"$T/settle" 2>&1 && is "nobody settles what goes on" "somebody does" "nobody does"
    has "nobody settles what goes on" "$(cat "$T/settle")" "somebody is at it"
    touch "$PLAY/hung-up"; wait $LIFT || is "it ends well" "it does not" "it does"
    has "it ends when the client has hung up" "$(tail -1 "$T/said")" "the copy is removed"
    is "all others in the copy have been told to end" "$(grep "mch_[1-9].* backend alone " "$PLAY/calls" | grep -c " $pid,")" 1
    settled
    is "whoever settles then hears where nothing is open" "$("$CLEAVE" settle 2>&1)" "nothing is open in /var/lib/cleave"
    is "and whoever is not root, where a lift is" "$(HOME=$T XDG_STATE_HOME='' setpriv --reuid 65534 --clear-groups "$CLEAVE" settle 2>&1 | tail -1)" \
        "what root has begun, as every \`lift\`, is settled by root: in /var/lib/cleave"
}

BEFORE=(journal ready held captured created fenced checked) AFTER=(given ended)
world_killed() {
    echo "== the command is killed at every step, while others are at it"; server; local killed=()
    for step in "${BEFORE[@]}" "${AFTER[@]}"; do running "$step"; done
    for step in "${BEFORE[@]}" "${AFTER[@]}"; do
        CLEAVE_DIE_AT=$step lift --app "$step" --patience 60 >"$T/$step.said" 2>&1 & killed+=($!)
    done
    wait "${killed[@]}" 2>/dev/null || :
    for step in "${BEFORE[@]}"; do
        has "$step: it is killed" "$(cat "$T/$step.said")" "killed at: $step"
        is "the session goes on in the original" "$(ask "$step" "$MORE")" 3
    done
    for step in "${AFTER[@]}"; do
        has "$step: it is killed" "$(cat "$T/$step.said")" "killed at: $step"
        for _ in $(seq 100); do [ "$(of "$step" pid)" != "" ] || break; sleep 0.1; done
        is "the session has ended in the original" "$(of "$step" pid)" ""
    done
    is "and goes on in the copy" "$("$CLEAVE" show | grep -c "owned by the copy")" 2
    touch "$PLAY/hung-up"; settled
    echo "== after all that it leaves as if nothing had been"
    rm "$PLAY/hung-up"; leaves held; touch "$PLAY/hung-up"; wait $LIFT || cat "$T/said"; settled
}

world_patience() {
    echo "== Virtax takes its time while the connection is held"; server; running dump
    echo 20 >"$PLAY/held-slow-point-wait"
    lift --app dump --patience 2 >"$T/said" 2>&1 & LIFT=$!
    said "nobody speaks"; local since=$SECONDS
    is "the client still gets its answer" "$(ask dump "$MORE")" 3
    is "in time" "$((SECONDS - since < 6))" 1
    wait $LIFT && is "the command gives up" "it does not" "it does"
    is "in time as well" "$((SECONDS - since < 10))" 1
    stays dump "the copy was not ready within 2 s"; settled
}

world_unheard() {
    echo "== while the connection is held nobody reads what the command says: a stopped terminal"; server; running dump
    mkfifo "$T/terminal"; exec 9<>"$T/terminal" # it takes the first two lines, and then no more
    python3 -c "import fcntl, os; fcntl.fcntl(9, fcntl.F_SETPIPE_SZ, 4096); os.write(9, bytes(4096 - 140))"
    lift --app dump --patience 2 >&9 2>"$T/said" & LIFT=$!
    until "$CLEAVE" show 2>/dev/null | grep -q "owned by nobody"; do sleep 0.02; done; local since=$SECONDS
    is "the client still gets its answer" "$(ask dump "$MORE")" 3
    is "in time" "$((SECONDS - since < 6))" 1
    is "the command had come so far, and waits" "$(tr -d '\0' <&9 2>/dev/null & sleep 0.5; kill $!)" ""
    wait $LIFT && is "it gives up when it goes on" "it does not" "it does"
    stays dump "the copy was not ready within 2 s"; settled
}

world_outage() {
    echo "== Virtax does not answer for a while, just after the decision"; server; running dump
    touch "$PLAY/received-outage"
    leaves dump; wait $LIFT && is "the command says that it is not over" "it does not" "it does"
    has "it is said how it stands" "$(cat "$T/said")" "Error: the session has left; cut 1 is not settled yet, and is tried again until it is"
    has "and that the original is not rid of it" "$(cat "$T/said")" "it still holds its locks there"
    sleep 2; mv "$PLAY/outage" "$PLAY/was-outage"
    for _ in $(seq 100); do [ "$(of dump pid)" != "" ] || break; sleep 0.1; done
    is "then it has ended in the original" "$(of dump pid)" ""
    has "and goes on in the copy" "$("$CLEAVE" show)" "owned by the copy"
    touch "$PLAY/outage"; sleep 2; mv "$PLAY/outage" "$PLAY/was-outage"
    touch "$PLAY/says-nothing"; while [ -e "$PLAY/says-nothing" ]; do sleep 0.05; done; sleep 1
    is "only a no is a no: the copy is still there" "$(made machine | wc -w)" 2
    touch "$PLAY/hung-up"; settled
    echo "== nor when the command is killed while the connection is held"; rm "$PLAY/hung-up" "$PLAY/captured"; running other
    echo 20 >"$PLAY/held-slow-point-wait"; "$CLEAVE" lift db --app other --patience 60 >"$T/said" 2>&1 & LIFT=$!
    said "nobody speaks"; touch "$PLAY/outage"; kill -9 $LIFT; wait $LIFT 2>/dev/null || :
    is "the client gets its answer" "$(ask other "$MORE")" 3
    has "whatever else is still to be done" "$("$CLEAVE" show)" "owned by the original"
    mv "$PLAY/outage" "$PLAY/was-outage"; settled
}

refused() { # name, why
    lift --app "$1" >"$T/said" 2>&1 && is "$1 is refused" "it is not" "it is"
    has "$1 is refused, and it is said why" "$(cat "$T/said")" "$2"
}
world_refused() {
    echo "== not every session may leave"; server
    refused nobody "no such session"
    client idle; refused idle "the session is in no transaction"
    client one; ask one "set application_name = 'two'" >/dev/null; ask one "$READS" >/dev/null; client two
    refused two "Error: backend $(sql "select max(pid) from pg_stat_activity where application_name = 'two'"): the session is in no transaction"
    lift --pid "$(of idle pid),999999" >"$T/said" 2>&1 && is "one that is not there is refused" "it is not" "it is"
    has "and it is said which" "$(cat "$T/said")" "Error: backend 999999: no such session"
    client writer; ask writer "begin; insert into orders values (4)" >/dev/null; refused writer "it has a transaction id"
    client locks; ask locks "begin read only; select pg_advisory_lock(1)" >/dev/null; refused locks "the session holds locks above ACCESS SHARE, 1 of them"
    client near "$T"; ask near "$READS" >/dev/null; refused near "the session comes from a local socket, not over IPv4"
    local tap; tap=$("$CLEAVE" tap mch_0); ip link set "$tap" down; ip link set "$tap" name away
    refused near "the machine runs on worker-0, and lift has to run there"; ip link set away name "$tap" up
    is "nobody has touched the machine" "$(inside ls /var/lib/cleave)$(grep -c " capture " "$PLAY/calls")" 0
    FROM=inside client itself 127.0.0.1; ask itself "$READS" >/dev/null; refused itself "the session comes from inside the machine"; stays itself ""
    FROM=inside client self; ask self "$READS" >/dev/null; refused self "the session comes from inside the machine"; stays self ""
    inside ip addr add 10.9.0.77/24 dev eth0; client other 10.9.0.77; ask other "$READS" >/dev/null
    refused other "PostgreSQL and the kernel do not agree on the session's connection"; stays other ""
    ip netns add box; ip -n box link add eth0 type veth peer name box netns "$(cat "$PLAY/machine")"
    inside ip addr add 172.30.0.1/24 dev box; inside ip link set box up
    ip -n box addr add 172.30.0.2/24 dev eth0; ip -n box link set eth0 up; ip -n box route add default via 172.30.0.1
    FROM="ip netns exec box" client boxed; ask boxed "$READS" >/dev/null; refused boxed "the session comes from inside the machine"; stays boxed ""
    client may; ask may "begin; $MORE" >/dev/null; refused may "the session's transaction is not READ ONLY"; stays may ""
    leads leader; refused leader "has exported its snapshot, and nobody reads by it yet"; stays leader ""
    settled
}

meanwhile() { # name, what it does, why it stays
    running "$1"; rm -f "$PLAY/captured"; echo 1.5 >"$PLAY/slow-machine-capture"
    lift --app "$1" >"$T/said" 2>&1 & LIFT=$!
    until [ -e "$PLAY/slow-machine-capture" ] && sleep 0.05 || grep -qs "look" "$PLAY/calls"; do sleep 0.05; done
    while [ -e "$PLAY/slow-machine-capture" ]; do sleep 0.02; done
    ask "$1" "$2" >/dev/null; wait $LIFT && is "$1 stays" "it does not" "it does"
    stays "$1" "the session has changed meanwhile"; has "namely" "$(cat "$T/said")" "$3"
}
world_meanwhile() {
    echo "== the session does something after it was looked at"; server
    meanwhile locks "select pg_advisory_lock(1)" "the session holds locks above ACCESS SHARE"
    meanwhile another "commit; begin read only; select 1" "it is in another transaction"
    meanwhile over "commit" "the session is in no transaction"
    echo "== the copy says no"; running dump
    echo "Error: the session has changed meanwhile: the session writes /tmp/dump" >"$PLAY/not-received"
    lift --app dump >"$T/said" 2>&1 && is "it stays" "it does not" "it does"
    stays dump "the session writes /tmp/dump"; settled
}

leads() { # name: exports its snapshot, whose name comes into $SNAPSHOT
    client "$1"; SNAPSHOT=$(ask "$1" "begin isolation level repeatable read, read only; select pg_export_snapshot(); lock table orders in access share mode")
}
reads() { # name: by it
    client "$1"; is "$1 reads by it" "$(ask "$1" "begin isolation level repeatable read, read only; set transaction snapshot '$SNAPSHOT'; $MORE")" 3
}
parallel() { # names: the first one leads. All have the name dump, as far as PostgreSQL knows
    local one; leads "$1"
    for one in "${@:2}"; do reads "$one"; done
    PIDS=$(sql "select string_agg(pid::text, ',' order by backend_start) from pg_stat_activity where application_name in ('$1'$(printf ", '%s'" "${@:2}"))")
    for one; do ask "$one" "set application_name = 'dump'" >/dev/null; done
}
world_parallel() {
    echo "== the sessions of a parallel dump leave together"; server; parallel first second third
    sql "alter table orders add note text" >"$T/alter" & ALTER=$!
    until [ "$(sql "select count(*) from pg_locks where not granted")" = 1 ]; do sleep 0.05; done
    local flows; flows=$(sql "select '10.9.0.2:5432=10.9.0.1:' || client_port from pg_stat_activity where application_name = 'dump' order by pid")
    leaves dump; said "their locks are free"; wait $ALTER
    has "it is said who" "$(cat "$T/said")" "backends ${PIDS//,/, }: read only, and may leave together"
    has "and that nobody speaks on any of them" "$(cat "$T/said")" "held: nobody speaks on their 3 connections"
    is "the statement is done" "$(sql "select count(note) from orders")" 0
    is "all their runs in the original have ended" "$(of dump pid)" ""
    is "their connections are the copy's, by one decision" "$("$CLEAVE" show | sed -n 1,4p | sort | xargs)" "$(sort <<<"$flows" | xargs) cut 1: owned by the copy"
    for one in $(head -2 <<<"$flows"); do touch "$PLAY/hung-up-$one"; done; sleep 2.5
    is "the copy stays for as long as one of them is there" "$(made machine | wc -w)" 2
    touch "$PLAY/hung-up-$(tail -n 1 <<<"$flows")"; wait $LIFT || is "it ends well" "it does not" "it does"
    has "it ends when all have hung up" "$(tail -n 2 "$T/said" | head -1)" "all clients have hung up"; settled
}
world_same_port() {
    echo "== a segment comes that begins a connection by the port of the one that has left"; server; running dump; leaves dump
    said "its locks are free"; is "the connection is the copy's" "$("$CLEAVE" show | grep -c " 10.9.0.2:5432=")" 1
    PORT=$("$CLEAVE" show | sed -n 's/.*=10.9.0.1://p')
    comes() { # which: 2 begins one, 4 breaks one off
        python3 -c "import socket, struct, sys
socket.socket(socket.AF_INET, socket.SOCK_RAW, socket.IPPROTO_TCP).sendto(
    struct.pack('!HHIIBBHHH', int(sys.argv[1]), 5432, 1, 0, 5 << 4, int(sys.argv[2]), 9999, 0, 0), ('10.9.0.2', 0))" "$PORT" "$1"
    }
    comes 2; sleep 3; is "it still is" "$("$CLEAVE" show | grep -c " 10.9.0.2:5432=")" 1
    is "and the command waits for it" "$(kill -0 $LIFT && echo yes)" yes
    echo "== the client has broken it off, and begins another one"; comes 4; comes 2
    wait $LIFT || is "it ends well" "it does not" "it does"
    has "for the client the old one is over, whatever the copy says" "$(cat "$T/said")" "the client has hung up"; settled
}
world_parallel_killed() {
    echo "== the command is killed before and after their sessions have left"; server; parallel first second
    CLEAVE_DIE_AT=checked lift --app dump --patience 60 >"$T/said" 2>&1 & wait $! 2>/dev/null || :
    has "it is killed" "$(cat "$T/said")" "killed at: checked"
    is "they go on in the original" "$(ask first "$MORE") $(ask second "$MORE")" "3 3"; settled
    CLEAVE_DIE_AT=given lift --app dump --patience 60 >"$T/said" 2>&1 & wait $! 2>/dev/null || :
    has "it is killed again" "$(cat "$T/said")" "killed at: given"
    for _ in $(seq 100); do [ "$(of dump pid)" != "" ] || break; sleep 0.1; done
    is "they have ended in the original" "$(of dump pid)" ""; touch "$PLAY/hung-up"; settled
}
world_parallel_one_by_one() {
    echo "== nobody is left behind who needs the locks of one that leaves"; server; parallel first second third
    lift --pid "${PIDS%,*}" >"$T/said" 2>&1 && is "they stay" "they do not" "they do"
    has "they stay, and it is said with whom they may leave" "$(cat "$T/said")" "they can only leave together, with --pid $PIDS"
    has "nothing has changed" "$(cat "$T/said")" "Error: nothing has changed: the sessions stay where they were"
    echo "== somebody else begins to read by their snapshot when they have been looked at"
    rm -f "$PLAY/calls"; echo 1.5 >"$PLAY/slow-machine-capture"; lift --app dump >"$T/said" 2>&1 & LIFT=$!
    until grep -qs " look " "$PLAY/calls"; do sleep 0.02; done; while [ -e "$PLAY/slow-machine-capture" ]; do sleep 0.02; done
    reads fourth; wait $LIFT && is "they stay" "they do not" "they do"
    has "they stay, and it is said why" "$(cat "$T/said")" "the sessions have changed meanwhile"
    has "namely" "$(cat "$T/said")" "$(of fourth pid) read at the same moment as backend ${PIDS%%,*}, as the sessions of a"
    is "they go on" "$(for one in first second third fourth; do ask $one "$MORE"; done | xargs)" "3 3 3 3"; settled
    echo "== and when they have left"; rm -f "$PLAY/captured"; ask fourth "set application_name = 'dump'" >/dev/null
    touch "$PLAY/received-outage"; leaves dump; wait $LIFT && is "the command says that it is not over" "it does not" "it does"
    has "it says so of all" "$(cat "$T/said")" "Error: the sessions have left; cut 1 is not settled yet, and is tried again until it is"
    has "and how it stands" "$(cat "$T/said")" "they still hold their locks there"
    reads fifth; local fifth; fifth=$(of fifth pid); mv "$PLAY/outage" "$PLAY/was-outage"
    until [ -z "$(of dump pid)" ]; do sleep 0.05; done
    is "it ends with them" "$(of fifth pid)" ""; is "and is told" "$(ask fifth "$MORE" | grep -o "terminating connection")" "terminating connection"
    until grep -qs "backend $fifth had just begun" /var/lib/cleave/1.log; do sleep 0.05; done; touch "$PLAY/hung-up"; settled
}

world_late() {
    echo "== the copy speaks before there is a fence"; server; running dump
    printf '1\n2\n3\n' >"$PLAY/speaks"
    lift --app dump >"$T/said" 2>&1 && is "it gives up" "it does not" "it does"
    stays dump "the fence was late three times"; settled
    echo 1 >"$PLAY/speaks"; leaves dump
    is "after one time there is another copy" "$(grep -c "the fence was late: another copy" "$T/said") $(made machine)" "1 $(made network) $(made network) db"
    touch "$PLAY/hung-up"; wait $LIFT || cat "$T/said"; settled
    echo "== the copy gets another card when the fence is up"; rm "$PLAY/hung-up"; running other; touch "$PLAY/another-tap"
    lift --app other >"$T/said" 2>&1 && is "it stays" "it does not" "it does"
    stays other "is another device than the one the fence is on"; settled
}

world_stubborn() {
    echo "== the original's run of the session does not end"; server; running dump
    local pid; pid=$(of dump pid); kill -STOP "$pid"
    leaves dump; said "does not end yet: it still holds its locks there"
    is "nothing else is said" "$(grep -c "its locks are free" "$T/said")" 0
    kill -CONT "$pid"; said "it has ended at the original now"; is "until it has" "$(of dump pid)" ""
    touch "$PLAY/hung-up"; wait $LIFT || cat "$T/said"; settled
    echo "== and the client hangs up before it has"; rm "$PLAY/hung-up"; running other; pid=$(of other pid); kill -STOP "$pid"
    leaves other; touch "$PLAY/hung-up"; wait $LIFT && is "the command says that it is not over" "it does not" "it does"
    has "and why" "$(tail -1 "$T/said")" "it still holds its locks there"
    kill -CONT "$pid"; settled; is "then it has ended" "$(of other pid)" ""
}

world_detach() {
    echo "== the command does not wait, and two leave at a time"; server; running one; running two
    local flow; flow=10.9.0.2:5432=10.9.0.1:$(of one client_port)
    for _ in $(seq 10); do
        rm -rf /sys/fs/bpf/cleave
        seq 8 | xargs -P 8 -I{} "$CLEAVE" guard "$("$CLEAVE" tap mch_0)" >"$T/said" 2>&1 || is "many can put the valve there at a time" "$(cat "$T/said")" ""
    done
    exec 8>>/var/lib/cleave/0.lock; flock 8 # somebody else is choosing a number
    lift --app one --detach >"$T/said" 2>&1 8>&- & LIFT=$!
    lift --app two --detach >"$T/two.said" 2>&1 8>&- & TWO=$!
    local gate; gate=$(stat -c %i /var/lib/cleave/0.lock)
    for _ in $(seq 100); do # until both wait for it, or have not waited
        [ "$(grep -c -- "-> FLOCK.*:$gate " /proc/locks)" = 2 ] || compgen -G "/var/lib/cleave/*.json" >/dev/null && break
        sleep 0.1
    done
    is "one at a time chooses its number" "$(compgen -G "/var/lib/cleave/*.json")" ""; exec 8>&-
    wait $TWO || cat "$T/two.said"; wait $LIFT || cat "$T/said"
    is "both are in a copy" "$("$CLEAVE" show | grep -c "owned by the copy")" 2
    touch "$PLAY/hung-up-$flow"; until [ "$(ls /var/lib/cleave/*.json | wc -l)" = 1 ]; do sleep 0.1; done
    is "the first is over: the address is still needed" "$(inside ip -o -4 addr show lo | grep -c inet)" 2
    touch "$PLAY/hung-up"; settled
}

world_copy_dies() {
    echo "== the copy dies while the session is there"; server; running dump
    leaves dump; said "its locks are free"
    vx machine stop "$(vx machine list --json | jq -r '.machines[] | select(.name != "db") | .id')"
    wait $LIFT || is "it ends" "it does not: $(cat "$T/said")" "it does"
    settled
}

world_terminal() {
    echo "== somebody kills the command and all that belongs to it"; server; running dump
    set -m; leaves dump; set +m; kill -KILL -- -$LIFT; wait $LIFT 2>/dev/null || :
    for _ in $(seq 100); do [ "$(of dump pid)" != "" ] || break; sleep 0.1; done
    is "somebody comes after it all the same" "$(of dump pid)" ""
    touch "$PLAY/hung-up"; settled
}

world_on_its_way() {
    echo "== the command is killed, and its last order is on its way"; server; running dump
    echo "disk list" >"$PLAY/late-machine-create" # whoever tidies up has looked for machines then, and what it needs is there
    "$CLEAVE" lift db --app dump --patience 60 >"$T/said" 2>&1 & LIFT=$! # and no shell between
    until grep -qs "machine create" "$PLAY/calls"; do sleep 0.02; done; kill -9 $LIFT; wait $LIFT 2>/dev/null || :
    settled; sleep 1; is "nor does anything come later" "$(made machine)" db
    is "the session goes on in the original" "$(ask dump "$MORE")" 3
    echo "== nor does what it waits for outlive it"; echo 60 >"$PLAY/slow-machine-capture"
    "$CLEAVE" lift db --app dump --patience 60 >"$T/said" 2>&1 & LIFT=$! # and no shell between
    while [ -e "$PLAY/slow-machine-capture" ]; do sleep 0.02; done; kill -9 $LIFT; wait $LIFT 2>/dev/null || :
    sleep 0.2; is "it has ended" "$(pgrep -f "vx.py machine capture")" ""; settled
}

world_gone() {
    echo "== the machine is stopped while the session is away"; server; running dump
    leaves dump; said "its locks are free"; vx machine stop mch_0
    touch "$PLAY/hung-up"; wait $LIFT || is "it ends well" "it does not" "it does"
    has "what is left in the machine is said" "$(cat "$T/said")" "mch_0 does not run: /var/lib/cleave/session-"
    is "nothing else is" "$(ls /var/lib/cleave | grep -v '\.lock$')$(made machine)$(made disk)$(made point)$(made network)" db
}

# --- all worlds, each with its own network, mounts and processes, of which nothing stays

world_template() {
    chmod 755 "$BASE"; install -d -o postgres "$BASE/data"
    (cd "$BASE"; runuser -u postgres -- "$BIN/initdb" -D data -A trust; echo "host all all all trust" >>data/pg_hba.conf
        echo "create table orders(id int); insert into orders select generate_series(1, 3)" |
            runuser -u postgres -- "$BIN/postgres" --single -D data postgres)
}
if [ -n "${3:-}" ]; then
    BASE=$3 BAD=0; T=$(mktemp -d "$BASE/world.XXXXXX"); export T
    ip link set lo up; mount -t sysfs none /sys; mount -t bpf none /sys/fs/bpf
    mkdir -p /run/netns /var/lib/cleave; mount -t tmpfs none /run/netns; mount -t tmpfs none /var/lib/cleave
    "world_$2"; exit $BAD
fi
BASE=$(mktemp -d "${TMPDIR:-/tmp}/cleave-lift.XXXXXX"); trap 'rm -rf "${BASE:?}"' EXIT
world() { timeout -s KILL 150 unshare --net --mount --pid --fork --kill-child --mount-proc --propagation private "$ME" "$CLEAVE" "$1" "$BASE"; }
export -f world; export ME CLEAVE BASE
world_template >"$BASE/said" 2>&1 || { cat "$BASE/said"; exit 1; }
if [ -n "${2:-}" ]; then world "$2"; exit; fi
mkdir "$BASE/all"
declare -F | sed -n 's/^declare -f world_//p' | grep -v template |
    xargs -P "$(nproc)" -I{} bash -c 'world {} >"$BASE/all/{}" 2>&1 || echo "BAD  {} ended with $?" >>"$BASE/all/{}"'
cat "$BASE"/all/*
! grep -q '^BAD' "$BASE"/all/* && echo "all well"
