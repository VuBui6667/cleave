#!/usr/bin/env bash
# What there is to see when a client has heard nothing for five seconds: dump.sh PORT
PORT=$1; [ ! -e /tmp/dumped-$PORT ] || exit; touch /tmp/dumped-$PORT
{
    echo "##### client port $PORT, $(date -u +%T.%N)"
    sudo sh -c 'cat /var/lib/cleave/*.json | jq -c "del(.work.split.then)"; tail -n 30 /var/lib/cleave/*.log'
    sudo --preserve-env=VIRTAX_API,VIRTAX_API_KEY,CLEAVE_VX cleave show; sudo cleave edge show
    tail -n 45 /tmp/vx-times | cut -c1-170
    ip -br link | grep virtax
    sudo bpftool map dump pinned /sys/fs/bpf/cleave/EDGE_WITH | tail -n 80
    sudo bpftool map dump pinned /sys/fs/bpf/cleave/EDGE_SHARES | head -n 12
    # Now, and once more when it has asked again.
    sleep "${2:-12}"
    for one in $(ls -tr /tmp/cap*); do sudo tcpdump -tttt -e -nn -r "$one" "tcp port $PORT or icmp" 2>/dev/null; done | tail -n 260 | cut -c1-260
    echo "##### end of $PORT"
} >>/tmp/dumps 2>&1
