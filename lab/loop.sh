#!/usr/bin/env bash
# A lab session: runs what arrives on the branch lab-in, answers on the branch
# lab-out. Ends after LAB_MINUTES, after 25 minutes without an order, or on an
# order that says only "stop".
set -uo pipefail

END=$((SECONDS + ${LAB_MINUTES:-120} * 60))
IN="$RUNNER_TEMP/in" OUT="$RUNNER_TEMP/out"
URL="https://x-access-token:${GITHUB_TOKEN}@github.com/${GITHUB_REPOSITORY}"

git clone -q --depth 1 --branch lab-in "$URL" "$IN"
git init -q "$OUT"
git -C "$OUT" config user.name lab
git -C "$OUT" config user.email lab@users.noreply.github.com
# Each answer comes after the ones before it. A new fork has none.
! git -C "$OUT" fetch -q --depth 1 "$URL" lab-out || git -C "$OUT" reset -q --soft FETCH_HEAD

# Should the memory run out, a machine goes, and not the lab.
echo -900 | sudo tee /proc/$$/oom_score_adj >/dev/null

answer() { # id, exit code; the text is in $OUT/answer.log
    # Whatever an order printed, the cluster's key does not leave the host.
    [ ! -f "$HOME/virtax/.virtax-state/api-key" ] || sed -i "s/$(cat "$HOME/virtax/.virtax-state/api-key")/(the key)/g" "$OUT/answer.log"
    echo "$1 $2" >"$OUT/answer.id"
    git -C "$OUT" add -A
    git -C "$OUT" commit -q --allow-empty -m "answer"
    git -C "$OUT" push -q "$URL" HEAD:refs/heads/lab-out
}

last=$(git -C "$IN" rev-parse HEAD)
[ -f "$HOME/virtax/env" ] && echo "the lab is ready" >"$OUT/answer.log" || echo "the lab is ready, but Virtax is not up: see ~/up.log" >"$OUT/answer.log"
answer "$last" 0
echo "ready at order $last"
idle=$SECONDS
while [ $SECONDS -lt $END ] && [ $((SECONDS - idle)) -lt 1500 ]; do
    if ! git -C "$IN" fetch -q --depth 1 origin lab-in; then sleep 3; continue; fi
    new=$(git -C "$IN" rev-parse FETCH_HEAD)
    if [ "$new" = "$last" ]; then sleep 2; continue; fi
    last=$new
    git -C "$IN" checkout -q -f "$new"
    [ "$(cat "$IN/lab/.order")" != stop ] || break
    echo "order $new"
    (cd "$IN" && timeout -k 5 "$(cat lab/.seconds)" bash lab/.order) >"$OUT/answer.log" 2>&1
    code=$?
    answer "$new" $code
    echo "answered with $code"
    idle=$SECONDS
done
echo "the session is over"
