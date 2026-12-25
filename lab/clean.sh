#!/usr/bin/env bash
# Takes away what world.sh and town.sh have made: every machine on the networks
# that they created, with its disks and its public ports, the networks, and what
# the trials wrote down. lab/clean.sh [world|town]
set -uo pipefail
[ ! -f "$HOME/virtax/env" ] || . "$HOME/virtax/env"
network() { vx machine get "$1" --json | jq -r '.shape.devices[] | select(.kind == "net") | .network'; }
for made in ${*:-world town}; do
    NET=$(sed -n 's/^NET=//p' "$HOME/$made/ids" 2>/dev/null); [ -n "$NET" ] || continue
    for machine in $(vx machine list --json | jq -r '.machines[].id'); do
        [ "$(network "$machine")" = "$NET" ] || continue
        for port in $(vx port list --machine "$machine" --json | jq -r '.ports[].id'); do vx port release "$port"; done
        vx machine stop "$machine"; vx machine wait "$machine" stopped; vx machine remove "$machine" --disks all
    done >/dev/null
    vx network remove "$NET" >/dev/null && rm -rf "${HOME:?}/$made"
done
