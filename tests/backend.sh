#!/usr/bin/env bash
# What `lift` asks of a PostgreSQL backend, without Virtax.
#
# A server in namespaces of its own, clients that come to it over a network, and
# the program beside the server, as it would be inside the machine. Then the
# server's machine gets another address, as a copy does, while its sessions are
# in the middle of something. Needs PostgreSQL's server programs: those in PGBIN,
# or the newest that there are.
#
#     sudo tests/backend.sh [PROGRAM]
set -euo pipefail
ME=$(realpath "$0") HERE=$(dirname "$(realpath "$0")")
CLEAVE=$(realpath "${1:-$HERE/../target/x86_64-unknown-linux-musl/release/cleave}")
BIN=${PGBIN:-$(printf "%s\n" /usr/lib/postgresql/*/bin | sort -V | tail -n 1)}
if [ -z "${2:-}" ]; then # nothing of it stays, no process either
    T=$(mktemp -d "${TMPDIR:-/tmp}/cleave-backend.XXXXXX"); trap 'rm -rf "${T:?}"' EXIT
    timeout -s KILL 100 unshare --net --mount --pid --fork --kill-child --mount-proc --propagation private "$ME" "$CLEAVE" "$T"
    exit
fi
T=$2 BAD=0

is() { # what, what it is, what it shall be
    if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "BAD  $1: '$2', not '$3'"; BAD=1; fi
}
postgres() { local program=$1; shift; (cd "$T" && runuser -u postgres -- "$BIN/$program" "$@"); }
backend() { "$CLEAVE" backend "$@" 2>&1; }
sql() { psql -h "$T" -U postgres -XAtqc "$1" 2>&1; }
of() { sql "select $2 from pg_stat_activity where application_name = '$1'"; }
until_is() { until [ "$(of "$1" "$2")" = "$3" ]; do sleep 0.02; done; } # a session is as it says
client() { # name, options, statements one after the other: a client that comes over the network
    local name=$1 options=$2 words=(); shift 2
    for one; do words+=(-c "$one"); done
    PGAPPNAME=$name PGOPTIONS=$options ip netns exec client psql -h 10.9.0.2 -U postgres -XAt "${words[@]}" >"$T/$name.out" 2>"$T/$name.err" &
}
WAITS="select pg_sleep(99)"
waits() { until_is "$1" "query = '$WAITS'" t; }
look() { # a session, by its name: its connection, or why it may not leave
    PID=$(of "$1" pid); XACT=$(sql "select virtualtransaction from pg_locks where pid = $PID and virtualxid = virtualtransaction")
    backend look "$PID" "$T/data" "$XACT"
}
stays() { # what it is, its name, why
    waits "$2"; is "$1 stays" "$(look "$2")" "Error: $3"
}

# --- the server

ip link set lo up; mkdir -p /run/netns /var/lib/cleave; mount -t tmpfs none /run/netns; mount -t tmpfs none /var/lib/cleave
ip netns add client; ip link add eth0 type veth peer name eth0 netns client
ip addr add 10.9.0.2/24 dev eth0; ip -n client addr add 10.9.0.1/24 dev eth0; ip link set eth0 up; ip -n client link set eth0 up
chmod 755 "$T"; chown postgres "$T"; postgres initdb -D data -A trust >/dev/null; echo "host all all 10.9.0.0/24 trust" >>"$T/data/pg_hba.conf"
postgres pg_ctl -D data -l log -w -o "-k $T -c listen_addresses='*'" start >/dev/null
sql "create extension dblink; create table orders(id int); insert into orders values (1), (2), (3)"
BEGIN="begin read only" READS="select count(*) from orders"

echo "== who may leave"
client good "" "$BEGIN" "$READS" "$WAITS"; waits good
is "one that only reads may: its connection" "$(look good)" "10.9.0.2:5432=10.9.0.1:$(of good client_port)"
client writes "" "begin" "$READS" "$WAITS"
stays "one that may write" writes "the session's transaction is not READ ONLY"
client within "" "begin" "$READS" "savepoint one" "set transaction read only" "$WAITS"
stays "one that only reads within a savepoint" within "the session is within a savepoint"
client early "" "$BEGIN" "\\! sleep 99"; until_is early state "idle in transaction"
is "one that has read nothing yet stays" "$(look early)" "Error: the session's transaction has not read anything yet"
client leads "" "begin isolation level repeatable read read only" "select pg_export_snapshot()" "$WAITS"
stays "one that others read with" leads "other sessions read by its snapshot, as those of \`pg_dump -j\` do, and rely on its locks"
client files "" "$BEGIN" "$READS" "copy (select pg_sleep(99)) to '$T/file'"; until_is files wait_event PgSleep
is "one that writes a file stays" "$(look files)" "Error: the session writes $T/file"
client starts "" "$BEGIN" "$READS" "copy (select pg_sleep(99)) to program 'sleep 99'"; until_is starts wait_event PgSleep
is "one that has started a program stays" "$(look starts)" "Error: the session has started a program"
client calls "" "$BEGIN" "select dblink_connect('host=10.9.0.2 user=postgres')" "$READS" "$WAITS"
stays "one with a second connection" calls "the session has 2 TCP connections, and only one can go with it"
PGAPPNAME=near psql -h "$T" -U postgres -Xqc "$BEGIN" -c "$READS" -c "$WAITS" >/dev/null 2>&1 &
stays "one that has none" near "the session has 0 TCP connections, and only one can go with it"

echo "== the address is there a second time, for as long as somebody needs it"
mkdir /var/lib/cleave/one /var/lib/cleave/two; echo 1 >/proc/sys/net/ipv4/conf/all/arp_announce
address() { echo "$(ip -o -4 addr show lo | grep -c 10.9.0.2/32) $(cat /proc/sys/net/ipv4/conf/all/arp_announce)"; }
is "one session keeps it" "$(backend keep 10.9.0.2 /var/lib/cleave/one)$(address)" "1 2"
is "and another one" "$(backend keep 10.9.0.2 /var/lib/cleave/two)$(address)" "1 2"
is "the first is over" "$(backend release 10.9.0.2 /var/lib/cleave/one)$(address)" "1 2"
is "which may be said twice" "$(backend release 10.9.0.2 /var/lib/cleave/one)$(address)" "1 2"
is "so is the second" "$(backend release 10.9.0.2 /var/lib/cleave/two)$(address)" "0 1"
backend keep 10.9.0.2 /var/lib/cleave/one >/dev/null

echo "== in the copy"
sql "create function until_told() returns void language plpgsql as \$\$ begin
    while (pg_stat_file('$T/go', true)).size is null loop perform pg_sleep(0.02); end loop; end \$\$"
UNTIL_TOLD="select until_told()" WRITES="insert into orders values (4)"
STREAM="copy (select g, md5(g::text) from generate_series(1, 500000) g) to stdout"
TWIN=$(sql "$STREAM" | md5sum)
PGAPPNAME=reader ip netns exec client psql -h 10.9.0.2 -U postgres -XAtq -c "$BEGIN" -c "$STREAM" -c commit -c "$WRITES" 2>"$T/reader.err" |
    { until [ -e "$T/go" ]; do sleep 0.05; done; md5sum; } >"$T/reader.out" & # it reads no more than fits until it is told
client silent "" "$BEGIN" "$READS" "$UNTIL_TOLD" "commit" "\\! sleep 99"
client writes_on "-c synchronous_commit=off" "$BEGIN" "$READS" "$UNTIL_TOLD" "commit; begin read write; $WRITES; commit"
client changes "" "$BEGIN" "$READS" "$UNTIL_TOLD" "copy (select pg_sleep(99)) to '$T/file'"
printf '%s;\n' "$BEGIN" "$READS" "$UNTIL_TOLD" "commit" >"$T/bench.sql"
MODES="simple extended prepared" # in each of which a client may speak to PostgreSQL
for mode in $MODES; do
    PGAPPNAME=$mode ip netns exec client "$BIN/pgbench" -h 10.9.0.2 -U postgres -n -M "$mode" -f "$T/bench.sql" -t 10000 postgres >"$T/$mode.out" 2>&1 &
done
declare -A PIDS FLOWS XACTS
for one in reader silent writes_on changes $MODES; do
    if [ $one = reader ]; then until_is $one wait_event ClientWrite; else until_is $one "query like '%until_told%' and wait_event = 'PgSleep'" t; fi
    look $one >"$T/look"; PIDS[$one]=$PID FLOWS[$one]=$(cat "$T/look") XACTS[$one]=$XACT
done
receive() { # a session, for how many seconds it waits for the address, and if that is not so its process and connection
    backend receive "${3:-${PIDS[$1]}}" "$T/data" "${XACTS[$1]}" "${4:-${FLOWS[$1]}}" 10.9.0.4 "$2" | xargs -d '\n'
}
is "one that never gets its address" "$(receive silent 0)" "Error: the copy does not get its address"
(receive reader 10; echo "it is") >"$T/received" & RECEIVE=$!
sleep 0.3; is "it waits for the address" "$(cat "$T/received")" ""
ip addr flush dev eth0; ip addr add 10.9.0.4/24 dev eth0
wait $RECEIVE; is "the session is received" "$(xargs <"$T/received")" "it is"
is "not with somebody else's connection" "$(receive silent 1 "" "${FLOWS[reader]}")" "Error: the connection is not in the copy"
is "nor when it has ended" "$(receive silent 1 999999)" "Error: the session had ended by itself"
is "nor when it may write" "$(receive silent 1 "$(of writes pid)" "10.9.0.2:5432=10.9.0.1:$(of writes client_port)")" \
    "Error: the session has changed meanwhile  Caused by:     the session's transaction is not READ ONLY"
for one in silent writes_on $MODES; do is "$one is received" "$(receive $one 1)" ""; done
is "a smaller way is looked for" "$(cat /proc/sys/net/ipv4/tcp_mtu_probing)" 1
is "the connection is there" "$(backend has "${FLOWS[reader]}")" true

echo "== a session ends with its transaction, whatever it wants to do next"
touch "$T/go"; ENDED="FATAL:  terminating connection due to" # the next transaction, or a millisecond without one
over() { until [ "$(sql "select count(*) from pg_stat_activity where pid = ${PIDS[$1]}")" = 0 ]; do sleep 0.02; done; } # its session is
over reader; until [ -s "$T/reader.out" ]; do sleep 0.02; done
is "the client got every byte" "$(cat "$T/reader.out")" "$TWIN"
is "its next statement ends the session" "$(head -1 "$T/reader.err" | grep -o "$ENDED")" "$ENDED"
is "the connection is over" "$(backend has "${FLOWS[reader]}")" false
over silent; is "one that says nothing more ends too, with its COMMIT answered" "$(xargs <"$T/silent.out")" "BEGIN 3 COMMIT"
over writes_on; is "so does one that has sent a write together with its COMMIT" "$(xargs <"$T/writes_on.out") $(head -1 "$T/writes_on.err")" "BEGIN 3 COMMIT $ENDED administrator command"
for one in $MODES; do
    over $one; until grep -q "actually processed" "$T/$one.out"; do sleep 0.02; done
    is "one that never waits ends after one transaction: $one" "$(grep -o "actually processed: .*\|$ENDED" "$T/$one.out" | sort | xargs -d '\n')" "$ENDED actually processed: 1/10000"
done
is "nobody has written, and nobody else has ended" "$(sql "$READS") $(of good count\(\*\))" "3 1"
is "one that has not been received goes on" "$(until_is changes wait_event PgSleep; until [ -e "$T/file" ]; do sleep 0.02; done; echo so)" so
is "and is not received any more: it has changed" "$(receive changes 1)" "Error: the session has changed meanwhile  Caused by:     the session writes $T/file"
[ $BAD = 0 ] && echo "all well"
exit $BAD
