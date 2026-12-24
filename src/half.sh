# One machine becomes two, and this runs in both. In the original it pulls the
# cables of the containers that leave, stops everything for the instant of the
# copy, and lets the rest go on. In the copy it wakes those that left, at the
# far end of a tunnel that takes the place of their cables.
#
# Who has them is decided once, in the original: by a symbolic link, `home` or
# `moved-ADDRESS`, that is whoever's who is first to make it. The original
# opens its end of the tunnel only after `moved`. So a frame out of the tunnel
# tells the copy that they are its own, and neither half needs to be told more.
set -eu
cd "${0%/*}"
. ./facts # from outside: ADDRESS CARD TUNNEL VNI PATIENCE FIRST LEAVE STAY
[ ! -e places ] || . ./places # from `prepare`: BRIDGE PORTS LEAVING STAYING

fail() { echo "$*" >&2; exit 1; }
now() { read -r up _ </proc/uptime; echo "${up%.*}"; }
own() { ip -4 -o addr show dev "$CARD" | awk '{sub("/.*", "", $4); print $4; exit}'; }
ids() { for one in "$@"; do echo "${one%%:*}"; done; }
stand_still() { for group in $1; do grep -q '^frozen 1$' "$group/cgroup.events" || return 1; done; }
freeze() { for group in $2; do [ ! -e "$group" ] || echo "$1" >"$group/cgroup.freeze"; done; }
policies() { # no, or the containers' own
    for one in $LEAVE; do
        policy=${one#*:*:}
        [ "$policy" = no ] || docker update --restart="${1:-$policy}" "${one%%:*}" >/dev/null
    done
}

prepare() {
    for tool in ip nsenter setsid awk; do
        command -v $tool >/dev/null || fail "the machine has no $tool"
    done
    ip link add "$TUNNEL" type geneve id "$VNI" remote "$ADDRESS" dstport 6081 2>/dev/null && ip link del "$TUNNEL" ||
        fail "ip makes no geneve device in the machine: it needs iproute2"
    [ "$(own)" = "$ADDRESS" ] || fail "the machine's $CARD does not have $ADDRESS"
    ports='' leaving='' staying=''
    for one in $LEAVE $STAY; do
        id=${one%%:*}
        pid=${one#*:}
        pid=${pid%%:*}
        path=$(sed -n 's/^0:://p' "/proc/$pid/cgroup")
        rest=${path#*"$id"}
        group=/sys/fs/cgroup${path%%"$id"*}$id${rest%%/*}
        [ -e "$group/cgroup.freeze" ] || fail "no cgroup to freeze container $id by: $group"
        case " $LEAVE " in *" $one "*) ;; *) staying="$staying $group"; continue ;; esac
        leaving="$leaving $group"
        for peer in $(nsenter -t "$pid" -n ip -o link show type veth | sed -n 's/^[0-9]*: [^ ]*@if\([0-9]*\):.*/\1/p'); do
            port=$(ip -o link show | sed -n "s/^$peer: \([^@:]*\).*/\1/p")
            case " $ports " in *" $port "*) ;; *) ports="$ports $port" ;; esac
        done
    done
    set -- $ports
    [ $# -gt 0 ] || fail "those that leave are on no bridge"
    bridge=$(basename "$(readlink "/sys/class/net/$1/master")")
    for port; do [ -e "/sys/class/net/$bridge/brif/$port" ] || fail "$port is not on $bridge"; done
    printf "BRIDGE='%s' PORTS='%s' LEAVING='%s' STAYING='%s'\n" "$bridge" "$ports" "$leaving" "$staying" >places
    cat /proc/sys/kernel/random/boot_id >boot
    # Should the machine start again meanwhile, those that leave must wait for
    # what has been decided.
    policies no
}

still() { # everything stands still, and nobody hears those that leave
    echo $$ >stilling
    setsid sh ./half watch </dev/null >watch.log 2>&1 &
    for port in $PORTS; do ip link set "$port" down; done
    freeze 1 "$LEAVING $STAYING"
    tries=0
    until stand_still "$LEAVING $STAYING"; do
        tries=$((tries + 1))
        [ $tries -lt 300 ] || fail "not everything stands still"
        sleep 0.01
    done
}

watch() { # both halves run this: the clock of the original, the hands of the copy
    end=$(($(now) + PATIENCE))
    while [ ! -L decision ]; do
        address=$(own)
        if [ -n "$address" ] && [ "$address" != "$ADDRESS" ]; then
            arrive
            return
        fi
        [ "$(now)" -lt "$end" ] || decide home
        sleep 0.01
    done
    # Whoever decided may have died before the rest was done.
    obey "$(readlink decision)"
}

arrive() {
    stand_still "$LEAVING $STAYING" || fail "something runs already"
    for port in "/sys/class/net/$BRIDGE/brif"/*; do
        port=${port##*/}
        case " $PORTS " in *" $port "*) ;; *) ip link set "$port" nomaster down ;; esac
    done
    # The bridge's address is at the original, beyond the tunnel.
    ip addr flush dev "$BRIDGE"
    ip link set "$BRIDGE" address 02:c1:ea:7e:00:01
    for filter in /proc/sys/net/bridge/bridge-nf-call-ip*tables; do [ ! -e "$filter" ] || echo 0 >"$filter"; done
    tunnel "$ADDRESS"
    for port in $PORTS; do ip link set "$port" up; done
    : >arrived
    until [ "$(cat "/sys/class/net/$TUNNEL/statistics/rx_packets")" != 0 ]; do sleep 0.01; done
    wake
}

wake() {
    freeze 0 "$LEAVING"
    : >awake
}

tunnel() { # the other half's address
    ip link add "$TUNNEL" type geneve id "$VNI" remote "$1" dstport 6081 2>/dev/null || [ -e "/sys/class/net/$TUNNEL" ]
    ip link set "$TUNNEL" mtu "$(cat "/sys/class/net/$BRIDGE/mtu")" master "$BRIDGE" up
}

thaw() { freeze 0 "$STAYING"; }

arrived() { # asked in the copy, before the decision
    until [ -e arrived ]; do sleep 0.01; done
    stand_still "$LEAVING $STAYING" || fail "something runs already"
    [ "$(docker ps -q --no-trunc | sort)" = "$(ids $LEAVE $STAY | sort)" ] ||
        fail "containers have come or gone meanwhile"
}

decide() { # home, or moved-ADDRESS; says what stands
    if [ ! -L decision ] && [ "$(cat boot)" != "$(cat /proc/sys/kernel/random/boot_id)" ]; then
        echo restarted
        return
    fi
    choice=$1
    [ "$choice" = home ] || stand_still "$LEAVING" || choice=home
    obey "$choice"
}

obey() {
    ln -s "$1" decision 2>/dev/null || :
    case $(readlink decision) in
    home) home ;;
    moved-*) moved "$(readlink decision)" ;;
    esac
    readlink decision
}

home() {
    # One who is still stilling must not go on after this.
    while kill -0 "$(cat stilling 2>/dev/null)" 2>/dev/null; do sleep 0.01; done
    for port in $PORTS; do ip link set "$port" up 2>/dev/null || :; done
    freeze 0 "$LEAVING $STAYING"
    policies
    [ "$(cat boot)" = "$(cat /proc/sys/kernel/random/boot_id)" ] || docker start $(ids $LEAVE) >/dev/null
}

moved() {
    tunnel "${1#moved-}"
    ping -c 1 -W 1 -I "$BRIDGE" "$FIRST" >/dev/null 2>&1 &
}

left() { # in the original, when it is over
    # Docker shall know that they stand still. It can pause only what runs, so
    # they are stopped first, and run no instruction in between.
    for group in $LEAVING; do
        for list in $(find "$group" -name cgroup.procs); do
            while read -r process; do kill -STOP "$process" || :; done <"$list"
        done
    done
    freeze 0 "$LEAVING"
    docker pause $(ids $LEAVE) >/dev/null
}

alone() { # in the copy, when it is over
    [ -z "$STAY" ] || docker update --restart=no $(ids $STAY) >/dev/null
    [ -z "$STAY" ] || docker rm -f $(ids $STAY) >/dev/null
    policies
}

"$@"
