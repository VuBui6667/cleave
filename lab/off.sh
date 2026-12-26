#!/usr/bin/env bash
# `cleave off` from end to end: the database's container leaves its machine
# while an app transfers money, a report is read, and a client from outside
# talks to it by a published port. All three have to live through it.
#
# lab/off.sh NAME [STEP]: with a STEP the command is killed there, and what
# comes after it has to put things right. Before the decision the database
# stays at home, after it the copy has it. KILL=both kills the one who comes
# after as well, before the command: then the two halves have to do without
# anybody. MOVE=WORKER moves the copy there when it is done. LAST: for how many
# seconds the clients are busy. OUTSIDE=1: the client from outside is on no
# network of Virtax, and has come in by a public port. FILES=500: the database
# has a table of so many MB besides, as in criu.sh. ALONE=1: only the app is
# busy, as there. VX_TIMES=FILE: each call of vx is written there, with when it
# began and ended.
set -uo pipefail
NAME=${1:?} DIE=${2:-} KILL=${KILL:-one} LAST=${LAST:-40} # OFF: more words for the command; GIVE_UP=1: it has to give up
. "$(dirname "$0")/common.sh"
copy() { called shop-db; }
case $DIE in ''|decided|awake|named) END=moved;; created) END=either;; *) END=home;; esac
[ "$DIE$KILL" != createdboth ] || END=moved # nobody is there to give up
[ "${GIVE_UP:-0}" = 0 ] || END=home

anew
[ -z "${FILES:-}" ] || {
    run "$HOST" docker exec shop-app-1 psql -Xqc "create table filler as select g, repeat(md5(g::text), 30) t from generate_series(1, $((FILES * 1000))) g" -c "vacuum (freeze, analyze)" -c checkpoint; run "$HOST" sync
    say "the database has $(run "$HOST" docker exec shop-app-1 psql -XAtc 'select pg_size_pretty(pg_database_size(current_database()))')"
}
give "$HOST" /shop/report <<'S'
: >/tmp/times
psql -Xc "copy (select g, md5(g::text), repeat('x', 200) from generate_series(1, 2000000) g) to stdout" 2>/tmp/err |
    while dd bs=64k count=32 iflag=fullblock of=/tmp/part 2>/dev/null && [ -s /tmp/part ]; do
        read -r up _ </proc/uptime; echo "$up" >>/tmp/times; cat /tmp/part; [ "$1" = 0 ] || sleep "$1"
    done | md5sum
cat /tmp/err; awk 'NR>1 && $1-l>m {m=$1-l} {l=$1} END {print "silence", m, "pieces", NR}' /tmp/times
S
run "$HOST" docker cp /shop/report shop-report-1:/tmp/report >/dev/null 2>&1
[ -s "$LAB/town/twin" ] || run "$HOST" docker exec shop-report-1 sh /tmp/report 0 >"$LAB/town/twin"

FRONT=$(address "$HOST") DOOR=5433
guest() { run "$GUEST" "$@"; }
[ "${OUTSIDE:-0}" = 0 ] || {
    read -r FRONT DOOR < <("$(dirname "$0")/outside.sh" "$HOST" 5433)
    guest() { docker exec outside "$@"; }
}
run "$HOST" docker exec shop-app-1 pgbench -n -c 4 -R 100 -P 1 -T "$LAST" -l --log-prefix=/tmp/each >"$R/app" 2>&1 & APP=$!
[ -n "${ALONE:-}" ] || run "$HOST" docker exec shop-report-1 sh /tmp/report "$(bc <<<"scale=3; $LAST * 0.0035")" >"$R/report" 2>&1 & REPORT=$!
[ -n "${ALONE:-}" ] || guest sh -c "(echo 'select pg_backend_pid();'; for i in \$(seq $((LAST * 10 - 30))); do echo 'select 1;'; sleep 0.1; done; echo 'select pg_backend_pid();') | psql -h $FRONT -p $DOOR -U postgres -XAtq 2>&1 | awk '{read_=\"cat /proc/uptime\"; read_ | getline u; close(read_); split(u, a, \" \"); d = a[1] - l; if (NR > 1 && d > m) {n = m; m = d} else if (NR > 1 && d > n) n = d; l = a[1]; if (\$1 != 1) print} END {print \"answers\", NR, \"silence\", m, n}'" >"$R/guest" 2>&1 & GUESTS=$!
[ -z "${ALONE:-}" ] || { say "only the app is busy"; (head -1 "$LAB/town/twin"; echo "silence 0") >"$R/report"; printf '1\n1\nanswers %d silence 0 0\n' $((LAST * 10 - 28)) >"$R/guest"; }
BEGUN=$SECONDS; sleep "${WAIT:-4}"
if [ "$KILL" = both ]; then (until pkill -9 -f 'cleave settle'; do sleep 0.05; done) & fi
CLEAVE_DIE_AT=$DIE cleave off "$HOST" db ${OFF:-} >"$R/off" 2>&1; CODE=$?
sed 's/^/    /' "$R/off"
AWAY=$(sed -n 's/.*away for \([0-9]*\) ms.*/\1/p' "$R/off"); WHEN=$(awk '/away for/ {print int($1)}' "$R/off")
[ -z "$WHEN" ] || [ "$WHEN" -lt $((LAST - 12)) ] || { echo "$NAME: NO TRIAL: it left when the app had ended"; BAD=1; }
if [ "$KILL" = both ]; then sleep 12; [ -n "$(journals)" ] || fail "somebody has helped"; fi
if [ -n "${MOVE:-}" ]; then
    vx machine move "$(copy)" --to "$MOVE" --wait >"$R/move" 2>&1 || fail "the move: $(cat "$R/move")"
    [ $((SECONDS - BEGUN)) -lt $((LAST - 5)) ] || fail "it moved when the app had ended"
    say "after $((SECONDS - BEGUN)) s the copy runs on $(vx machine get "$(copy)" --json | jq -r .on)"
fi
[ -n "$DIE" ] || [ $((CODE != 0)) = "${GIVE_UP:-0}" ] || fail "off ended with $CODE"
[ -z "$DIE" ] || grep -q "^killed at: $DIE$" "$R/off" || fail "it was not killed at $DIE: it did not come that far"
for one in $APP $REPORT $GUESTS; do timeout $((BEGUN + LAST + 60 - SECONDS)) tail --pid="$one" -f /dev/null || fail "a client hangs"; done
[ "$KILL" = one ] || cleave settle
for _ in $(seq 60); do [ -z "$(journals)" ] && break; sleep 0.5; done

COPY=$(copy); [ $END != either ] || { [ -n "$COPY" ] && END=moved || END=home; }
[ $END = moved ] && THERE=$COPY || THERE=$HOST
[ $END = moved ] && [ -z "$COPY" ] && fail "there is no copy"
[ $END = home ] && [ -n "$COPY" ] && fail "there is a copy"
nothing_left
UP=" running unless-stopped"; ALL="/shop-app-1$UP,/shop-db-1$UP,/shop-report-1$UP"
[ $END = home ] && [ "$(states "$HOST")" != "$ALL" ] && fail "at home: $(states "$HOST")"
OUT=" paused unless-stopped"
[ $END = moved ] && [ "$(states "$HOST")" != "${ALL/db-1$UP/db-1$OUT}" ] && fail "at home: $(states "$HOST")"
[ $END = moved ] && [ "$(states "$COPY")" != "/shop-app-1$OUT,/shop-db-1$UP,/shop-report-1$OUT" ] && fail "in the copy: $(states "$COPY")"

grep progress "$R/app" | awk '{printf "%s:%d ", int($2), $4} END {print ""}' | sed 's/^/    tps /'; grep -E 'error|FATAL|aborted' "$R/app"
SLOW=$(run "$HOST" docker exec shop-app-1 sh -c 'cat /tmp/each*' | sort -n -k5 -k6 | awk '{t = $5 + $6 / 1e6; d = t - l; if (NR > 1 && d > m) {n = m; m = d} else if (NR > 1 && d > n) n = d; l = t} END {printf "%.2f (%.2f)", m, n}')
[ "$(head -1 "$LAB/town/twin")" = "$(head -1 "$R/report")" ] || fail "the report differs: $(cat "$R/report")"
[ "$(sed -n 1p "$R/guest")" = "$(sed -n 2p "$R/guest")" ] && [ "$(awk '/answers/ {print $2}' "$R/guest")" = $((LAST * 10 - 28)) ] || fail "from outside: $(cat "$R/guest")"
money "$THERE"
COUNT=$(sed -n 's/.*actually processed: \([0-9]*\).*/\1/p' "$R/app"); [ "$COUNT" = "$TRANSFERS" ] || fail "the app counts ${COUNT:-no} transactions, the database $TRANSFERS"
comes() { [ "$(guest psql -h "$FRONT" -p "$DOOR" -U postgres -XAtc 'select 1' 2>&1)" = 1 ] || fail "no new connection from outside$1"; }
asks "$HOST" shop-app-1; comes ""
if [ $END = moved ]; then # and then the tunnel goes, and all of it is there still
    cleave part "$HOST" 2>&1 | sed 's/^/    /'; parted "$HOST" "$COPY"; asks "$HOST" shop-app-1; comes ", with no tunnel"
    for one in "$HOST" "$COPY"; do [ "$(states "$one")" = "$ALL" ] || fail "parted, $one: $(states "$one")"; done
fi
echo "$NAME${DIE:+ killed at $DIE ($KILL)}: ${BAD:+BAD }${BAD:-OK} $END${AWAY:+, away for $AWAY ms}; silence: app $SLOW, report $(awk '/silence/ {print $2}' "$R/report"), outside $(awk '/silence/ {printf "%s (%s)", $4, $5}' "$R/guest") s; $TRANSFERS transactions"
