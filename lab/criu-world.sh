#!/usr/bin/env bash
# The world for criu.sh: two machines, `old` and `new`, each with Debian and
# Debian's own kernel, Podman and CRIU, on the network of the town that town.sh
# has made. With two workers there is one on each.
#
# They are `efi` machines, as CRIU needs a kernel with CONFIG_CHECKPOINT_RESTORE,
# and the one that Virtax starts for its `oci` machines has none. Nothing of
# Virtax runs inside an `efi` machine, so everything in there goes by ssh from the
# town's client. They have the town's label: clean.sh takes them away with it, and
# so does every trial of off.sh or live.sh, which begins with an empty town.
set -euo pipefail
. "$(dirname "$0")/here.sh"
. "$LAB/town/ids"
C=$LAB/town/criu LABEL=cleave-lab=town
[ ! -f "$C/ids" ] || { cat "$C/ids"; exit 0; }
mkdir -p "$C"; id() { jq -r .id; }
[ -e "$C/key" ] || ssh-keygen -q -t ed25519 -N '' -C lab -f "$C/key"

# Debian's disk is prepared from inside another machine, so that this needs
# neither root nor KVM here.
DISK=$(vx disk from-url https://cloud.debian.org/images/cloud/trixie/latest/debian-13-genericcloud-amd64.raw --name debian --label $LABEL --json | id)
BOOT=$(vx disk from-image docker.io/library/debian:13 --name helper-boot --label $LABEL --json | id)
vx disk wait "$DISK" >&2; vx disk wait "$BOOT" >&2; vx disk grow "$DISK" 8G >&2
HELPER=$(vx machine create "$BOOT" --name helper --label $LABEL --memory 1G --cpus 2 --net "eth0=$NET" --egress eth0=all --block "debian=$DISK" --json -- sleep 1000000 | id)
vx machine wait "$HELPER" running >&2
give "$HELPER" /key.pub <"$C/key.pub"
give "$HELPER" /prepare <<'P'
set -ex; export DEBIAN_FRONTEND=noninteractive
apt-get update -qq; apt-get install -y -qq --no-install-recommends fdisk cloud-guest-utils e2fsprogs
DISK=$(ls /dev/vd? | tail -n 1); growpart "$DISK" 1; e2fsck -fy "${DISK}1" || :; resize2fs "${DISK}1"; mount "${DISK}1" /mnt
for one in dev proc sys; do mount --bind /$one /mnt/$one; done
rm -f /mnt/etc/resolv.conf; cp /etc/resolv.conf /mnt/etc/resolv.conf
chroot /mnt sh -ec 'apt-get update -qq
    apt-get install -y -qq --no-install-recommends podman criu crun libcriu2 netavark aardvark-dns nftables openssh-server netcat-openbsd rsync curl
    touch /etc/cloud/cloud-init.disabled; ssh-keygen -A; systemctl enable ssh systemd-networkd
    mkdir -p /etc/containers; printf "[engine]\nevents_logger = \"file\"\n" >/etc/containers/containers.conf'
printf '[Match]\nType=ether\nName=e*\n[Network]\nDHCP=ipv4\n' >/mnt/etc/systemd/network/10-all.network
mkdir -p /mnt/root/.ssh; cp /key.pub /mnt/root/.ssh/authorized_keys; chmod 700 /mnt/root/.ssh
umount /mnt/dev /mnt/proc /mnt/sys /mnt; sync
P
run "$HELPER" bash /prepare >"$C/prepare" 2>&1 || { tail -n 5 "$C/prepare" >&2; exit 1; }
vx machine stop "$HELPER" >&2; vx machine wait "$HELPER" stopped >&2; vx machine remove "$HELPER" >&2; vx disk remove "$BOOT" >&2

OTHER=$(vx disk copy "$DISK" --name debian-2 --label $LABEL --json | id); vx disk wait "$OTHER" >&2
mapfile -t WORKERS < <(vx node list --json | jq -r '.members[] | select(.kind == "worker") | .name')
make() { vx machine create "$1" --kind efi --cpus 2 --memory 1G --name "$2" --label $LABEL --net "eth0=$NET" --egress eth0=all --known-as "eth0=$2" --on "$3" --json | id; }
OLD=$(make "$DISK" old "${WORKERS[0]}"); NEW=$(make "$OTHER" new "${WORKERS[-1]}")
vx machine wait "$OLD" running >&2; vx machine wait "$NEW" running >&2
give "$GUEST" /key <"$C/key"; run "$GUEST" sh -c 'chmod 600 /key; rm -f /known; command -v ssh || apk add -q openssh-client' >&2
AT_OLD=$(address "$OLD") AT_NEW=$(address "$NEW")
. "$(dirname "$0")/criu-common.sh"
for at in "$AT_OLD" "$AT_NEW"; do for _ in $(seq 60); do on "$at" true 2>/dev/null && break; sleep 1; done; done

# The two images, in both.
put "$AT_OLD" 'cat >/Containerfile' <<'F'
FROM docker.io/library/alpine:3.22
RUN apk add --no-cache nginx nginx-mod-rtmp
COPY live.conf /live.conf
F
put "$AT_OLD" 'cat >/live.conf' <<'F'
load_module /usr/lib/nginx/modules/ngx_rtmp_module.so;
user root; daemon off; worker_processes 1; error_log stderr; events {}
rtmp { server { listen 1935; application live { live on; hls on; hls_path /hls; hls_fragment 2s; hls_playlist_length 20s; } } }
http { access_log off; server { listen 8080; root /hls; } }
F
on "$AT_OLD" 'cd /; podman build -q -t live . && podman pull -q docker.io/library/postgres:17-alpine && podman save -q -m -o /images.tar localhost/live docker.io/library/postgres:17-alpine' >&2
put "$AT_OLD" 'cat >/lab.key; chmod 600 /lab.key' <"$C/key"
on "$AT_OLD" "rsync -e 'ssh -i /lab.key -o StrictHostKeyChecking=no -o LogLevel=ERROR' /images.tar root@$AT_NEW:/ && rm /images.tar" >&2
on "$AT_NEW" 'podman load -q -i /images.tar && rm /images.tar; podman run --rm localhost/live true' >&2
on "$AT_OLD" 'uname -r; criu --version; podman --version; crun --version | head -n 1; criu check' | tee "$C/versions" >&2
printf 'AT_OLD=%s\nAT_NEW=%s\n' "$AT_OLD" "$AT_NEW" | tee "$C/ids"
