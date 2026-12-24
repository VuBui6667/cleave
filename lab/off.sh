#!/usr/bin/env bash
# `cleave off` from end to end: the database's container leaves its machine
# while an app transfers money, a report is read, and a client from outside
# talks to it by a published port. All three have to live through it.
#
# lab/off.sh NAME [STEP]: with a STEP the command is killed there, and what
# comes after it has to put things right. Before the decision the database
# stays at home, after it the copy has it. KILL=both kills the one who comes
# after as well, before the command: then the two halves have to do without
# anybody. MOVE=WORKER moves the copy there when it is done.
set -uo pipefail
. "$HOME/virtax/env"; . "$HOME/town/ids"
NAME=$1 DIE=${2:-} KILL=${KILL:-one} # OFF: more words for the command; GIVE_UP=1: it has to give up
R=$HOME/town/$NAME; rm -rf "$R"; mkdir -p "$R"
BAD=
say() { echo "    $*"; }
fail() { echo "$NAME: FAILED: $*"; BAD=1; }
run() { local m=$1; shift; vx machine exec --no-terminal "$m" -- "$@"; }
give() { vx machine exec --no-terminal --input "$1" -- sh -c "cat >$2"; }
journals() { ls ~/.local/state/cleave/*.json 2>/dev/null; }
copy() { vx machine list --json | jq -r '.machines[] | select(.name == "host-db") | .id'; }
case $DIE in ''|decided|awake|named) END=moved;; created) END=either;; *) END=home;; esac
[ "$DIE$KILL" != createdboth ] || END=moved # nobody is there to give up
[ "${GIVE_UP:-0}" = 0 ] || END=home

# Anew. The database of an earlier trial is paused here and runs elsewhere.
for old in $(copy); do vx machine stop "$old"; vx machine wait "$old" stopped; vx machine remove "$old" --disks all; done >/dev/null 2>&1
run "$HOST" sh -c 'cd /shop; for t in $(ls /sys/class/net | grep ^cleave-); do ip link del $t; done
    docker rm -f shop-db-1; docker compose up -d --force-recreate -t 1
    until docker exec shop-app-1 psql -XAtc "select 1"; do sleep 0.3; done; sleep 1; docker exec shop-app-1 pgbench -q -i -s 5' >"$R/anew" 2>&1 || { fail "the shop does not open"; exit 1; }
# With less than 20 GiB free Virtax keeps every write waiting: that is no trial.
FREE=$(df --output=avail -BG / | tail -1 | tr -dc 0-9); [ "$FREE" -ge 24 ] || { echo "$NAME: NO TRIAL: $FREE GiB free"; exit 1; }
give "$HOST" /shop/report <<'S'
: >/tmp/times
psql -Xc "copy (select g, md5(g::text), repeat('x', 200) from generate_series(1, 2000000) g) to stdout" 2>/tmp/err |
    while dd bs=64k count=32 iflag=fullblock of=/tmp/part 2>/dev/null && [ -s /tmp/part ]; do
        read -r up _ </proc/uptime; echo "$up" >>/tmp/times; cat /tmp/part; [ "$1" = 0 ] || sleep "$1"
    done | md5sum
cat /tmp/err; awk 'NR>1 && $1-l>m {m=$1-l} {l=$1} END {print "silence", m, "pieces", NR}' /tmp/times
S
run "$HOST" docker cp /shop/report shop-report-1:/tmp/report >/dev/null 2>&1
[ -s "$HOME/town/twin" ] || run "$HOST" docker exec shop-report-1 sh /tmp/report 0 >"$HOME/town/twin"

ADDRESS=$(vx machine get "$HOST" --json | jq -r '.shape.devices[] | select(.kind == "net") | .address')
run "$HOST" docker exec shop-app-1 pgbench -n -c 4 -R 100 -P 1 -T 40 -l --log-prefix=/tmp/each >"$R/app" 2>&1 & APP=$!
run "$HOST" docker exec shop-report-1 sh /tmp/report 0.14 >"$R/report" 2>&1 & REPORT=$!
run "$GUEST" sh -c "(echo 'select pg_backend_pid();'; for i in \$(seq 370); do echo 'select 1;'; sleep 0.1; done; echo 'select pg_backend_pid();') | psql -h $ADDRESS -p 5433 -U postgres -XAtq 2>&1 | awk '{read_=\"cat /proc/uptime\"; read_ | getline u; close(read_); split(u, a, \" \"); if (NR > 1 && a[1] - l > m) m = a[1] - l; l = a[1]; if (\$1 != 1) print} END {print \"answers\", NR, \"silence\", m}'" >"$R/guest" 2>&1 & GUESTS=$!
sleep "${WAIT:-4}"
if [ "$KILL" = both ]; then (until pkill -9 -f 'cleave settle'; do sleep 0.05; done) & fi
CLEAVE_DIE_AT=$DIE cleave off host db ${OFF:-} >"$R/off" 2>&1; CODE=$?
sed 's/^/    /' "$R/off"
AWAY=$(sed -n 's/.*away for \([0-9]*\) ms.*/\1/p' "$R/off"); WHEN=$(awk '/away for/ {print int($1)}' "$R/off")
[ -z "$WHEN" ] || [ "$WHEN" -lt 28 ] || { echo "$NAME: NO TRIAL: it left when the app had ended"; BAD=1; }
if [ "$KILL" = both ]; then sleep 12; [ -n "$(journals)" ] || fail "somebody has helped"; fi
if [ -n "${MOVE:-}" ]; then
    vx machine move host-db --to "$MOVE" --wait >"$R/move" 2>&1 || fail "the move: $(cat "$R/move")"
    say "the copy runs on $(vx machine get "$(copy)" --json | jq -r .on), held still for $(vx machine moves "$(copy)" --json 2>/dev/null | jq -r '.moves[0].held_still // empty' 2>/dev/null)"
fi
[ -n "$DIE" ] || [ $((CODE != 0)) = "${GIVE_UP:-0}" ] || fail "off ended with $CODE"
for one in $APP $REPORT $GUESTS; do timeout 60 tail --pid="$one" -f /dev/null || fail "a client hangs"; done
[ "$KILL" = one ] || cleave settle
for _ in $(seq 60); do [ -z "$(journals)" ] && break; sleep 0.5; done

COPY=$(copy); [ $END != either ] || { [ -n "$COPY" ] && END=moved || END=home; }
[ $END = moved ] && THERE=$COPY || THERE=$HOST
[ $END = moved ] && [ -z "$COPY" ] && fail "there is no copy"
[ $END = home ] && [ -n "$COPY" ] && fail "there is a copy"
LEFT=$(for k in machine disk point network; do vx $k list --json; done | grep -c '"name": "cleave-')
[ "$LEFT" = 0 ] && [ -z "$(journals)" ] || fail "left behind: $LEFT, $(cat ~/.local/state/cleave/*.log 2>/dev/null)"
[ -z "$(run "$HOST" ls /var/lib/cleave)" ] || fail "left behind in the machine: $(run "$HOST" ls /var/lib/cleave)"
states() { run "$1" docker inspect -f '{{.Name}} {{.State.Status}} {{.HostConfig.RestartPolicy.Name}}' $(run "$1" docker ps -aq) | sort | paste -sd, ; }
UP=" running unless-stopped"; ALL="/shop-app-1$UP,/shop-db-1$UP,/shop-report-1$UP"
[ $END = home ] && [ "$(states "$HOST")" != "$ALL" ] && fail "at home: $(states "$HOST")"
[ $END = moved ] && [ "$(states "$HOST")" != "${ALL/db-1$UP/db-1 paused no}" ] && fail "at home: $(states "$HOST")"
[ $END = moved ] && [ "$(states "$COPY")" != "/shop-app-1 paused no,/shop-db-1$UP,/shop-report-1 paused no" ] && fail "in the copy: $(states "$COPY")"

grep progress "$R/app" | awk '{printf "%s:%d ", int($2), $4} END {print ""}' | sed 's/^/    tps /'; grep -E 'error|FATAL|aborted' "$R/app"
SLOW=$(run "$HOST" docker exec shop-app-1 sh -c 'cat /tmp/each*' | sort -n -k5 -k6 | awk '{t = $5 + $6 / 1e6; if (NR > 1 && t - l > m) m = t - l; l = t} END {print m}')
[ "$(head -1 "$HOME/town/twin")" = "$(head -1 "$R/report")" ] || fail "the report differs: $(cat "$R/report")"
[ "$(sed -n 1p "$R/guest")" = "$(sed -n 2p "$R/guest")" ] && [ "$(awk '/answers/ {print $2}' "$R/guest")" = 372 ] || fail "from outside: $(cat "$R/guest")"
SUMS=$(run "$THERE" docker exec shop-db-1 psql -U postgres -XAtqc "select (select sum(abalance) from pgbench_accounts), (select sum(tbalance) from pgbench_tellers), (select sum(bbalance) from pgbench_branches), (select sum(delta) from pgbench_history), (select count(*) from pgbench_history)")
IFS='|' read -r a b c d n <<<"$SUMS"; [ -n "$a" ] && [ "$a" = "$b" ] && [ "$b" = "$c" ] && [ "$c" = "$d" ] || fail "the money does not add up: $SUMS"
COUNT=$(sed -n 's/.*actually processed: \([0-9]*\).*/\1/p' "$R/app"); [ "$COUNT" = "$n" ] || fail "the app counts ${COUNT:-no} transactions, the database $n"
[ "$(run "$HOST" docker exec shop-app-1 psql -XAtc 'select 1' 2>&1)" = 1 ] || fail "no new connection from the app"
[ "$(run "$GUEST" psql -h "$ADDRESS" -p 5433 -U postgres -XAtc 'select 1' 2>&1)" = 1 ] || fail "no new connection from outside"
echo "$NAME${DIE:+ killed at $DIE ($KILL)}: ${BAD:+BAD }${BAD:-OK} $END${AWAY:+, away for $AWAY ms}; silence: app $SLOW, report $(awk '/silence/ {print $2}' "$R/report"), outside $(awk '/silence/ {print $4}' "$R/guest") s; $n transactions"
