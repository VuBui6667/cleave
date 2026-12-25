# What the trials of off share. Source it with NAME and R set.
[ ! -f "$HOME/virtax/env" ] || . "$HOME/virtax/env"
. "$HOME/town/ids"
rm -rf "$R"; mkdir -p "$R"
BAD=
say() { echo "    $*"; }
fail() { echo "$NAME: FAILED: $*"; BAD=1; }
run() { local m=$1; shift; vx machine exec --no-terminal "$m" -- "$@"; }
give() { vx machine exec --no-terminal --input "$1" -- sh -c "cat >$2"; }
journals() { ls ~/.local/state/cleave/*.json 2>/dev/null; }
called() { vx machine list --json | jq -r --arg name "$1" '.machines[] | select(.name == $name) | .id'; }
address() { vx machine get "$1" --json | jq -r '.shape.devices[] | select(.kind == "net") | .address'; }
network() { vx machine get "$1" --json | jq -r '.shape.devices[] | select(.kind == "net") | .network'; }
states() { run "$1" docker inspect -f '{{.Name}} {{.State.Status}} {{.HostConfig.RestartPolicy.Name}}' $(run "$1" docker ps -aq) | sort | paste -sd, ; }
# The shop as on its first day: every machine on the town's network but its two
# is gone, and so is what earlier trials left in the host.
anew() {
    for old in $(vx machine list --json | jq -r '.machines[].id'); do
        [ "$old" != "$HOST" ] && [ "$old" != "$GUEST" ] && [ "$(network "$old")" = "$NET" ] || continue
        vx machine stop "$old"; vx machine wait "$old" stopped; vx machine remove "$old" --disks all
    done >/dev/null 2>&1
    run "$HOST" sh -c 'cd /shop; for t in $(ls /sys/class/net | grep ^cleave-); do ip link del $t; done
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
    [ -z "$(run "$HOST" ls /var/lib/cleave)" ] || fail "left behind in the machine: $(run "$HOST" ls /var/lib/cleave)"
}
# The money in the database that runs in a machine: four sums that have to be
# equal, and the number of transfers.
money() {
    SUMS=$(run "$1" docker exec shop-db-1 psql -U postgres -XAtqc "select (select sum(abalance) from pgbench_accounts), (select sum(tbalance) from pgbench_tellers), (select sum(bbalance) from pgbench_branches), (select sum(delta) from pgbench_history), (select count(*) from pgbench_history)")
    IFS='|' read -r a b c d TRANSFERS <<<"$SUMS"
    [ -n "$a" ] && [ "$a" = "$b" ] && [ "$b" = "$c" ] && [ "$c" = "$d" ] || fail "the money does not add up: $SUMS"
}
