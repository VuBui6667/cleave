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
door() { vx port list --json | jq -r --arg to "$1" '.ports[] | select(.name == $to) | "\(.address) \(.port)"'; }
opens() { [ -n "$(door "$1")" ] || vx port allocate ports tcp --to "$2" --name "$1" "${@:3}" >/dev/null; }
# An address is served by one ingress node. If there are two, the machine has a public port at each of them, and a comma is
# between the two that are said.
if docker inspect ingress-1 >/dev/null 2>&1; then
    opens "$1-$2" "$1:eth0:$2" --address 192.168.77.4; opens "$1-$2-too" "$1:eth0:$2" --address 192.168.77.5
    echo "$(door "$1-$2"),$(door "$1-$2-too")"
else
    opens "$1-$2" "$1:eth0:$2"; door "$1-$2"
fi
