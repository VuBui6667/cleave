#!/usr/bin/env bash
# Sessions that must not leave: each has to be refused, and nothing be left.
set -uo pipefail
[ ! -f "$HOME/virtax/env" ] || . "$HOME/virtax/env"
. "$HOME/world/ids"
export CLEAVE_VX; CLEAVE_VX=$(command -v vx)
cleave() { sudo --preserve-env=VIRTAX_API,VIRTAX_API_KEY,CLEAVE_VX /usr/local/bin/cleave "$@"; }
N=0
try() { # what, where from, host, statements
    local what=$1 from=$2 host=$3; shift 3; N=$((N + 1)) # a name for each: some are still there when the next one comes
    vx machine exec --no-terminal "$from" -- env PGAPPNAME=no-$N timeout 8 psql -h "$host" -U postgres -Xq "$@" -c 'select pg_sleep(9)' >/dev/null 2>&1 &
    sleep 2
    if answer=$(timeout 40 sudo true; cleave lift db --app no-$N --detach 2>&1); then echo "BAD, let go: $what"; else echo "refused, $what: $(tail -n 1 <<<"$answer")"; fi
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
# The first of the sessions of a parallel dump: it holds the locks and the
# snapshot for the others, and says so to nobody.
vx machine exec --no-terminal "$CLIENT" -- timeout 20 sh -c 'rm -rf /tmp/parts; pg_dump -h db -U postgres -t orders -Z 0 -j 2 -Fd -f /tmp/parts; rm -rf /tmp/parts' >/dev/null 2>&1 &
for _ in $(seq 40); do
    LEADER=$(vx machine exec --no-terminal "$DB" -- psql -U postgres -XAtqc "select min(pid) filter (where backend_start = first) from (select *, min(backend_start) over () as first from pg_stat_activity where application_name = 'pg_dump') as dump having count(*) > 1")
    [ -z "$LEADER" ] || break; sleep 0.2
done
answer=$(cleave lift db --pid "$LEADER" --detach 2>&1) && echo "BAD, let go: the leader of pg_dump -j" || echo "refused, the leader of pg_dump -j: $(tail -n 1 <<<"$answer")"
wait
answer=$(cleave lift db --app nobody 2>&1) && echo "BAD" || echo "refused, no such session: $answer"
[ -z "$(sudo sh -c 'ls /var/lib/cleave/*.json' 2>/dev/null)" ] && echo "nothing left" || echo "BAD, left behind"
