#!/usr/bin/env bash
# What a machine hears that says something to one which has been stopped: with vx alone, without Cleave.
set -uo pipefail
NEEDS="vx jq bc" . "$(dirname "$0")/here.sh"
LABEL=cleave-lab=crowd; id() { jq -r .id; }
WORKERS=($(vx node list --json | jq -r '.members[] | select(.kind == "worker") | .name'))
NET=$(vx network create --name gone --label $LABEL --json | id)
IMAGE=$(vx disk from-image docker.io/library/python:3-alpine --name "gone's image" --label $LABEL --json | id); vx disk wait "$IMAGE" >/dev/null
machine() { local disk; disk=$(vx disk copy "$IMAGE" --name "$1" --label $LABEL --json | id); vx disk wait "$disk" >/dev/null
    vx machine create "$disk" --name "$1" --label $LABEL --on "$2" --cpus 1 --memory 256M --net "eth0=$NET" --wait --json --command python3 -- -uc "$3" | id; }
SERVE='
import socket, threading, time
door = socket.create_server(("", 7000))
def one(sock):
    while got := sock.recv(100): sock.sendall(got)
while True: threading.Thread(target=one, args=(door.accept()[0],)).start()'
ASK='
import socket, struct, sys, time, threading
def one(every):
    sock = socket.create_connection((sys.argv[1], 7000)); sock.settimeout(0.05); last = None; begun = time.time(); sent = 0
    while time.time() - begun < 45:
        try:
            if time.time() - begun >= every * (sent + 1): sock.sendall(b"x"); sent += 1
            now = "heard" if sock.recv(100) else "end"
        except TimeoutError: now = "nothing"
        except OSError as error: now = repr(error)
        state = sock.getsockopt(6, 11, 8); says = f"every {every} s: {now}, state {state[0]}, retransmits {state[2]}, soft error {sock.getsockopt(1, 4) if False else None}"
        key = (now if now not in ("nothing", "heard") else "", state[0], state[2] > 0)
        if key != last: print(f"{time.time():.3f} {says}", flush=True); last = key
        if now.startswith(("OS", "Conn", "Brok", "end", "Timeout")): break
        time.sleep(0.02)
    print(f"{time.time():.3f} every {every} s: over", flush=True)
all = [threading.Thread(target=one, args=(every,)) for every in (0.3, 7, 14)]
[t.start() for t in all]; [t.join() for t in all]'
B=$(machine server "${WORKERS[0]}" "$SERVE"); AT=$(address "$B")
for w in 0 1; do A[$w]=$(machine "asks-$w" "${WORKERS[$w]}" "import time; time.sleep(1000000)"); done
sleep 2; P1=$(docker inspect -f '{{.State.Pid}}' worker-1)
sudo tcpdump -U -i any -nn -e -w /tmp/here.pcap "net 10.64.0.0/10 and (tcp or icmp or arp)" >/dev/null 2>&1 &
sudo nsenter -t "$P1" -n tcpdump -U -i any -nn -e -w /tmp/there.pcap "net 10.64.0.0/10 and (tcp or icmp or arp)" >/dev/null 2>&1 &
sleep 2; echo "server at $AT on ${WORKERS[0]}; asks-0 at $(address "${A[0]}"), asks-1 at $(address "${A[1]}")"
for w in 0 1; do run "${A[$w]}" python3 -c "$ASK" "$AT" 2>&1 | sed "s/^/asks-$w: /" & J[$w]=$!; done
sleep 3; echo "$(date +%s.%3N) stop"; vx machine stop "$B"; vx machine wait "$B" stopped; echo "$(date +%s.%3N) stopped"; sleep 5
echo "$(date +%s.%3N) start"; vx machine start "$B"; vx machine wait "$B" running; echo "$(date +%s.%3N) running"; wait "${J[0]}" "${J[1]}"
sleep 1; sudo pkill tcpdump; sleep 1
for f in here there; do echo "== $f: resets and what routers say"; sudo tcpdump -tt -nn -e -r /tmp/$f.pcap 'icmp or tcp[13] & 4 != 0' 2>/dev/null | sed 's/ethertype IPv4 (0x0800), //;s/, options \[.*\]//' | head -40; done
echo "== there: all of asks-1 from the stop on"; sudo tcpdump -tt -nn -e -r /tmp/there.pcap "host $(address "${A[1]}")" 2>/dev/null | sed 's/ethertype IPv4 (0x0800), //;s/, options \[.*\]//' | tail -n 120
