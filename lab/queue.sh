#!/usr/bin/env bash
# Runs the lines of ~/queue one after the other, for as long as the lab is
# there, and writes what they say into ~/queue.log. More can be added at any
# time: echo './off.sh one-more' >>~/queue
cd "$(dirname "$0")" || exit
touch ~/queue
while sleep 0.5; do
    job=$(head -n 1 ~/queue); [ -n "$job" ] || continue
    sed -i 1d ~/queue
    echo "## $job"; bash -c "$job" 2>&1
    echo "    ($(df --output=avail -BG / | tail -1 | tr -dc 0-9) GiB free, $(date -u +%T))"
done >>~/queue.log 2>&1
