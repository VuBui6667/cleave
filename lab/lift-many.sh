#!/usr/bin/env bash
# Many lifts, one after the other, each at a random moment of a stream whose
# every byte is known, while another client asks the same database all the time.
# When its transaction is over the first one asks for more, and has to be told
# that its session has ended.
# lab/lift-many.sh COUNT [NAME]
set -uo pipefail
[ ! -f "$HOME/virtax/env" ] || . "$HOME/virtax/env"
. "$HOME/world/ids"
COUNT=${1:-20} NAME=${2:-many} R=$HOME/world/${2:-many}; rm -rf "$R"; mkdir -p "$R"
run() { local m=$1; shift; vx machine exec --no-terminal "$m" -- "$@"; }
export CLEAVE_VX; CLEAVE_VX=$(command -v vx)
cleave() { sudo --preserve-env=VIRTAX_API,VIRTAX_API_KEY,CLEAVE_VX /usr/local/bin/cleave "$@"; }
GAP='{getline up <"/proc/uptime"; close("/proc/uptime"); split(up, t, " "); if (NR > 1 && t[1] - l > m) m = t[1] - l; l = t[1]} END {print m * 1000}'
vx machine exec --no-terminal --input "$CLIENT" -- sh -c 'cat >/tmp/stream' <<'S'
set -o pipefail
: >/tmp/times
PGAPPNAME=many psql -h db -U postgres -XAtq -v VERBOSITY=terse -c 'begin read only' -c "copy (select g, md5(g::text) from generate_series(1, 700000) g) to stdout" -c commit -c "$2" 2>/tmp/err |
    while dd bs=64k count=2 iflag=fullblock of=/tmp/part 2>/dev/null && [ -s /tmp/part ]; do
        read -r up _ </proc/uptime; echo "$up" >>/tmp/times; cat /tmp/part; [ "$1" = 0 ] || sleep "$1"
    done | md5sum | cut -d' ' -f1
cat /tmp/err
S
WANT=$(run "$CLIENT" sh /tmp/stream 0 ''); GOOD=0
TOLD='terminating connection due to (administrator command|idle-session timeout)'; ASKS="select 'and more'"
for n in $(seq "$COUNT"); do
    run "$CLIENT" sh /tmp/stream 0.06 "$ASKS" >"$R/got" 2>&1 & STREAM=$!
    run "$CLIENT" sh -c "(for i in \$(seq 600); do echo 'select 1;'; sleep 0.02; done) | psql -h db -U postgres -XAtq | awk '$GAP'" >"$R/other" 2>&1 & OTHER=$!
    sleep "$((RANDOM % 3)).$((RANDOM % 9 + 1))"
    cleave lift db --app many >"$R/lift" 2>&1; CODE=$?
    timeout 30 tail --pid=$STREAM -f /dev/null; wait $OTHER
    HELD=$(sed -n 's/.*held for \([0-9]*\) ms.*/\1/p' "$R/lift")
    SILENCE=$(run "$CLIENT" awk 'NR > 1 && $1 - l > m {m = $1 - l} {l = $1} END {print m * 1000}' /tmp/times)
    if [ $CODE = 0 ] && [ -n "$HELD" ] && [ "$(head -n 1 "$R/got")" = "$WANT" ] && grep -qE "$TOLD" "$R/got"; then
        GOOD=$((GOOD + 1)); echo "$HELD $SILENCE $(cat "$R/other")" >>"$R/numbers"
    else
        cp "$R/lift" "$R/lift-$n"; echo "$NAME-$n: BAD: ended with $CODE, $(tail -n 2 "$R/lift" | paste -sd' '), $(head -c 200 "$R/got")"
    fi
done
LEFT=$(for k in machine disk point network; do vx $k list --json; done | grep -c '"name": "cleave-')
of() { sort -n -k"$1" "$R/numbers" | awk -v c="$1" '{v[NR] = $c} END {printf "%d ms median, %d ms at most", v[int((NR + 1) / 2)], v[NR]}'; }
echo "$NAME: $GOOD of $COUNT lifts right, $LEFT things left behind; held $(of 1); the stream was silent for $(of 2); another client waited for $(of 3)"
