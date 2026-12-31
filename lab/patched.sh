#!/usr/bin/env bash
# Puts a changed Virtax in the place of the released one: lab/patched.sh DIRECTORY, in which are vx and the programs that
# are not as released. For a cluster that `VIRTAX_RAISE_AFTER=1 LAB_WORKERS=2 lab/up.sh` has made and that is thrown away:
# with a newer build on every node the cluster agrees on that build's rules, and there is no way back from there.
# .github/workflows/patched.yml does all of it, with ../patches.
set -euo pipefail
FROM=$(cd "${1:?}" && pwd)
. "$(dirname "$0")/here.sh"
[ -z "$(vx machine list --json | jq -r '.machines[].id')" ] || { echo "there are machines" >&2; exit 1; }
on() { case $1 in here) shift; sudo "$@" ;; *) local host=$1; shift; ssh "$host" sudo "$@" ;; esac; }
HOSTS=(here virtax-worker-1 virtax-ingress-0) PARTS=(ingress worker storage control)
for host in "${HOSTS[@]}"; do for part in "${PARTS[@]}"; do on "$host" systemctl stop "virtax-$part" 2>/dev/null </dev/null || true; done; done
for host in "${HOSTS[@]}"; do
    for part in ingress worker control; do
        ! on "$host" test -x "/usr/local/bin/virtax-$part" </dev/null || {
            on "$host" tee "/usr/local/bin/virtax-$part.new" <"$FROM/virtax-$part" >/dev/null
            on "$host" chmod 755 "/usr/local/bin/virtax-$part.new" </dev/null
            on "$host" mv "/usr/local/bin/virtax-$part.new" "/usr/local/bin/virtax-$part" </dev/null; echo "$host has another virtax-$part"; }
    done
done
install -m 755 "$FROM/vx" "$(command -v vx)"
for part in control storage worker ingress; do for host in "${HOSTS[@]}"; do
    ! on "$host" systemctl cat "virtax-$part" >/dev/null 2>&1 </dev/null || on "$host" systemctl start "virtax-$part" </dev/null || echo "$host: virtax-$part does not start"
done; done
for _ in $(seq 90); do
    [ "$(vx node list --json 2>/dev/null | jq '[.members[] | select(.health == "alive")] | length')" = 3 ] && break; sleep 1
done
sleep 20; vx node list
