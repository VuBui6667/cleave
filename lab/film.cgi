#!/bin/sh
printf 'Content-Type: video/mp2t\r\n\r\n'
exec ffmpeg -v error -nostdin -threads 1 -i /film.mp4 -an -vf scale=426:240 -c:v libx264 -preset veryfast -threads 1 \
    -flags bitexact -fflags bitexact -flush_packets 1 -f mpegts -
