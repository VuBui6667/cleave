# Sourced by every script here that uses a cluster. What they make in it has
# the label cleave-lab, so that clean.sh finds it, wherever a script has ended.
# What they write down is in a directory of its own.
[ ! -f "$HOME/virtax/env" ] || . "$HOME/virtax/env" # of a cluster that up.sh has made
LAB=$HOME/.cleave-lab
# What runs something on the ingress node, as root here and there.
INGRESS=${INGRESS:-docker exec -i ingress-0}
# For each of them, if there are two (LAB_INGRESS=2).
EDGES=(--edge "$INGRESS"); ! docker inspect ingress-1 >/dev/null 2>&1 || EDGES+=(--edge "docker exec -i ingress-1")
# The same for the second worker.
SECOND=${SECOND:-docker exec -i worker-1}
for tool in ${NEEDS:-vx jq bc cleave}; do
    command -v "$tool" >/dev/null || { echo "this needs $tool in the PATH" >&2; exit 1; }
done
vx node list >/dev/null || exit # it says why
# What there is of the world or the town, of one kind, by id.
ours() { vx "$2" list --label "cleave-lab=$1" --json | jq -r ".$2s[].id"; }
run() { local m=$1; shift; vx machine exec --no-terminal "$m" -- "$@"; }
give() { vx machine exec --no-terminal --input "$1" -- sh -c "cat >$2"; }
network() { vx machine get "$1" --json | jq -r '.shape.devices[] | select(.kind == "net") | .network'; }
address() { vx machine get "$1" --json | jq -r '.shape.devices[] | select(.kind == "net") | .address'; }
# A machine with HAProxy, in two versions, each with everything else that is in its image: /front says which of them runs.
FRONTS='until [ -e /ready ]; do sleep 0.1; done
    export FRONT=$(chroot /front /usr/local/sbin/haproxy -v | sed -n "s/^HAProxy version \([0-9.]*\).*/\1/p"); exec chroot /front /usr/local/sbin/haproxy -f /front.cfg'
haproxy() { # machine, version: its configuration is what is said to this
    local it where=/haproxy-$2
    give "$1" $where.cfg || return
    [ -s "$LAB/haproxy-$2.tar" ] || { it=$(docker create "haproxy:$2-alpine") && docker export "$it" >"$LAB/haproxy-$2.tar"; docker rm "$it"; } >/dev/null
    give "$1" $where.tar <"$LAB/haproxy-$2.tar" || return
    # 3.2 does not start without a /dev/null.
    run "$1" sh -c "mkdir $where && tar -xf $where.tar -C $where && rm $where.tar && mv $where.cfg $where/front.cfg && mkdir -p $where/dev && { [ -e $where/dev/null ] || mknod -m 666 $where/dev/null c 1 3; }"
}
# Cleave works on the worker's network, and root knows neither where vx
# is nor the key.
CLEAVE_VX=$(command -v vx); export CLEAVE_VX
[ -z "${VX_TIMES:-}" ] || { export VX_TIMES VX_ITSELF=$CLEAVE_VX; CLEAVE_VX=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/timed.sh; }
# A copy that has written something which the original does not have is switched off, and not removed. Says which, and what that
# is, and removes it, as whoever does not need it would.
kept() {
    local copy
    for copy in $(sudo sh -c 'cat /var/lib/cleave/*.kept 2>/dev/null' | jq -r .copy); do
        as_root settle 2>&1 | grep "$copy" | sed 's/^/    /'; vx machine remove "$copy" --disks all >/dev/null
    done
    as_root settle >/dev/null 2>&1 || :
}
as_root() { sudo --preserve-env=VIRTAX_API,VIRTAX_API_KEY,CLEAVE_VX,CLEAVE_DIE_AT,CLEAVE_DIE_AFTER,VX_TIMES,VX_ITSELF "$(command -v cleave)" "$@"; }
