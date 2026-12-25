#!/usr/bin/env bash
# The world for `lift`: a PostgreSQL machine, a machine for its clients, and a
# table worth dumping. The database is on the worker where this runs: `cleave
# lift` works on the machine's own tap. POSTGRES=18 for another tag of the
# image postgres. lab/clean.sh takes it all away again.
set -euo pipefail
. "$(dirname "$0")/here.sh"
W=$LAB/world ROWS=${ROWS:-400000} POSTGRES=${POSTGRES:-17-alpine} LABEL=cleave-lab=world
[ ! -f "$W/ids" ] || { cat "$W/ids"; exit 0; }
[ -z "$(ours world network)" ] || { echo "there is one already, or a part of one: lab/clean.sh world takes it away" >&2; exit 1; }
id() { jq -r .id; }
HERE=$(vx node list --json | jq -r '.members[] | select(.kind == "worker") | "\(.name) \(.at)"' |
    while read -r name at; do ! ip -o -4 addr | grep -qF " $at/" || echo "$name"; done)
[ -n "$HERE" ] || { echo "this has to run on a worker: none of them has an address of this host" >&2; exit 1; }
NET=$(vx network create --name world --label $LABEL --json | id)
for who in db client; do
    [ $who = db ] || POSTGRES=${POSTGRES%-alpine}-alpine
    disk=$(vx disk from-image "docker.io/library/postgres:$POSTGRES" --name "$who-boot" --label $LABEL --json | id)
    vx disk wait "$disk"
    [ $who = db ] && command=(--on "$HERE") memory=1G || { command=(-- sleep 1000000); memory=512M; }
    machine=$(vx machine create "$disk" --name $who --label $LABEL --cpus 1 --memory $memory --net "eth0=$NET" --known-as "eth0=$who" \
        --env POSTGRES_HOST_AUTH_METHOD=trust --wait --json "${command[@]}" | id)
    declare "$who=$machine"
done
for _ in $(seq 60); do run "$db" pg_isready -q -h 127.0.0.1 && break; sleep 1; done
run "$db" psql -h 127.0.0.1 -U postgres -qc "create table orders(id bigserial primary key, note text)" \
    -c "insert into orders(note) select repeat(md5(g::text), 32) from generate_series(1, $ROWS) g" -c "vacuum analyze orders" -c checkpoint
mkdir -p "$W"; printf 'NET=%s\nDB=%s\nCLIENT=%s\n' "$NET" "$db" "$client" | tee "$W/ids"
run "$db" psql -h 127.0.0.1 -U postgres -Atc "select pg_size_pretty(pg_table_size('orders')), version()"
