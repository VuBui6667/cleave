#!/usr/bin/env bash
# A client that is on no network of Virtax: a container on the host's own, called
# outside, that comes in by a public port. Gives the public address and the port
# that lead to a port of a machine. lab/outside.sh MACHINE PORT [NAME IMAGE LAST],
# where the last three are another container, and the last number of its address
set -euo pipefail
. "$(dirname "$0")/here.sh"
WHO=${3:-outside}
# The network of our lab, if this is it.
NET=(); ! docker network inspect lab >/dev/null 2>&1 || NET=(--network lab --ip "192.168.77.${5:-50}")
docker inspect "$WHO" >/dev/null 2>&1 ||
    docker run -d --name "$WHO" "${NET[@]}" "${4:-docker.io/library/python:3-alpine}" sleep 1000000 >/dev/null 2>&1
# Both ingress nodes have the public address: each connection goes by one of them, and stays with it.
! docker inspect ingress-1 >/dev/null 2>&1 || sudo nsenter -t "$(docker inspect -f '{{.State.Pid}}' "$WHO")" -n sh -c 'echo 1 >/proc/sys/net/ipv4/fib_multipath_hash_policy
    ip route replace 203.0.113.1/32 nexthop via 192.168.77.4 nexthop via 192.168.77.5'
door() { vx port list --json | jq -r --arg to "$1-$2" '.ports[] | select(.name == $to) | "\(.address) \(.port)"'; }
[ -n "$(door "$1" "$2")" ] || vx port allocate ports tcp --to "$1:eth0:$2" --name "$1-$2" >/dev/null
door "$1" "$2"
