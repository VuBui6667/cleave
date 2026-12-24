#!/usr/bin/env bash
# `off` by hand: the database's container leaves its machine for a copy, while
# an app transfers money, a report is read, and a client from outside talks to
# it by a published port. What stays reaches it by a tunnel in its old place.
set -uo pipefail
. "$HOME/virtax/env"; . "$HOME/town/ids"
NAME=${1:-off}; R=$HOME/town/$NAME; [ ! -f "$R/left" ] || mv "$R/left" "$HOME/town/left.$$"; rm -rf "$R"; mkdir -p "$R"; START=$(date +%s%N); BAD=
say() { printf '%8.3f %s\n' "$((($(date +%s%N) - START) / 1000000))e-3" "$*"; }
fail() { say "FAILED: $*"; BAD=1; }
run() { local m=$1; shift; vx machine exec --no-terminal "$m" -- "$@"; }
give() { vx machine exec --no-terminal --input "$1" -- sh -c "cat >$2"; }
dsql() { run "$1" docker exec shop-db-1 psql -U postgres -XAtqc "$2"; }

give "$HOST" /shop/cut <<'S'
# In the original and, being there when it is copied, in the copy.
set -e
n=$(docker exec shop-db-1 cat /sys/class/net/eth0/iflink)
port=$(ip -o link | sed -n "s/^$n: \([^@:]*\).*/\1/p")
bridge=$(basename "$(readlink /sys/class/net/$port/master)")
echo "port=$port bridge=$bridge" >/shop/where
group() { for id in $(docker ps -q --no-trunc "$@"); do ls -d /sys/fs/cgroup/docker/$id; done; }
group >/shop/all; group --filter name=shop-db-1 >/shop/db; grep -vxFf /shop/db /shop/all >/shop/rest
S
give "$HOST" /shop/freeze <<'S'
set -e; . /shop/where
ip link set "$port" down
# Not docker pause: one after the other it takes most of a second.
for g in $(cat /shop/all); do echo 1 >$g/cgroup.freeze; done
for g in $(cat /shop/all); do until grep -q "frozen 1" $g/cgroup.events; do :; done; done
S
give "$HOST" /shop/thaw_rest <<'S'
for g in $(cat /shop/rest); do echo 0 >$g/cgroup.freeze; done
S
give "$HOST" /shop/tunnel <<'S'
# tunnel OTHER: the bridge goes on in the other machine
. /shop/where
ip link add cleave0 type geneve id 7 remote "$1" dstport 6081 && ip link set cleave0 mtu 1500 master "$bridge" up
S
give "$HOST" /shop/arrive <<'S'
# arrive NEW ORIGINAL: in the copy, before the database wakes
set -e; . /shop/where
until ip -4 -o addr show dev eth0 | grep -q " $1/"; do sleep 0.01; done
for one in $(ls /sys/class/net/$bridge/brif); do [ "$one" = "$port" ] || ip link set "$one" nomaster down; done
ip addr flush dev "$bridge"
ip link set "$bridge" address 02:c1:ea:7e:00:01
echo 0 >/proc/sys/net/bridge/bridge-nf-call-iptables
sh /shop/tunnel "$2"
ip link set "$port" up
echo arrived
S
# Anew: an earlier trial left the database paused here and running elsewhere.
# Its machine and points go, or the worker runs out of memory and disk.
for old in "$HOME"/town/*/left "$HOME"/town/left.*; do
    [ -f "$old" ] || continue
    ( . "$old"; [ -z "$COPY" ] || { vx machine stop "$COPY"; vx machine wait "$COPY" stopped; vx machine remove "$COPY" --disks all; }
      for one in $POINT $FIRST; do vx point remove "$one"; done ) >/dev/null 2>&1; rm -f "$old"
done
run "$HOST" sh -c 'ip link del cleave0; cd /shop; for g in $(cat /shop/all); do echo 0 >$g/cgroup.freeze; done; docker compose up -d --force-recreate -t 1
    until docker exec shop-app-1 psql -XAtc "select 1"; do sleep 0.3; done; sleep 1; docker exec shop-app-1 pgbench -q -i -s 5' >"$R/anew" 2>&1 || exit 1
# With less than 20 GiB free Virtax keeps every write waiting: that is no trial.
FREE=$(df --output=avail -BG / | tail -1 | tr -dc 0-9); say "the worker's disk has $FREE GiB free"; [ "$FREE" -ge 24 ] || { say "NO TRIAL: too little"; exit 1; }
run "$HOST" sh /shop/cut || exit 1
run "$HOST" cat /shop/where
give "$HOST" /shop/report <<'S'
: >/tmp/times
psql -Xc "copy (select g, md5(g::text), repeat('x', 200) from generate_series(1, 2000000) g) to stdout" 2>/tmp/err |
    while dd bs=64k count=32 iflag=fullblock of=/tmp/part 2>/dev/null && [ -s /tmp/part ]; do
        read -r up _ </proc/uptime; echo "$up" >>/tmp/times; cat /tmp/part; [ "$1" = 0 ] || sleep "$1"
    done | md5sum
cat /tmp/err; awk 'NR>1 && $1-l>m {m=$1-l} {l=$1} END {print "silence", m, "pieces", NR}' /tmp/times
S
run "$HOST" docker cp /shop/report shop-report-1:/tmp/report >/dev/null 2>&1
run "$HOST" docker exec shop-report-1 sh /tmp/report 0 >"$R/twin"; say "twin: $(paste -sd' ' "$R/twin")"
# The first capture carries most of the memory, so that the second is short.
# DURING=yes makes it under load, as in life, and everything longer.
first() { say "first capture"; FIRST=$(vx machine capture "$HOST" --name "$NAME" --json | jq -r .id); vx point wait "$FIRST" >/dev/null 2>&1; say "first capture done"; }
LONG=1; [ "${DURING:-no}" = no ] && first || LONG=2
run "$HOST" sh -c 'docker exec shop-app-1 sh -c "rm -f /tmp/each*"'
run "$HOST" docker exec shop-app-1 pgbench -n -c 4 -R 100 -P 1 -T $((LONG * 32)) -l --log-prefix=/tmp/each >"$R/app" 2>&1 & APP=$!
run "$HOST" docker exec shop-report-1 sh /tmp/report 0.1$((LONG * 2 - 2)) >"$R/report" 2>&1 & REPORT=$!
ADDRESS=$(vx machine get "$HOST" --json | jq -r '.shape.devices[] | select(.kind == "net") | .address')
run "$GUEST" sh -c "(echo 'select pg_backend_pid();'; for i in \$(seq $((LONG * 280))); do echo 'select 1;'; sleep 0.1; done; echo 'select pg_backend_pid();') | psql -h $ADDRESS -p 5433 -U postgres -XAtq 2>&1 | awk '{read_=\"cat /proc/uptime\"; read_ | getline u; close(read_); split(u, a, \" \"); if (NR > 1 && a[1] - l > m) m = a[1] - l; l = a[1]; if (\$1 != 1) print} END {print \"answers\", NR, \"silence\", m}'" >"$R/guest" 2>&1 & OUTSIDE=$!
sleep 5
run "$HOST" docker exec shop-db-1 psql -U postgres -XAtc "select application_name, pid from pg_stat_activity where backend_type = 'client backend' and pid <> pg_backend_pid() order by pid" >"$R/before"
[ $LONG = 1 ] || first
for l in $APP $REPORT $OUTSIDE; do kill -0 $l 2>/dev/null || fail "a client was done before the move"; done

T1=$(date +%s%N); run "$HOST" sh /shop/freeze || fail freeze; say "frozen, the cable is out"
POINT=$(vx machine capture "$HOST" --name "$NAME" --json | jq -r .id); say "captured"
# The order to capture is answered before the machine is captured: thawed now,
# the app could run in the copy too. Only a point that is ready is behind us.
vx point wait "$POINT" >/dev/null 2>&1; say "the point is ready"
thaw() { local OUT; for _ in $(seq 200); do OUT=$(run "$HOST" sh /shop/thaw_rest 2>&1) && break; case "$OUT" in *phase*) sleep 0.02;; *) break;; esac; done; [ -z "$OUT" ] || say "FAILED: thaw: $OUT"
 say "the rest goes on, after $((($(date +%s%N) - T1) / 1000000)) ms"; }
thaw & THAW=$!
DISK=$(vx disk copy "$(vx point get "$POINT" --json | jq -r '.disks[] | select(.name == "boot") | .disk')" --name "$NAME" --json | jq -r .id); vx disk wait "$DISK" >/dev/null 2>&1
COPY=$(vx machine create "$DISK" --point "$POINT" --name "$NAME" --net "eth0=$NET" --egress eth0=none --json | jq -r .id)
NEW=$(vx machine get "$COPY" --json | jq -r '.shape.devices[] | select(.kind == "net") | .address'); say "the copy has $NEW"
for _ in $(seq 100); do OUT=$(run "$COPY" sh /shop/arrive "$NEW" "$ADDRESS" 2>&1); case "$OUT" in *arrived*) break;; *"phase"*) sleep 0.05;; *) break;; esac; done
case "$OUT" in *arrived*) ;; *) fail "arrive: $OUT";; esac; say "the copy is ready"
# TUNNEL=no is the control: without it everything has to hang.
{ [ "${TUNNEL:-yes}" = no ] || run "$HOST" sh /shop/tunnel "$NEW"; } & run "$COPY" sh -c 'echo 0 >$(cat /shop/db)/cgroup.freeze'; wait $!
say "the database runs in the copy; it was away for $((($(date +%s%N) - T1) / 1000000)) ms"; wait $THAW
for l in $APP $REPORT $OUTSIDE; do kill -0 $l 2>/dev/null || fail "a client did not live through the move"; done
THERE=$(run "$COPY" sh -c 'for g in $(cat /shop/rest); do cat $g/cgroup.freeze; done; cat $(cat /shop/db)/cgroup.freeze' | paste -sd' ')
[ "$THERE" = "1 1 0" ] && say "in the copy the app and the report stay frozen" || fail "frozen in the copy: $THERE"

timeout ${PATIENCE:-60} tail --pid=$APP -f /dev/null || fail "the app hangs"; timeout ${PATIENCE:-60} tail --pid=$REPORT -f /dev/null || fail "the report hangs"; timeout ${PATIENCE:-40} tail --pid=$OUTSIDE -f /dev/null || fail "the client from outside hangs"
grep progress "$R/app" | awk '{printf "%s:%s ", $2, $4} END {print ""}'; grep -E 'error|FATAL|aborted' "$R/app"
say "app: $(run "$HOST" docker exec shop-app-1 sh -c 'cat /tmp/each* | sort -n -k5 -k6' | awk '{t = $5 + $6 / 1e6; if (NR > 1 && t - l > m) m = t - l; l = t; if ($3 > s) s = $3} END {print "longest without a commit", m, "s, slowest transaction", s / 1e6, "s"}')"
say "report: $(paste -sd' ' "$R/report")"; [ "$(head -1 "$R/twin")" = "$(head -1 "$R/report")" ] && say "SAME REPORT" || fail "the report differs"
say "outside: $(paste -sd' ' "$R/guest")"; [ "$(sed -n 1p "$R/guest")" = "$(sed -n 2p "$R/guest")" ] || fail "another backend"
say "states: original $(run "$HOST" docker inspect -f '{{.State.Status}}' shop-db-1), copy $(run "$COPY" docker inspect -f '{{.State.Status}}' shop-db-1); name still resolves: $(run "$HOST" docker exec shop-app-1 getent hosts db)"
SUMS=$(dsql "$COPY" "select (select sum(abalance) from pgbench_accounts), (select sum(tbalance) from pgbench_tellers), (select sum(bbalance) from pgbench_branches), (select sum(delta) from pgbench_history), (select count(*) from pgbench_history)")
say "the money: $SUMS"; IFS='|' read -r a b c d n <<<"$SUMS"; [ "$a" = "$b" ] && [ "$b" = "$c" ] && [ "$c" = "$d" ] || fail "the money does not add up"
COUNT=$(sed -n 's/.*actually processed: \([0-9]*\).*/\1/p' "$R/app"); say "transactions the app counts: ${COUNT:-none}, the database: $n"; [ "$COUNT" = "$n" ] || fail "transactions lost or doubled"
say "a new connection from the app: $(run "$HOST" docker exec shop-app-1 psql -XAtc 'select 1' 2>&1); from outside: $(run "$GUEST" psql -h "$ADDRESS" -p 5433 -U postgres -XAtc 'select 1' 2>&1)"
echo "COPY=$COPY POINT=$POINT FIRST=$FIRST" >"$R/left"; [ -n "$BAD" ] && say BAD || say "ALL WELL"
