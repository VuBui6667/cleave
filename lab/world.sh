#!/usr/bin/env bash
# The world a crossing happens in: a PostgreSQL machine, a machine for its
# clients, and a table worth dumping. Once a lab.
# The database is on the worker where this runs: `cleave lift` works on the
# machine's own tap. POSTGRES=18 for another tag of the image postgres.
set -euo pipefail
[ ! -f "$HOME/virtax/env" ] || . "$HOME/virtax/env"
W=$HOME/world; mkdir -p "$W"; ROWS=${ROWS:-400000} POSTGRES=${POSTGRES:-17-alpine}
[ ! -f "$W/ids" ] || { cat "$W/ids"; exit 0; }
id() { jq -r .id; }
HERE=$(vx node list --json | jq -r '.members[] | select(.kind == "worker") | "\(.name) \(.at)"' |
    while read -r name at; do ! ip -o -4 addr | grep -qF " $at/" || echo "$name"; done)
[ -n "$HERE" ] || { echo "this has to run on a worker"; exit 1; }
NET=$(vx network create --name shop --json | id)
for who in db client; do
    [ $who = db ] || POSTGRES=${POSTGRES%-alpine}-alpine
    disk=$(vx disk from-image "docker.io/library/postgres:$POSTGRES" --name "$who-boot" --json | id)
    vx disk wait "$disk"
    [ $who = db ] && command=(--on "$HERE") memory=1G || { command=(-- sleep 1000000); memory=512M; }
    machine=$(vx machine create "$disk" --name $who --cpus 1 --memory $memory --net "eth0=$NET" --known-as "eth0=$who" \
        --env POSTGRES_HOST_AUTH_METHOD=trust --wait --json "${command[@]}" | id)
    declare "$who=$machine"
done
echo "NET=$NET DB=$db CLIENT=$client" | tr ' ' '\n' >"$W/ids.new"
for _ in $(seq 60); do vx machine exec "$db" -- pg_isready -q -h 127.0.0.1 && break; sleep 1; done
vx machine exec "$db" -- psql -h 127.0.0.1 -U postgres -qc "create table orders(id bigserial primary key, note text)" \
    -c "insert into orders(note) select repeat(md5(g::text), 32) from generate_series(1, $ROWS) g" -c "vacuum analyze orders" -c checkpoint
mv "$W/ids.new" "$W/ids"; cat "$W/ids"
vx machine exec "$db" -- psql -h 127.0.0.1 -U postgres -Atc "select pg_size_pretty(pg_table_size('orders')), version()"
