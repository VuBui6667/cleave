#!/usr/bin/env bash
# What becomes of files that a server writes for those who are connected: each has it open for a moment only, and whoever has
# sent it is told then that it is kept. lab/kept.sh NAME, on a cluster with two workers and an ingress node:
#   while it does that, `cleave replace` refuses, and names a file
#   while nobody sends anything it goes on, and then those who were there before send more, which only the copy has
#   when they have left, the copy is switched off and not removed. Once it is started again each of these files is there
set -uo pipefail
NAME=${1:?} HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/here.sh"
LABEL=cleave-lab=crowd BAD= R=$LAB/kept/$NAME; rm -rf "$R"; mkdir -p "$R"
fail() { echo "$NAME: FAILED: $*"; BAD=1; }
id() { jq -r .id; }
OTHER=$(vx node list --json | jq -r '[.members[] | select(.kind == "worker") | .name][1] // empty')
[ -n "$OTHER" ] || { fail "there is no other worker"; exit 1; }
NET=$(ours crowd network | head -n 1); [ -n "$NET" ] || NET=$(vx network create --name crowd --label $LABEL --json | id)
DISK=$(vx disk from-image docker.io/library/python:3-alpine --name "box-$NAME" --label $LABEL --json | id); vx disk wait "$DISK" >/dev/null
SERVER=$(vx machine create "$DISK" --name "box-$NAME" --label $LABEL --on "$(vx node list --json | jq -r '[.members[] | select(.kind == "worker") | .name][0]')" \
    --cpus 1 --memory 512M --net "eth0=$NET" --wait --json --command sh -- -c 'until [ -e /ready ]; do sleep 0.1; done; exec python3 -u /server.py' | id)
give "$SERVER" /server.py <<'P'
import os, socketserver
os.makedirs("/srv", exist_ok=True)
class One(socketserver.StreamRequestHandler):
    def handle(self):
        for line in self.rfile:
            name = line.decode().strip()
            with open(f"/srv/{name}", "w") as file:
                file.write(name)
            os.sync()
            self.wfile.write(f"kept {name}\n".encode())
class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = daemon_threads = True
Server(("", 7000), One).serve_forever()
P
run "$SERVER" touch /ready
ADDRESS=$("$HERE/outside.sh" "$SERVER" 7000 crowd docker.io/library/python:3-alpine 51 | tr ' ' :) || { fail "no way in from outside"; exit 1; }
there() { docker exec crowd sh -c "$1"; }
docker exec -i crowd sh -c 'rm -rf /send /leave /kept; cat >/sends.py' <<'P'
import os, socket, sys, time
host, port = sys.argv[1].split(":")
all = [socket.create_connection((host, int(port)), timeout=60) for _ in range(3)]
number, kept = 0, open("/kept", "a")
while not os.path.exists("/leave"):
    time.sleep(0.2)
    if os.path.exists("/send"):
        number += 1
        for who, one in enumerate(all):
            one.sendall(f"{who}-{number}\n".encode())
            heard = one.recv(100).decode()
            assert heard == f"kept {who}-{number}\n", heard
            print(f"{who}-{number}", file=kept, flush=True)
P
for _ in $(seq 100); do run "$SERVER" sh -c 'grep -q ":1B58 00000000:0000 0A" /proc/net/tcp' && break; sleep 0.2; done
there 'touch /send'; docker exec crowd python3 /sends.py "$ADDRESS" >"$R/crowd" 2>&1 & CROWD=$!
sleep 3
replace() { as_root replace "$SERVER" --port 7000 --to "$OTHER" --edge "$INGRESS" --new 'echo second >/version' --ready 'grep -q ":1B58 00000000:0000 0A" /proc/net/tcp' 2>&1 | tee "$R/$1" | sed 's/^/    /'; return "${PIPESTATUS[0]}"; }
echo "    while it writes one file after the other:"
! replace refused || fail "it was not refused"
grep -q "writes /srv/" "$R/refused" || fail "it does not say what is written"
there 'rm /send'; sleep 1; BEFORE=$(there 'wc -l </kept')
echo "    while nobody sends anything, after $BEFORE files:"
replace done || fail "it was not replaced"
there 'touch /send'; sleep 4; there 'rm /send'; sleep 1; there 'touch /leave'
wait "$CROWD" || fail "the clients: $(tail -n 2 "$R/crowd")"
there "tail -n +$((BEFORE + 1)) /kept" | sort >"$R/kept"
echo "    those who were there before have sent $(wc -l <"$R/kept") more, which are kept, as they were told"
as_root drain 1 --within 0 2>&1 | tee "$R/drain" | sed 's/^/    /'
COPY=$(sudo sh -c 'cat /var/lib/cleave/*.kept' | jq -r .copy)
[ "$(vx machine get "$COPY" --json | jq -r .phase)" = stopped ] || fail "the copy is not there, switched off"
run "$SERVER" ls /srv >"$R/original"; [ -z "$(sort "$R/original" | comm -12 - "$R/kept")" ] || fail "the original has them too"
vx machine start "$COPY" >/dev/null; for _ in $(seq 100); do run "$COPY" ls /srv >"$R/copy" 2>/dev/null && break; sleep 0.3; done
MISSING=$(sort "$R/copy" | comm -13 - "$R/kept" | wc -l)
[ "$MISSING" = 0 ] && echo "    the copy is started again, and has every one of them" || fail "the copy lacks $MISSING of them"
vx machine stop "$COPY" >/dev/null; vx machine wait "$COPY" stopped >/dev/null; vx machine remove "$COPY" --disks all >/dev/null
LEFT=$(for k in machine disk point network port; do vx $k list --json; done | grep -c '"name": "cleave-'); [ "$LEFT" = 0 ] || fail "left behind: $LEFT"
as_root settle 2>&1 | tee "$R/settle" | sed 's/^/    once that is removed: /'; ! grep -q kept "$R/settle" || fail "it is still named"
vx machine stop "$SERVER" >/dev/null; vx machine wait "$SERVER" stopped >/dev/null; vx machine remove "$SERVER" --disks all >/dev/null
[ -n "$BAD" ] || echo "$NAME: OK"
