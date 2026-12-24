#!/usr/bin/env bash
# Sessions that must not leave: each has to be refused, and nothing be left.
set -uo pipefail
[ ! -f "$HOME/virtax/env" ] || . "$HOME/virtax/env"
. "$HOME/world/ids"
export CLEAVE_VX; CLEAVE_VX=$(command -v vx)
cleave() { sudo --preserve-env=VIRTAX_API,VIRTAX_API_KEY,CLEAVE_VX /usr/local/bin/cleave "$@"; }
try() { # what, where from, host, statements
    local what=$1 from=$2 host=$3; shift 3
    vx machine exec --no-terminal "$from" -- env PGAPPNAME=no timeout 8 psql -h "$host" -U postgres -Xq "$@" -c 'select pg_sleep(9)' >/dev/null 2>&1 &
    sleep 2
    if answer=$(timeout 40 sudo true; cleave lift db --app no --detach 2>&1); then echo "BAD, let go: $what"; else echo "refused, $what: $(tail -n 1 <<<"$answer")"; fi
    wait
}
try "not read only" "$CLIENT" db -c 'begin'
try "has written" "$CLIENT" db -c 'begin' -c "insert into orders(note) values ('no')"
try "holds a stronger lock" "$CLIENT" db -c 'begin read only' -c 'select pg_advisory_lock(1)'
try "no transaction block, but a statement that could write" "$CLIENT" db
try "from inside the machine" "$DB" 127.0.0.1 -c 'begin read only'
answer=$(cleave lift db --app nobody 2>&1) && echo "BAD" || echo "refused, no such session: $answer"
[ -z "$(sudo sh -c 'ls /var/lib/cleave/*.json' 2>/dev/null)" ] && echo "nothing left" || echo "BAD, left behind"
