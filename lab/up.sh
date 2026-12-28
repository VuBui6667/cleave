#!/usr/bin/env bash
# Installs Virtax on this one Linux host, over SSH to itself, as
# https://docs.virtax.dev/setup/install/one-server describes.
# With LAB_WORKERS=2 the host is the control node and the first worker, and a
# container on it is the second: with a network, disk, processes and BPF file
# system of its own, and a copy of its own of Virtax's kernel module, so that no
# byte of a machine's memory gets from one worker to the other but by the pool
# or the network. The pool is one for both, which the host serves over NVMe/TCP.
# One more container is the ingress node, by which clients from outside come in.
# For a host that is thrown away afterwards, and for no other: see below.
set -euo pipefail
[ "${THROWAWAY:-}" = yes ] || {
    echo "This is for a host that is thrown away afterwards. It deletes whole directories of other tools to make" \
        "room (/usr/lib/jvm, /opt/pipx, /home/linuxbrew and more), changes the firewall, and installs Virtax," \
        "which has no uninstall. If that is what you want: THROWAWAY=yes $0" >&2
    exit 1
}

VERSION="${VIRTAX_VERSION:-0.1.24}"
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
    /opt/hostedtoolcache /usr/local/share/powershell /usr/local/share/chromium /opt/microsoft /opt/google \
    /opt/az /opt/pipx /usr/lib/firefox /home/linuxbrew \
    /usr/local/julia* /usr/lib/jvm /usr/lib/google-cloud-sdk /usr/share/miniconda /usr/lib/llvm-16 /usr/lib/llvm-17 /usr/share/az_*
df -h / | tail -1

step "packages"
packages=(dkms "linux-headers-$(uname -r)" jq clang libbpf-dev)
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
    step "a second host"
    SECOND="$HOME/worker-1"
    PACKAGE=virtax-host-dkms_${VERSION}_all.deb
    mkdir -p "$SECOND/image"
    cp ~/.ssh/lab.pub "$SECOND/image/"
    curl -fsSL "$RELEASES/releases/$VERSION/$PACKAGE" -o "$SECOND/image/$PACKAGE"
    # The package is in the image for the installer: it finds the first
    # worker's module loaded, and leaves it alone only if it knows its source.
    docker build -q -t lab-worker --build-arg "KERNEL=$(uname -r)" -f - "$SECOND/image" <<'IMAGE' >/dev/null &
FROM ubuntu:24.04
ARG KERNEL
RUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
    systemd systemd-sysv dbus openssh-server sudo iproute2 nftables kmod e2fsprogs curl ca-certificates jq dkms gcc make linux-headers-$KERNEL >/dev/null
RUN useradd -m -s /bin/bash lab && echo 'lab ALL=(ALL) NOPASSWD:ALL' >/etc/sudoers.d/lab && install -d -o lab -m 700 /home/lab/.ssh && systemctl enable ssh
COPY *.deb /root/
RUN dpkg -i /root/*.deb
COPY --chown=lab lab.pub /home/lab/.ssh/authorized_keys
IMAGE
    IMAGE=$!
    # The kernel module again, under another name: a second host's own.
    (
        cd "$SECOND"
        dpkg-deb -x "image/$PACKAGE" .
        cd "usr/src/virtax-host-$VERSION"
        sed -i 's/virtax_host/virtax_host1/g' Kbuild
        sed -i 's/"virtax-\(control\|memory\|storage\)"/"virtax1-\1"/' c/*.c
        make >"$SECOND/make.log" 2>&1
        sudo insmod virtax_host1.ko
    )
    docker network create --subnet 192.168.77.0/24 --gateway 192.168.77.1 -o com.docker.network.bridge.name=lab0 lab >/dev/null
    sudo ip addr add 192.168.77.2/24 dev lab0 # the control node; the first worker and the pool are at .1
    wait $IMAGE
    # From 0.1.23 on Virtax looks whether a host has the modules that its kernel needs.
    KERNEL=/lib/modules/$(uname -r) MODULES=()
    for one in kernel modules.order modules.builtin modules.builtin.modinfo; do MODULES+=(-v "$KERNEL/$one:$KERNEL/$one:ro"); done
    host() { # name, address, and what comes before its init
        docker run -d --name "$1" --hostname "$1" --privileged --cgroupns private --network lab --ip "$2" \
            --tmpfs /run --tmpfs /run/lock --stop-signal SIGRTMIN+3 -v "$1:/var/lib/virtax" "${MODULES[@]}" lab-worker sh -c "
                rm -f /dev/virtax*; $3
                depmod
                tr -d - </proc/sys/kernel/random/uuid >/etc/machine-id # the image's is the same for all
                mount -t bpf bpf /sys/fs/bpf
                exec /sbin/init" >/dev/null
        known "virtax-$1" "$2" lab
    }
    host worker-1 192.168.77.3 'for one in control memory storage; do mknod -m 600 /dev/virtax-$one c $(tr : " " </sys/class/misc/virtax1-$one/dev); done'
    # Virtax wants the ingress node apart from the workers.
    host ingress-0 192.168.77.4 ""

    step "a pool for both, over NVMe/TCP"
    # By a loop device: straight from a file, the kernel's target fails a read
    # of which the page cache has only a part.
    sudo truncate -s 256G /var/lib/lab-pool
    POOL=$(sudo losetup --sector-size 4096 --show -f /var/lib/lab-pool)
    sudo modprobe -a nvmet nvmet-tcp
    mountpoint -q /sys/kernel/config || sudo mount -t configfs none /sys/kernel/config
    SUBSYSTEM=nqn.2026-12.lab:pool NGUID=$(cat /proc/sys/kernel/random/uuid)
    sudo bash -euc "cd /sys/kernel/config/nvmet
        mkdir -p subsystems/$SUBSYSTEM/namespaces/1 ports/1
        echo 1 >subsystems/$SUBSYSTEM/attr_allow_any_host
        cd subsystems/$SUBSYSTEM/namespaces/1; echo -n $POOL >device_path; echo $NGUID >device_nguid; echo 1 >enable
        cd /sys/kernel/config/nvmet/ports/1; echo tcp >addr_trtype; echo ipv4 >addr_adrfam; echo 192.168.77.1 >addr_traddr; echo 4420 >addr_trsvcid
        ln -s /sys/kernel/config/nvmet/subsystems/$SUBSYSTEM subsystems/$SUBSYSTEM"

    step "the other hosts answer"
    for one in worker-1 ingress-0; do
        for _ in $(seq 60); do ssh -o ConnectTimeout=2 virtax-$one 'sudo -n true' 2>/dev/null && break; sleep 1; done
        ssh virtax-$one 'hostname; systemctl is-system-running; ls -l /dev/kvm /dev/virtax* 2>/dev/null; findmnt -n /sys/fs/bpf /var/lib/virtax; ip -br -4 addr' || true
    done
fi

step "virtax-install"
mkdir -p "$CLUSTER" && cd "$CLUSTER"
curl -fsSLO "$RELEASES/latest/virtax-install-linux-x86_64"
curl -fsSLO "$RELEASES/latest/SHA256SUMS"
grep ' virtax-install-linux-x86_64$' SHA256SUMS | sha256sum -c
install -m 755 virtax-install-linux-x86_64 virtax-install
API=$ADDRESS
[ "$WORKERS" = 1 ] || API=192.168.77.2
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

[[cluster.ranges]]
name = "ports"
use = "ports"
blocks = ["192.168.77.4/32"]
only = [{ from = 30000, to = 32767 }]

[[ingress]]
name = "ingress-0"
ssh = "virtax-ingress-0"
at = "192.168.77.4"
addresses = ["192.168.77.4"]
edge = ["eth0"]

[cluster.worker.storage.target]
paths = ["192.168.77.1:4420"]
subsystem = "$SUBSYSTEM"

[cluster.worker.storage.pools.shared]
nguid = "$NGUID"

[[control]]
name = "ctl-0"
ssh = "virtax-lab"
at = "192.168.77.2"
TOML
    [ "$WORKERS" = 1 ] || for n in 0 1; do
        [ $n = 0 ] && ssh=virtax-lab at=192.168.77.1 card=$CARD || ssh=virtax-worker-1 at=192.168.77.3 card=eth0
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
