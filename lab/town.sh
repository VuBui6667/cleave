#!/usr/bin/env bash
# The world for `off`: one machine, called shop, with Docker in it (Virtax's
# init mounts no cgroups, so the machine does it first) and an app, its database
# and a report in a compose project; and a machine for a client from outside.
# MEMORY=1G for a live move: it needs room for the machine three times, and a
# runner has 7 GiB. lab/clean.sh takes it all away again.
set -euo pipefail
. "$(dirname "$0")/here.sh"
T=$LAB/town LABEL=cleave-lab=town
[ ! -f "$T/ids" ] || { cat "$T/ids"; exit 0; }
[ -z "$(ours town network)" ] || { echo "there is one already, or a part of one: lab/clean.sh town takes it away" >&2; exit 1; }
id() { jq -r .id; }
mkdir -p "$T"
NET=$(vx network create --name town --label $LABEL --json | id)
make() { # name, image, size..., -- command
    local name=$1 image=$2 disk; shift 2
    disk=$(vx disk from-image "docker.io/library/$image" --name "$name-boot" --label $LABEL --json | id); vx disk wait "$disk" >&2
    vx machine create "$disk" --name "$name" --label $LABEL --net "eth0=$NET" --known-as "eth0=$name" --json "$@" | id
}
make guest postgres:17-alpine --memory 256M -- sleep 1000000 >"$T/guest" & BESIDE=$!
HOST=$(make shop docker:28-dind --cpus 2 --memory "${MEMORY:-2G}" --env DOCKER_TLS_CERTDIR= -- sh -c 'mkdir -p /sys/fs/cgroup; mount -t cgroup2 none /sys/fs/cgroup
    dockerd-entrypoint.sh dockerd -H unix:///var/run/docker.sock >/var/log/dockerd 2>&1; sleep 1000000')
wait $BESIDE
vx machine wait "$HOST" running >&2
for _ in $(seq 60); do run "$HOST" docker info >/dev/null 2>&1 && break; sleep 1; done
run "$HOST" mkdir -p /shop; give "$HOST" /shop/compose.yaml <<'Y'
name: shop
x-pg: &pg {image: "postgres:17-alpine", restart: unless-stopped, environment: {POSTGRES_HOST_AUTH_METHOD: trust, PGHOST: db, PGUSER: postgres}}
services:
  db: {<<: *pg, environment: {POSTGRES_HOST_AUTH_METHOD: trust}, ports: ["5433:5432"], volumes: ["data:/var/lib/postgresql/data"]}
  app: {<<: *pg, command: sleep 1000000}
  report: {<<: *pg, command: sleep 1000000}
volumes: {data: {}}
Y
run "$HOST" docker compose -f /shop/compose.yaml up -d --quiet-pull >&2
for _ in $(seq 60); do run "$HOST" docker exec shop-app-1 psql -XAtc 'select 1' >/dev/null 2>&1 && break; sleep 1; done
run "$HOST" docker exec shop-app-1 pgbench -q -i -s 5 >&2
printf 'NET=%s\nHOST=%s\nGUEST=%s\n' "$NET" "$HOST" "$(cat "$T/guest")" | tee "$T/ids"
