#!/bin/bash
# Runs one experiment in its own network and mount namespace: ./isolated.sh MODE [TAG]
cd "$(dirname "$0")"; mkdir -p /run/netns
exec unshare -n -m bash -c 'mount -t tmpfs x /run/netns; mount -t bpf bpf /sys/fs/bpf; ip link set lo up; exec python3 run.py "$@"' _ "$@"
