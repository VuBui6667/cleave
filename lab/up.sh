#!/usr/bin/env bash
# Installs Virtax on this one Linux host, over SSH to itself, as
# https://docs.virtax.dev/setup/install/one-server describes.
# For a throwaway host only: Virtax has no uninstall.
set -euo pipefail

VERSION="${VIRTAX_VERSION:-0.1.19}"
RELEASES=https://storage.googleapis.com/virtax-releases
CLUSTER="${VIRTAX_CLUSTER:-$HOME/virtax}"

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

step "packages"
if ! dpkg -s dkms "linux-headers-$(uname -r)" jq clang libbpf-dev >/dev/null 2>&1; then
    sudo apt-get update -qq
    sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq dkms "linux-headers-$(uname -r)" jq clang libbpf-dev >/dev/null
fi

step "SSH to itself"
CARD=$(ip -4 route get 1.1.1.1 | grep -oP 'dev \K\S+')
ADDRESS=$(ip -4 route get 1.1.1.1 | grep -oP 'src \K\S+')
install -d -m 700 ~/.ssh
[ -f ~/.ssh/lab ] || ssh-keygen -q -t ed25519 -N '' -f ~/.ssh/lab
grep -qf ~/.ssh/lab.pub ~/.ssh/authorized_keys 2>/dev/null || cat ~/.ssh/lab.pub >>~/.ssh/authorized_keys
chmod 600 ~/.ssh/authorized_keys
grep -q 'Host virtax-lab' ~/.ssh/config 2>/dev/null || cat >>~/.ssh/config <<CONFIG
Host virtax-lab
    HostName $ADDRESS
    User $USER
    IdentityFile ~/.ssh/lab
    StrictHostKeyChecking accept-new
CONFIG
sudo systemctl start ssh
ssh virtax-lab 'sudo -n true'
echo "card $CARD, address $ADDRESS"

step "what machines send and receive may pass this host's firewall"
sudo iptables -C FORWARD -s 10.64.0.0/10 -j ACCEPT 2>/dev/null || sudo iptables -I FORWARD -s 10.64.0.0/10 -j ACCEPT
sudo iptables -C FORWARD -d 10.64.0.0/10 -m conntrack --ctstate RELATED,ESTABLISHED -j ACCEPT 2>/dev/null ||
    sudo iptables -I FORWARD -d 10.64.0.0/10 -m conntrack --ctstate RELATED,ESTABLISHED -j ACCEPT

step "virtax-install"
mkdir -p "$CLUSTER" && cd "$CLUSTER"
curl -fsSLO "$RELEASES/latest/virtax-install-linux-x86_64"
curl -fsSLO "$RELEASES/latest/SHA256SUMS"
grep ' virtax-install-linux-x86_64$' SHA256SUMS | sha256sum -c
install -m 755 virtax-install-linux-x86_64 virtax-install
cat >cluster.toml <<TOML
[release]
version = "$VERSION"

[cluster]
ssh = "virtax-lab"
at = "$ADDRESS"
name_servers = ["1.1.1.1", "8.8.8.8"]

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
./virtax-install up cluster.toml

step "vx"
curl -fsSL "$RELEASES/install-vx.sh" | VIRTAX_VERSION="$VERSION" sh
[ -z "${GITHUB_ACTIONS:-}" ] || echo "::add-mask::$(cat .virtax-state/api-key)"
umask 077
cat >"$CLUSTER/env" <<ENV
export PATH="\$HOME/.local/bin:\$PATH"
export VIRTAX_API="$ADDRESS"
export VIRTAX_API_KEY="\$(cat "$CLUSTER/.virtax-state/api-key")"
ENV
. "$CLUSTER/env"
vx node list
step "up"
