#!/usr/bin/env bash
# Sourced by up.sh and servers.sh: containers on this server that Virtax takes for hosts of their own, with a network, disk,
# processes and BPF file system of their own. They are in the network `lab`, and their user lab may do everything.

# Their image, from a directory with our key and Virtax's package for the host.
image() {
    docker build -q -t lab-worker --build-arg "KERNEL=$(uname -r)" -f - "$1" <<'IMAGE' >/dev/null
FROM ubuntu:24.04
ARG KERNEL
RUN apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
    systemd systemd-sysv dbus openssh-server sudo iproute2 nftables kmod e2fsprogs curl ca-certificates jq dkms gcc make linux-headers-$KERNEL >/dev/null
RUN useradd -m -s /bin/bash lab && echo 'lab ALL=(ALL) NOPASSWD:ALL' >/etc/sudoers.d/lab && install -d -o lab -m 700 /home/lab/.ssh && systemctl enable ssh
COPY *.deb /root/
RUN dpkg -i /root/*.deb
COPY --chown=lab lab.pub /home/lab/.ssh/authorized_keys
IMAGE
}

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
}
