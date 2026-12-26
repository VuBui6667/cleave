#!/usr/bin/env bash
# What else leaves than a database its app, and how two machines part. lab/more.sh WHICH:
#
# app      the app leaves, and the database stays
# two      the database and the report leave together
# twice    the database leaves, and then the report leaves too; then the third
#          machine parts from the first, and at last the first from the second
# part     the database leaves, and `cleave part` ends the tunnel: not while
#          somebody has something open, unless told so
# restart  the database leaves, and then both machines are started anew
# first    only the old one is
# second   only the new one is, while the app goes on
# sleeps   the new machine hibernates, and wakes: the two are joined as before
# store    from another project beside it: a Redis that keeps nothing on disk
#          leaves a client that counts, and one that only listens
# later    somebody makes a copy of each of the two afterwards, on the same
#          network: neither has a part in what goes on between them
# again    somebody starts the database where it no longer lives
# direct   somebody has come to the new machine itself, and stays when the two
#          part; and somebody else came there for the report, which stayed
# bound    from another project: a Redis that may not write its own files, and
#          has its data in a directory of the machine, leaves. Then the old
#          machine is started anew, while somebody counts at the new one
# lifted   the machine has its address a second time, as a lift leaves it
# refused  what must not leave
#
# The clients run inside their containers and write there: whoever leaves takes
# its half of the work along, and what it writes.
set -uo pipefail
NAME=${1:?}
. "$(dirname "$0")/common.sh"
BEFORE=0
load() { # transfers from the app for so many seconds, by containers alone
    run "$HOST" docker exec -d shop-app-1 sh -c "pgbench -n -c 4 -R 100 -P 1 -T $1 >/tmp/app 2>&1; echo ended >>/tmp/app"
}
loaded() { # the machine the app is in, and that of the database: all transfers are there
    for _ in $(seq 90); do run "$1" docker exec shop-app-1 grep -q '^ended' /tmp/app 2>/dev/null && break; sleep 1; done
    run "$1" docker exec shop-app-1 cat /tmp/app >"$R/app" 2>&1
    grep -E 'error|FATAL|aborted' "$R/app" && fail "the app"
    money "$2"
    COUNT=$(sed -n 's/.*actually processed: \([0-9]*\).*/\1/p' "$R/app")
    [ "$COUNT" = $((TRANSFERS - BEFORE)) ] || fail "the app counts ${COUNT:-no} transfers, the database $TRANSFERS, $BEFORE of them before"
    BEFORE=$TRANSFERS
    grep progress "$R/app" | awk '{printf "%d ", $4} END {print ""}' | sed 's/^/    tps /'
}
off() { cleave off "$@" >"$R/off" 2>&1 || fail "off ended with $?"; sed 's/^/    /' "$R/off"; }
part() { cleave part "$@" >"$R/part" 2>&1 || fail "part ended with $?"; sed 's/^/    /' "$R/part"; }
# Once they have parted, everybody has a name in both machines that answers.
two() { # machine...
    local one
    parted "$@"
    for one in "$@"; do [ "$(states "$one")" = "/shop-app-1$UP,/shop-db-1$UP,/shop-report-1$UP" ] || fail "parted, $one: $(states "$one")"; done
}
starts_anew() { # machine...
    local one
    for one in "$@"; do
        vx machine stop "$one"; vx machine wait "$one" stopped; vx machine start "$one"; vx machine wait "$one" running
        for _ in $(seq 90); do run "$one" docker info >/dev/null 2>&1 && break; sleep 1; done
    done >/dev/null 2>&1
    # The machine was not asked to end anything: PostgreSQL has to read its log first.
    for _ in $(seq 90); do run "$COPY" docker exec shop-db-1 pg_isready -qU postgres && break; sleep 1; done >/dev/null 2>&1
    sleep 5
}
outside() { # machine: the client from outside comes by its published port
    [ "$(run "$GUEST" psql -h "$(address "$1")" -p 5433 -U postgres -XAtc 'select count(*) from pgbench_history' 2>&1)" = "$TRANSFERS" ] || fail "no way from outside, by $1"
}
begun() { run "$1" docker inspect -f '{{.State.StartedAt}}' shop-app-1 shop-db-1 shop-report-1; }
speed() { # one select after the other, from the app: how long each takes
    run "$HOST" docker exec shop-app-1 pgbench -n -S -c 1 -T 4 2>&1 | sed -n 's/^latency average = //p'
}
UP=" running unless-stopped" OUT=" paused unless-stopped"
much() { # machine, container: what it sends fills every packet, by one tunnel or by two
    [ "$(run "$1" docker exec "$2" sh -c 'head -c 3000000 /dev/zero | tr "\0" x | fold -w 1000 | timeout 20 psql -XqAt -c "create temp table much (x text)" -c "copy much from stdin" -c "select sum(length(x)) from much"' 2>&1)" = 3000000 ] ||
        fail "$2 in $1 cannot send much to the database"
}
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
    much "$HOST" shop-app-1; much "$REPORT" shop-report-1
    part "$REPORT"; two "$REPORT"; asks "$REPORT" shop-report-1; asks "$HOST" shop-app-1; much "$HOST" shop-app-1
    [ "$(halves "$HOST")" = joined ] || fail "the first is joined to: $(halves "$HOST")"
    part "$HOST"; two "$HOST" "$DB" "$REPORT"; asks "$REPORT" shop-report-1; asks "$HOST" shop-app-1; money "$DB"
    ;;
part)
    anew; load 15; sleep 2; off "$HOST" db
    COPY=$(called shop-db); loaded "$HOST" "$COPY"; say "a select by the tunnel takes $(speed)"
    run "$HOST" docker exec -d shop-report-1 sh -c '(echo "begin; lock pgbench_history in share mode;"; sleep 1000) | psql'; sleep 1
    if cleave part "$HOST" >"$R/part" 2>&1; then fail "it parts although somebody has something open"; fi
    sed 's/^/    /' "$R/part"; grep -qF 'shop-report-1 (1)' "$R/part" || fail "it does not say who"
    asks "$HOST" shop-app-1; [ "$(halves "$HOST") $(halves "$COPY")" = "joined joined" ] || fail "it has begun"
    begins=$(date +%s%N); part "$HOST" --cut; say "it took $((($(date +%s%N) - begins) / 1000000)) ms"
    asks "$HOST" shop-app-1; two "$HOST" "$COPY"
    [ "$(run "$COPY" docker exec shop-db-1 psql -U postgres -XAtc "select count(*) from pg_locks where relation = 'pgbench_history'::regclass")" = 0 ] || fail "the database has not heard that the report's session ended, and keeps its lock"
    say "a select by the doors takes $(speed)"; load 15; loaded "$HOST" "$COPY"; outside "$HOST"; outside "$COPY"
    WAS=$(begun "$HOST"; begun "$COPY")
    for machine in "$HOST" "$COPY"; do run "$machine" docker compose -f /shop/compose.yaml up -d >"$R/up" 2>&1 || fail "up: $(cat "$R/up")"; done
    [ "$(begun "$HOST"; begun "$COPY")" = "$WAS" ] || fail "up has started somebody anew"
    ;;
first)
    anew; load 15; sleep 2; off "$HOST" db
    COPY=$(called shop-db); loaded "$HOST" "$COPY"; WAS=$SUMS; BEGUN=$(run "$COPY" docker inspect -f '{{.State.StartedAt}}' shop-db-1)
    starts_anew "$HOST"; asks "$HOST" shop-app-1; two "$COPY" "$HOST"; asks "$HOST" shop-app-1
    money "$COPY"; [ "$SUMS" = "$WAS" ] || fail "it was $WAS, and is $SUMS"; outside "$HOST"; outside "$COPY"
    [ "$(run "$COPY" docker inspect -f '{{.State.StartedAt}}' shop-db-1)" = "$BEGUN" ] || fail "the database has started anew"
    ;;
second)
    anew; load 15; sleep 2; off "$HOST" db
    COPY=$(called shop-db); loaded "$HOST" "$COPY"; WAS=$SUMS
    run "$HOST" docker exec -d shop-app-1 sh -c 'while sleep 0.2; do read -r up _ </proc/uptime; echo "$up $(PGCONNECT_TIMEOUT=2 psql -XAtc "select 1" 2>&1 | head -1)"; done >/tmp/tries'
    starts_anew "$COPY"; two "$COPY" "$HOST"; asks "$HOST" shop-app-1
    money "$COPY"; [ "$SUMS" = "$WAS" ] || fail "it was $WAS, and is $SUMS"; outside "$HOST"; outside "$COPY"
    say "the app was without a database for $(run "$HOST" docker exec shop-app-1 cat /tmp/tries | awk '$2 == 1 {if ($1 - l > m && l) m = $1 - l; l = $1} END {print m}') s"
    ;;
sleeps)
    anew; load 15; sleep 2; off "$HOST" db
    COPY=$(called shop-db); loaded "$HOST" "$COPY"
    run "$HOST" docker exec -d shop-app-1 sh -c '(echo "create temp table mine as select 42 as it;"; sleep 45; echo "select it from mine;") | psql -XAtq >/tmp/mine 2>&1; echo ended >>/tmp/mine'
    sleep 2; vx machine hibernate "$COPY" --wait >"$R/sleeps" 2>&1 || fail "it does not hibernate: $(cat "$R/sleeps")"
    vx machine wake "$COPY" >>"$R/sleeps" 2>&1; vx machine wait "$COPY" running; sleep 5
    [ "$(halves "$HOST") $(halves "$COPY")" = "joined joined" ] || fail "they are not joined any more"
    asks "$HOST" shop-app-1
    for _ in $(seq 90); do run "$HOST" docker exec shop-app-1 grep -q ended /tmp/mine 2>/dev/null && break; sleep 1; done
    [ "$(run "$HOST" docker exec shop-app-1 cat /tmp/mine | paste -sd' ')" = "42 ended" ] || fail "the session: $(run "$HOST" docker exec shop-app-1 cat /tmp/mine)"
    part "$HOST"; two "$HOST" "$COPY"; asks "$HOST" shop-app-1
    ;;
restart)
    anew; load 15; sleep 2; off "$HOST" db
    COPY=$(called shop-db); loaded "$HOST" "$COPY"; WAS=$SUMS
    starts_anew "$COPY" "$HOST"
    money "$COPY"; [ "$SUMS" = "$WAS" ] || fail "it was $WAS, and is $SUMS"
    asks "$HOST" shop-app-1; asks "$HOST" shop-report-1; outside "$HOST"; outside "$COPY"
    cleave part "$HOST" | sed 's/^/    /'; cleave part "$COPY" | sed 's/^/    /'; two "$HOST" "$COPY"
    load 15; loaded "$HOST" "$COPY"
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
        [ -z "$(halves "$LATER")" ] || fail "$LATER thinks that it is joined"
    done
    ;;
again)
    anew; load 15; sleep 2; off "$HOST" db
    COPY=$(called shop-db); loaded "$HOST" "$COPY"; WAS=$SUMS
    no() { # what, where, command: it fails, and starts no second one
        if run "$2" "${@:3}" >"$R/said" 2>&1; then fail "$1 does not fail"; else say "$1: $(grep -m 1 -iE 'cannot|error|no such' "$R/said" | cut -c1-200)"; fi
        [ -n "${GONE:-}" ] || [ "$(states "$HOST") $(states "$COPY")" = "/shop-app-1$UP,/shop-db-1$OUT,/shop-report-1$UP /shop-app-1$OUT,/shop-db-1$UP,/shop-report-1$OUT" ] || fail "$1: $(states "$HOST") $(states "$COPY")"
    }
    COMPOSE="docker compose -f /shop/compose.yaml"
    no "up at home" "$HOST" $COMPOSE up -d; asks "$HOST" shop-app-1
    no "up in the copy" "$COPY" $COMPOSE up -d; asks "$HOST" shop-app-1
    run "$HOST" $COMPOSE restart -t 1 db >"$R/said" 2>&1 || fail "restart at home: $(cat "$R/said")"
    BEGAN=$(date +%s.%N) TRIED=1 # as after every restart, somebody may be refused for a moment
    until [ "$(run "$HOST" docker exec -e PGCONNECT_TIMEOUT=10 shop-app-1 psql -XAtc 'select 1' 2>/dev/null)" = 1 ] || [ $TRIED = 20 ]; do TRIED=$((TRIED + 1)); done
    say "restart at home: the app got through at try $TRIED, after $(bc <<<"scale=1; ($(date +%s.%N) - $BEGAN) / 1") s"
    parted "$HOST" "$COPY"; asks "$HOST" shop-app-1
    GONE=yes; [ -z "$(run "$HOST" pgrep -x postgres)" ] || fail "restart at home: it runs twice"
    run "$HOST" $COMPOSE down -t 1 >/dev/null 2>&1; no "down and up at home" "$HOST" $COMPOSE up -d
    [ -z "$(run "$HOST" pgrep -x postgres)" ] || fail "down and up at home: it runs twice"
    money "$COPY"; [ "$SUMS" = "$WAS" ] || fail "it was $WAS, and is $SUMS"
    ;;
direct)
    anew; load 15; sleep 2; off "$HOST" db
    COPY=$(called shop-db); loaded "$HOST" "$COPY"
    run "$GUEST" sh -c "(for i in \$(seq 100); do echo 'select pg_backend_pid();'; sleep 0.3; done) | psql -h $(address "$COPY") -p 5433 -U postgres -XAtq 2>&1; echo ended" >"$R/direct" & DIRECT=$!
    sleep 3; part "$HOST"; two "$HOST" "$COPY"; asks "$HOST" shop-app-1
    [ "$(run "$COPY" sh -c 'ip -o -4 addr show | grep -c "br-.*/32 "')" = 1 ] || fail "the address of who is there has gone"
    wait $DIRECT; [ "$(sort "$R/direct" | uniq -c | awk '{print $1}' | paste -sd' ')" = "100 1" ] || fail "who had come to the new machine: $(sort "$R/direct" | uniq -c | paste -sd,)"
    for _ in $(seq 20); do [ "$(run "$COPY" sh -c 'ip -o -4 addr show | grep -c "br-.*/32 "')" = 0 ] && break; sleep 1; done
    [ "$(run "$COPY" sh -c 'ip -o -4 addr show | grep -c "br-.*/32 "')" = 0 ] || fail "the address is still there when nobody comes from it any more"
    say "who had come to the new machine has had 100 answers on one connection"
    ;;
bound)
    anew
    run "$HOST" mkdir -p /notes/data
    give "$HOST" /notes/compose.yaml <<'Y'
name: notes
services:
  store: {image: "redis:8-alpine", command: redis-server --appendonly yes --appendfsync always --save "", restart: always, read_only: true, user: root, ports: ["6380:6379"], volumes: ["/notes/data:/data"]}
  clerk: {image: "redis:8-alpine", command: sleep 1000000, restart: always}
Y
    clerk() { run "$HOST" docker exec "$@"; }
    kept() { run "$HOST" sh -c 'find /notes/data -type f | sort | xargs md5sum | md5sum'; }
    run "$HOST" docker compose -f /notes/compose.yaml up -d --quiet-pull >"$R/up" 2>&1
    for _ in $(seq 60); do [ "$(clerk notes-clerk-1 redis-cli -h store ping 2>/dev/null)" = PONG ] && break; sleep 0.5; done
    clerk notes-store-1 touch /file >/dev/null 2>&1 && fail "it may write its own files"
    off "$HOST" store; COPY=$(called shop-store); WAS=$(kept)
    ! grep -q '^in ' "$R/off" || fail "something is said: $(grep '^in ' "$R/off")"
    run "$GUEST" sh -c "exec 3<>/dev/null; (echo client id; for i in \$(seq 200); do echo incr n; sleep 0.3; done; echo client id) | nc -w 5 $(address "$COPY") 6380; echo ended" >"$R/count" & COUNTS=$!
    sleep 3; starts_anew "$HOST"; parted "$HOST" "$COPY"
    wait $COUNTS; tr -d '\r:' <"$R/count" >"$R/counted"
    awk 'NR == 1 {id = $1} NR > 1 && NR <= 201 && $1 != NR - 1 {bad = 1} NR == 202 && $1 != id {bad = 1} END {exit bad || NR != 203}' "$R/counted" ||
        fail "who counts at the new machine: $(tail -n 4 "$R/counted" | paste -sd' ')"
    [ "$(kept)" = "$WAS" ] || fail "somebody has written into the data that was left behind"
    [ "$(clerk notes-clerk-1 redis-cli -h store get n)" = 200 ] || fail "the clerk does not find the store: $(clerk notes-clerk-1 redis-cli -h store get n 2>&1)"
    [ -z "$(run "$HOST" pgrep redis-server)" ] || fail "it runs twice"
    say "counted to 200 on one connection, while the old machine started anew"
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
