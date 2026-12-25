#!/bin/sh
# The people around a live stream, for lab/live.sh. It runs in the machine of the
# client from outside: stream.sh WHAT ADDRESS SECONDS [NAME], everything in /stream.
#
# make    draws the video, with its frame number and a clock in the picture, and
#         writes down what is in it: every packet, and every picture
# send    sends it at the speed of life, as the program of whoever is on air does
# copy    watches, and writes down every packet of picture and sound as it comes
# hls     watches as a browser does, piece by piece over HTTP, and writes down
#         every picture
# play    watches with mpv, a usual player, which writes down whether it stops
#
# AGAIN=1: who loses the server comes again, `send` after two seconds, as OBS
# does, and at the place where the broadcast would be by then; the others after one.
# START=20: `send` begins there in the video.
WHAT=$1 ADDRESS=$2 LAST=$3 NAME=${4:-$1}
cd /stream || exit
RTMP=rtmp://$ADDRESS:1935/live/shop HLS=http://$ADDRESS:8080/shop.m3u8
now() { read -r up _ </proc/uptime; echo "$up"; }
stamped() { while read -r line; do read -r up _ </proc/uptime; echo "$up $line"; done; } # when each line came
again() { # seconds to wait, command...
    pause=$1; shift
    while "$@"; [ -n "$AGAIN" ] && [ ! -e over ]; do sleep "$pause"; done
}
FF="ffmpeg -nostdin -v error"
copy() { $FF -i "$RTMP" -map 0:v -map 0:a -c copy -flush_packets 1 -f framemd5 - 2>>"$NAME.err" | stamped >>"$NAME.seen"; }
hls() { $FF -threads 1 -live_start_index -2 -i "$HLS" -map 0:v -fps_mode passthrough -flush_packets 1 -f framemd5 - 2>>"$NAME.err" | stamped >>"$NAME.seen"; }
play() { mpv --no-config --ytdl=no --vo=null --ao=null --term-status-msg='${playback-time/full} ${paused-for-cache} ${demuxer-cache-duration}\n' "$HLS" 2>&1 | tr '\r' '\n' | stamped >>"$NAME.seen"; }
send() {
    at=$(echo "$(now) $BEGUN" | awk '{print $1 - $2}')
    $FF -re -ss "$at" -i video.flv -map 0 -c copy -f flv "$RTMP" 2>>"$NAME.err"; code=$?
    echo "$(now) ended with $code" >>"$NAME.end"
    [ $code != 0 ] || : >over
}
case $WHAT in
make)
    [ ! -e "of-$LAST" ] || exit 0
    rm -f of-*
    FONT=$(find /usr/share/fonts -name DejaVuSansMono-Bold.ttf | head -n 1)
    $FF -y -f lavfi -i "testsrc2=size=640x360:rate=25,drawbox=y=ih-90:h=90:color=black@0.7:t=fill,drawtext=fontfile=$FONT:fontsize=40:fontcolor=white:x=20:y=h-65:text='LIVE  %{pts\:hms}  %{n}'" \
        -f lavfi -i "aevalsrc='0.1*sin(2*PI*(300+20*t)*t)':s=44100" -t "$LAST" \
        -c:v libx264 -preset ultrafast -g 50 -b:v 1M -maxrate 1M -bufsize 1M -pix_fmt yuv420p -c:a aac -b:a 96k -f flv video.flv || exit
    $FF -i video.flv -map 0:v -map 0:a -c copy -f framemd5 - | grep -v '^#' >packets
    $FF -i video.flv -map 0:v -fps_mode passthrough -f framemd5 - | grep -v '^#' >pictures
    : >"of-$LAST"
    ;;
send) BEGUN=$(echo "$(now) ${START:-0}" | awk '{print $1 - $2}'); again 2 send ;;
copy | hls | play) again 1 "$WHAT" ;;
esac
