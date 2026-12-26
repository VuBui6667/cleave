#!/usr/bin/env bash
# What a long read costs the others besides locks: as long as it runs, VACUUM
# may not take away a row that has died since it began, in any table of that
# database. lab/vacuum.sh NAME, in the world of lab/world.sh: a dump reads
# `orders`, meanwhile each row of another table changes five times. VACUUM is
# asked before the dump is lifted, after it, and what the table has grown to.
set -uo pipefail
. "$(dirname "$0")/here.sh"
. "$LAB/world/ids"
NAME=${1:?} PAUSE=${PAUSE:-0.15}
R=$LAB/world/$NAME; rm -rf "$R"; mkdir -p "$R"
sql() { run "$DB" psql -U postgres -XAtqc "$*"; }
dump() { run "$CLIENT" sh -c "PGAPPNAME=$1 pg_dump -h db -U postgres -t orders --restrict-key=cleave | while dd bs=64k count=32 iflag=fullblock of=/tmp/$1 2>/dev/null && [ -s /tmp/$1 ]; do cat /tmp/$1; sleep $2; done | md5sum"; }
vacuum() { run "$DB" psql -U postgres -XAtqc "vacuum (verbose) stock" 2>&1 | grep -o 'tuples: .*'; }
size() { sql "select pg_size_pretty(pg_table_size('stock'))"; }
turns() { for _ in 1 2 3 4 5; do sql "update stock set many = many + 1"; vacuum >/dev/null; done; }
fail() { echo "$NAME: FAILED: $*"; exit 1; }

sql "drop table if exists stock"; sql "create table stock with (autovacuum_enabled = off) as select g as id, 0 as many from generate_series(1, 100000) g"
TWIN=$(dump twin 0)
echo "    a table of 100,000 rows, $(size); every row changes five times, with a VACUUM after each"
turns; echo "    while nobody reads:          $(vacuum); $(size)"
sql "vacuum full stock"
dump lifted "$PAUSE" >"$R/lifted" 2>&1 & DUMP=$!
until [ -n "$(sql "select 1 from pg_stat_activity where application_name = 'lifted' and query like 'COPY%'")" ]; do sleep 0.1; done
turns; echo "    while the dump reads here:   $(vacuum); $(size)"
as_root lift "$DB" --app lifted >"$R/lift" 2>&1 & LIFT=$!
until grep -q 'given to the copy' "$R/lift"; do kill -0 $LIFT 2>/dev/null || { cat "$R/lift"; fail "it is not lifted"; }; sleep 0.1; done
until [ -z "$(sql "select 1 from pg_stat_activity where application_name = 'lifted'")" ]; do sleep 0.1; done
kill -0 $DUMP 2>/dev/null || fail "the dump was over before"
echo "    once it reads in the copy:   $(vacuum)"
turns; echo "    five more changes of all:    $(vacuum); $(size)"
kill -0 $DUMP 2>/dev/null || fail "the dump was over before that"
wait $DUMP; wait $LIFT || fail "lift: $(tail -n 2 "$R/lift")"
grep -o 'held for.*' "$R/lift" | sed 's/^/    /'
[ "$(tail -n 1 "$R/lifted")" = "$TWIN" ] || fail "the file: $TWIN / $(tail -n 2 "$R/lifted")"
echo "$NAME: OK, and the dump is the same as one that was made here"
