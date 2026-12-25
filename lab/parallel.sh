#!/usr/bin/env bash
# `cleave lift` with a whole `pg_dump -j`: all its sessions leave together, and
# its files have to be those of a twin that read at the same moment and that
# nobody disturbed. lab/parallel.sh NAME [STEP]: the command is killed at STEP,
# and KILL=both leaves nobody to come after, as in lift.sh.
#
# An ALTER TABLE waits for the table that comes last, and 40 orders a second for
# that ALTER. A `pg_dump -j` does not live through this: it asks for each table
# again when its turn comes, does not wait, and ends with an error. So the ALTER
# begins just before the command, but after the dump has ended when the command
# is killed before the decision and the dump stays. LIFT=no: without Cleave.
# JOBS: how many sessions besides the first one. PAUSE: how long the dump stands
# still after every 20 ms of work, in seconds: it must not have come to the last
# table when the first copy of a machine is ready.
set -uo pipefail
. "$(dirname "$0")/here.sh"
. "$LAB/world/ids"
NAME=${1:?} DIE=${2:-} KILL=${KILL:-one} JOBS=${JOBS:-3} PAUSE=${PAUSE:-0.6} LIFT=${LIFT:-yes} BAD=
R=$LAB/world/$NAME; rm -rf "$R"; mkdir -p "$R"
sql() { run "$DB" psql -U postgres -XAtqc "$*"; }
fail() { echo "$NAME: FAILED: $*"; BAD=1; }
left() { sudo sh -c 'ls /var/lib/cleave/*.json' 2>/dev/null; }
case $DIE in journal | ready | held | captured | created | fenced | checked) STAYS=1 ;; *) STAYS= ;; esac

[ "$(sql "select to_regclass('part_12')")" = part_12 ] || {
    sql "$(for n in $(seq 12); do
        echo "create table part_$n as select g as id, repeat(md5((g * $n)::text), 32) as note from generate_series(1, $((36000 - 2500 * n))) g;"
    done)"
    sql "vacuum analyze"; sql "checkpoint"
}
give "$CLIENT" /tmp/parts <<'PARTS'
name=$1 jobs=$2 pause=$3 more=${4:-}; rm -rf "/tmp/$name"
PGAPPNAME=$name pg_dump -h db -U postgres -t 'part_*' -Fd -Z 1 -j "$jobs" $more -f "/tmp/$name" 2>"/tmp/$name.err" & dump=$!
if [ "$name" = lifted ]; then # is slow once all are there, and stands still for as long as there is /tmp/still
    while kill -0 $dump 2>/dev/null && [ "$(pgrep -P $dump | wc -l)" -lt "$jobs" ]; do sleep 0.02; done
    while kill -0 $dump 2>/dev/null; do
        all="$dump $(pgrep -P $dump | xargs)"; kill -STOP $all; sleep "$pause"
        while [ -e /tmp/still ]; do sleep 0.1; done
        kill -CONT $all; sleep 0.02
    done 2>/dev/null
fi
wait $dump; code=$?; cat "/tmp/$name.err"
echo "ended $code md5 $(pg_restore -f - --restrict-key=cleave "/tmp/$name" | md5sum | cut -d' ' -f1)"
rm -rf "/tmp/$name"
PARTS
run "$CLIENT" sh -c "rm -f /tmp/still; echo \"insert into part_12 values (0, 'shop')\" >/tmp/shop; exec pgbench -h db -U postgres -n -c 2 -R 40 -P 1 -T 300 -f /tmp/shop postgres" >"$R/shop" 2>&1 & SHOP=$!
run "$CLIENT" sh /tmp/parts lifted "$JOBS" "$PAUSE" >"$R/lifted" 2>&1 & DUMP=$!
for _ in $(seq 100); do [ "$(sql "select count(*) from pg_stat_activity where application_name = 'lifted' and backend_xmin is not null")" = $((JOBS + 1)) ] && break; done
run "$CLIENT" touch /tmp/still; SNAPSHOT=$(sql "select pg_ls_dir('pg_snapshots')")
run "$CLIENT" sh /tmp/parts twin "$JOBS" 0 "--snapshot=$SNAPSHOT" >"$R/twin" 2>&1
run "$CLIENT" rm /tmp/still; sleep "${WAIT:-1}"
alter() { sql "alter table part_12 add column c_$RANDOM$RANDOM int"; date +%s.%N >"$R/altered"; }
[ -n "$STAYS" ] || { alter & ALTER=$!; sleep 0.5; }
BEFORE=$(date +%s.%N) SINCE="the command" CODE=0; : >"$R/lift"
[ "$KILL" != both ] || (until sudo pkill -9 -f 'cleave settl[e]'; do sleep 0.02; done) &
[ "$LIFT" != no ] || SINCE="it was asked for"
[ "$LIFT" = no ] || { CLEAVE_DIE_AT=$DIE as_root lift "$DB" --app lifted >"$R/lift" 2>&1; CODE=$?; }
if [ "$KILL" = both ]; then
    sleep 5; [ -n "$(left)" ] || fail "somebody has helped"
    as_root settle
fi
timeout 120 tail --pid=$DUMP -f /dev/null || fail "the dump did not end"
[ -z "$STAYS" ] || { BEFORE=$(date +%s.%N) SINCE="the dump's end"; alter & ALTER=$!; }
timeout 20 tail --pid=$ALTER -f /dev/null || fail "the ALTER did not end"
sed 's/^/    /' "$R/lift"
if [ "$LIFT" = no ]; then
    grep -q "could not obtain lock on relation" "$R/lifted" || fail "the dump lives: $(tail -n 1 "$R/lifted")"
    echo "    the dump: $(grep -m 1 error: "$R/lifted")"
else
    [[ "$(tail -n 1 "$R/twin")" = "ended 0 md5 "* ]] && [ "$(cat "$R/twin")" = "$(cat "$R/lifted")" ] || fail "the files: $(tail -n 2 "$R/twin") / $(tail -n 3 "$R/lifted")"
fi
[ -n "$DIE" ] || [ $CODE = 0 ] || fail "lift ended with $CODE"
[ -z "$DIE" ] || grep -q "^killed at: $DIE$" "$R/lift" || fail "it was not killed at $DIE: it did not come that far"
for _ in $(seq 40); do [ -z "$(left)" ] && break; sleep 0.5; done
LEFT=$(for k in machine disk point network; do vx $k list --json; done | grep -c '"name": "cleave-')
[ "$LEFT" = 0 ] && [ -z "$(left)" ] || fail "left behind: $LEFT, $(sudo sh -c 'cat /var/lib/cleave/*.log' 2>/dev/null)"
[ -z "$(as_root show | grep '^cut')" ] || fail "a cut is left in the valve"
[ -z "$(sql "select pg_ls_dir('pg_snapshots')")" ] || fail "a snapshot is left"
sleep 1; [ "$(sql "select count(*) from pg_stat_activity where application_name = 'lifted'")" = 0 ] || fail "a session is left"
kill $SHOP 2>/dev/null; run "$CLIENT" pkill pgbench
echo "$NAME${DIE:+ killed at $DIE ($KILL)}: ${BAD:+BAD }${BAD:-OK} $((JOBS + 1)) sessions, ALTER through $(awk -v then="$BEFORE" '{printf "%.2f", $1 - then}' "$R/altered") s after $SINCE, longest shop pause $(awk '/ tps/ {n = / 0.0 tps/ ? n + 1 : 0} n > m {m = n} END {print m + 0}' "$R/shop") s"
