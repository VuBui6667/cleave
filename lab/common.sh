# What the trials of off share. Source it with NAME set.
. "$(dirname "$0")/here.sh"
. "$LAB/town/ids"
R=$LAB/town/${NAME:?}; rm -rf "$R"; mkdir -p "$R"
BAD=
say() { echo "    $*"; }
fail() { echo "$NAME: FAILED: $*"; BAD=1; }
journals() { if [ "$(id -u)" = 0 ]; then ls /var/lib/cleave/*.json; else ls ~/.local/state/cleave/*.json; fi 2>/dev/null; }
# By name, on the town's network: others may have machines of the same name.
called() {
    for one in $(vx machine list --json | jq -r --arg name "$1" '.machines[] | select(.name == $name) | .id'); do
        [ "$(network "$one")" != "$NET" ] || echo "$one"
    done
}
# Its containers, and how they are, but for Cleave's doors.
states() {
    run "$1" docker inspect -f '{{.Name}} {{.State.Status}} {{.HostConfig.RestartPolicy.Name}}' $(run "$1" docker ps -aq) |
        grep -v '^/cleave-door-' | sort | paste -sd,
}
# What the halves have in a machine: `joined` for each that watches over a
# tunnel. One whose machine has started again since takes itself away when asked.
halves() {
    run "$1" sh -c 'for one in /var/lib/cleave/*; do
        [ ! -d "$one" ] || case $("$one/cleave" half "$one" who 2>&1) in "copy "* | "original "*) echo joined;; esac
        [ ! -d "$one" ] || [ -e "$one/joined" ] || echo "$one"; done' | paste -sd' '
}
# Waits until these machines are joined to none, and says so if they stay so.
parted() {
    local one
    for one in "$@"; do
        for _ in $(seq 60); do [ -z "$(halves "$one")" ] && break; sleep 0.5; done
        [ -z "$(halves "$one")" ] || fail "$one has not parted: $(run "$one" sh -c 'cat /var/lib/cleave/*/log')"
        [ -z "$(run "$one" sh -c 'ls /sys/class/net | grep ^cleave-')" ] || fail "$one has a tunnel"
    done
}
asks() { # machine, container: a new connection, by the database's name
    local began said; began=$(date +%s.%N)
    said=$(run "$1" docker exec -e PGCONNECT_TIMEOUT=10 "$2" psql -XAtc 'select 1' 2>&1)
    [ "$said" = 1 ] || fail "$2 does not find the database, after $(bc <<<"$(date +%s.%N) - $began") s: $(tail -n 1 <<<"$said" | cut -c1-200)"
}
# The shop as on its first day: every machine on the town's network but its two
# is gone, and so is what earlier trials left in the host.
anew() {
    for old in $(vx machine list --json | jq -r '.machines[].id'); do
        [ "$old" != "$HOST" ] && [ "$old" != "$GUEST" ] && [ "$(network "$old")" = "$NET" ] || continue
        vx machine stop "$old"; vx machine wait "$old" stopped; vx machine remove "$old" --disks all
    done >/dev/null 2>&1
    run "$HOST" sh -c 'for one in /var/lib/cleave/*/; do [ ! -d "$one" ] || { fuser -k "$one/lock"; rm -r "$one"; }; done
        cd /shop; for t in $(ls /sys/class/net | grep ^cleave-); do ip link del $t; done
        docker rm -fv $(docker ps -aq); docker volume rm $(docker volume ls -q); docker compose up -d --force-recreate -t 1 || exit
        until docker exec shop-app-1 psql -XAtc "select 1"; do sleep 0.3; done; sleep 1; docker exec shop-app-1 pgbench -q -i -s 5' >"$R/anew" 2>&1 || { fail "the shop does not open"; exit 1; }
    # With less than 20 GiB free Virtax keeps every write waiting: that is no
    # trial. The lab's workers are on this very host.
    [ -f "$HOME/virtax/env" ] || return 0
    FREE=$(df --output=avail -BG / | tail -1 | tr -dc 0-9); [ "$FREE" -ge 24 ] || { echo "$NAME: NO TRIAL: $FREE GiB free"; exit 1; }
}
nothing_left() {
    LEFT=$(for k in machine disk point network; do vx $k list --json; done | grep -c '"name": "cleave-')
    [ "$LEFT" = 0 ] && [ -z "$(journals)" ] || fail "left behind: $LEFT, $(cat ~/.local/state/cleave/*.log 2>/dev/null)"
    LEFT=$(halves "$HOST"); LEFT=${LEFT//joined/}; [ -z "${LEFT// /}" ] || fail "left behind in the machine: $LEFT"
}
# The money in the database that runs in a machine: four sums that have to be
# equal, and the number of transfers.
money() {
    SUMS=$(run "$1" docker exec shop-db-1 psql -U postgres -XAtqc "select (select sum(abalance) from pgbench_accounts), (select sum(tbalance) from pgbench_tellers), (select sum(bbalance) from pgbench_branches), (select sum(delta) from pgbench_history), (select count(*) from pgbench_history)")
    IFS='|' read -r a b c d TRANSFERS <<<"$SUMS"
    [ -n "$a" ] && [ "$a" = "$b" ] && [ "$b" = "$c" ] && [ "$c" = "$d" ] || fail "the money does not add up: $SUMS"
}
