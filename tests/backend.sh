#!/usr/bin/env bash
# What `lift` asks of a PostgreSQL backend, without Virtax.
#
# A server and its client in two network namespaces, and the program beside the
# server, as it would be inside the machine. Then the server's machine gets
# another address, as a copy does, while a session is being read. Needs
# PostgreSQL's server programs.
#
#     sudo tests/backend.sh [PROGRAM]
set -euo pipefail
cd "$(dirname "$0")/.."
CLEAVE=$(realpath "${1:-target/x86_64-unknown-linux-musl/release/cleave}")
BIN=$(printf '%s\n' /usr/lib/postgresql/*/bin | sort -V | tail -n 1)
W=backend$$ BAD=0 T=$(mktemp -d)
end() {
    [ ! -f "$T/data/postmaster.pid" ] || postgres pg_ctl -D "$T/data" -m immediate stop >/dev/null
    for one in db client; do ip netns del "$W-$one" 2>/dev/null || true; done
    rm -rf "$T"
}
trap end EXIT

is() { # what, what it is, what it shall be
    if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "BAD  $1: '$2', not '$3'"; BAD=1; fi
}
postgres() { local program=$1; shift; (cd "$T" && runuser -u postgres -- "$BIN/$program" "$@"); }
db() { ip netns exec "$W-db" "$@"; }
backend() { db "$CLEAVE" backend "$@" 2>&1; }
sql() { psql -h "$T" -U postgres -XAtqc "$1" 2>&1; }
session() { # name, statements: a client, that reads no more than fits once it is told to stop
    local name=$1 words=(); shift
    for one; do words+=(-c "$one"); done
    # shellcheck disable=SC2069
    PGAPPNAME=$name ip netns exec "$W-client" psql -h 10.9.0.2 -U postgres -XAtq "${words[@]}" 2>"$T/$name.err" |
        { until [ -e "$T/read" ]; do sleep 0.05; done; md5sum; } >"$T/$name.md5" &
    until [ "$(sql "select count(*) from pg_stat_activity where application_name = '$name' and state = 'active'")" = 1 ]; do sleep 0.05; done
}
of() { sql "select $2 from pg_stat_activity where application_name = '$1'"; }

chmod 755 "$T"; install -d -o postgres "$T/data"
postgres initdb -D "$T/data" -A trust >/dev/null
echo "host all all 10.9.0.0/24 trust" >>"$T/data/pg_hba.conf"
chown postgres "$T"
for one in db client; do ip netns add "$W-$one"; ip -n "$W-$one" link set lo up; done
ip -n "$W-db" link add eth0 type veth peer name eth0 netns "$W-client"
ip -n "$W-db" addr add 10.9.0.2/24 dev eth0; ip -n "$W-client" addr add 10.9.0.3/24 dev eth0
for one in db client; do ip -n "$W-$one" link set eth0 up; done
(cd "$T"; db runuser -u postgres -- "$BIN/pg_ctl" -D data -l log -w -o "-k $T -c listen_addresses='*'" start) >/dev/null

STREAM="copy (select g, md5(g::text) from generate_series(1, 500000) g) to stdout"
TWIN=$(sql "$STREAM" | md5sum)
session reader "begin read only" "$STREAM" "commit" "create table no()"
session writer "begin" "$STREAM"
PGAPPNAME=local psql -h "$T" -U postgres -Xqc "begin read only" -c "select pg_sleep(99)" >/dev/null 2>&1 & disown
until [ "$(of local state)" = active ]; do sleep 0.05; done
PID=$(of reader pid); FLOW="10.9.0.2:5432=10.9.0.3:$(of reader client_port)"

is "the session's connection, as the kernel has it" "$(backend look "$PID")" "$FLOW"
is "one that may write stays" "$(backend look "$(of writer pid)")" "Error: the session's transaction is not READ ONLY"
is "one without a connection stays" "$(backend look "$(of local pid)")" "Error: the session has 0 TCP connections, and only one can go with it"
is "the address is kept a second time" "$(backend keep 10.9.0.2)$(backend keep 10.9.0.2)$(ip -n "$W-db" -o -4 addr show dev lo | grep -c 10.9.0.2/32)" 1
is "until now anybody may write" "$(sql "create table before()")" ""

# As in a copy: an order is there before the new address is.
is "a copy that never gets its address" "$(backend receive "$PID" 10.9.0.4 "$T/data" 0)" "Error: the copy does not get its address"
(backend receive "$PID" 10.9.0.4 "$T/data" 10; echo "ended") >"$T/received" & RECEIVE=$!
sleep 0.3
is "it waits for the address" "$(cat "$T/received")" ""
ip -n "$W-db" addr flush dev eth0; ip -n "$W-db" addr add 10.9.0.4/24 dev eth0
wait $RECEIVE
is "it receives the session" "$(cat "$T/received")" "$(printf '\nended')"
is "a session that has ended" "$(backend receive 999999999 10.9.0.4 "$T/data" 1)" "Error: the session had ended by itself"
is "one that may write is not received" "$(backend receive "$(of writer pid)" 10.9.0.4 "$T/data" 1)" "Error: the session is no longer read only"
is "nobody writes any more" "$(sql "create table no()")" "ERROR:  cannot execute CREATE TABLE in a read-only transaction"
is "who insists is not told that it is done" "$(timeout 2 psql -h "$T" -U postgres -Xqc "begin read write" -c "create table no()" -c "commit" >/dev/null 2>&1; echo $?)" 124

is "the connection is there" "$(backend has "$FLOW")" true
touch "$T/read"
until [ -s "$T/reader.md5" ]; do sleep 0.05; done
is "the client got every byte" "$(cat "$T/reader.md5")" "$TWIN"
is "its next statement may not write" "$(cat "$T/reader.err")" "ERROR:  cannot execute CREATE TABLE in a read-only transaction"
is "the connection is over" "$(backend has "$FLOW")" false
[ $BAD = 0 ] && echo "all well"
exit $BAD
