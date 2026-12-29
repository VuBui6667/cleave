#!/usr/bin/env bash
# Runs the lines of ~/.cleave-lab/queue one after the other, for as long as the
# lab is there, and writes what they say into queue.log beside it. More can be
# added at any time: echo './split.sh one-more answers' >>~/.cleave-lab/queue
cd "$(dirname "$0")" || exit
. ./here.sh
mkdir -p "$LAB"; touch "$LAB/queue"
while sleep 0.5; do
    job=$(head -n 1 "$LAB/queue"); [ -n "$job" ] || continue
    sed -i 1d "$LAB/queue"
    echo "## $job"; bash -c "$job" 2>&1
    echo "    ($(df --output=avail -BG / | tail -1 | tr -dc 0-9) GiB free, $(date -u +%T))"
done >>"$LAB/queue.log" 2>&1
