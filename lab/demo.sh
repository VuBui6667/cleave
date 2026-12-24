#!/usr/bin/env bash
# The two acts, once each, with everything that anybody saw written down as it
# came: time, who, what. lab/demo.sh lift|off; the record is in ~/demo.
set -uo pipefail
ACT=$1 R=$HOME/demo; mkdir -p "$R"
[ ! -f "$HOME/virtax/env" ] || . "$HOME/virtax/env"
OUT=$R/$ACT.tsv; : >"$OUT"
note() { while IFS= read -r line; do printf '%s\t%s\t%s\n' "$EPOCHREALTIME" "$1" "$line"; done >>"$OUT"; }
run() { local m=$1; shift; vx machine exec --no-terminal "$m" -- "$@"; }
give() { vx machine exec --no-terminal --input "$1" -- sh -c "cat >$2"; }
say() { echo "$*" | note scene; }
shell() { echo "\$ $1" | note shell; shift; "$@" 2>&1 | note shell; } # what one types, and what is run
export CLEAVE_VX; CLEAVE_VX=$(command -v vx)
root() { sudo --preserve-env=VIRTAX_API,VIRTAX_API_KEY,CLEAVE_VX /usr/local/bin/cleave "$@"; }

lift() {
    . "$HOME/world/ids"
    # The backup, read slowly: how much of it is there, five times a second.
    give "$CLIENT" /tmp/backup <<'S'
set -o pipefail; : >/tmp/$1.size
PGAPPNAME=$1 pg_dump -h db -U postgres -t orders --snapshot="$2" --restrict-key=cleave 2>/tmp/$1.err |
    { n=0; while dd bs=64k count=16 iflag=fullblock of=/tmp/$1.part 2>/dev/null && [ -s /tmp/$1.part ]; do
        n=$((n + 1)); echo "$n MB" >&2; cat /tmp/$1.part; [ "$3" = 0 ] || sleep "$3"; done; } | grep -v setval | md5sum | cut -d' ' -f1 >/tmp/$1.md5
echo "pg_dump ended with $?"; cat /tmp/$1.err; echo "md5 $(cat /tmp/$1.md5)"
S
    # What earlier trials left: columns that nobody wants to see.
    run "$DB" psql -U postgres -Xqc "do \$\$ declare c text; begin for c in select attname from pg_attribute where attrelid = 'orders'::regclass
        and attnum > 2 and not attisdropped loop execute 'alter table orders drop column ' || quote_ident(c); end loop; end \$\$"
    run "$CLIENT" sh -c "echo \"insert into orders(note) values ('shop')\" >/tmp/shop"
    run "$DB" sh -c 'psql -U postgres -XAtq -c "begin isolation level repeatable read" -c "select pg_export_snapshot()" -c "select pg_sleep(600)"' >"$R/snapshot" 2>&1 &
    for _ in $(seq 50); do SNAPSHOT=$(head -1 "$R/snapshot"); [ -z "$SNAPSHOT" ] || break; sleep 0.1; done
    run "$CLIENT" sh /tmp/backup twin "$SNAPSHOT" 0 2>/dev/null | note twin
    say start
    run "$CLIENT" pgbench -h db -U postgres -n -c 2 -R 40 -P 1 -T 80 -f /tmp/shop postgres 2>&1 | note shop &
    sleep 4
    run "$CLIENT" sh /tmp/backup pg_dump "$SNAPSHOT" 0.13 2>&1 | note backup & BACKUP=$!
    sleep 1; run "$DB" psql -U postgres -XAtqc "select pg_terminate_backend(pid) from pg_stat_activity where query like '%pg_sleep(600)%' and pid <> pg_backend_pid()" >/dev/null
    WHO="select pid, application_name, state, coalesce(wait_event_type, ''), left(query, 46) from pg_stat_activity where application_name in ('pg_dump', 'fix')"
    sleep 7; say fix
    { echo 'alter table orders add column paid boolean'; run "$DB" env PGAPPNAME=fix psql -U postgres -Xc 'alter table orders add column paid boolean'; } 2>&1 | note fix &
    sleep 5; run "$DB" psql -U postgres -XAtqc "$WHO" | note original
    sleep 5; say lift
    (sleep 4; run "$DB" psql -U postgres -XAtqc "$WHO" | sed 's/^/after: /' | note original
        COPY=$(vx machine list --json | jq -r '.machines[] | select(.name | startswith("cleave-")) | .id')
        run "$COPY" psql -U postgres -XAtqc "$WHO" | note copy) &
    shell 'cleave lift db --app pg_dump' root lift db --app pg_dump
    wait $BACKUP; say end; sleep 3
    run "$CLIENT" pkill pgbench; run "$DB" psql -U postgres -Xqc 'alter table orders drop column paid'
    wait
}

off() {
    NAME=demo R=$HOME/town/demo; . "$(dirname "$0")/common.sh"; OUT=$HOME/demo/off.tsv
    say() { echo "$*" | note scene; }
    anew; ADDRESS=$(address "$HOST"); say start
    HERE=$(vx machine get "$HOST" --json | jq -r .on); [ "$HERE" = worker-0 ] && THERE=worker-1 || THERE=worker-0
    run "$HOST" docker exec shop-app-1 pgbench -n -c 4 -R 100 -P 1 -T 130 2>&1 | note app & APP=$!
    run "$GUEST" sh -c "(for i in \$(seq 1150); do echo 'select pg_backend_pid(), (select count(*) from pgbench_history);'; sleep 0.1; done) | psql -h $ADDRESS -p 5433 -U postgres -XAtq" 2>&1 | note outside &
    show() { shell 'vx machine list' sh -c 'vx machine list | grep -E "NAME|host" | cut -c27-'; }
    sleep 6; show; sleep 1; say off
    shell 'cleave off host db' cleave off host db
    COPY=$(called host-db); show
    run "$HOST" docker ps -a --format '{{.Names}}  {{.Status}}' | note original
    run "$COPY" docker ps -a --format '{{.Names}}  {{.Status}}' | note copy
    sleep 4; say move
    shell "vx machine move $COPY --to $THERE --wait" vx machine move "$COPY" --to "$THERE" --wait; show
    say moved; wait $APP; say end
    money "$COPY"; echo "$SUMS" | note money
    wait; nothing_left
}
"$ACT"
wc -l "$OUT"
