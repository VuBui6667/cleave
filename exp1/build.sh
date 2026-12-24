#!/bin/bash
# Builds the eBPF programs and a RAM-only guest (kernel + Postgres in an initramfs).
# KERNEL must point to an Ubuntu vmlinuz; OUT is where the images go.
set -e
cd "$(dirname "$0")"; : "${KERNEL:?}" "${OUT:?}"
clang -O2 -g -target bpf -I/usr/include/$(uname -m)-linux-gnu -c flow.bpf.c -o flow.bpf.o
clang -O2 flowctl.c -o flowctl -lbpf
R=$OUT/root; rm -rf "$R"; PG=/usr/lib/postgresql/16
mkdir -p "$R"/{bin,etc,proc,sys,dev,tmp,lib64,data,usr/share/postgresql,run/postgresql}
cp /bin/busybox "$R/bin/"; for a in sh ip mount su ln mkdir cat sleep; do ln -s busybox "$R/bin/$a"; done
mkdir -p "$R$PG"; cp -a $PG/bin $PG/lib "$R$PG/"; cp -a /usr/share/postgresql/16 "$R/usr/share/postgresql/"
rm -rf "$R$PG/lib/bitcode"; [ -d /usr/share/zoneinfo ] && cp -a /usr/share/zoneinfo "$R/usr/share/"
ldd $PG/bin/postgres | grep -oE '/[^ ]+' | sort -u | while read l; do mkdir -p "$R$(dirname $l)"; cp -L "$l" "$R$l"; done
echo 'root:x:0:0::/:/bin/sh
postgres:x:100:100::/data:/bin/sh' > "$R/etc/passwd"; echo 'postgres:x:100:' > "$R/etc/group"
D=$OUT/pgdata; rm -rf "$D"; mkdir -p "$D"; chown postgres "$D"; chmod 755 "$OUT"
su postgres -s /bin/bash -c "$PG/bin/initdb -D $D -A trust --no-locale -E UTF8 -N" >/dev/null
echo "host all all 0.0.0.0/0 trust" >> "$D/pg_hba.conf"
printf "listen_addresses='*'\nfsync=off\nshared_buffers=32MB\njit=off\nunix_socket_directories='/tmp'\ndynamic_shared_memory_type=sysv\ntimezone='UTC'\nlog_timezone='UTC'\n" >> "$D/postgresql.conf"
rm -rf "$R/data"; cp -a "$D" "$R/data"; chown -R 100:100 "$R/data"; chmod 700 "$R/data"; chmod 1777 "$R/tmp"
cat > "$R/init" <<'I'
#!/bin/sh
export PATH=/bin
mount -t proc p /proc; mount -t sysfs s /sys; mount -t devtmpfs d /dev
ip link set lo up; ip addr add 10.0.0.2/24 dev eth0; ip link set eth0 up
ip neigh add 10.0.0.1 lladdr 02:00:00:00:00:01 nud permanent dev eth0
ip route add default via 10.0.0.1
echo GUEST-UP
su postgres -c "/usr/lib/postgresql/16/bin/postgres -D /data"
echo POSTGRES-EXITED; exec sh
I
chmod +x "$R/init"; (cd "$R" && find . | cpio -o -H newc --quiet | gzip -1) > "$OUT/guest.gz"
cp "$KERNEL" "$OUT/vmlinuz"; ls -la "$OUT"/*.gz "$OUT/vmlinuz"
