#!/usr/bin/env bash
# Takes away what world.sh, town.sh and split.sh have made, also where one of them did not
# come to its end: every machine on their networks, the copies among them, with
# its disks and its public ports, the networks, and what the trials wrote down.
# It touches nothing else in the cluster. What stays are the valve's three maps
# on the worker, in /sys/fs/bpf/cleave until it starts again, and its empty lock
# files in /var/lib/cleave. lab/clean.sh [world|town|crowd]
set -uo pipefail
NEEDS="vx jq"
. "$(dirname "$0")/here.sh"
left() { for kind in machine point disk network; do ours "$which" $kind || return; done; }
for which in ${*:-world town crowd}; do
    networks=$(ours "$which" network) && LEFT=$(left) || exit
    [ -n "$LEFT" ] || [ -d "$LAB/$which" ] || { echo "there is no $which"; continue; }
    for machine in $(vx machine list --json | jq -r '.machines[].id'); do
        net=$(network "$machine") # one that is on another network as well is not ours
        [[ -n $net && $'\n'$networks$'\n' == *$'\n'"$net"$'\n'* && $net != *$'\n'* ]] || continue
        for port in $(vx port list --machine "$machine" --json | jq -r '.ports[].id'); do vx port release "$port"; done
        vx machine stop "$machine"; vx machine wait "$machine" stopped; vx machine remove "$machine" --disks all
    done >/dev/null
    for kind in point disk network; do
        for one in $(ours "$which" $kind); do vx $kind remove "$one"; done
    done >/dev/null
    LEFT=$(left) || exit
    if [ -z "$LEFT" ]; then
        rm -rf "${LAB:?}/${which:?}"; echo "the $which is gone"
    else
        echo "of the $which there is still $(paste -sd' ' <<<"$LEFT")"
    fi
done
[ ! -d "$LAB" ] || rmdir --ignore-fail-on-non-empty "$LAB"
