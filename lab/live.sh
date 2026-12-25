#!/usr/bin/env bash
# A shop sells on a live stream: the server that the stream goes through leaves
# the machine of the shop with `cleave off`, while it is on air and orders come
# in. Nobody may miss a picture, and no order may be lost.
#
# lab/live.sh NAME [STEP]: with a STEP the command is killed there, as in off.sh.
# OFF: more words for the command, such as "--to worker-1". LAST: how long the
# broadcast is. Afterwards the two machines part, and there is another
# broadcast, in which the server is started anew instead: to compare.
#
# What is real: the server (nginx with its RTMP module), the connections, and
# the player (mpv). What stands in: a video for the camera, and programs for
# those who watch and buy.
set -uo pipefail
NAME=${1:?} DIE=${2:-} LAST=${LAST:-60} HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/common.sh"
case $DIE in ''|decided|awake|named) END=moved;; created) END=either;; *) END=home;; esac
anew; ADDRESS=$(address "$HOST")

run "$HOST" mkdir -p /studio
give "$HOST" /studio/compose.yaml <<'Y'
name: studio
services:
  live:
    build: {dockerfile_inline: "FROM alpine:3.22\nRUN apk add --no-cache nginx nginx-mod-rtmp\n"}
    command: nginx -c /live.conf
    configs: [{source: live, target: /live.conf}]
    tmpfs: /hls
    ports: ["1935:1935", "8080:8080"]
    restart: unless-stopped
configs:
  live:
    content: |
      load_module /usr/lib/nginx/modules/ngx_rtmp_module.so;
      user root; daemon off; worker_processes 1; error_log stderr; events {}
      rtmp { server { listen 1935; application live { live on; hls on; hls_path /hls; hls_fragment 2s; hls_playlist_length 20s; } } }
      http { access_log off; server { listen 8080; root /hls; } }
Y
run "$HOST" docker compose -f /studio/compose.yaml up -d --build >"$R/up" 2>&1 || { fail "no server: $(tail -n 3 "$R/up")"; exit 1; }
run "$GUEST" sh -c 'command -v mpv ffmpeg || apk add -q ffmpeg mpv font-dejavu; mkdir -p /stream' >"$R/guest" 2>&1 || { fail "no viewers: $(tail -n 3 "$R/guest")"; exit 1; }
give "$GUEST" /stream/stream.sh <"$HERE/stream.sh"
run "$GUEST" sh /stream/stream.sh make - "$LAST" || { fail "no video"; exit 1; }
run "$HOST" docker exec -i shop-app-1 psql -Xq -c "create table stock (item int primary key, there int not null); insert into stock select g, 1000000 from generate_series(1, 50) g; create table orders (id bigserial primary key, item int not null, pieces int not null)" ||
    fail "no stock"
run "$HOST" docker exec shop-app-1 sh -c 'printf "%s\n" "\\set item random(1, 50)" "\\set pieces random(1, 3)" "begin;" "update stock set there = there - :pieces where item = :item;" "insert into orders (item, pieces) values (:item, :pieces);" "commit;" >/tmp/order'

on_air() { # somebody who takes part: what, name, and more of the environment
    run "$GUEST" sh -c "cd /stream; ${3:-} setsid sh stream.sh $1 $ADDRESS $LAST $2 >/dev/null 2>&1 </dev/null &"
}
quiet() { # by a pattern that is not found in this very order
    run "$GUEST" sh -c 'pkill -KILL -f "[s]tream\.sh"; pkill -KILL ffmpeg; pkill -KILL mpv; cd /stream; rm -f over *.seen *.end *.err'
}
over() { # waits for the end of the broadcast, and lets the viewers see it; ffmpeg needs to be told twice
    run "$GUEST" sh -c "for i in \$(seq $((LAST * 2 + 60))); do [ ! -e /stream/over ] || break; sleep 0.5; done; sleep 6; pkill ffmpeg; pkill mpv; sleep 1; pkill ffmpeg; sleep 1; cat /stream/send.end"
}
fetch() { # where to: what they have written down
    mkdir -p "$1"; local one
    for one in packets pictures $(run "$GUEST" sh -c 'cd /stream; ls *.seen *.err 2>/dev/null'); do run "$GUEST" cat "/stream/$one" >"$1/$one"; done
}

quiet
run "$HOST" docker exec shop-app-1 pgbench -n -c 4 -R 50 -P 1 -T $((LAST - 5)) -f /tmp/order >"$R/orders" 2>&1 & ORDERS=$!
on_air send send; sleep 2; on_air copy copy; sleep 6; on_air hls hls; on_air play play; sleep 7
run "$GUEST" cat /proc/uptime >"$R/asked"; echo "\$ cleave off shop live ${OFF:-}"
CLEAVE_DIE_AT=$DIE cleave off shop live ${OFF:-} >"$R/off" 2>&1; CODE=$?
sed 's/^/    /' "$R/off"
AWAY=$(sed -n 's/.*away for \([0-9]*\) ms.*/\1/p' "$R/off")
[ -n "$DIE" ] || [ $CODE = 0 ] || fail "off ended with $CODE"
[ -z "$DIE" ] || grep -q "^killed at: $DIE$" "$R/off" || fail "it was not killed at $DIE: it did not come that far"
run "$GUEST" test -e /stream/over && { echo "$NAME: NO TRIAL: the broadcast was over"; BAD=1; }
on_air copy copy-later # by the address that the shop has always had
SENT=$(over); [[ $SENT == *"ended with 0" ]] && [ "$(wc -l <<<"$SENT")" = 1 ] || fail "who is on air lost the server: $SENT"
wait $ORDERS
for _ in $(seq 60); do [ -z "$(journals)" ] && break; sleep 0.5; done
fetch "$R/first"; python3 "$HERE/seen.py" "$R/first" copy copy-later hls play >"$R/seen" 2>&1 || fail "somebody has missed something"
sed 's/^/    /' "$R/seen"

COPY=$(called shop-live); [ $END != either ] || { [ -n "$COPY" ] && END=moved || END=home; }
[ $END = moved ] && THERE=$COPY || THERE=$HOST
[ $END = moved ] && [ -z "$COPY" ] && fail "there is no copy"
[ $END = home ] && [ -n "$COPY" ] && fail "there is a copy"
nothing_left
UP=" running unless-stopped" OUT=" paused unless-stopped"; SHOP="/shop-app-1$UP,/shop-db-1$UP,/shop-report-1$UP"
[ $END = home ] && [ "$(states "$HOST")" != "$SHOP,/studio-live-1$UP" ] && fail "at home: $(states "$HOST")"
[ $END = moved ] && [ "$(states "$HOST")" != "$SHOP,/studio-live-1$OUT" ] && fail "at home: $(states "$HOST")"
[ $END = moved ] && [ "$(states "$COPY")" != "${SHOP//$UP/$OUT},/studio-live-1$UP" ] && fail "in the copy: $(states "$COPY")"
COUNT=$(sed -n 's/.*actually processed: \([0-9]*\).*/\1/p' "$R/orders"); grep -E 'error|FATAL|aborted' "$R/orders" && fail "the shop"
[ "$(run "$HOST" docker exec shop-db-1 psql -U postgres -XAtc 'select (select count(*) from orders), (select sum(there) from stock) + (select sum(pieces) from orders)')" = "$COUNT|50000000" ] || fail "the orders do not add up"
awk '/^progress/ {printf "%d ", $4} END {print ""}' "$R/orders" | sed 's/^/    orders in each second: /'

# The same video once more, from its middle on: over the way that new
# connections take now, and with the server started anew.
[ $END = home ] || { cleave part "$HOST" 2>&1 | sed 's/^/    /'; parted "$HOST" "$COPY"; }
quiet; on_air send send "START=$((LAST - 26)) AGAIN=1"; sleep 2; for one in copy hls play; do on_air $one $one AGAIN=1; [ $one != copy ] || sleep 5; done; sleep 5
run "$GUEST" cat /proc/uptime >"$R/again"
run "$THERE" docker compose -f /studio/compose.yaml restart -t 1 live >"$R/restart" 2>&1 || fail "restart: $(cat "$R/restart")"
over | sed 's/^/    and now it is started anew: who is on air: at /'; fetch "$R/second"; python3 "$HERE/seen.py" "$R/second" copy hls play | sed 's/^/    started anew: /'
echo "$NAME${DIE:+ killed at $DIE (one)}: ${BAD:+BAD }${BAD:-OK} $END${AWAY:+, away for $AWAY ms}; on air $LAST s; player still for $(sed -n 's/^play: .* still for \([0-9.]*\) s.*/\1/p' "$R/seen") s; $COUNT orders"
