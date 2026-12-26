#!/usr/bin/env python3
"""A page in the browser that shows a machine divide while its clients are being served.

    watch.py MACHINE CLIENTS ADDRESS MANY PIECES [--to WORKER] [--port 8300] [--record FILE --divide 14 --last 45]

MACHINE is the one with the language model, at ADDRESS, and CLIENTS the one in which MANY clients ask it, each again and
again. lab/watch.sh makes both and starts this. The page is only for this computer; from another one:

    ssh -L 8300:127.0.0.1:8300 WORKER      and then http://127.0.0.1:8300

With --to the copy goes to another worker. With --record there is no page: it divides after 14 seconds, and what the page
would have been told is written into FILE, or into the page's own copy if that is an .html, which then plays it without
anything else.
"""

import argparse, http.server, json, os, re, subprocess, sys, threading, time

HERE = os.path.dirname(os.path.realpath(__file__))
arguments = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
for one in ("machine", "clients", "address", "many", "pieces"):
    arguments.add_argument(one)
arguments.add_argument("--port", type=int, default=8300)
arguments.add_argument("--to")
arguments.add_argument("--record")
arguments.add_argument("--divide", type=float, default=14)
arguments.add_argument("--last", type=float, default=45)
arguments = arguments.parse_args()

BEGAN = time.monotonic()
CLEAVE = ["sudo", "--preserve-env=VIRTAX_API,VIRTAX_API_KEY,CLEAVE_VX", subprocess.run(["which", "cleave"], capture_output=True, text=True).stdout.strip()]
events, news, busy, quick = [], threading.Condition(), False, False


def tell(**what):
    with news:
        events.append({"t": round(time.monotonic() - BEGAN, 2), **what})
        news.notify_all()


def crowd():
    words = ["vx", "machine", "exec", "--no-terminal", arguments.clients, "--", "python3", "/crowd/crowd.py", "wall", arguments.address, arguments.many, arguments.pieces]
    asks = subprocess.Popen(words, stdout=subprocess.PIPE, text=True)
    for line in asks.stdout:
        tell(**json.loads(line))
    tell(line="the clients have ended")


def owners():
    """Who has which connection, as the valve's table on this worker says."""
    before = None
    while True:
        said = subprocess.run([*CLEAVE, "show"], capture_output=True, text=True).stdout
        at, held, cut, owner = {}, [], 0, ""
        for line in said.splitlines():
            if found := re.match(r"cut (\d+): owned by (.*)", line):
                cut, owner = int(found[1]), found[2]
            elif found := re.match(r"  [\d.]+:\d+=[\d.]+:(\d+)$", line):
                if "nobody" in owner:
                    held.append(int(found[1]))
                elif "copy" in owner:
                    at[found[1]] = cut
            elif not line.startswith("  "):
                owner = ""
        if (at, held) != before:
            before = at, held
            tell(at=at, held=held)
        time.sleep(0.1 if quick else 1)  # each look costs the processor something that the machines may need


def command(*words):
    global busy, quick
    with news:
        if busy:
            return
        busy = True
    tell(busy=True)
    tell(line="$ cleave " + " ".join(words).replace(arguments.machine, "box"))
    does = subprocess.Popen([*CLEAVE, *words], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    for line in does.stdout:
        quick = "ready to hold" in line or "held:" in line
        tell(line=line.rstrip().replace(arguments.machine, "box"))
    does.wait()
    busy = False
    tell(busy=False)


def divide():
    command("split", arguments.machine, "--port", "8080", *(["--to", arguments.to] if arguments.to else []))


def drain():
    for cut in sorted({cut for event in events[-2000:] if "at" in event for cut in event["at"].values()}):
        command("drain", str(cut))


class Page(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def answer(self, code, kind="text/plain", body=b""):
        self.send_response(code)
        self.send_header("Content-Type", kind)
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def is_ours(self):
        return self.headers.get("Host", "").rsplit(":", 1)[0] in ("127.0.0.1", "localhost")

    def do_GET(self):
        if not self.is_ours():
            return self.answer(403)
        if self.path == "/":
            return self.answer(200, "text/html; charset=utf-8", open(f"{HERE}/watch.html", "rb").read())
        if self.path != "/events":
            return self.answer(404)
        self.answer(200, "text/event-stream")
        told = 0
        try:
            while True:
                with news:
                    news.wait_for(lambda: len(events) > told)
                    new, told = events[told:], len(events)
                self.wfile.write(f"data: {json.dumps(new)}\n\n".encode())
                self.wfile.flush()
                time.sleep(0.05)
        except OSError:
            pass

    def do_POST(self):
        # A page of somebody else cannot send this header.
        order = {"/divide": divide, "/drain": drain}.get(self.path)
        if not order or not self.is_ours() or self.headers.get("X-Cleave") != "watch":
            return self.answer(403)
        threading.Thread(target=order, daemon=True).start()
        self.answer(204)


tell(on=json.loads(subprocess.run(["vx", "machine", "get", arguments.machine, "--json"], capture_output=True, text=True).stdout).get("on") or "")
for one in (crowd, owners):
    threading.Thread(target=one, daemon=True).start()
if arguments.record:
    time.sleep(arguments.divide)
    divide()
    time.sleep(max(0, arguments.last - (time.monotonic() - BEGAN)))
    with news:
        kept = [event for event in events if "busy" not in event]
    # It takes a moment to see that some are held. The command has said when it was.
    since = next((event["t"] for event in kept if " held: " in event.get("line", "")), None)
    if since and (seen := next((event for event in kept if event.get("held") and event["t"] > since), None)):
        seen["t"] = since
        kept.sort(key=lambda event: event["t"])
    about = {"what": os.environ.get("WHAT", ""), "how": os.environ.get("HOW", "")}
    text = json.dumps({"about": about, "events": kept}, separators=(",", ":"), ensure_ascii=False).replace("</", "<\\/")
    if arguments.record.endswith(".html"):
        text = open(f"{HERE}/watch.html").read().replace('type="application/json">null<', f'type="application/json">{text}<')
    with open(arguments.record, "w") as out:
        out.write(text)
    drain()
else:
    print(f"open http://127.0.0.1:{arguments.port} and press Ctrl-C when you have seen enough", flush=True)
    try:
        http.server.ThreadingHTTPServer(("127.0.0.1", arguments.port), Page).serve_forever()
    except KeyboardInterrupt:
        drain()
