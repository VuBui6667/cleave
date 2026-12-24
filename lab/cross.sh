#!/usr/bin/env bash
# One crossing by hand: a pg_dump that blocks an ALTER TABLE, and with it a
# shop, leaves with a copy of the machine. NAME tells runs apart; FAULT=hold
# leaves the hold out, to see that the check of the file notices.
set -uo pipefail
. "$HOME/virtax/env"; . "$HOME/world/ids"
NAME=${NAME:-one} FAULT=${FAULT:-} CUT=${CUT:-$RANDOM}
R=$HOME/world/$NAME; rm -rf "$R"; mkdir -p "$R"
START=$(date +%s%N)
say() { printf '%8.3f %s\n' "$((($(date +%s%N) - START) / 1000000))e-3" "$*"; }
die() { say "STOP: $*"; exit 1; }
run() { local m=$1; shift; vx machine exec --no-terminal "$m" -- "$@"; }
sql() { local m=$1; shift; run "$m" psql -U postgres -XAtqc "$*"; }
cleave() { sudo /usr/local/bin/cleave "$@"; }

vx machine exec --no-terminal --input "$CLIENT" -- sh -c 'cat >/tmp/dump' <<'DUMP'
set -o pipefail
name=$1 snapshot=$2 pause=$3
: >/tmp/$name.times
rm -f /tmp/$name.fifo; mkfifo /tmp/$name.fifo; wc -c </tmp/$name.fifo >/tmp/$name.bytes &
PGAPPNAME=$name pg_dump -h db -U postgres -t orders --snapshot="$snapshot" --restrict-key=cleave 2>/tmp/$name.err |
    while dd bs=64k count=32 iflag=fullblock of=/tmp/$name.part 2>/dev/null && [ -s /tmp/$name.part ]; do
        read -r up _ </proc/uptime; echo "$up" >>/tmp/$name.times
        cat /tmp/$name.part; [ "$pause" = 0 ] || sleep "$pause"
    done | tee /tmp/$name.fifo | grep -v setval | md5sum >/tmp/$name.md5
echo "$name: pg_dump ended with $?"; wait
cat /tmp/$name.err
awk -v n=$name 'NR>1 && $1-l>m {m=$1-l; at=NR} {l=$1} END {print n ": longest silence", m, "s, at piece", at, "of", NR}' /tmp/$name.times
echo "$name: $(cat /tmp/$name.bytes) bytes, $(cat /tmp/$name.md5)"
rm -f /tmp/$name.part /tmp/$name.fifo
DUMP

say "the shop opens"
run "$CLIENT" sh -c "echo \"insert into orders(note) values ('shop')\" >/tmp/shop; exec pgbench -h db -U postgres -n -c 2 -R 40 -P 1 -T ${SHOP:-45} -f /tmp/shop postgres" >"$R/shop" 2>&1 &
sleep 2
run "$DB" sh -c 'psql -U postgres -XAtq -c "begin isolation level repeatable read" -c "select pg_export_snapshot()" -c "select pg_sleep(600)"' >"$R/snapshot" 2>&1 &
sleep 1; SNAPSHOT=$(head -1 "$R/snapshot"); say "snapshot $SNAPSHOT"
run "$CLIENT" sh /tmp/dump twin "$SNAPSHOT" 0 2>&1 | tee "$R/twin"
run "$CLIENT" sh /tmp/dump lifted "$SNAPSHOT" 0.05 >"$R/lifted" 2>&1 & DUMP=$!
sleep 2; sql "$DB" "select pg_terminate_backend(pid) from pg_stat_activity where query like '%pg_sleep(600)%' and pid <> pg_backend_pid()" >/dev/null
say "the dump runs"
(run "$DB" psql -U postgres -XAtqc "alter table orders add column if not exists c_$CUT int"; say "the ALTER TABLE is through") & ALTER=$!
sleep 2

TAP=$(cleave tap "$DB")
OLD=$(vx machine get "$DB" --json | jq -r '.. | .address? // empty' | grep -m1 -oE '^10\.[0-9.]+')
cleave guard "$TAP" || die "no valve"
run "$DB" sh -c "ip addr add $OLD/32 dev lo 2>/dev/null; echo 2 >/proc/sys/net/ipv4/conf/all/arp_announce"
IFS='|' read -r PID PEER PORT < <(sql "$DB" "select pid, host(client_addr), client_port from pg_stat_activity where application_name = 'lifted'")
[ -n "${PORT:-}" ] || die "no connection to lift"
BORN=$(sql "$DB" "select pg_postmaster_start_time()")
say "tap $TAP, backend $PID, $OLD:5432=$PEER:$PORT; waiting on locks: $(sql "$DB" "select count(*) from pg_locks where not granted")"
FIRST=$(vx machine capture "$DB" --name "$NAME-first" --json | jq -r .id); vx point wait "$FIRST" >/dev/null 2>&1; say "first capture"

[ "$FAULT" = hold ] || { cleave hold "$CUT" "$TAP" "$OLD:5432=$PEER:$PORT" || die "no hold"; }
HELD=$(date +%s%N); say "held"
POINT=$(vx machine capture "$DB" --name "$NAME" --json | jq -r .id); say "captured"
vx point wait "$POINT" >/dev/null 2>&1 || die "the point is not kept"; say "the point is ready"
DISK=$(vx disk copy "$(vx point get "$POINT" --json | jq -r '.disks[] | select(.name == "boot") | .disk')" --name "$NAME" --json | jq -r .id)
vx disk wait "$DISK" >/dev/null 2>&1; say "the disk is copied"
COPY=$(vx machine create "$DISK" --point "$POINT" --name "db-$NAME" --net "eth0=$EMPTY" --egress eth0=none --json | jq -r .id)
CTAP=$(cleave tap "$COPY"); cleave fence "$CTAP" || die "fence"
NEW=$(vx machine get "$COPY" --json | jq -r '.. | .address? // empty' | grep -m1 -oE '^10\.[0-9.]+'); say "the copy $COPY has $NEW"
for _ in $(seq 200); do [ "$(sql "$COPY" "select 1" 2>/dev/null)" = 1 ] && break; sleep 0.01; done
sql "$COPY" "select count(pg_terminate_backend(pid)) from pg_stat_activity where backend_type = 'client backend' and pid <> pg_backend_pid() and application_name <> 'lifted'" | sed 's/^/          sessions ended in the copy: /'
say "the copy answers"
[ "$FAULT" != hold ] || cleave hold "$CUT" "$TAP" "$OLD:5432=$PEER:$PORT"
cleave give "$CUT" "$CTAP" "$NEW" || die "not given"
say "given; held for $((($(date +%s%N) - HELD) / 1000000)) ms"
say "ended at the original: $(sql "$DB" "select pg_terminate_backend($PID)")"
sleep 1
say "in the copy: $(sql "$COPY" "select pid, state, wait_event, pg_postmaster_start_time() = '$BORN' from pg_stat_activity where application_name = 'lifted'")"
run "$COPY" sh -c 'ip -4 -o a'
wait $ALTER; timeout "${DUMPTIME:-25}" tail --pid=$DUMP -f /dev/null || say "the dump did not end"
cat "$R/lifted"; cleave show
[ "$(awk '/bytes/{print $2,$4}' "$R/twin")" = "$(awk '/bytes/{print $2,$4}' "$R/lifted")" ] && say "SAME FILE" || say "THE FILE DIFFERS"
grep progress "$R/shop" | awk '{printf "%s:%s ", $2, $4} END {print ""}'
say "orders at the original: $(sql "$DB" "select count(*), count(*) filter (where note = 'shop') from orders")"
(vx machine stop "$COPY"; vx machine wait "$COPY" stopped; vx machine remove "$COPY" --disks all; vx point remove "$POINT"; vx point remove "$FIRST") >"$R/clean" 2>&1; cleave forget "$CUT"; kill $(jobs -p) 2>/dev/null
say "done"
