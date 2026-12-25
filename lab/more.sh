#!/usr/bin/env bash
# Other ways to part than a database that leaves its app. lab/more.sh WHICH:
#
# app      the app leaves, and the database stays
# two      the database and the report leave together
# twice    the database leaves, and then the report leaves too
# restart  the database leaves, and then both machines are started anew: from
#          here on they are two, and the app is told the new address
# store    from another project beside it: a Redis that keeps nothing on disk
#          leaves a client that counts, and one that only listens
# later    somebody makes a copy of each of the two afterwards, on the same
#          network: neither has a part in what goes on between them
# again    somebody starts the database where it no longer lives
# lifted   the machine has its address a second time, as a lift leaves it
# refused  what must not leave
#
# The clients run inside their containers and write there: whoever leaves takes
# its half of the work along, and what it writes.
set -uo pipefail
NAME=${1:?}
. "$(dirname "$0")/common.sh"
load() { # transfers from the app for so many seconds, by containers alone
    run "$HOST" docker exec -d shop-app-1 sh -c "pgbench -n -c 4 -R 100 -P 1 -T $1 >/tmp/app 2>&1; echo ended >>/tmp/app"
}
loaded() { # the machine the app is in, and that of the database: all transfers are there
    for _ in $(seq 90); do run "$1" docker exec shop-app-1 grep -q '^ended' /tmp/app 2>/dev/null && break; sleep 1; done
    run "$1" docker exec shop-app-1 cat /tmp/app >"$R/app" 2>&1
    grep -E 'error|FATAL|aborted' "$R/app" && fail "the app"
    money "$2"
    COUNT=$(sed -n 's/.*actually processed: \([0-9]*\).*/\1/p' "$R/app")
    [ "$COUNT" = "$TRANSFERS" ] || fail "the app counts ${COUNT:-no} transfers, the database $TRANSFERS"
    grep progress "$R/app" | awk '{printf "%d ", $4} END {print ""}' | sed 's/^/    tps /'
}
off() { cleave off "$@" >"$R/off" 2>&1 || fail "off ended with $?"; sed 's/^/    /' "$R/off"; }
asks() { # machine, container: a new connection, by the database's name
    [ "$(run "$1" docker exec "$2" psql -XAtc 'select 1' 2>&1)" = 1 ] || fail "$2 does not find the database"
}
UP=" running unless-stopped" OUT=" paused no"
case $1 in
app)
    anew; load 40; sleep 5; off "$HOST" app
    COPY=$(called shop-app); loaded "$COPY" "$HOST"; asks "$COPY" shop-app-1; asks "$HOST" shop-report-1
    [ "$(states "$HOST")" = "/shop-app-1$OUT,/shop-db-1$UP,/shop-report-1$UP" ] || fail "at home: $(states "$HOST")"
    [ "$(states "$COPY")" = "/shop-app-1$UP,/shop-db-1$OUT,/shop-report-1$OUT" ] || fail "in the copy: $(states "$COPY")"
    ;;
two)
    anew; load 40
    SUM="psql -XAtc \"select sum(hashtext(repeat(g::text, 20))) from generate_series(1, 12000000) g\"" # some 10 s
    run "$HOST" docker exec shop-report-1 sh -c "$SUM" >"$R/twin"
    run "$HOST" docker exec -d shop-report-1 sh -c "$SUM >/tmp/sum 2>&1; echo ended >>/tmp/sum"; sleep 1
    off "$HOST" db report --name shop-two
    COPY=$(called shop-two); loaded "$HOST" "$COPY"; asks "$HOST" shop-app-1; asks "$COPY" shop-report-1
    [ "$(run "$COPY" docker exec shop-report-1 cat /tmp/sum)" = "$(cat "$R/twin"; echo ended)" ] || fail "the report: $(run "$COPY" docker exec shop-report-1 cat /tmp/sum)"
    [ "$(states "$HOST")" = "/shop-app-1$UP,/shop-db-1$OUT,/shop-report-1$OUT" ] || fail "at home: $(states "$HOST")"
    ;;
twice)
    anew; load 75; sleep 3; off "$HOST" db; off "$HOST" report
    DB=$(called shop-db) REPORT=$(called shop-report); loaded "$HOST" "$DB"
    asks "$HOST" shop-app-1; asks "$REPORT" shop-report-1
    [ "$(states "$HOST")" = "/shop-app-1$UP,/shop-db-1$OUT,/shop-report-1$OUT" ] || fail "at home: $(states "$HOST")"
    [ "$(states "$DB")" = "/shop-app-1$OUT,/shop-db-1$UP,/shop-report-1$OUT" ] || fail "in the first copy: $(states "$DB")"
    [ "$(states "$REPORT")" = "/shop-app-1$OUT,/shop-db-1$OUT,/shop-report-1$UP" ] || fail "in the second copy: $(states "$REPORT")"
    ;;
restart)
    anew; load 15; sleep 2; off "$HOST" db
    COPY=$(called shop-db); loaded "$HOST" "$COPY"; WAS=$SUMS
    for machine in "$COPY" "$HOST"; do
        vx machine stop "$machine"; vx machine wait "$machine" stopped
        vx machine start "$machine"; vx machine wait "$machine" running
        for _ in $(seq 90); do run "$machine" docker info >/dev/null 2>&1 && break; sleep 1; done
    done >/dev/null 2>&1
    sleep 5; UP=" running unless-stopped" OUT=" exited no"
    [ "$(states "$HOST")" = "/shop-app-1$UP,/shop-db-1$OUT,/shop-report-1$UP" ] || fail "at home: $(states "$HOST")"
    [ "$(states "$COPY")" = "/shop-app-1$OUT,/shop-db-1$UP,/shop-report-1$OUT" ] || fail "in the copy: $(states "$COPY")"
    money "$COPY"; [ "$SUMS" = "$WAS" ] || fail "it was $WAS, and is $SUMS"
    say "the new address, from outside: $(run "$GUEST" psql -h "$(address "$COPY")" -p 5433 -U postgres -XAtc 'select count(*) from pgbench_history' 2>&1)"
    THERE=$(run "$HOST" docker exec -e PGHOST="$(address "$COPY")" -e PGPORT=5433 shop-app-1 psql -XAtc 'select count(*) from pgbench_history' 2>&1)
    [ "$THERE" = "$TRANSFERS" ] || fail "the app does not reach it there: $THERE"
    ;;
store)
    anew; COUNT_TO=4000
    run "$HOST" mkdir -p /till
    give "$HOST" /till/compose.yaml <<'Y'
name: till
x-redis: &redis {image: "redis:8-alpine", restart: unless-stopped}
services:
  store: {<<: *redis, command: 'redis-server --save "" --appendonly no'}
  clerk: {<<: *redis, command: sleep 1000000}
Y
    clerk() { run "$HOST" docker exec "$@"; }
    run "$HOST" docker compose -f /till/compose.yaml up -d --quiet-pull >"$R/up" 2>&1
    for _ in $(seq 60); do [ "$(clerk till-clerk-1 redis-cli -h store ping 2>/dev/null)" = PONG ] && break; sleep 0.5; done
    load 40
    clerk -d till-clerk-1 sh -c 'redis-cli -h store subscribe news >/tmp/news 2>&1'
    clerk -d till-clerk-1 sh -c "(echo client id; i=0; while [ \$i -lt $COUNT_TO ]; do echo incr n; i=\$((i + 1)); sleep 0.01; done
        echo client id; echo publish news hello) | redis-cli -h store >/tmp/count 2>&1; echo ended >>/tmp/count"
    sleep 3; off "$HOST" store
    [ "$(awk '/away for/ {print int($1)}' "$R/off")" -lt 30 ] || fail "no trial: it left when the clerk had counted to the end"
    COPY=$(called shop-store); loaded "$HOST" "$HOST"
    for _ in $(seq 60); do clerk till-clerk-1 grep -q '^ended' /tmp/count && break; sleep 1; done
    clerk till-clerk-1 cat /tmp/count >"$R/count"; clerk till-clerk-1 cat /tmp/news >"$R/news"
    # The same connection from the first answer to the last, and in between
    # every number once, one after the other. Then the one who listened.
    awk -v to=$COUNT_TO 'NR == 1 {id = $1} NR > 1 && NR <= to + 1 && $1 != NR - 1 {bad = 1} NR == to + 2 && $1 != id {bad = 1}
        END {exit bad || NR != to + 4}' "$R/count" || fail "the clerk: $(tail -n 5 "$R/count" | paste -sd' ')"
    grep -q '^hello$' "$R/news" || fail "the listener: $(paste -sd' ' "$R/news")"
    [ "$(run "$COPY" docker exec till-store-1 redis-cli get n)" = $COUNT_TO ] || fail "the store has counted differently"
    [ "$(clerk till-clerk-1 redis-cli -h store get n)" = $COUNT_TO ] || fail "no new connection to the store"
    SHOP="/shop-app-1$UP,/shop-db-1$UP,/shop-report-1$UP"
    [ "$(states "$HOST")" = "$SHOP,/till-clerk-1$UP,/till-store-1$OUT" ] || fail "at home: $(states "$HOST")"
    [ "$(states "$COPY")" = "${SHOP//$UP/$OUT},/till-clerk-1$OUT,/till-store-1$UP" ] || fail "in the copy: $(states "$COPY")"
    say "counted to $COUNT_TO, and the listener has heard"
    ;;
later)
    anew; load 60; sleep 3; off "$HOST" db
    COPY=$(called shop-db)
    for machine in "$HOST" "$COPY"; do
        POINT=$(vx machine capture "$machine" --name later --label cleave-lab=town --json | jq -r .id); vx point wait "$POINT"
        DISK=$(vx disk copy "$(vx point get "$POINT" --json | jq -r '.disks[] | select(.name == "boot") | .disk')" --name later --label cleave-lab=town --json | jq -r .id); vx disk wait "$DISK"
        LATER=$(vx machine create "$DISK" --point "$POINT" --name later --on "$(vx machine get "$machine" --json | jq -r .on)" --net "eth0=$NET" --json | jq -r .id)
        vx machine wait "$LATER" running; vx point remove "$POINT"
        say "a copy of $machine: $LATER at $(address "$LATER"), $(states "$LATER")"
    done 2>&1 | grep -v '^ *$'
    loaded "$HOST" "$COPY"; asks "$HOST" shop-app-1; asks "$HOST" shop-report-1
    for LATER in $(called later); do
        THERE=$(run "$LATER" docker exec shop-db-1 psql -U postgres -XAtc 'select count(*) from pgbench_history' 2>&1)
        say "$LATER has seen: $THERE"; [ "$THERE" != "$TRANSFERS" ] || fail "$LATER has all of them"
        run "$LATER" timeout 5 docker exec -e PGCONNECT_TIMEOUT=3 shop-app-1 psql -XAtc 'select 1' >/dev/null 2>&1 && fail "the app in $LATER finds a database"
    done
    ;;
again)
    anew; load 15; sleep 2; off "$HOST" db
    COPY=$(called shop-db); loaded "$HOST" "$COPY"; WAS=$SUMS
    no() { # what, where, command: it fails, and starts no second one
        if run "$2" "${@:3}" >"$R/said" 2>&1; then fail "$1 does not fail"; else say "$1: $(grep -m 1 -iE 'cannot|error|no such' "$R/said" | cut -c1-200)"; fi
        [ -z "$(run "$HOST" docker ps -q --filter name=shop-db-1 --filter status=running)" ] || fail "$1: it runs twice"
        [ -z "$(run "$COPY" docker ps -q --filter name=shop-app-1 --filter status=running)" ] || fail "$1: the app runs twice"
    }
    UP="docker compose -f /shop/compose.yaml"
    no "up at home" "$HOST" $UP up -d; asks "$HOST" shop-app-1
    no "up in the copy" "$COPY" $UP up -d; asks "$HOST" shop-app-1
    no "restart at home" "$HOST" $UP restart -t 1 db
    THERE=$(run "$HOST" docker exec -e PGHOST="$(run "$COPY" docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' shop-db-1)" shop-app-1 psql -XAtc 'select count(*) from pgbench_history' 2>&1)
    [ "$THERE" = "$TRANSFERS" ] || fail "the app does not reach it by its address: $THERE"
    run "$HOST" $UP down -t 1 >/dev/null 2>&1; no "down and up at home" "$HOST" $UP up -d
    money "$COPY"; [ "$SUMS" = "$WAS" ] || fail "it was $WAS, and is $SUMS"
    ;;
lifted)
    anew; run "$HOST" ip addr add "$(address "$HOST")/32" dev lo; load 40; sleep 3; off "$HOST" db
    COPY=$(called shop-db); loaded "$HOST" "$COPY"; asks "$HOST" shop-app-1; run "$HOST" ip addr del "$(address "$HOST")/32" dev lo
    ;;
refused)
    anew
    run "$HOST" sh -c 'docker network create other; docker network connect other shop-report-1
        docker run -d --name neighbour --network container:shop-app-1 postgres:17-alpine sleep 1000
        docker run -d --name open --network host postgres:17-alpine sleep 1000
        docker run -d --name shared --network shop_default --volumes-from shop-db-1 postgres:17-alpine sleep 1000
        docker run -d --name asleep --network shop_default postgres:17-alpine sleep 1000; docker pause asleep' >"$R/more" 2>&1
    for what in report neighbour app open shared asleep nobody; do
        if answer=$(cleave off "$HOST" $what 2>&1); then fail "let go: $what"; else say "$what: $(sed -n 's/^Error: //p' <<<"$answer")"; fi
    done
    run "$HOST" docker rm -f neighbour open shared asleep >/dev/null 2>&1
    ;;
esac
nothing_left
echo "$NAME: $([ -z "$BAD" ] && echo OK || echo BAD)"
