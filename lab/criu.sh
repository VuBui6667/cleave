#!/usr/bin/env bash
# The same tasks as `cleave off` has in live.sh and off.sh, done with Podman and
# CRIU as well as we know how: a container goes from the machine `old` to the
# machine `new` of criu-world.sh, with its open connections.
#
# lab/criu.sh live NAME     the server of the live stream, while it is on air
# lab/criu.sh killed NAME   the same; whoever moves it is gone when it is written
#                           down. After ten seconds somebody sets it up at home
# lab/criu.sh db NAME       the database, with FILES (500) MB in a table besides
# lab/criu.sh one NAME      a single session of the database, as `lift` has it
#
# What Cleave does by itself is done by hand here, before the clock starts: the
# second machine is there and has the images, a tunnel joins the containers'
# networks, and the database's files have been copied, twice.
set -uo pipefail
KIND=${1:?} NAME=${2:?} LAST=${LAST:-60} FILES=${FILES:-500} HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/common.sh"
. "$LAB/town/criu/ids"
. "$HERE/criu-common.sh"
old() { on "$AT_OLD" "$@"; }
new() { on "$AT_NEW" "$@"; }

# Both machines as on their first day, and the network by hand: the bridge
# `studio0` in the new one, which Podman may use and not change, a tunnel, and in
# the old one something that keeps the bridge there when the container has gone.
put "$AT_OLD" 'cat >/anew' <<'P'
exec >/anew.log 2>&1; podman rm -fa -t 0; podman volume rm -af; nft delete table ip hand; ip link del over; ip link del hold
mkdir -p /box; mountpoint -q /box || mount -t tmpfs -o size=400m none /box; rm -f /box/box.tar # in memory: the disk would only make it slower
podman network exists shop || podman network create shop
podman network exists studio || podman network create --interface-name studio0 --opt mtu=1400 --subnet 172.31.7.0/24 studio
case $3 in
db) podman run -d --name db --network studio --ip 172.31.7.6 --shm-size 128m -e POSTGRES_HOST_AUTH_METHOD=trust -v data:/var/lib/postgresql/data docker.io/library/postgres:17-alpine
    podman run -d --name app --network studio --ip 172.31.7.7 --add-host db:172.31.7.6 -e PGHOST=db -e PGUSER=postgres docker.io/library/postgres:17-alpine sleep 1000000 ;;
*)  podman run -d --name db --network shop --shm-size 128m -e POSTGRES_HOST_AUTH_METHOD=trust -v data:/var/lib/postgresql/data docker.io/library/postgres:17-alpine
    podman run -d --name app --network shop -e PGHOST=db -e PGUSER=postgres docker.io/library/postgres:17-alpine sleep 1000000
    podman run -d --name live --network studio --ip 172.31.7.5 --tmpfs /hls -p 1935:1935 -p 8080:8080 localhost/live nginx -c /live.conf ;;
esac
ip link add over type vxlan id 7 remote $2 local $1 dev ens2 dstport 4790; ip link set over mtu 1400 up master studio0
ip link add hold type dummy; ip link set hold up master studio0; ip neigh flush dev studio0
until podman exec app psql -XAtc 'select 1'; do sleep 0.5; done; sleep 1; podman exec app pgbench -q -i -s 5
P
put "$AT_NEW" 'cat >/anew' <<'P'
exec >/anew.log 2>&1; pkill nc; podman rm -fa -t 0; podman volume rm -af; podman network rm studio; ip link del over; ip link del studio0
mkdir -p /box; mountpoint -q /box || mount -t tmpfs -o size=400m none /box; rm -f /box/box.tar /criu.said
ip link add studio0 type bridge; ip link add over type vxlan id 7 remote $1 local $2 dev ens2 dstport 4790
ip link set over mtu 1400 up master studio0; ip link set studio0 mtu 1400 up
podman network create --disable-dns --interface-name studio0 --opt mode=unmanaged --opt mtu=1400 --subnet 172.31.7.0/24 studio
P
new "sh /anew $AT_OLD $AT_NEW"; old "sh /anew $AT_OLD $AT_NEW $KIND"

# The move itself: written down, sent, and set up again. $1: this machine's
# address, $2: the other's, $3: the container.
put "$AT_OLD" 'cat >/move' <<'P'
now() { date +%s.%N; }
S="ssh -i /lab.key -o StrictHostKeyChecking=no -o LogLevel=ERROR"; V=/var/lib/containers/storage/volumes/data/_data
# Podman takes the rules for the published ports away with the container. These
# lead who comes anew over the bridge, and let them wait until it is there.
printf 'table ip hand {\n chain pre { type nat hook prerouting priority -110; ip daddr %s tcp dport { 1935, 8080 } dnat to 172.31.7.5; }\n chain hold { type filter hook forward priority -10; }\n}\n' $1 | nft -f -
a=$(now); nft add rule ip hand hold ip daddr 172.31.7.5 drop
podman container checkpoint --tcp-established --file-locks --ignore-volumes --export /box/box.tar --compress none $3 >/move.log 2>&1 || { cat /move.log; nft flush chain ip hand hold; exit 1; }
b=$(now)
if [ "$4" = killed ]; then
    nft flush chain ip hand hold; echo "written down, and whoever did it is gone"; sleep 10
    echo "ten seconds later: here $(podman ps -a --format '{{.Names}} {{.Status}}' | grep $3), there $($S root@$2 podman ps -a --format '{{.Names}}' | grep -c $3) of it"
    podman rm $3 >/dev/null; podman container restore --tcp-established --file-locks --ignore-volumes --import /box/box.tar >/move.log 2>&1 || cat /move.log
    now | awk -v a=$a '{printf "set up again by hand, at home: away for %d ms\n", ($1 - a) * 1000}'; exit
fi
[ $3 != db ] || rsync -a --inplace --delete -e "$S" $V/ root@$2:$V/
c=$(now); (timeout 60 nc -l 7002 >/said) & nc -N $2 7000 </box/box.tar; wait; d=$(now); nft flush chain ip hand hold
[ "$(cat /said)" = "code 0" ] || { echo "it was not set up again: $(cat /said)"; exit 1; }
echo "$a $b $c $d" | awk '{printf "away for %d ms: written down in %d, the files'"'"' last changes in %d, sent and set up again in %d\n", ($4-$1)*1000, ($2-$1)*1000, ($3-$2)*1000, ($4-$3)*1000}'
echo "sent: $(stat -c %s /box/box.tar | awk '{printf "%.0f MB", $1 / 1e6}')"
P
put "$AT_NEW" 'cat >/take' <<'P'
nc -l 7000 >/box/box.tar; podman container restore --tcp-established --file-locks --ignore-volumes --import /box/box.tar >/take.log 2>&1; code=$?
echo "code $code" | nc -N $1 7002
[ $code = 0 ] || cat $(find /var/lib/containers/storage/overlay-containers -name restore.log) | grep Error | head -n 5 >/criu.said
P
take() { new "setsid sh /take $AT_OLD >/dev/null 2>&1 </dev/null &"; sleep 1; }
move() { # container
    echo "\$ podman container checkpoint --tcp-established --export … $1; podman container restore --tcp-established --import …"
    old "sh /move $AT_OLD $AT_NEW $1 $KIND" >"$R/move" 2>&1 || fail "the move"
    sed 's/^/    /' "$R/move"; new 'cat /criu.said 2>/dev/null' | sed 's/^/    CRIU: /'; AWAY=$(sed -n 's/.*away for \([0-9]*\) ms.*/\1/p' "$R/move")
}

case $KIND in
live | killed)
    run "$GUEST" sh -c 'command -v mpv ffmpeg || apk add -q ffmpeg mpv font-dejavu; mkdir -p /stream' >"$R/guest" 2>&1 || { fail "no viewers"; exit 1; }
    give "$GUEST" /stream/stream.sh <"$HERE/stream.sh"; run "$GUEST" sh /stream/stream.sh make - "$LAST" || { fail "no video"; exit 1; }
    put "$AT_OLD" 'podman exec -i app psql -Xq' <<<"create table stock (item int primary key, there int not null); insert into stock select g, 1000000 from generate_series(1, 50) g; create table orders (id bigserial primary key, item int not null, pieces int not null)"
    printf '%s\n' '\set item random(1, 50)' '\set pieces random(1, 3)' 'begin;' 'update stock set there = there - :pieces where item = :item;' 'insert into orders (item, pieces) values (:item, :pieces);' 'commit;' |
        put "$AT_OLD" 'podman exec -i app sh -c "cat >/tmp/order"'
    on_air() { run "$GUEST" sh -c "cd /stream; setsid sh stream.sh $1 $AT_OLD $LAST $2 >/dev/null 2>&1 </dev/null &"; }
    run "$GUEST" sh -c 'pkill -KILL -f "[s]tream\.sh"; pkill -KILL ffmpeg; pkill -KILL mpv; cd /stream; rm -f over *.seen *.end *.err'
    old "podman exec app pgbench -n -c 4 -R 50 -P 1 -T $((LAST - 5)) -f /tmp/order" >"$R/orders" 2>&1 & ORDERS=$!
    on_air send send; sleep 2; on_air copy copy; sleep 6; on_air hls hls; on_air play play; sleep 6
    [ $KIND = killed ] || take
    move live; on_air copy copy-later
    SENT=$(run "$GUEST" sh -c "for i in \$(seq $((LAST * 2 + 60))); do [ ! -e /stream/over ] || break; sleep 0.5; done; sleep 6; pkill ffmpeg; pkill mpv; sleep 1; pkill ffmpeg; sleep 1; cat /stream/send.end")
    [[ $SENT == *"ended with 0" ]] && [ "$(wc -l <<<"$SENT")" = 1 ] || fail "who is on air lost the server: $SENT"
    wait $ORDERS
    for one in packets pictures $(run "$GUEST" sh -c 'cd /stream; ls *.seen *.err 2>/dev/null'); do run "$GUEST" cat "/stream/$one" >"$R/$one"; done
    python3 "$HERE/seen.py" "$R" copy copy-later hls play >"$R/seen" 2>&1 || [ $KIND = killed ] || fail "somebody has missed something" # after ten seconds a player stands still: that is what we want to know
    sed 's/^/    /' "$R/seen"; COUNT=$(sed -n 's/.*actually processed: \([0-9]*\).*/\1/p' "$R/orders")
    [ "$(old podman exec db psql -U postgres -XAtc "'select (select count(*) from orders), (select sum(there) from stock) + (select sum(pieces) from orders)'")" = "$COUNT|50000000" ] || fail "the orders do not add up"
    WHAT="on air $LAST s; player still for $(sed -n 's/^play: .* still for \([0-9.]*\) s.*/\1/p' "$R/seen") s; $COUNT orders" ;;
db)
    old "podman exec app psql -Xqc 'create table filler as select g, repeat(md5(g::text), 30) t from generate_series(1, $((FILES * 1000))) g' -c 'vacuum (freeze, analyze)' -c checkpoint; sync"
    echo "    the database has $(old "podman exec app psql -XAtc 'select pg_size_pretty(pg_database_size(current_database()))'")"
    new 'podman volume create data' >/dev/null
    FIRST="rsync -a --inplace --delete -e 'ssh -i /lab.key -o StrictHostKeyChecking=no -o LogLevel=ERROR' /var/lib/containers/storage/volumes/data/_data/ root@$AT_NEW:/var/lib/containers/storage/volumes/data/_data/"
    BEFORE=$SECONDS; old "$FIRST" 2>/dev/null; echo "    its files were copied beforehand, in $((SECONDS - BEFORE)) s"
    old "podman exec app pgbench -n -c 4 -R 100 -P 1 -T $LAST" >"$R/app" 2>&1 & APP=$!
    sleep 4; old "$FIRST" 2>/dev/null; take; move db
    [ -n "$AWAY" ] || old podman exec app pkill pgbench # it would wait for ever
    wait $APP
    grep -E 'error|FATAL|aborted' "$R/app" && fail "the app"
    COUNT=$(sed -n 's/.*actually processed: \([0-9]*\).*/\1/p' "$R/app"); awk '/^progress/ {printf "%d ", $4} END {print ""}' "$R/app" | sed 's/^/    transfers in each second: /'
    SUMS=$(new podman exec db psql -U postgres -XAtc "'select (select sum(abalance) from pgbench_accounts), (select sum(delta) from pgbench_history), (select count(*) from pgbench_history)'"); IFS='|' read -r a b c <<<"$SUMS"
    [ -n "$a" ] && [ "$a" = "$b" ] && [ "$c" = "$COUNT" ] || fail "the money does not add up: $SUMS, $COUNT transfers"
    WHAT="the longest second without a transfer: $(awk '/^progress/ {if ($4 == 0) {n++; if (n > m) m = n} else n = 0} END {print m + 0}' "$R/app") s in a row; $COUNT transfers" ;;
one)
    put "$AT_OLD" 'cat >/one' <<'P'
podman exec -d app psql -Xc "begin; select count(*) from pg_class; select pg_sleep(600)"; sleep 2
session=$(ps axo pid,args | awk '/postgres: postgres postgres .*SELECT/ && !/awk/ {print $1; exit}'); ps -o pid,args -p $session | tail -n 1
for more in "" "--shell-job --ext-unix-sk --file-locks --external mnt[]:m --manage-cgroups=ignore"; do
    rm -rf /one.d; mkdir /one.d; echo "criu dump --tree $session --tcp-established --leave-running $more"
    criu dump --tree $session --tcp-established --leave-running $more -D /one.d -o /one.d/log -v4; echo "ended with $?: $(grep Error /one.d/log | head -n 1)"
done
P
    old 'sh /one' | sed 's/^/    /'; WHAT="one session" ;;
esac
echo "$NAME ($KIND, with CRIU): ${BAD:+BAD }${BAD:-OK}${AWAY:+, away for $AWAY ms}; $WHAT"
