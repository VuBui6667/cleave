#!/usr/bin/env bash
# Every way an off can go: whole, killed at each step with somebody who comes
# after, killed with nobody, and given up. lab/off-all.sh [ROUNDS]
cd "$(dirname "$0")" || exit
for round in $(seq "${1:-1}"); do
    for n in 1 2 3; do ./off.sh "whole-$round-$n"; done
    for step in journal prepared ready still captured created decided awake named; do
        ./off.sh "$step-$round" $step
    done
    for step in still captured created decided awake; do KILL=both ./off.sh "nobody-$step-$round" $step; done
    GIVE_UP=1 OFF="--patience 0" ./off.sh "patience-$round"
done
echo "all done"
