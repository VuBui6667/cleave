#!/usr/bin/env bash
# Sessions that must not leave: each has to be refused, and nothing be left.
set -uo pipefail
. "$(dirname "$0")/here.sh"
. "$LAB/world/ids"
N=0
try() { # what, where from, host, statements
    local what=$1 from=$2 host=$3; shift 3; N=$((N + 1)) # a name for each: some are still there when the next one comes
    vx machine exec --no-terminal "$from" -- env PGAPPNAME=no-$N timeout 8 psql -h "$host" -U postgres -Xq "$@" -c 'select pg_sleep(9)' >/dev/null 2>&1 &
    sleep 2
    if answer=$(as_root lift "$DB" --app no-$N --detach 2>&1); then echo "BAD, let go: $what"; else echo "refused, $what: $(tail -n 1 <<<"$answer")"; fi
    wait
}
try "not read only" "$CLIENT" db -c 'begin'
try "has written" "$CLIENT" db -c 'begin' -c "insert into orders(note) values ('no')"
try "holds a stronger lock" "$CLIENT" db -c 'begin read only' -c 'select pg_advisory_lock(1)'
try "no transaction block, but a statement that could write" "$CLIENT" db
try "from inside the machine" "$DB" 127.0.0.1 -c 'begin read only' -c 'select 1'
try "from inside the machine, by its own address" "$DB" db -c 'begin read only' -c 'select 1'
try "has not read anything yet" "$CLIENT" db -c 'begin read only' -c '\! sleep 7'
try "within a savepoint" "$CLIENT" db -c 'begin read only' -c 'savepoint one'
try "writes a file" "$CLIENT" db -c 'begin read only' -c "copy (select g, pg_sleep(0.01) from generate_series(1, 600) g) to '/tmp/written'"
try "writes to a program" "$CLIENT" db -c 'begin read only' -c "copy (select g, pg_sleep(0.01) from generate_series(1, 600) g) to program 'cat >/dev/null'"
# The sessions of a parallel dump, one by one: the first one holds the locks and
# the snapshot for the others, and says so to nobody. Together they may leave,
# see parallel.sh.
vx machine exec --no-terminal "$CLIENT" -- timeout 20 sh -c 'rm -rf /tmp/parts; pg_dump -h db -U postgres -t orders -Z 0 -j 2 -Fd -f /tmp/parts; rm -rf /tmp/parts' >/dev/null 2>&1 &
for _ in $(seq 40); do
    read -r LEADER OTHER < <(vx machine exec --no-terminal "$DB" -- psql -U postgres -XAtF' ' -qc "select pid, lead(pid) over by_start from pg_stat_activity where application_name = 'pg_dump' and backend_xmin is not null window by_start as (order by backend_start)")
    [ -z "$OTHER" ] || break; sleep 0.2
done
for who in "the first of a pg_dump -j without the others=$LEADER" "one of the others without the first=$OTHER"; do
    answer=$(as_root lift "$DB" --pid "${who#*=}" --detach 2>&1) && echo "BAD, let go: ${who%=*}" || echo "refused, ${who%=*}: $(tail -n 1 <<<"$answer")"
done
wait
answer=$(as_root lift "$DB" --app nobody 2>&1) && echo "BAD" || echo "refused, no such session: $answer"
[ -z "$(sudo sh -c 'ls /var/lib/cleave/*.json' 2>/dev/null)" ] && echo "nothing left" || echo "BAD, left behind"
