#!/usr/bin/env bash
# `cleave lift` from end to end, against a twin. lab/lift.sh NAME [STEP]: with a
# STEP the command is killed there, and what comes after it has to put things
# right: before the decision the dump stays at home, after it the copy ends it.
# KILL=both kills the one who comes after as well, before the command: then
# nothing happens for five seconds, until somebody says `cleave settle`.
# OUTSIDE=1: the dump's client is on no network of Virtax, and has come in by a
# public port.
# COPY_DIES=1 stops the copy two seconds after it was given the connection: the
# dump has to be told, and not wait for ever.
set -uo pipefail
[ ! -f "$HOME/virtax/env" ] || . "$HOME/virtax/env"
. "$HOME/world/ids"
NAME=$1 DIE=${2:-} KILL=${KILL:-one} PAUSE=${PAUSE:-0.03} # LIFT: more words for the command; GIVE_UP=1: it has to give up
R=$HOME/world/$NAME; rm -rf "$R"; mkdir -p "$R"
run() { local m=$1; shift; vx machine exec --no-terminal "$m" -- "$@"; }
sql() { local m=$1; shift; run "$m" psql -U postgres -XAtqc "$*"; }
export CLEAVE_DIE_AT=$DIE CLEAVE_VX; CLEAVE_VX=$(command -v vx)
cleave() { sudo --preserve-env=VIRTAX_API,VIRTAX_API_KEY,CLEAVE_VX,CLEAVE_DIE_AT /usr/local/bin/cleave "$@"; }
fail() { echo "$NAME: FAILED: $*"; BAD=1; }
say() { echo "    $*"; }
BAD=

client() { run "$CLIENT" env PGHOST=db "$@"; } # where the dump goes
[ "${OUTSIDE:-0}" = 0 ] || {
    read -r FRONT DOOR < <("$(dirname "$0")/outside.sh" "$DB" 5432)
    client() { docker exec -e PGHOST="$FRONT" -e PGPORT="$DOOR" outside "$@"; }
}
cat >"$R/dump" <<'DUMP'
set -o pipefail
name=$1 snapshot=$2 pause=$3
: >/tmp/$name.times
PGAPPNAME=$name pg_dump -U postgres -t orders --snapshot="$snapshot" --restrict-key=cleave 2>/tmp/$name.err |
    while dd bs=64k count=32 iflag=fullblock of=/tmp/$name.part 2>/dev/null && [ -s /tmp/$name.part ]; do
        read -r up _ </proc/uptime; echo "$up" >>/tmp/$name.times
        cat /tmp/$name.part; [ "$pause" = 0 ] || sleep "$pause"
    done | grep -v setval | md5sum >/tmp/$name.md5
code=$?; cat /tmp/$name.err
echo "ended $code md5 $(cut -d' ' -f1 /tmp/$name.md5) silence $(awk 'NR>1 && $1-l>m {m=$1-l} {l=$1} END {print m}' /tmp/$name.times)"
DUMP
client sh -c "echo $(base64 -w 0 "$R/dump") | base64 -d >/tmp/dump"
run "$CLIENT" sh -c "echo \"insert into orders(note) values ('shop')\" >/tmp/shop; exec pgbench -h db -U postgres -n -c 2 -R 40 -P 1 -T 300 -f /tmp/shop postgres" >"$R/shop" 2>&1 & SHOP=$!
run "$DB" sh -c 'psql -U postgres -XAtq -c "begin isolation level repeatable read" -c "select pg_export_snapshot()" -c "select pg_sleep(600)"' >"$R/snapshot" 2>&1 &
for _ in $(seq 50); do SNAPSHOT=$(head -1 "$R/snapshot"); [ -z "$SNAPSHOT" ] || break; sleep 0.1; done
client sh /tmp/dump twin "$SNAPSHOT" 0 >"$R/twin" 2>&1
client sh /tmp/dump lifted "$SNAPSHOT" "$PAUSE" >"$R/lifted" 2>&1 & DUMP=$!
sleep 1.5; sql "$DB" "select pg_terminate_backend(pid) from pg_stat_activity where query like '%pg_sleep(600)%' and pid <> pg_backend_pid()" >/dev/null
(run "$DB" psql -U postgres -XAtqc "alter table orders add column c_$RANDOM$RANDOM int"; date +%s.%N >"$R/altered") & ALTER=$!
sleep "${WAIT:-1}"
BEFORE=$(date +%s.%N)
if [ "${COPY_DIES:-0}" = 1 ]; then
    (until COPY=$(sed -n 's/.*given to the copy \(mch_[0-9a-f]*\).*/\1/p' "$R/lift" 2>/dev/null) && [ -n "$COPY" ]; do sleep 0.1; done
        sleep 2; date +%s.%N >"$R/died"; vx machine stop "$COPY" >/dev/null) &
fi
if [ "$KILL" = both ]; then (until sudo pkill -9 -f 'cleave settl[e]'; do sleep 0.02; done) & fi
cleave lift db --app lifted ${LIFT:-} >"$R/lift" 2>&1; CODE=$?
if [ "$KILL" = both ]; then
    sleep 5; sudo sh -c 'ls /var/lib/cleave/*.json' >/dev/null 2>&1 || fail "somebody has helped"
    CLEAVE_DIE_AT="" cleave settle
fi
timeout 60 tail --pid=$DUMP -f /dev/null || fail "the dump did not end"
timeout 20 tail --pid=$ALTER -f /dev/null || fail "the ALTER did not end"
sed 's/^/    /' "$R/lift"
read -r _ a _ m1 _ s1 < <(tail -n 1 "$R/twin"); read -r _ b _ m2 _ s2 < <(tail -n 1 "$R/lifted")
if [ "${COPY_DIES:-0}" = 1 ]; then
    [ "$b" != 0 ] || fail "the dump has noticed nothing"
    say "the dump was told within $(bc <<<"$(date +%s.%N) - $(cat "$R/died")" | cut -c1-5) s: $(grep -m1 error "$R/lifted")"
else
    [ "$a$b" = 00 ] && [ "$m1" = "$m2" ] || fail "the file: $(tail -n 1 "$R/twin") / $(tail -n 3 "$R/lifted")"
fi
[ -n "$DIE" ] || [ $((CODE != 0)) = "${GIVE_UP:-0}" ] || fail "lift ended with $CODE"
[ -z "$DIE" ] || grep -q "^killed at: $DIE$" "$R/lift" || fail "it was not killed at $DIE: it did not come that far"
for _ in $(seq 40); do [ -z "$(sudo sh -c 'ls /var/lib/cleave/*.json' 2>/dev/null)" ] && break; sleep 0.5; done
LEFT=$(for k in machine disk point network; do vx $k list --json; done | grep -c '"name": "cleave-')
[ "$LEFT" = 0 ] && [ -z "$(sudo sh -c 'ls /var/lib/cleave/*.json' 2>/dev/null)" ] || fail "left behind: $LEFT, $(sudo sh -c 'cat /var/lib/cleave/*.log' 2>/dev/null)"
[ -z "$(cleave show | grep '^cut')" ] || fail "a cut is left in the valve"
[ "$(sql "$DB" "select count(*) from orders where note = 'shop' and id > (select max(id) - 5 from orders)")" -gt 0 ] || fail "the shop"
sleep 1; run "$DB" true; kill $SHOP 2>/dev/null; run "$CLIENT" pkill pgbench
echo "$NAME${DIE:+ killed at $DIE ($KILL)}: ${BAD:+BAD }${BAD:-OK} silence $s2 s, ALTER through $(echo "$(cat "$R/altered") - $BEFORE" | bc | cut -c1-5) s after the command, longest shop pause $(grep -c ' 0.0 tps' "$R/shop") s"
