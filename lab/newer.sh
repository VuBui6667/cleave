#!/usr/bin/env bash
# The Virtax of up.sh gets a newer release, as https://docs.virtax.dev/setup/upgrades describes, while the machines run:
# lab/newer.sh VERSION, with two workers. Each worker is emptied before it gets what is new, so the machines move to the
# other one and back. What the system in them runs on is still the older kernel: Virtax gives them the newer one when they
# start again.
set -euo pipefail
NEW=${1:?}
. "$(dirname "$0")/here.sh"
RELEASES=https://storage.googleapis.com/virtax-releases
PACKAGE=virtax-host-dkms_${NEW}_all.deb PLACE=$HOME/worker-1/$NEW
# The second worker has a kernel module of its own, which the installer does not know of: see up.sh. So it gets the newer
# one by itself, when nothing of Virtax runs there any more and before anything of it starts again. And the installer asks
# there with python3 what the module still has.
docker exec worker-1 sh -c 'command -v python3 || { apt-get update -qq; DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends python3; }' >/dev/null 2>&1
rm -rf "$PLACE"; mkdir -p "$PLACE"; cd "$PLACE"
curl -fsSLO "$RELEASES/releases/$NEW/$PACKAGE"; dpkg-deb -x "$PACKAGE" .
cd "usr/src/virtax-host-$NEW"
sed -i 's/virtax_host/virtax_host1/g' Kbuild
sed -i 's/"virtax-\(control\|memory\|storage\)"/"virtax1-\1"/' c/*.c
make >"$PLACE/make.log" 2>&1
docker cp -q virtax_host1.ko worker-1:/root/virtax_host1.ko
# The module that the installer finds loaded there is the first worker's, and it wants to know whose file that is.
docker cp -q "$PLACE/$PACKAGE" worker-1:/root/; docker exec worker-1 sh -c "dpkg -i /root/$PACKAGE" >"$PLACE/dpkg.log" 2>&1
docker exec -i worker-1 sh -c 'cat >/root/its-module && chmod +x /root/its-module' <<'IT'
#!/bin/sh -e
[ -e /root/virtax_host1.ko ] && [ -d "/usr/src/virtax-host-NEW" ] || exit 0
rmmod virtax_host1; insmod /root/virtax_host1.ko; rm /root/virtax_host1.ko
for one in control memory storage; do rm -f /dev/virtax-$one; mknod -m 600 /dev/virtax-$one c $(tr : " " </sys/class/misc/virtax1-$one/dev); done
IT
docker exec worker-1 sh -ec "sed -i s/virtax-host-NEW/virtax-host-$NEW/ /root/its-module
    mkdir -p /etc/systemd/system/virtax-storage.service.d
    printf '%s\n' '[Service]' 'ExecStartPre=/root/its-module' >/etc/systemd/system/virtax-storage.service.d/lab.conf; systemctl daemon-reload"
cd "$(dirname "$(readlink -f "$HOME/virtax/cluster.toml")")"
sed -i "s/^version = .*/version = \"$NEW\"/" cluster.toml
./virtax-install up cluster.toml
curl -fsSL "$RELEASES/install-vx.sh" | VIRTAX_VERSION=$NEW sh >/dev/null
vx node list
