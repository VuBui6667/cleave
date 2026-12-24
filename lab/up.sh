#!/usr/bin/env bash
# Installs Virtax on this one Linux host, over SSH to itself, as
# https://docs.virtax.dev/setup/install/one-server describes.
# With LAB_WORKERS=2 the host is the control node and the first worker, and a
# virtual machine on it, with a kernel and a host module of its own, is the
# second worker. Both use one pool, which the host serves over NVMe/TCP.
# For a throwaway host only: Virtax has no uninstall.
set -euo pipefail

VERSION="${VIRTAX_VERSION:-0.1.19}"
RELEASES=https://storage.googleapis.com/virtax-releases
CLUSTER="${VIRTAX_CLUSTER:-$HOME/virtax}"
WORKERS="${LAB_WORKERS:-1}"

step() { printf '\n== %s (at %s s)\n' "$*" "$SECONDS"; }

step "this host"
echo "$(. /etc/os-release && echo "$PRETTY_NAME"), kernel $(uname -r), $(nproc) processors, $(free -m | awk '/Mem:/{print $2}') MiB of memory"
grep -m1 'model name' /proc/cpuinfo; grep -m1 -oE 'vmx|svm' /proc/cpuinfo || echo "no vmx or svm"
df -h / | tail -1
ls -l /dev/kvm

# Virtax keeps 20 GiB of a worker's disk free and lets every write of a machine
# wait below that: a machine then never gets past its boot. A runner starts with
# 13 GiB, so what it brings for other people's builds goes.
step "room on the disk"
sudo rm -rf /usr/local/lib/android /usr/share/dotnet /opt/ghc /usr/local/.ghcup /usr/share/swift \
    /opt/hostedtoolcache/CodeQL /usr/local/share/powershell /usr/local/share/chromium /opt/microsoft /opt/google \
    /usr/local/julia* /usr/lib/jvm /usr/lib/google-cloud-sdk /usr/share/miniconda /usr/lib/llvm-16 /usr/lib/llvm-17 /usr/share/az_*
df -h / | tail -1

VM="$HOME/worker-1"
if [ "$WORKERS" = 2 ]; then
    mkdir -p "$VM"
    curl -fsSL -o "$VM/image" https://cloud-images.ubuntu.com/releases/26.04/release/ubuntu-26.04-server-cloudimg-amd64.img &
    IMAGE=$!
fi

step "packages"
packages=(dkms "linux-headers-$(uname -r)" jq clang libbpf-dev)
[ "$WORKERS" = 1 ] || packages+=("linux-modules-extra-$(uname -r)" qemu-system-x86 qemu-utils cloud-image-utils)
if ! dpkg -s "${packages[@]}" >/dev/null 2>&1; then
    sudo apt-get update -qq
    sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends "${packages[@]}" >/dev/null
fi

step "SSH to itself"
CARD=$(ip -4 route get 1.1.1.1 | grep -oP 'dev \K\S+')
ADDRESS=$(ip -4 route get 1.1.1.1 | grep -oP 'src \K\S+')
install -d -m 700 ~/.ssh
[ -f ~/.ssh/lab ] || ssh-keygen -q -t ed25519 -N '' -f ~/.ssh/lab
grep -qf ~/.ssh/lab.pub ~/.ssh/authorized_keys 2>/dev/null || cat ~/.ssh/lab.pub >>~/.ssh/authorized_keys
chmod 600 ~/.ssh/authorized_keys
known() { # name, address, user
    grep -q "Host $1\$" ~/.ssh/config 2>/dev/null || cat >>~/.ssh/config <<CONFIG
Host $1
    HostName $2
    User $3
    IdentityFile ~/.ssh/lab
    StrictHostKeyChecking accept-new
CONFIG
}
known virtax-lab "$ADDRESS" "$USER"
sudo systemctl start ssh
ssh virtax-lab 'sudo -n true'
echo "card $CARD, address $ADDRESS"

step "what machines send and receive may pass this host's firewall"
let_pass() { sudo iptables -C FORWARD "$@" -j ACCEPT 2>/dev/null || sudo iptables -I FORWARD "$@" -j ACCEPT; }
let_pass -s 10.64.0.0/10
let_pass -d 10.64.0.0/10 -m conntrack --ctstate RELATED,ESTABLISHED

if [ "$WORKERS" = 2 ]; then
    step "a second host: a virtual machine"
    sudo ip link add lab0 type bridge
    sudo ip addr add 10.77.0.1/24 dev lab0 # the first worker, the pool, and the way out of the second
    sudo ip addr add 10.77.0.2/24 dev lab0 # the control node
    sudo ip link set lab0 up
    sudo ip tuntap add lab1 mode tap
    sudo ip link set lab1 master lab0 up
    sudo sysctl -qw net.ipv4.ip_forward=1
    let_pass -i lab0
    let_pass -o lab0
    sudo iptables -t nat -I POSTROUTING -s 10.77.0.0/24 -o "$CARD" -j MASQUERADE
    cat >"$VM/user" <<USER
#cloud-config
hostname: worker-1
users:
  - {name: lab, sudo: "ALL=(ALL) NOPASSWD:ALL", shell: /bin/bash, ssh_authorized_keys: ["$(cat ~/.ssh/lab.pub)"]}
package_update: false
bootcmd:
  - systemctl mask --now apt-daily.timer apt-daily-upgrade.timer unattended-upgrades.service
USER
    cat >"$VM/network" <<NETWORK
version: 2
ethernets:
  card0:
    match: {macaddress: "52:54:00:4d:00:03"}
    set-name: card0
    addresses: [10.77.0.3/24]
    routes: [{to: default, via: 10.77.0.1}]
    nameservers: {addresses: [1.1.1.1, 8.8.8.8]}
NETWORK
    wait $IMAGE
    cloud-localds --network-config="$VM/network" "$VM/seed" "$VM/user"
    qemu-img create -q -f qcow2 -b "$VM/image" -F qcow2 "$VM/disk" 80G
    sudo qemu-system-x86_64 -name worker-1 -machine q35,accel=kvm -cpu host -smp 2 -m "${LAB_SECOND_MEMORY:-3072}" \
        -drive "file=$VM/disk,if=virtio,format=qcow2,cache=unsafe,discard=unmap" -drive "file=$VM/seed,if=virtio,format=raw,readonly=on" \
        -netdev tap,id=card,ifname=lab1,script=no,downscript=no,vhost=on -device virtio-net-pci,netdev=card,mac=52:54:00:4d:00:03 \
        -display none -serial "file:$VM/console" -daemonize -pidfile "$VM/pid"
    known virtax-lab-1 10.77.0.3 lab

    step "a pool for both, over NVMe/TCP"
    sudo truncate -s 256G /var/lib/lab-pool
    sudo modprobe -a nvmet nvmet-tcp
    mountpoint -q /sys/kernel/config || sudo mount -t configfs none /sys/kernel/config
    SUBSYSTEM=nqn.2026-12.lab:pool NGUID=$(cat /proc/sys/kernel/random/uuid)
    sudo bash -euc "cd /sys/kernel/config/nvmet
        mkdir -p subsystems/$SUBSYSTEM/namespaces/1 ports/1
        echo 1 >subsystems/$SUBSYSTEM/attr_allow_any_host
        cd subsystems/$SUBSYSTEM/namespaces/1; echo -n /var/lib/lab-pool >device_path; echo $NGUID >device_nguid; echo 1 >buffered_io; echo 1 >enable
        cd /sys/kernel/config/nvmet/ports/1; echo tcp >addr_trtype; echo ipv4 >addr_adrfam; echo 10.77.0.1 >addr_traddr; echo 4420 >addr_trsvcid
        ln -s /sys/kernel/config/nvmet/subsystems/$SUBSYSTEM subsystems/$SUBSYSTEM"

    step "the second host answers"
    for _ in $(seq 120); do ssh -o ConnectTimeout=2 virtax-lab-1 'cloud-init status --wait >/dev/null; sudo -n true' 2>/dev/null && break; sleep 1; done
    ssh virtax-lab-1 'echo "$(. /etc/os-release && echo "$PRETTY_NAME"), kernel $(uname -r), $(nproc) processors, $(free -m | awk "/Mem:/{print \$2}") MiB of memory"; ls -l /dev/kvm; df -h / | tail -1'
fi

step "virtax-install"
mkdir -p "$CLUSTER" && cd "$CLUSTER"
curl -fsSLO "$RELEASES/latest/virtax-install-linux-x86_64"
curl -fsSLO "$RELEASES/latest/SHA256SUMS"
grep ' virtax-install-linux-x86_64$' SHA256SUMS | sha256sum -c
install -m 755 virtax-install-linux-x86_64 virtax-install
API=$ADDRESS
[ "$WORKERS" = 1 ] || API=10.77.0.2
{
    cat <<TOML
[release]
version = "$VERSION"

[cluster]
name_servers = ["1.1.1.1", "8.8.8.8"]
TOML
    [ "$WORKERS" = 1 ] && cat <<TOML
ssh = "virtax-lab"
at = "$ADDRESS"

[[cluster.ranges]]
name = "ports"
use = "ports"
blocks = ["$ADDRESS/32"]
only = [{ from = 30000, to = 32767 }]

[[cluster.ranges]]
name = "hosts"
use = "hosts"
blocks = ["$ADDRESS/32"]

[cluster.worker]
outside = "$CARD"

[[control]]
name = "ctl-0"

[[worker]]
name = "worker-0"
[worker.storage.pools.local]
file = "/var/lib/virtax/pool.img"
size = "${VIRTAX_POOL:-60GiB}"

[[ingress]]
name = "ingress-0"
addresses = ["$ADDRESS"]
TOML
    [ "$WORKERS" = 1 ] || cat <<TOML

[cluster.worker.storage.target]
paths = ["10.77.0.1:4420"]
subsystem = "$SUBSYSTEM"

[cluster.worker.storage.pools.shared]
nguid = "$NGUID"

[[control]]
name = "ctl-0"
ssh = "virtax-lab"
at = "10.77.0.2"
TOML
    [ "$WORKERS" = 1 ] || for n in 0 1; do
        [ $n = 0 ] && ssh=virtax-lab at=10.77.0.1 card=$CARD || ssh=virtax-lab-1 at=10.77.0.3 card=card0
        id=$(cat /proc/sys/kernel/random/uuid)
        cat <<TOML

[[worker]]
name = "worker-$n"
ssh = "$ssh"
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
[ -z "${GITHUB_ACTIONS:-}" ] || echo "::add-mask::$(cat .virtax-state/api-key)"
umask 077
cat >"$CLUSTER/env" <<ENV
export PATH="\$HOME/.local/bin:\$PATH"
export VIRTAX_API="$API"
export VIRTAX_API_KEY="\$(cat "$CLUSTER/.virtax-state/api-key")"
ENV
. "$CLUSTER/env"
vx node list
step "up"
