#!/usr/bin/env bash
# A server gets something new while people are connected to it, and nobody is cut
# off. They are outside the cluster, in the container crowd, and come by a public
# port. For servers of ours that say who they are and check every answer:
# REPLACE=1 lab/split.sh.
#
# lab/replace.sh NAME KIND, on a cluster with two workers and an ingress node.
# KIND is the server, each of them as it is, in a machine with one processor:
#   answers   llama-server of llama.cpp: MANY read an answer that a language
#             model writes for them, and it gets a bigger model
#   shells    sshd: MANY work in a terminal, and it gets other settings. It is told before not to turn away who comes
#             too often without a password, for that is what the one does who asks
#   rooms     ngircd: MANY talk with each other in one room, and it gets another name. What each of them says all others
#             have to hear, so what the server knows of them must not be divided
#   rows      PostgREST: MANY have one row after the other written into a PostgreSQL that is in another machine, and it
#             gets a newer version. Each row takes 0.2 s, and PostgreSQL keeps a process for each connection that PostgREST
#             has with it: those that were there before have to write to the end. It is counted what is written twice, what
#             is missing, and who was told that it went wrong. And one request has a transaction open for OPEN seconds: it
#             begins just before, and ends when what is new serves. APART=1: PostgreSQL is on the other worker. TIMES=3:
#             one new version after the other, each as soon as the last one serves, and with each MANY more come, who stay with
#             it. So in the end four versions write into the same database, and the transaction of the first is open still
#   fronts    HAProxy, which is itself what stands in front: behind it are two PostgREST, one on each worker, and behind these the
#             same PostgreSQL. It gets a newer version, from 3.0 to 3.2, with everything else that is in its image. MANY do the
#             same as with rows, each by one connection to HAProxy and one from there, and the transaction is open through
#             all of them. When it is done it has to have the same connections with the two as before
# One after the other comes all the while, and asks what the server is. NEXT more
# come when it is done. WITHOUT=1: the machine is started again without Cleave.
# FINISH=3: with --finish 3.
#
# And with rows, what else one can do. WITHOUT=beside: HAProxy has stood in front from the beginning, in a machine of its
# own. A second machine gets the new version, whoever comes is sent there, and when the last of the others has left the
# first one is stopped, and gets it too. WITHOUT=move: vx moves the machine to the other worker, and that is all.
#
# NEWER=0.1.26, with rows or fronts: first Virtax itself gets that release, by newer.sh, while all of them are connected. Its
# machines go on with the kernel that they have, until they start again. So it is looked which one the server's machine has
# before, after that, and when it is done, and which its copy has.
set -uo pipefail
NAME=${1:?} KIND=${2:?} HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/here.sh"
LABEL=cleave-lab=crowd BAD= R=$LAB/replace/$NAME; rm -rf "$R"; mkdir -p "$R"
fail() { echo "$NAME: FAILED: $*"; BAD=1; }
id() { jq -r .id; }
# By the clock of those who write it down, wherever they are.
now() { ${DOCKER_HOST:+docker exec crowd} cut -d' ' -f1 /proc/uptime; }
there() { docker exec crowd python3 /crowd.py "$@"; }
WORKER=$(vx node list --json | jq -r '[.members[] | select(.kind == "worker") | .name][0]')
OTHER=$(vx node list --json | jq -r '[.members[] | select(.kind == "worker") | .name][1] // empty')
[ -n "$OTHER" ] || { fail "there is no other worker"; exit 1; }
NET=$(ours crowd network | head -n 1); [ -n "$NET" ] || NET=$(vx network create --name crowd --label $LABEL --json | id)
machine() { # image, memory, what runs in it, and its name if it is not the server's
    local disk; disk=$(vx disk list --label $LABEL --json | jq -r --arg name "of $1" '[.disks[] | select(.name == $name)][0].id // empty')
    [ -n "$disk" ] || disk=$(vx disk from-image "$1" --name "of $1" --label $LABEL --json | id)
    vx disk wait "$disk" >/dev/null; disk=$(vx disk copy "$disk" --name "${4:-box-$NAME}" --label $LABEL --json | id); vx disk wait "$disk" >/dev/null
    vx machine create "$disk" --name "${4:-box-$NAME}" --label $LABEL --on "${ON:-$WORKER}" --cpus 1 --memory "$2" --net "eth0=$NET" --wait --json --command sh -- -c "$3" | id
}
cached() { [ -s "$LAB/${1##*/}" ] || curl -fsSL "$1" -o "$LAB/${1##*/}"; }

NEXT=${NEXT:-4} TIMES=${TIMES:-1} ASKS=$KIND BACKS=()
[ $KIND != fronts ] || APART=1 MANY=${MANY:-40}
[ -z "${NEWER:-}" ] || EACH=${EACH:-2400} LASTS=${LASTS:-420}
case $KIND in
answers)
    MANY=${MANY:-8} EACH=${EACH:-900} PORT=8080 FROM=https://huggingface.co/bartowski
    SERVER=$(machine ghcr.io/ggml-org/llama.cpp:server 2G "until [ -e /ready ]; do sleep 0.1; done
        exec /app/llama-server -m \$(readlink -f /model) --host 0.0.0.0 --port $PORT --parallel $((MANY + NEXT)) --kv-unified -c $(((MANY + NEXT) * (EACH + 100))) -t 1")
    for size in 135M 360M; do
        FILE=SmolLM2-$size-Instruct-Q8_0.gguf; cached $FROM/SmolLM2-$size-Instruct-GGUF/resolve/main/$FILE
        give "$SERVER" /$FILE <"$LAB/$FILE" || fail "no model"
    done
    run "$SERVER" sh -c 'ln -s /SmolLM2-135M-Instruct-Q8_0.gguf /model; touch /ready'
    NEW='ln -sf /SmolLM2-360M-Instruct-Q8_0.gguf /model' READY="curl -sf http://127.0.0.1:$PORT/health" ;;
shells)
    MANY=${MANY:-8} EACH=${EACH:-80} PORT=22
    SERVER=$(machine docker.io/library/python:3-alpine 512M 'command -v sshd || apk add -q openssh-server; ssh-keygen -A; until [ -s /root/.ssh/authorized_keys ]; do sleep 0.1; done
        chmod 700 /root/.ssh; passwd -u root; [ -e /once ] || echo PerSourcePenalties no >>/etc/ssh/sshd_config; touch /once; exec /usr/sbin/sshd -D -e')
    NEW='echo VersionAddendum second >>/etc/ssh/sshd_config' READY='pgrep sshd' ;;
rooms)
    MANY=${MANY:-8} EACH=${EACH:-450} PORT=6667
    SERVER=$(machine docker.io/library/python:3-alpine 512M 'command -v ngircd || apk add -q ngircd
        [ -e /irc.conf ] || printf "%s\n" "[Global]" "Name = first.lab" "Info = a room" "Listen = 0.0.0.0" "Ports = 6667" "[Limits]" "MaxConnectionsIP = 0" "MaxPenaltyTime = 0" "[Options]" "DNS = no" "Ident = no" "PAM = no" >/irc.conf
        exec ngircd -n -f /irc.conf')
    NEW='sed -i s/first.lab/second.lab/ /irc.conf' READY='grep -q ":1A0B 00000000:0000 0A" /proc/net/tcp' ;;
rows | fronts)
    [ "$TIMES" = 1 ] && ANY=(16.8 18.0) || { ANY=(14.0 16.0 16.8 18.0) EACH=${EACH:-900} OPEN=${OPEN:-200}; }
    MANY=${MANY:-8} EACH=${EACH:-350} OPEN=${OPEN:-70} PORT=3000 FROM=https://github.com/PostgREST/postgrest/releases/download
    BEHIND=$(ON=${APART:+$OTHER} machine docker.io/library/postgres:17-alpine 512M 'POSTGRES_HOST_AUTH_METHOD=trust exec docker-entrypoint.sh postgres -c max_connections=400' "behind-$NAME")
    sql() { run "$BEHIND" psql -U postgres -h 127.0.0.1 -Atc "$1"; }
    for _ in $(seq 120); do sql 'select 1' >/dev/null 2>&1 && break; sleep 0.5; done
    sql "create table rows(who int, number int, by int default pg_backend_pid()); create role anon; grant insert, select on rows to anon;
        create function put(who int, number int, takes float default 0.2) returns int language plpgsql volatile as
        \$\$ begin perform pg_sleep(takes); insert into rows(who, number) values (who, number); return number; end \$\$;" >/dev/null || fail "no database"
    server() { # which version, and the machine's name if it is not the server's
        local it one file; it=$(machine docker.io/library/python:3-alpine 512M 'until [ -e /ready ]; do sleep 0.1; done; exec /server /server.conf' "${2:-}")
        for one in "${ANY[@]}"; do
            file=postgrest-v$one-linux-static-x86-64.tar.xz; cached $FROM/v$one/$file
            tar -xJOf "$LAB/$file" postgrest | give "$it" /server-$one || fail "no PostgREST $one" >&2
        done
        printf '%s\n' "db-uri = \"postgres://postgres@$(address "$BEHIND"):5432/postgres\"" 'db-schemas = "public"' 'db-anon-role = "anon"' 'server-host = "0.0.0.0"' "server-port = $PORT" 'db-pool-max-idletime = 3600' "db-pool = $((MANY < 10 ? 10 : MANY))" | give "$it" /server.conf
        run "$it" sh -c "chmod +x /server-*; ln -s /server-$1 /server; touch /ready"; echo "$it"
    }
    NEW='ln -sf /server-18.0 /server' READY="wget -qO /dev/null http://127.0.0.1:$PORT/"
    if [ $KIND = rows ]; then SERVER=$(server "${ANY[0]}"); else
        KIND=rows BACKS=("$(server 18.0 "first-$NAME")" "$(ON=$OTHER server 18.0 "second-$NAME")") NEW='ln -sfn /haproxy-3.2 /front'
        SERVER=$(machine docker.io/library/python:3-alpine 512M "$FRONTS")
        for one in 3.0 3.2; do
            printf '%s\n' global ' maxconn 2000' defaults ' mode http' ' timeout connect 5s' ' timeout client 1d' ' timeout server 1d' ' http-reuse never' 'listen all' " bind :$PORT" ' http-response set-header x-front "${FRONT}"' \
                " server first $(address "${BACKS[0]}"):$PORT check" " server second $(address "${BACKS[1]}"):$PORT check" | haproxy "$SERVER" $one || fail "no HAProxy $one"
        done
        run "$SERVER" sh -c 'ln -s /haproxy-3.0 /front; touch /ready'
    fi
    # The connections that HAProxy has with the two behind it: each by the port that they know.
    behind() { local one; for one in "${BACKS[@]}"; do run "$one" cat /proc/net/tcp | awk -v at="$(printf %04X $PORT)" -v from="$(address "$SERVER" | awk -F. '{printf "%02X%02X%02X%02X", $4, $3, $2, $1}')" -v who="$one" \
        '$4 == "01" && $2 ~ ":" at "$" && index($3, from ":") == 1 { print who, $3 }'; done | sort; } ;;
*) echo "what is $KIND?" >&2; exit 1 ;;
esac
DOOR=$SERVER
if [ "${WITHOUT:-}" = beside ]; then
    DOOR=$(machine docker.io/library/haproxy:3.0-alpine 256M 'until [ -s /front.cfg ]; do sleep 0.1; done; exec haproxy -f /front.cfg' "front-$NAME")
    printf '%s\n' global ' stats socket ipv4@127.0.0.1:9999 level admin' defaults ' mode tcp' ' timeout connect 5s' ' timeout client 1d' ' timeout server 1d' \
        'listen all' " bind :$PORT" " server first $(address "$SERVER"):$PORT" " server second 127.0.0.1:1 disabled" | give "$DOOR" /front.cfg
    front() { run "$DOOR" sh -c "echo '$1' | nc 127.0.0.1 9999"; }
fi
ADDRESS=$("$HERE/outside.sh" "$DOOR" $PORT crowd docker.io/library/python:3-alpine 51 | tr ' ' :) || { fail "no way in from outside"; exit 1; }
docker cp -q "$HERE/crowd.py" crowd:/
if [ $KIND = shells ]; then
    docker exec crowd sh -c 'command -v ssh || apk add -q openssh-client; [ -e /root/.ssh/id_ed25519 ] || ssh-keygen -q -t ed25519 -N "" -f /root/.ssh/id_ed25519' >/dev/null
    run "$SERVER" mkdir -p /root/.ssh; docker exec crowd cat /root/.ssh/id_ed25519.pub | give "$SERVER" /root/.ssh/authorized_keys
fi
for _ in $(seq 240); do run "$SERVER" sh -c "$READY" >/dev/null 2>&1 && break; sleep 0.5; done
run "$SERVER" sh -c "$READY" >/dev/null 2>&1 || { fail "no server: $(vx machine logs "$SERVER" 2>&1 | tail -n 5)"; exit 1; }

docker exec crowd rm -rf /seen
there $KIND "$ADDRESS" /seen "$MANY" "$EACH" >"$R/crowd" 2>&1 & CROWD=($!)
there asks "$ADDRESS" $ASKS ${LASTS:-$((90 * TIMES))} /asks $((TIMES + 1)) >"$R/asks" 2>&1 & CROWD+=($!)
if [ -n "${NEWER:-}" ]; then
    # Of each kernel that one has built, the notes in it are others.
    kernel() { run "$1" sha256sum /sys/kernel/notes | cut -c1-12; }
    sleep 6; WAS=$(kernel "$SERVER") OLDER=$(vx version | grep -oE '[0-9]+\.[0-9]+\.[0-9]+' | head -n 1) BEGAN=$(now)
    echo "\$ lab/newer.sh $NEWER"
    "$HERE/newer.sh" "$NEWER" >"$R/newer" 2>&1 || { fail "Virtax did not get $NEWER: $(tail -n 5 "$R/newer")"; exit 1; }
    hash -r; STILL_HAS=$(kernel "$SERVER") TOOK=$(bc <<<"$(now) - $BEGAN")
    echo "    Virtax $OLDER is $(vx version | grep -oE '[0-9]+\.[0-9]+\.[0-9]+' | head -n 1) after $TOOK s, on the control node, both workers and the ingress node; the machine has run all the while"
    echo "    its kernel was $WAS, and is $STILL_HAS"
    [ "$WAS" = "$STILL_HAS" ] || fail "it has another kernel already"
fi
sleep 12; BEGINS=$(now)
if [ -n "${BEHIND:-}" ]; then
    there long "$ADDRESS" "$OPEN" >"$R/long" 2>&1 & LONG=$!; sleep 1
    # The processes that PostgreSQL has for this machine.
    opened() { sql "select pid, round(extract(epoch from clock_timestamp() - xact_start)) from pg_stat_activity where query like '%put%' and xact_start < clock_timestamp() - interval '${1} s'"; }
    BY=$(sql "select string_agg(pid::text, ',') from pg_stat_activity where client_addr in ($(for one in "${BACKS[@]:-$SERVER}"; do printf "'%s', " "$(address "$one")"; done)null)") OPENED=$(opened 0.7)
    # Who only asks has left a second later.
    [ -z "${BACKS[*]}" ] || { behind >"$R/behind.0"; sleep 1.5; behind | comm -12 "$R/behind.0" - >"$R/behind"; }
fi
after() { bc <<<"$(now) - $BEGINS"; }
again() {
    run "$SERVER" sh -c "$NEW"; vx machine stop "$SERVER" >/dev/null; vx machine wait "$SERVER" stopped >/dev/null; vx machine start "$SERVER" >/dev/null
    until run "$SERVER" sh -c "$READY" >/dev/null 2>&1; do sleep 0.5; done
}
if [ "${WITHOUT:-}" = beside ]; then
    SECOND_ONE=$(server 18.0 "beside-$NAME"); until run "$SECOND_ONE" sh -c "$READY" >/dev/null 2>&1; do sleep 0.5; done
    front "set server all/second addr $(address "$SECOND_ONE") port $PORT; set server all/second state ready; set server all/first state drain" >"$R/front"
    echo "    whoever comes gets what is new after $(after) s, from a second machine"
    # The fifth column is how many are connected.
    (until [ "$(front 'show stat' | awk -F, '$1 == "all" && $2 == "first" { print $5 }')" = 0 ]; do sleep 0.2; done
        echo "    the last of those who were connected has left the first machine after $(after) s: it can be stopped"
        again; echo "    it serves with what is new after $(after) s") >"$R/left" & EMPTY=$!
elif [ "${WITHOUT:-}" = move ]; then
    vx machine move "$SERVER" --to "$OTHER" --wait >/dev/null || fail "it did not move"
    echo "    it is on the other worker after $(after) s, and has nothing that is new"
elif [ -n "${WITHOUT:-}" ]; then
    again; echo "    it is started again without Cleave, and serves after $(after) s"
else
    echo "\$ cleave replace box-$NAME --port $PORT --to $OTHER --edge \"$INGRESS\" --new \"$NEW\" --ready \"$READY\"${APART:+ --worker \"$SECOND\"}${FINISH:+ --finish $FINISH}"
    # What whoever stays with it says goes with the copy, and is wanted if something is wrong.
    (while sleep 0.5; do sudo sh -c 'cat /var/lib/cleave/*.log' >"$R/said.new" 2>/dev/null && [ -s "$R/said.new" ] && mv "$R/said.new" "$R/said"; done) & SAID=$!
    for ((n = 1; n <= TIMES; n++)); do
        [ "$TIMES" = 1 ] || { NEW="ln -sf /server-${ANY[n]} /server"; echo "    --new \"$NEW\", after $(after) s:"; }
        as_root replace "$SERVER" --port $PORT --to "$OTHER" --edge "$INGRESS" ${APART:+--worker "$SECOND"} --new "$NEW" --ready "$READY" ${FINISH:+--finish "$FINISH"} 2>&1 | sed 's/^/    /'
        [ "${PIPESTATUS[0]}" = 0 ] || fail "replace ended with an error"
        [ "$n" = "$TIMES" ] || { there $KIND "$ADDRESS" /seen "$MANY" "$EACH" $((MANY * n)) 0 >>"$R/crowd" 2>&1 & CROWD+=($!); sleep 3; }
    done
    [ "$TIMES" = 1 ] || echo "    after $(after) s there are $(vx machine list --json | grep -c '"name": "cleave-') copies beside it, each with those who came by its version"
fi
ENDS=$(now)
if [ -n "${NEWER:-}" ]; then
    HAS_NOW=$(kernel "$SERVER") COPY=$(vx machine list --json | jq -r '[.machines[] | select(.name | startswith("cleave-"))][0].id // empty')
    echo "    its kernel is $HAS_NOW now, and it has run for $(run "$SERVER" cut -d. -f1 /proc/uptime) s${COPY:+; that of the copy is $(kernel "$COPY"), and it has run for $(run "$COPY" cut -d. -f1 /proc/uptime) s}"
    [ "$HAS_NOW" != "$WAS" ] || fail "it has the older kernel still"
    [ -n "${WITHOUT:-}" ] || [ "$(kernel "$COPY")" = "$WAS" ] || fail "the copy has another kernel"
fi
[ -z "${BACKS[*]}" ] || HAS=$(behind | comm -12 "$R/behind" - | wc -l)
[ -z "${BEHIND:-}" ] || LAST=$(sql "select count(*) from rows") STILL=$(opened 5)
there $KIND "$ADDRESS" /seen "$NEXT" $((EACH / 4)) $((MANY * TIMES)) 0 >>"$R/crowd" 2>&1 & CROWD+=($!)
for one in "${CROWD[@]}"; do wait "$one" || [ -n "${WITHOUT:-}" ] || fail "the clients: $(cat "$R/crowd" "$R/asks" | tail -n 2 | paste -sd' ')"; done
sed 's/^/    /' "$R/asks"
there sum /seen "$BEGINS" "$ENDS" >"$R/sum" 2>&1 || { [ -n "${WITHOUT:-}" ] || fail "somebody has not got everything"; }
sed 's/^/    /' "$R/sum"
if [ -n "${BEHIND:-}" ]; then
    # This one may end last, and its row is there only then.
    if wait "$LONG"; then LONG=; else LONG="$(tail -n 1 "$R/long")"; fi
    read -r ALL TWICE <<<"$(sql "select count(*), count(*) - count(distinct (who, number)) from rows" | tr '|' ' ')"
    WANTED=$((TIMES * MANY * EACH + NEXT * (EACH / 4) + 1))
    BY_ONE=$(sql "select by from rows where who = 1000")
    echo "    one transaction was open before, by process ${OPENED%%|*}; it was when all was done, by process ${STILL%%|*}, for ${STILL##*|} s; and it ended by process ${BY_ONE:-none}: $(tail -n 1 "$R/long")"
    echo "    the database has $ALL rows of $WANTED, and $TWICE of them for the second time"
    # Those who were there before write to the end by the processes that PostgreSQL had for them.
    read -r BEFORE LATER NEWER <<<"$(sql "select count(distinct by) filter (where was), count(*) filter (where was and at > $LAST), count(distinct by) filter (where not was)
        from (select by, who < $MANY and by in ($BY) as was, row_number() over (order by ctid) as at from rows) as all_rows" | tr '|' ' ')"
    STRANGE=$(sql "select count(*) from rows where who < $MANY and by not in ($BY)")
    if [ -n "${BACKS[*]}" ]; then
        echo "    it had $(wc -l <"$R/behind") connections with the two behind it when it began, and $HAS of these when it was done; the first $MANY had $LATER rows written after that"
        STRANGE=0 # the two have gone on all the while, and may connect to PostgreSQL as they like
        [ -n "${WITHOUT:-}" ] || { [ "$HAS" -gt "$MANY" ] && [ "$HAS" = "$(wc -l <"$R/behind")" ]; } || fail "it had to connect again"
    else echo "    PostgreSQL had $BEFORE processes for the first $MANY when it began: they wrote $LATER rows after it was done, and $STRANGE rows of theirs came by another one"; fi
    if [ -z "${WITHOUT:-}" ]; then
        [ "$TWICE" = 0 ] || fail "something was done twice"
        [ "$ALL" = "$WANTED" ] || fail "something is missing, or too much"
        [ -z "$LONG" ] && [ -n "$STILL" ] && [ "${OPENED%%|*} ${STILL%%|*}" = "$BY_ONE $BY_ONE" ] || fail "the open transaction: $LONG"
        [ "$STRANGE" = 0 ] || fail "somebody had to connect to PostgreSQL again"
        ! grep -q "were told" "$R/sum" || fail "somebody was told that it went wrong"
    fi
fi
there told /seen /asks "$BEGINS" >"$R/told"
[ -z "${EMPTY:-}" ] || { wait "$EMPTY"; cat "$R/left"; }
if [ -z "${WITHOUT:-}" ]; then
    # Nobody is with the copy any more, so it goes by itself.
    BEGAN=$SECONDS; for _ in $(seq 150); do sudo sh -c 'ls /var/lib/cleave/*.json' >/dev/null 2>&1 || break; sleep 1; done
    # A shell writes down what was said to it. And Virtax's own init wrote an empty file into the machine, up to 0.1.26.
    KEPT=$(kept); [ -z "$KEPT" ] || { echo "$KEPT"; [ $KIND = shells ] || [[ ${NEWER:+$KEPT} = *"does not have: /var/lib/virtax/written. "* ]] || fail "the server writes nothing, and its copy was kept"; }
    LEFT=$(for k in machine disk point network port; do vx $k list --json; done | grep -c '"name": "cleave-')
    [ "$LEFT" = 0 ] && ! sudo sh -c 'ls /var/lib/cleave/*.json' >/dev/null 2>&1 || fail "left behind: $LEFT, $(sudo sh -c 'cat /var/lib/cleave/*.log')"
    LEFT=$(run "$SERVER" sh -c 'ls /var/lib/cleave' 2>/dev/null; sudo $INGRESS ls /sys/fs/bpf/cleave 2>/dev/null); [ -z "$LEFT" ] || fail "left behind: $LEFT"
    [ -n "$BAD" ] || echo "    the copy has gone by itself, $((SECONDS - BEGAN)) s after the last one"
fi
[ -z "${SAID:-}" ] || { kill "$SAID"; wait "$SAID" 2>/dev/null; [ -z "$BAD" ] || sed 's/^/    whoever stays with it: /' "$R/said" 2>/dev/null; }
for one in "$SERVER" ${BACKS[@]+"${BACKS[@]}"} ${BEHIND:-} ${SECOND_ONE:-} ${EMPTY:+"$DOOR"}; do vx machine stop "$one"; vx machine wait "$one" stopped; vx machine remove "$one" --disks all; done >/dev/null
[ -n "$BAD" ] || echo "$NAME: OK"
