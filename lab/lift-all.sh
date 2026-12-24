#!/usr/bin/env bash
# Every way a lift can go: whole, killed at each step with somebody who comes
# after, killed with nobody, with the command back at once, given up, with a
# copy that dies, and refused.
# lab/lift-all.sh [ROUNDS]
cd "$(dirname "$0")" || exit
for round in $(seq "${1:-1}"); do
    for n in 1 2 3; do WAIT=0.$((RANDOM % 9)) ./lift.sh "whole-$round-$n"; done
    for step in journal ready held captured created fenced checked given ended; do
        ./lift.sh "$step-$round" $step
    done
    for step in held given; do KILL=both ./lift.sh "nobody-$step-$round" $step; done
    LIFT="--detach" ./lift.sh "detached-$round"
    GIVE_UP=1 LIFT="--patience 0" ./lift.sh "patience-$round"
    COPY_DIES=1 PAUSE=0.1 ./lift.sh "dies-$round"
done
./refuse.sh
echo "all done"
