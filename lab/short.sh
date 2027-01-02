#!/usr/bin/env bash
# Every short trial there is, shared out over fourteen hosts that each have a Virtax of their own, with two workers and an
# ingress node, as up.sh makes it: lab/short.sh NUMBER does the part of one of them, from 1 to 14. One after the other
# they take nearly two hours. On GitHub's runners all at once: gh workflow run trials -f kind=short
# 15 measures what a packet costs, and 16 to 23 are the trials of a load balancer: these only if they are asked for,
# with -f numbers=16,17,18,19,20,21,22,23
# 24 to 30 begin with an older Virtax, which gets a newer release while people are connected: -f virtax=0.1.25 for these
set -uo pipefail
cd "$(dirname "$0")" || exit
N=${1:?} BAD=0
t() {
    # None of them takes half as long, but a machine for which there is no room is waited for without an end.
    echo "## $1"; timeout -k 10 1500 bash -c "$1" 2>&1 | grep -v "^│" | tee ~/said; [ "${PIPESTATUS[0]}" = 0 ] || BAD=1
    ! grep -q "^[^ ]*: FAILED" ~/said || BAD=1
    echo "    ($(df --output=avail -BG / | tail -1 | tr -dc 0-9) GiB free, $(date -u +%T))"
}
REPLACES="REPLACE=1 OUTSIDE=1 TO=1 EDGE=1 LATER=30"
case $N in
1 | 2 | 3) # the servers of others, as they are, with Cleave and without
    t "MANY=30 ./replace.sh room-$N rooms"; t "./replace.sh rows-$N rows"; t "APART=1 ./replace.sh rows-apart-$N rows"
    t "WITHOUT=1 MANY=30 ./replace.sh room-without-$N rooms"; t "WITHOUT=1 ./replace.sh rows-without-$N rows"
    # three new versions, one after the other, while a transaction of the first is open
    t "TIMES=3 ./replace.sh rows-four-$N rows" ;;
4 | 5 | 6)
    M=$((N - 3))
    t "./replace.sh model-$M answers"; t "WITHOUT=1 ./replace.sh model-without-$M answers"
    t "./replace.sh ssh-$M shells"; t "WITHOUT=1 ./replace.sh ssh-without-$M shells"
    # What each of them was told, and when: docs/replace.svg is drawn from the first of these.
    (cd ~/.cleave-lab/replace && wc -l ./*/told && tar cz model-$M/told model-without-$M/told | base64 -w 400 | sed 's/^/TAR /')
    t "./kept.sh kept-$M"
    [ $N != 5 ] || t "FINISH=0 ./replace.sh rows-unfinished rows" ;;
7) # nobody is left to decide, or whoever is there is killed at a step
    for step in held captured; do t "BOTH=1 SPLIT='--patience 3' MANY=100 LATER=30 TO=1 ./split.sh nobody-$step sums $step"; done
    t "BOTH=1 $REPLACES MANY=100 ./split.sh nobody-replaces sums held"
    for step in checked given; do t "$REPLACES EACH=80 MANY=100 ./split.sh gone-$step sums $step"; done ;;
8)
    for step in speaks direct; do t "$REPLACES EACH=80 MANY=100 ./split.sh gone-$step sums $step"; done
    for step in left new; do t "AFTER=1 $REPLACES EACH=80 MANY=100 ./split.sh dies-$step sums $step"; done ;;
9) for step in stopped started up; do t "AFTER=1 $REPLACES EACH=80 MANY=100 ./split.sh dies-$step sums $step"; done
    t "SICK=1 $REPLACES EACH=120 MANY=100 ./split.sh sick-1 sums" ;;
10) # all kinds of replace, for our own server, which checks every answer
    t "$REPLACES EACH=80 MANY=200 ./split.sh again-1 sums"; t "$REPLACES EACH=80 MANY=200 ./split.sh again-2 sums"
    t "$REPLACES EACH=70 MANY=1000 ./split.sh many-1 sums"; t "ASLEEP=1 $REPLACES EACH=80 MANY=60 ./split.sh busy-1 sums"
    t "AGAIN=1 $REPLACES EACH=80 MANY=100 ./split.sh twice-1 sums" ;;
11) # and of split
    t "TO=1 ./split.sh now-sums-1 sums"; t "./split.sh now-here-1 sums"; t "OUTSIDE=1 TO=1 EDGE=1 ./split.sh now-direct-1 sums"
    t "OUTSIDE=1 TO=1 EDGE=1 THEN=off ./split.sh now-off-1 sums"; t "TO=1 ./split.sh now-ssh-1 shells"
    t "TO=1 ./split.sh now-nginx-1 files"; t "TO=1 ./split.sh now-ai-1 answers"; t "TO=1 PEOPLE=6 ./split.sh now-talks-1 talks" ;;
12)
    t "cd .. && ./try.sh replace"; t "cd .. && TO=1 ./try.sh terminal"
    t "TO=1 ./split.sh now-given-1 sums given"; t "TO=1 ./split.sh now-moved-1 sums moved"
    t "TO=1 THERE=1 ./split.sh now-there-1 sums"; t "TO=1 THERE=1 ./split.sh now-speaks-1 sums speaks"
    t "TO=1 THEN=home ./split.sh now-home-1 sums"; t "TO=1 THEN=stray ./split.sh now-stray-1 sums" ;;
13) # what else one can do, while a transaction is open for one minute or for five
    for n in 1 2 3; do t "WITHOUT=beside ./replace.sh rows-beside-$n rows"; t "WITHOUT=move ./replace.sh rows-moved-$n rows"; done
    for n in 1 2 3; do t "OPEN=300 WITHOUT=beside ./replace.sh rows-beside-long-$n rows"; t "OPEN=300 ./replace.sh rows-long-$n rows"; done ;;
14) # how long it takes with more memory, and with more clients. A runner has 16 GiB, and the machine is there twice
    BIG="$REPLACES EACH=240"
    for n in 1 2; do
        t "$BIG MANY=100 MEMORY=1G FILL=600 ./split.sh memory-1-$n sums"; t "$BIG MANY=100 MEMORY=2G FILL=1500 ./split.sh memory-2-$n sums"
        t "$BIG MANY=100 MEMORY=4G FILL=3300 ./split.sh memory-4-$n sums"; t "$BIG MANY=100 MEMORY=4G FILL=3300 CHURN=100 ./split.sh churn-4-$n sums"
        t "$BIG MANY=5000 MEMORY=1G ./split.sh many-5000-$n sums"
    done ;;
15) for n in 1 2 3; do t "./cost.sh cost-$n"; done ;; # what a packet costs. Only if it is asked for: this is no trial of Cleave
16 | 17 | 18) # the load balancer itself. Only if it is asked for, for it came after the others
    M=$((N - 15)); t "./replace.sh front-$M fronts"; t "WITHOUT=1 ./replace.sh front-without-$M fronts"; t "MANY=100 ./replace.sh front-many-$M fronts"
    # The same with a balancer that knows nothing but TCP, and with our own clients, who check every answer: 1,000, and then 5,000
    t "FRONT=1 $REPLACES EACH=120 MANY=1000 MEMORY=1G ./split.sh balancer-$M sums"
    t "FRONT=1 PACE=2 $REPLACES EACH=180 MANY=5000 MEMORY=1G ./split.sh balancer-5000-$M sums"
    [ $N != 16 ] || { t "cd .. && ./try.sh"; t "cd .. && TO=1 ./try.sh terminal"; } ;;
19) # and with the command killed at a step, or whoever stays with it
    for step in held checked given direct; do t "FRONT=1 $REPLACES EACH=120 MANY=1000 MEMORY=1G ./split.sh balancer-$step sums $step"; done
    for step in new started; do t "FRONT=1 AFTER=1 $REPLACES EACH=120 MANY=1000 MEMORY=1G ./split.sh balancer-$step sums $step"; done ;;
20) # does everybody get his answers by way of such a balancer at all, if nobody replaces it? Then twice as many, and as many
    # who come to our server itself, and ask no faster than these
    t "FRONT=1 PACE=2 WITHOUT=1 OUTSIDE=1 TO=1 LATER=30 EACH=180 MANY=5000 MEMORY=1G ./split.sh balancer-alone-1 sums"
    t "FRONT=1 PACE=2 $REPLACES EACH=180 MANY=10000 MEMORY=1G ./split.sh balancer-10000-1 sums"
    for n in 1 2 3; do t "PACE=2 $REPLACES EACH=180 MANY=5000 MEMORY=1G ./split.sh paced-5000-$n sums"; done ;;
21 | 22 | 23) # again with 10,000, and first with nothing replaced
    t "FRONT=1 PACE=2 WITHOUT=1 OUTSIDE=1 TO=1 LATER=30 EACH=180 MANY=10000 MEMORY=1G ./split.sh balancer-alone-10000-$((N - 20)) sums"
    for n in 2 3; do t "FRONT=1 PACE=2 $REPLACES EACH=180 MANY=10000 MEMORY=1G ./split.sh balancer-10000-$(((N - 21) * 2 + n)) sums"; done ;;
24 | 25 | 26) t "NEWER=0.1.30 ./replace.sh newer-$((N - 23)) rows" ;; # and then the machine gets the newer kernel
27 | 28 | 29) t "NEWER=0.1.30 ./replace.sh newer-front-$((N - 26)) fronts" ;;
30) t "NEWER=0.1.30 WITHOUT=1 ./replace.sh newer-without-1 rows" ;;
esac
exit $BAD
