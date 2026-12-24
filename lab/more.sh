#!/usr/bin/env bash
# Other ways to part than a database that leaves its app. lab/more.sh WHICH:
#
# app      the app leaves, and the database stays
# two      the database and the report leave together
# twice    the database leaves, and then the report leaves too
# restart  the database leaves, and then both machines are started anew: from
#          here on they are two, and the app is told the new address
# refused  what must not leave
#
# The clients run inside their containers and write there: whoever leaves takes
# its half of the work along, and what it writes.
set -uo pipefail
NAME=$1 R=$HOME/town/$1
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
    anew; load 40; sleep 5; off host app
    COPY=$(called host-app); loaded "$COPY" "$HOST"; asks "$COPY" shop-app-1; asks "$HOST" shop-report-1
    [ "$(states "$HOST")" = "/shop-app-1$OUT,/shop-db-1$UP,/shop-report-1$UP" ] || fail "at home: $(states "$HOST")"
    [ "$(states "$COPY")" = "/shop-app-1$UP,/shop-db-1$OUT,/shop-report-1$OUT" ] || fail "in the copy: $(states "$COPY")"
    ;;
two)
    anew; load 40
    SUM="psql -XAtc \"select sum(hashtext(repeat(g::text, 20))) from generate_series(1, 12000000) g\"" # some 10 s
    run "$HOST" docker exec shop-report-1 sh -c "$SUM" >"$R/twin"
    run "$HOST" docker exec -d shop-report-1 sh -c "$SUM >/tmp/sum 2>&1; echo ended >>/tmp/sum"; sleep 1
    off host db report --name host-two
    COPY=$(called host-two); loaded "$HOST" "$COPY"; asks "$HOST" shop-app-1; asks "$COPY" shop-report-1
    [ "$(run "$COPY" docker exec shop-report-1 cat /tmp/sum)" = "$(cat "$R/twin"; echo ended)" ] || fail "the report: $(run "$COPY" docker exec shop-report-1 cat /tmp/sum)"
    [ "$(states "$HOST")" = "/shop-app-1$UP,/shop-db-1$OUT,/shop-report-1$OUT" ] || fail "at home: $(states "$HOST")"
    ;;
twice)
    anew; load 75; sleep 3; off host db; off host report
    DB=$(called host-db) REPORT=$(called host-report); loaded "$HOST" "$DB"
    asks "$HOST" shop-app-1; asks "$REPORT" shop-report-1
    [ "$(states "$HOST")" = "/shop-app-1$UP,/shop-db-1$OUT,/shop-report-1$OUT" ] || fail "at home: $(states "$HOST")"
    [ "$(states "$DB")" = "/shop-app-1$OUT,/shop-db-1$UP,/shop-report-1$OUT" ] || fail "in the first copy: $(states "$DB")"
    [ "$(states "$REPORT")" = "/shop-app-1$OUT,/shop-db-1$OUT,/shop-report-1$UP" ] || fail "in the second copy: $(states "$REPORT")"
    ;;
restart)
    anew; load 15; sleep 2; off host db
    COPY=$(called host-db); loaded "$HOST" "$COPY"; WAS=$SUMS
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
refused)
    anew
    run "$HOST" sh -c 'docker network create other; docker network connect other shop-report-1
        docker run -d --name neighbour --network container:shop-app-1 postgres:17-alpine sleep 1000
        docker run -d --name open --network host postgres:17-alpine sleep 1000
        docker run -d --name shared --network shop_default --volumes-from shop-db-1 postgres:17-alpine sleep 1000
        docker run -d --name asleep --network shop_default postgres:17-alpine sleep 1000; docker pause asleep' >"$R/more" 2>&1
    for what in report neighbour app open shared asleep nobody; do
        if answer=$(cleave off host $what 2>&1); then fail "let go: $what"; else say "$what: $(sed -n 's/^Error: //p' <<<"$answer")"; fi
    done
    run "$HOST" docker rm -f neighbour open shared asleep >/dev/null 2>&1
    ;;
esac
nothing_left
echo "$NAME: $([ -z "$BAD" ] && echo OK || echo BAD)"
