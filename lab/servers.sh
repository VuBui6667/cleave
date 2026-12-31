#!/usr/bin/env bash
# Installs Virtax on two servers of their own, for the trials with --to: this one
# is the control node, the first worker, and serves the pool for both over
# NVMe/TCP; the other one is the second worker.
#
#   THROWAWAY=yes lab/servers.sh ubuntu@10.0.0.12 /dev/nvme1n1 10.0.0.99
#
# The first word is the other server, which this one reaches by ssh, the second
# an empty disk for the pool, WHICH IS WRITTEN OVER, and the third one more
# address of this server, for the control node. Both need KVM, a kernel of 6.17
# or later and sudo without a password, and may send each other everything.
# We have used it on two virtual machines at a cloud, on different hardware.
# MACHINES=10.200.0.0/16: the machines' addresses, if the servers' own are among Virtax's usual ones.
#
# EDGE=ubuntu@10.0.0.13: a third server is the ingress node, as it has to be for
# --edge and for `cleave replace`, with ports from 30000 on for whoever is outside.
# CROWD=ubuntu@10.0.0.14: and those live on a fourth, in Docker's containers.
# Neither needs KVM, and both can be small.
# EDGE=here: a container on this server is the ingress node, and whoever is outside lives in one beside it. So there is only one
# other server, and if that loses its power nobody else does: OF=rows REPLACE=1 DIES=1 lab/long.sh.
set -euo pipefail
[ "${THROWAWAY:-}" = yes ] || { echo "Virtax has no uninstall, and the disk is written over. If that is what you want: THROWAWAY=yes $0 $*" >&2; exit 1; }
OTHER=${1:?} DISK=${2:?} CONTROL=${3:?} EDGE=${EDGE:-} CROWD=${CROWD:-}
VERSION=${VIRTAX_VERSION:-0.1.28} RELEASES=https://storage.googleapis.com/virtax-releases CLUSTER=$HOME/virtax
step() { printf '\n== %s (at %s s)\n' "$*" "$SECONDS"; }
[ -z "$(lsblk -no FSTYPE,MOUNTPOINT "$DISK" | tr -d ' \n')" ] || { echo "$DISK is not empty" >&2; exit 1; }
CARD=$(ip -4 route get 1.1.1.1 | grep -oP 'dev \K\S+') ADDRESS=$(ip -4 route get 1.1.1.1 | grep -oP 'src \K\S+')

. "$(cd "$(dirname "$0")" && pwd)/host.sh"

step "the two servers"
[ -f ~/.ssh/lab ] || { echo "no ~/.ssh/lab: a key by which this server may come to both" >&2; exit 1; }
known() { # name, user@address
    grep -q "^Host $1\$" ~/.ssh/config 2>/dev/null || printf 'Host %s\n    HostName %s\n    User %s\n    IdentityFile %s/.ssh/lab\n    StrictHostKeyChecking accept-new\n' "$1" "${2#*@}" "${2%@*}" "$HOME" >>~/.ssh/config
}
known virtax-worker-0 "$USER@$ADDRESS"; known virtax-worker-1 "$OTHER"
for one in virtax-worker-0 virtax-worker-1; do
    ssh $one 'echo "$(hostname): $(. /etc/os-release; echo $PRETTY_NAME), kernel $(uname -r), $(nproc) processors of $(grep -m1 "model name" /proc/cpuinfo | cut -d: -f2 | xargs), $(free -m | awk "/Mem:/{print \$2}") MiB"
        sudo -n test -c /dev/kvm && sudo apt-get update -qq && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends dkms jq bc clang libbpf-dev linux-headers-$(uname -r) >/dev/null'
done
# As a /32: with a wider one, what the machines send to the outside may leave with
# this address, and a cloud lets only the first one of a card out: so do the containers.
WIDE=$(ip -o -4 addr show dev "$CARD" | grep -oE " ${CONTROL//./\\.}/[0-9]+" | grep -v /32 | tr -d ' ' || true)
if [ -n "$WIDE" ]; then
    FIRST=$(ip -o -4 addr show dev "$CARD" | grep -oE " ${ADDRESS//./\\.}/[0-9]+" | tr -d ' ')
    printf 'addr del %s dev %s\naddr replace %s dev %s\n' "$WIDE" "$CARD" "$FIRST" "$CARD" | sudo ip -batch -
    ip route | grep -q '^default' || sudo netplan apply
fi
ip -o -4 addr | grep -qF " $CONTROL/" || sudo ip addr add "$CONTROL/32" dev "$CARD"
if [ "$EDGE" = here ]; then
    command -v docker >/dev/null || sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq docker.io >/dev/null
    docker() { sudo docker "$@"; }; sudo usermod -aG docker "$USER"
    # The other server gets there by way of this one, and everything goes as it is.
    docker network create --subnet 192.168.77.0/24 --gateway 192.168.77.1 -o com.docker.network.bridge.name=lab0 \
        -o com.docker.network.bridge.enable_ip_masquerade=false -o com.docker.network.bridge.gateway_mode_ipv4=routed lab >/dev/null
    sudo sysctl -qw net.ipv4.ip_forward=1
    for way in -i -o; do sudo iptables -I DOCKER-USER $way lab0 -j ACCEPT; done
    sudo iptables -t nat -I POSTROUTING -s 192.168.77.0/24 -o "$CARD" -j MASQUERADE
    sudo iptables -t nat -I POSTROUTING -s 192.168.77.0/24 -d "${OTHER#*@}" -j RETURN
    ssh virtax-worker-1 "printf '%s\n' '[Unit]' 'Before=virtax-worker.service' 'After=network-online.target' 'Wants=network-online.target' '[Service]' 'Type=oneshot' 'ExecStart=/usr/sbin/ip route replace 192.168.77.0/24 via $ADDRESS' 'RemainAfterExit=yes' '[Install]' 'WantedBy=multi-user.target' | sudo tee /etc/systemd/system/way-to-lab.service >/dev/null
        sudo systemctl enable --now --quiet way-to-lab"
    PACKAGE=virtax-host-dkms_${VERSION}_all.deb IMAGE=$HOME/ingress-0; mkdir -p "$IMAGE"
    curl -fsSL "$RELEASES/releases/$VERSION/$PACKAGE" -o "$IMAGE/$PACKAGE"; ssh-keygen -y -f ~/.ssh/lab >"$IMAGE/lab.pub"
    image "$IMAGE"; host ingress-0 192.168.77.4 ""
    EDGE=lab@192.168.77.4; known virtax-ingress-0 "$EDGE"
    for _ in $(seq 60); do ssh -o ConnectTimeout=2 virtax-ingress-0 'sudo -n true' 2>/dev/null && break; sleep 1; done
fi
if [ -n "$EDGE" ]; then
    known virtax-ingress-0 "$EDGE"
    ssh virtax-ingress-0 'echo "$(hostname): kernel $(uname -r), $(nproc) processors, for whoever comes in"; sudo -n true'
    CARD_2=$(ssh virtax-ingress-0 'ip -4 route get 1.1.1.1' | grep -oP 'dev \K\S+')
fi
if [ -n "$CROWD" ]; then
    known virtax-crowd "$CROWD"
    ssh virtax-crowd 'command -v docker >/dev/null || { sudo apt-get update -qq && sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq docker.io >/dev/null; }; sudo usermod -aG docker "$USER"'
    command -v docker >/dev/null || sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq docker.io >/dev/null
fi
CARD_1=$(ssh virtax-worker-1 'ip -4 route get 1.1.1.1' | grep -oP 'dev \K\S+')
echo "from one to the other: $(ping -c 20 -i 0.2 -q "${OTHER#*@}" | tail -n 1)"

step "a pool for both, over NVMe/TCP"
sudo modprobe -a nvmet nvmet-tcp
mountpoint -q /sys/kernel/config || sudo mount -t configfs none /sys/kernel/config
SUBSYSTEM=nqn.2026-12.lab:pool NGUID=$(cat /proc/sys/kernel/random/uuid)
sudo bash -euc "cd /sys/kernel/config/nvmet
    mkdir -p subsystems/$SUBSYSTEM/namespaces/1 ports/1
    echo 1 >subsystems/$SUBSYSTEM/attr_allow_any_host
    cd subsystems/$SUBSYSTEM/namespaces/1; echo -n $DISK >device_path; echo $NGUID >device_nguid; echo 1 >enable
    cd /sys/kernel/config/nvmet/ports/1; echo tcp >addr_trtype; echo ipv4 >addr_adrfam; echo $ADDRESS >addr_traddr; echo 4420 >addr_trsvcid
    ln -s /sys/kernel/config/nvmet/subsystems/$SUBSYSTEM subsystems/$SUBSYSTEM"

step "virtax-install"
mkdir -p "$CLUSTER" && cd "$CLUSTER"
for file in virtax-install-linux-x86_64 SHA256SUMS; do curl -fsSLO "$RELEASES/latest/$file"; done
grep ' virtax-install-linux-x86_64$' SHA256SUMS | sha256sum -c
install -m 755 virtax-install-linux-x86_64 virtax-install
{
    cat <<TOML
[release]
version = "$VERSION"

[cluster]
name_servers = ["1.1.1.1", "8.8.8.8"]
addresses = "${MACHINES:-10.64.0.0/10}"

[cluster.worker.storage.target]
paths = ["$ADDRESS:4420"]
subsystem = "$SUBSYSTEM"

[cluster.worker.storage.pools.shared]
nguid = "$NGUID"

[[control]]
name = "ctl-0"
ssh = "virtax-worker-0"
at = "$CONTROL"
TOML
    [ -z "$EDGE" ] || cat <<TOML

[[cluster.ranges]]
name = "ports"
use = "ports"
blocks = ["${EDGE#*@}/32"]
only = [{ from = 30000, to = 32767 }]

[[ingress]]
name = "ingress-0"
ssh = "virtax-ingress-0"
at = "${EDGE#*@}"
addresses = ["${EDGE#*@}"]
edge = ["$CARD_2"]
TOML
    for n in 0 1; do
        [ $n = 0 ] && at=$ADDRESS card=$CARD || at=${OTHER#*@} card=$CARD_1
        id=$(cat /proc/sys/kernel/random/uuid)
        cat <<TOML

[[worker]]
name = "worker-$n"
ssh = "virtax-worker-$n"
at = "$at"
outside = "$card"
spare = 1
[worker.storage.target]
host_nqn = "nqn.2014-08.org.nvmexpress:uuid:$id"
host_id = "$id"
TOML
    done
} >cluster.toml
./virtax-install up cluster.toml

step "vx"
curl -fsSL "$RELEASES/install-vx.sh" | VIRTAX_VERSION="$VERSION" sh
umask 077
cat >"$CLUSTER/env" <<ENV
export PATH="\$HOME/.local/bin:\$PATH"
export VIRTAX_API="$CONTROL"
export VIRTAX_API_KEY="\$(cat "$CLUSTER/.virtax-state/api-key")"
ENV
# Root here has no names for them.
[ -z "$EDGE" ] || [ "$EDGE" = lab@192.168.77.4 ] || echo "export INGRESS=\"ssh -F $HOME/.ssh/config virtax-ingress-0 sudo\"" >>"$CLUSTER/env"
[ -z "$CROWD" ] || echo 'export DOCKER_HOST=ssh://virtax-crowd' >>"$CLUSTER/env"
. "$CLUSTER/env"
vx node list
step "up"
