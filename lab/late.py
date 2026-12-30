#!/usr/bin/env python3
"""A small server that writes rows into a PostgreSQL in another machine, as PostgREST does for long.sh, and in the way of
many small programs behind a web page: it does its work first, and only then connects to the database, anew for each row.
So nobody sees by its connections that it is at work. And it does not look whether the one who has asked is still there.

    late.py DATABASE     POST /rpc/put {"who": 1, "number": 1, "takes": 0.3}   takes that many seconds, and then writes it
"""
import http.server, json, socket, struct, sys, time

VERSION = open("/version").read().strip()


def says(line, kind, what):
    line.sendall(kind + struct.pack("!I", len(what) + 4) + what)


def heard(said):
    """Until it is ready for the next question."""
    while (kind := said.read(1)) != b"Z":
        what = said.read(struct.unpack("!I", said.read(4))[0] - 4)
        if kind in (b"", b"E"):
            raise ConnectionError(f"the database says {what!r}")


def ask(question):
    with socket.create_connection((sys.argv[1], 5432), timeout=60) as line, line.makefile("rb") as said:
        says(line, b"", struct.pack("!I", 3 << 16) + b"user\0postgres\0\0")
        heard(said)
        said.read(5)
        says(line, b"Q", question.encode() + b"\0")
        heard(said)


class Server(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def tell(self, what):
        self.send_response(200)
        self.send_header("Content-Length", str(len(what)))
        self.end_headers()
        self.wfile.write(what)

    def do_GET(self):
        self.tell(b"here\n")

    def do_POST(self):
        asked = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        time.sleep(float(asked["takes"]))
        ask(f"set app.settings.version = '{VERSION}'; select put({int(asked['who'])}, {int(asked['number'])}, 0)")
        self.tell(json.dumps(VERSION).encode())

    def log_message(self, *_):
        pass


http.server.ThreadingHTTPServer.request_queue_size = 128
http.server.ThreadingHTTPServer(("0.0.0.0", 3000), Server).serve_forever()
