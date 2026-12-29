#!/usr/bin/env bash
# What there is to see when a client has heard nothing for five seconds: dump.sh PORT
PORT=$1; [ ! -e /tmp/stalls/$PORT ] || exit; mkdir -p /tmp/stalls/$PORT; cd /tmp/stalls/$PORT || exit; HERE=$OLDPWD
. "$HERE/lab/here.sh" 2>/dev/null
db() { M=$(vx machine list --json | jq -r '.machines // . | .[] | select(.name | startswith("behind-")) | .id' | head -1); vx machine exec --no-terminal "$M" -- psql -U postgres -h 127.0.0.1 -Atc "select pid, client_addr, client_port, state, wait_event, now() - query_start, now() - state_change, left(query, 90) from pg_stat_activity where client_addr is not null order by query_start"; vx machine exec --no-terminal "$M" -- cat /proc/net/tcp; }
look() {
    date -u +%T.%N
    sudo sh -c 'cat /var/lib/cleave/*.json; echo; cat /var/lib/cleave/*.log'
    sudo --preserve-env=VIRTAX_API,VIRTAX_API_KEY,CLEAVE_VX "$(command -v cleave)" show; sudo "$(command -v cleave)" edge show
    COPY=$(sudo sh -c 'cat /var/lib/cleave/*.json' | jq -r '.work.split.copy' | head -1)
    echo "--- the copy $COPY"; vx machine exec --no-terminal "$COPY" -- sh -c 'cat /proc/net/tcp; ps; ls -la /var/lib/cleave/*; cd /var/lib/cleave/split-*; for one in given direct ways late rest left ways-are; do echo "-- $one"; cat $one; done' 2>&1
    echo "--- the database"; db 2>&1
    echo "--- machines"; vx machine list 2>&1; ip -br link | grep virtax
}
look >first 2>&1; sudo bpftool map dump pinned /sys/fs/bpf/cleave/EDGE_WITH >with 2>&1; sudo tail -n 120 /tmp/vx-times >times 2>&1
sleep 9; look >second 2>&1
ls -tr /tmp/cap* | tail -n 2 | while read -r one; do sudo cp "$one" "./$(basename "$one").pcap"; done; ls -tr /tmp/two* | tail -n 2 | while read -r one; do sudo cp "$one" "./$(basename "$one").pcap"; done; sudo chown -R "$(id -u)" .; gzip -f ./*.pcap
echo "looked at $PORT: $(ls -la | wc -l) files"
