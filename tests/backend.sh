#!/usr/bin/env bash
# What `lift` asks of a PostgreSQL backend, without Virtax.
#
# A server in namespaces of its own, clients that come to it over a network, and
# the program beside the server, as it would be inside the machine. Then the
# server's machine gets another address, as a copy does, while its sessions are
# in the middle of something. Needs PostgreSQL's server programs: those in PGBIN,
# or the newest that there are.
#
#     sudo tests/backend.sh [PROGRAM]
set -euo pipefail
ME=$(realpath "$0") HERE=$(dirname "$(realpath "$0")")
CLEAVE=$(realpath "${1:-$HERE/../target/x86_64-unknown-linux-musl/release/cleave}")
BIN=${PGBIN:-$(printf "%s\n" /usr/lib/postgresql/*/bin | sort -V | tail -n 1)}
if [ -z "${2:-}" ]; then # nothing of it stays, no process either
    T=$(mktemp -d "${TMPDIR:-/tmp}/cleave-backend.XXXXXX"); trap 'rm -rf "${T:?}"' EXIT
    timeout -s KILL 100 unshare --net --mount --pid --fork --kill-child --mount-proc --propagation private "$ME" "$CLEAVE" "$T"
    exit
fi
T=$2 BAD=0

is() { # what, what it is, what it shall be
    if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "BAD  $1: '$2', not '$3'"; BAD=1; fi
}
postgres() { local program=$1; shift; (cd "$T" && runuser -u postgres -- "$BIN/$program" "$@"); }
backend() { PGHOST=$T "$CLEAVE" backend "$@" 2>&1; }
of_all() { echo --user postgres --data "${DATA:-$T/data}"; }
sql() { psql -h "$T" -U postgres -XAtqc "$1" 2>&1; }
of() { sql "select $2 from pg_stat_activity where application_name = '$1'"; }
until_is() { until [ "$(of "$1" "$2")" = "$3" ]; do sleep 0.02; done; } # a session is as it says
client() { # name, options, statements one after the other: a client that comes over the network
    local name=$1 options=$2 words=(); shift 2
    for one; do words+=(-c "$one"); done
    PGAPPNAME=$name PGOPTIONS=$options ip netns exec client psql -h 10.9.0.2 -U postgres -XAt "${words[@]}" >"$T/$name.out" 2>"$T/$name.err" &
}
WAITS="select pg_sleep(99)"
waits() { until_is "$1" "query = '$WAITS'" t; }
session() { # by its name: as PostgreSQL knows it
    sql "select pid || ',' || (select virtualtransaction from pg_locks l where l.pid = s.pid and virtualxid = virtualtransaction) || ',10.9.0.2:' ||
        current_setting('port') || '=10.9.0.1:' || greatest(client_port, 1) from pg_stat_activity s where application_name = '$1' order by pid"
}
sessions() { for one; do session "$one"; done; }
look() { backend look $(of_all) $(sessions "$@"); } # nothing if they may leave together, or why not
stays() { # what it is, its name, why
    waits "$2"; is "$1 stays" "$(look "$2")" "Error: $3"
}

# --- the server

ip link set lo up; mkdir -p /run/netns /var/lib/cleave; mount -t tmpfs none /run/netns; mount -t tmpfs none /var/lib/cleave
ip netns add client; ip link add eth0 type veth peer name eth0 netns client
ip addr add 10.9.0.2/24 dev eth0; ip -n client addr add 10.9.0.1/24 dev eth0; ip link set eth0 up; ip -n client link set eth0 up
chmod 755 "$T"; chown postgres "$T"; postgres initdb -D data -A trust >/dev/null; echo "host all all 10.9.0.0/24 trust" >>"$T/data/pg_hba.conf"
cp -r "$T/data" "$T/fresh"; cp "$BIN/postgres" "$T/program"
postgres pg_ctl -D data -l log -w -o "-k $T -c listen_addresses='*'" start >/dev/null
sql "create extension dblink; create table orders(id int); insert into orders values (1), (2), (3)"
install -d -o postgres "$T/elsewhere"; sql "create tablespace elsewhere location '$T/elsewhere'"
sql "create table others tablespace elsewhere as select * from orders; create extension file_fdw; create server files foreign data wrapper file_fdw;
    create foreign table lines(line text) server files options (filename '$T/lines')"; seq 9999 >"$T/lines"; chmod 644 "$T/lines"
BEGIN="begin read only" READS="select count(*) from orders"

echo "== who may leave"
client good "" "$BEGIN" "$READS" "$WAITS"; waits good
is "one that only reads may" "$(look good)" ""
is "with its own connection only" "$(backend look $(of_all) "$(session good | sed 's/=.*/=10.9.0.1:7/')")" \
    "Error: PostgreSQL and the kernel do not agree on the session's connection: 10.9.0.2:5432=10.9.0.1:7 and 10.9.0.2:5432=10.9.0.1:$(of good client_port)"
client reads "" "$BEGIN" "declare all_of_it cursor for select * from lines" "fetch all_of_it" "select count(*) from others" "$WAITS"; waits reads
is "so may one that reads a file, and what is kept on another disk" "$(look reads)" ""
is "and both together" "$(look good reads)" ""
client writes "" "begin" "$READS" "$WAITS"
stays "one that may write" writes "the session's transaction is not READ ONLY"
client within "" "begin" "$READS" "savepoint one" "set transaction read only" "$WAITS"
stays "one that only reads within a savepoint" within "the session is within a savepoint"
client early "" "$BEGIN" "\\! sleep 99"; until_is early state "idle in transaction"
is "one that has read nothing yet stays" "$(look early)" "Error: the session's transaction has not read anything yet"
is "but not with one that may not: it is said which" "$(look good within)" "Error: backend $(of within pid): the session is within a savepoint"
client files "" "$BEGIN" "$READS" "copy (select pg_sleep(99)) to '$T/file'"; until_is files wait_event PgSleep
is "one that writes a file stays" "$(look files)" "Error: the session writes $T/file"
client starts "" "$BEGIN" "$READS" "copy (select pg_sleep(99)) to program 'sleep 99'"; until_is starts wait_event PgSleep
is "one that has started a program stays" "$(look starts)" "Error: the session has started a program"
client calls "" "$BEGIN" "select dblink_connect('host=10.9.0.2 user=postgres')" "$READS" "$WAITS"
stays "one with a second connection" calls "the session has 2 TCP connections, and only one can go with it"
PGAPPNAME=near psql -h "$T" -U postgres -Xqc "$BEGIN" -c "$READS" -c "$WAITS" >/dev/null 2>&1 &
stays "one that has none" near "the session has 0 TCP connections, and only one can go with it"

echo "== the sessions of a parallel dump leave together or not at all"
SAME="isolation level repeatable read, read only"
leads() { # its name: exports its snapshot, whose name comes into $SNAPSHOT
    client "$1" "" "begin $SAME" "select pg_export_snapshot()" "lock table orders in access share mode" "$WAITS"; waits "$1"; SNAPSHOT=$(sed -n 2p "$T/$1.out")
}
reads() { local name=$1; shift; client "$name" "" "begin $SAME" "set transaction snapshot '$SNAPSHOT'" "$READS" "$@"; } # by it
leads leader; one_moment="begin; set transaction read only; select pg_sleep(99)"
PGAPPNAME=other psql -h "$T" -U postgres -Xqc "$one_moment" >/dev/null 2>&1 & until_is other wait_event PgSleep
is "whoever reads has the same oldest transaction" "$(of other "backend_xmin = '$(of leader backend_xmin)'")" t
is "the first one stays as long as there is nobody else" "$(look leader)" \
    "Error: backend $(of leader pid) has exported its snapshot, and nobody reads by it yet: whoever will, as the rest of a \`pg_dump -j\` that has just begun, relies on its locks"
reads second "$WAITS"; reads third "$WAITS"; waits second; waits third
is "it does not leave without the others" "$(look leader second)" "Error: $(of third pid) read at the same moment as backend $(of leader pid), as the sessions \
of a \`pg_dump -j\` do, and may rely on its locks: they can only leave together, with --pid $(of leader pid),$(of second pid),$(of third pid)"
is "nor is it possible later" "$(backend still $(of_all) $(sessions leader second) | grep -o "may rely on its locks")" "may rely on its locks"
is "all together may" "$(look leader second third)" ""
is "and are still where they were" "$(backend still $(of_all) $(sessions leader second third))" ""
is "one of the others may leave alone: it needs nobody where nobody else is" "$(look second)" ""
for one in fourth fifth; do reads $one "set application_name = 'same'" "$WAITS"; done # as with --snapshot: they have it from somebody else
until_is same "count(*)" 2; FIRST_TWO=$(session same)
client sixth "" "begin read only" "set application_name = 'same'" "$WAITS"; until_is same "count(*) filter (where query = '$WAITS')" 3
is "who reads by the snapshot of somebody else leaves with all of his name" "$(backend look $(of_all) $FIRST_TWO)" ""
read -r FOURTH FIFTH _ < <(cut -d, -f1 <<<"$FIRST_TWO" | xargs)
is "and not without them" "$(backend look $(of_all) $(head -n 1 <<<"$FIRST_TWO"))" "Error: $FIFTH read at the same moment as backend $FOURTH, as the sessions \
of a \`pg_dump -j\` do, and may rely on its locks: they can only leave together, with --pid $FOURTH,$FIFTH"
is "but whoever reads at other moments is none of them" "$(backend look $(of_all) $(session same | grep -vF "$FIRST_TWO"))" ""
sql "select pg_terminate_backend(pid, 5000) from pg_stat_activity where application_name = 'same'" >/dev/null

echo "== they end where they were"
LEAVE=$(sessions leader second third); reads late "$WAITS"; waits late # it has come after they were looked at
LATE=$(of late pid); kill -STOP "$LATE"
is "not before one has ended that has just begun to rely on them" "$(backend end $(of_all) $LEAVE) $(of leader state)" "false active"
is "from where on nobody else can" "$(reads later; wait $!; head -1 "$T/later.err")" "ERROR:  invalid snapshot data in file \"pg_snapshots/$SNAPSHOT\""
kill -CONT "$LATE"; until [ -z "$(of late pid)" ]; do sleep 0.02; done
is "then they do" "$(backend end $(of_all) $LEAVE)" true
is "all of them" "$(of "leader' or application_name = 'second' or application_name = 'third" pid)$(ls "$T/data/pg_snapshots")" ""
is "which may be said twice" "$(backend end $(of_all) $LEAVE)" true
leads leader; reads second "$WAITS"; reads late "$WAITS"; waits second; waits late
is "whoever had to end too is named" "$(LATE=$(of late pid); [ "$(backend end $(of_all) $(sessions leader second))" = "true $LATE" ] && echo so)" so
is "PostgreSQL has nothing to say about it" "$(grep -c "could not unlink" "$T/log")" 0
is "somebody else goes on" "$(of other state) $(of good state)" "active active"
sql "select pg_terminate_backend($(of other pid))" >/dev/null

echo "== not every PostgreSQL is known"
odd() { # what, a name, what it becomes, why it stays: its program calls something by another name, or does not call it at all
    local of=${T:?}/${1// /-}; mkdir "$of"; cp -r "$T/fresh" "$of/data"; PORT=$((PORT + 1))
    python3 - "$T/program" "$of/postgres" "$2" "$3" <<'P'
import struct, sys
program, name, new = bytearray(open(sys.argv[1], "rb").read()), sys.argv[3].encode() + b"\0", sys.argv[4].encode()
start, (size, count) = struct.unpack_from("<Q", program, 40)[0], struct.unpack_from("<HH", program, 58)
sections = [struct.unpack_from("<IIQQQQIIQQ", program, start + size * i) for i in range(count)]
symbols = next(one for one in sections if one[1] == 11)
names = sections[symbols[6]][4]
for at in range(symbols[4], symbols[4] + symbols[5], 24):
    word, place = struct.unpack_from("<I4xQ", program, at)
    if program.startswith(name, names + word):
        break
else:
    sys.exit("no such name")
if new:
    program[names + word : names + word + len(new)] = new
else:
    for _, _, flags, address, offset, length, *_ in sections:
        at = program.find(b"\xe8", offset) if flags & 4 else -1
        while 0 <= at < offset + length - 5:
            if address + at - offset + 5 + struct.unpack_from("<i", program, at + 1)[0] == place:
                program[at : at + 5] = b"\x0f\x1f\x44\0\0"  # nothing, in as many bytes
            at = program.find(b"\xe8", at + 1)
open(sys.argv[2], "wb").write(program)
P
    chmod 755 "$of/postgres"; chown -R postgres "$of"; mount --bind "$of/postgres" "$BIN/postgres" # where it finds the rest, and for nobody else
    postgres pg_ctl -D "$of/data" -l "$of/log" -w -o "-p $PORT -k $T -c listen_addresses='*'" start >/dev/null; export PGPORT=$PORT
    client "$1" "" "$BEGIN" "select 1" "$WAITS"; waits "$1"
    is "$1: its sessions stay" "$(DATA=$of/data look "$1")" "Error: $4"; unset PGPORT
}
PORT=5432
odd "one that is too old" IdleSessionTimeout IdleSessionTimeouT "this PostgreSQL has no IdleSessionTimeout: it has to be version 14 or later"
odd "one that was built differently" AtStart_GUC "" "this PostgreSQL is built in a way that is not known here: nothing calls its AtStart_GUC"

echo "== the address is there a second time, for as long as somebody needs it"
mkdir /var/lib/cleave/one /var/lib/cleave/two; echo 1 >/proc/sys/net/ipv4/conf/all/arp_announce
address() { echo "$(ip -o -4 addr show lo | grep -c 10.9.0.2/32) $(cat /proc/sys/net/ipv4/conf/all/arp_announce)"; }
is "one session keeps it" "$(backend keep 10.9.0.2 /var/lib/cleave/one)$(address)" "1 2"
is "and another one" "$(backend keep 10.9.0.2 /var/lib/cleave/two)$(address)" "1 2"
is "the first is over" "$(backend release 10.9.0.2 /var/lib/cleave/one)$(address)" "1 2"
is "which may be said twice" "$(backend release 10.9.0.2 /var/lib/cleave/one)$(address)" "1 2"
is "so is the second" "$(backend release 10.9.0.2 /var/lib/cleave/two)$(address)" "0 1"
backend keep 10.9.0.2 /var/lib/cleave/one >/dev/null

echo "== in the copy"
sql "create function until_told() returns void language plpgsql as \$\$ begin
    while (pg_stat_file('$T/go', true)).size is null loop perform pg_sleep(0.02); end loop; end \$\$"
UNTIL_TOLD="select until_told()" WRITES="insert into orders values (4)"
STREAM="copy (select g, md5(g::text) from generate_series(1, 500000) g) to stdout"
TWIN=$(sql "$STREAM" | md5sum)
PGAPPNAME=reader ip netns exec client psql -h 10.9.0.2 -U postgres -XAtq -c "$BEGIN" -c "$STREAM" -c commit -c "$WRITES" 2>"$T/reader.err" |
    { until [ -e "$T/go" ]; do sleep 0.05; done; md5sum; } >"$T/reader.out" & # it reads no more than fits until it is told
client silent "" "$BEGIN" "$READS" "$UNTIL_TOLD" "commit" "\\! sleep 99"
client writes_on "-c synchronous_commit=off" "$BEGIN" "$READS" "$UNTIL_TOLD" "commit; begin read write; $WRITES; commit"
client changes "" "$BEGIN" "$READS" "$UNTIL_TOLD" "copy (select pg_sleep(99)) to '$T/file'"
printf '%s;\n' "$BEGIN" "$READS" "$UNTIL_TOLD" "commit" >"$T/bench.sql"
MODES="simple extended prepared" # in each of which a client may speak to PostgreSQL
for mode in $MODES; do
    PGAPPNAME=$mode ip netns exec client "$BIN/pgbench" -h 10.9.0.2 -U postgres -n -M "$mode" -f "$T/bench.sql" -t 10000 postgres >"$T/$mode.out" 2>&1 &
done
leads leader # and reads only when the machine is a copy, where somebody waits for the lock that is next
reads worker "$UNTIL_TOLD" "lock table others in access share mode nowait" "select count(*) from others"
PGAPPNAME=holder psql -h "$T" -U postgres -Xqc "begin; lock table others in access share mode; select pg_sleep(99)" >/dev/null 2>&1 &
until_is holder wait_event PgSleep
PGAPPNAME=alter psql -h "$T" -U postgres -Xqc "alter table others add note text" >/dev/null 2>&1 & until_is alter wait_event_type Lock
declare -A PIDS ALL
for one in reader silent writes_on changes leader worker $MODES; do
    case $one in
    reader) until_is $one wait_event ClientWrite ;;
    leader) waits $one ;;
    *) until_is $one "query like '%until_told%' and wait_event = 'PgSleep'" t ;;
    esac
    is "$one may leave" "$([ $one = leader ] || look $one)" ""; PIDS[$one]=$(of $one pid) ALL[$one]=$(session $one)
done
EVERYBODY="${ALL[*]}" # leaves together
receive() { # for how many seconds it waits for the address, and who
    backend receive $(of_all) --address 10.9.0.4 --patience "$@" | xargs -d '\n'
}
flow() { echo "${1##*,}"; } # a session's
receive 0 "${ALL[silent]}" >/dev/null || :; is "for one alone nobody has to go at once" "$(of alter wait_event_type) $(of holder state)" "Lock active"
ALTER=$(of alter pid); kill -STOP "$ALTER"
(receive 0 $EVERYBODY || :; receive 10 $EVERYBODY; echo "they are") >"$T/received" & RECEIVE=$!
sleep 1.5; is "without the address nobody is received, and it is waited for" "$(xargs <"$T/received")" "Error: the copy does not get its address"
ip addr flush dev eth0; ip addr add 10.9.0.4/24 dev eth0
sleep 1; is "nor is anybody while somebody waits there for a lock" "$(xargs <"$T/received")" "Error: the copy does not get its address"
kill -CONT "$ALTER"; wait $RECEIVE || :; is "the sessions are received" "$(tail -n 1 "$T/received")" "they are"
is "nobody waits for a lock there" "$(of alter pid) $(sql "select count(*) from pg_locks where not granted")" " 0"
is "nor has anybody else anything to do" "$(until [ -z "$(of holder pid)$(of good pid)" ]; do sleep 0.02; done; echo so)" so
is "nobody is received with somebody else's connection" "$(receive 1 $EVERYBODY "${ALL[silent]%,*},$(flow "${ALL[reader]}")")" \
    "Error: backend ${PIDS[silent]}: the connection is not in the copy"
is "nor when he has ended" "$(receive 1 $EVERYBODY "999999,${ALL[silent]#*,}")" "Error: backend 999999: the session had ended by itself"
client writer "" "begin" "$READS" "$WAITS"; waits writer
is "nor when he may write, and it is said who" "$(receive 1 $EVERYBODY "$(session writer)")" \
    "Error: backend $(of writer pid): the session has changed meanwhile  Caused by:     the session's transaction is not READ ONLY"
is "a smaller way is looked for" "$(cat /proc/sys/net/ipv4/tcp_mtu_probing)" 1
is "the connections are there" "$(backend has "$(flow "${ALL[reader]}")" 10.9.0.2:1=10.9.0.1:1 "$(flow "${ALL[silent]}")")" "$(flow "${ALL[reader]}") $(flow "${ALL[silent]}")"

echo "== a session ends with its transaction, whatever it wants to do next"
touch "$T/go"; ENDED="FATAL:  terminating connection due to" # the next transaction, or a millisecond without one
over() { until [ "$(sql "select count(*) from pg_stat_activity where pid = ${PIDS[$1]}")" = 0 ]; do sleep 0.02; done; } # its session is
over reader; until [ -s "$T/reader.out" ]; do sleep 0.02; done
is "the client got every byte" "$(cat "$T/reader.out")" "$TWIN"
is "its next statement ends the session" "$(head -1 "$T/reader.err" | grep -o "$ENDED")" "$ENDED"
client guest "" "begin" "$READS" "$WAITS"; waits guest
is "who comes later can be told to end as well" "$(backend alone $(of_all) $EVERYBODY >/dev/null; until [ -z "$(of guest pid)" ]; do sleep 0.02; done; of leader state)" active
is "it is said when there is none" "$(backend has "$(flow "${ALL[reader]}")" 10.9.0.2:1=10.9.0.1:1)" none
is "the connection is over" "$(backend has "$(flow "${ALL[reader]}")" "$(flow "${ALL[leader]}")")" "$(flow "${ALL[leader]}")"
over worker; is "one that asks for the next table gets it at once" "$(tail -n 2 "$T/worker.out" | xargs)" "LOCK TABLE 3"
over silent; is "one that says nothing more ends too, with its COMMIT answered" "$(xargs <"$T/silent.out")" "BEGIN 3 COMMIT"
over writes_on; is "so does one that has sent a write together with its COMMIT" "$(xargs <"$T/writes_on.out") $(head -1 "$T/writes_on.err")" "BEGIN 3 COMMIT $ENDED administrator command"
for one in $MODES; do
    over $one; until grep -q "actually processed" "$T/$one.out"; do sleep 0.02; done
    is "one that never waits ends after one transaction: $one" "$(grep -o "actually processed: .*\|$ENDED" "$T/$one.out" | sort | xargs -d '\n')" "$ENDED actually processed: 1/10000"
done
is "nobody has written" "$(sql "$READS")" 3
is "one goes on in the same transaction" "$(until_is changes wait_event PgSleep; until [ -e "$T/file" ]; do sleep 0.02; done; echo so)" so
is "and is not received any more: it has changed" "$(receive 1 "${ALL[changes]}")" "Error: the session has changed meanwhile  Caused by:     the session writes $T/file"
[ $BAD = 0 ] && echo "all well"
exit $BAD
