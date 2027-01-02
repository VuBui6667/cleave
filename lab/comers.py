#!/usr/bin/env python3
"""Those who come and go while a machine divides again and again: for long.sh, in a machine of their own.

    comers.py sums ADDRESS MINUTES MANY         ask the server of tests/split.py, one question after the other
    comers.py files ADDRESS MINUTES MANY FILE   fetch files from a web server, at 1 MB a second, one after the other on
                                                one connection. FILE has their checksums, as sha256sum writes them
    comers.py answers ADDRESS MINUTES MANY      ask a language model (llama-server), and read its answer
    comers.py rows ADDRESS MINUTES MANY FILE [may-lose] [patient]
                                                have one row after the other written by PostgREST into a PostgreSQL that is
                                                in another machine. Now and then a transaction is open for some seconds.
                                                FILE gets who has how many rows, as `psql -At` says what is there

So many are always there. Each stays for between five seconds and a minute (with `rows` 20 s), or for one answer of the
model, which is as long. Then somebody else takes the place, by a new connection. Everything that they get is checked: the sums, the
files, and that no word of an answer is missing. A line for every minute, and one for all of it. It ends with 1 if
anybody had a wrong answer, lost the connection or did not get one. With `may-lose` those who lost it are only counted.
With `patient` they wait for 70 s and not for 30: on a network that loses something TCP asks for the sixth time after 31 s.
Each wait of more than 12 s is said, and for a connection how often it was asked for.

If the server of `sums` or `rows` is called v1, v2 and so on, whoever comes has to get what is at least as new as what anybody had
got before he came, and the same for as long as he stays.
"""
import collections, hashlib, http.client, json, random, re, selectors, socket, struct, sys, threading, time

KIND, ADDRESS, MINUTES, MANY = sys.argv[1], sys.argv[2], float(sys.argv[3]), int(sys.argv[4])
DOORS = [one.partition(":")[::2] for one in ADDRESS.split(",")]  # from outside one comes by another port than the server's own
PATIENCE = 70 if "patient" in sys.argv[6:] else 30  # who waits longer than that for a connection or an answer has lost it
came = left = answers = 0
longest, waited, wrong = 0.0, 0.0, []
lost = [] if "may-lose" in sys.argv[6:] else wrong
newest, versions = {host: 0 for host, _ in DOORS}, {}  # by each of these addresses, and when somebody got each version first
late = []  # how long after that somebody has still got the one before it, by another address
begun = said = time.monotonic()
END = begun + MINUTES * 60


def comes():
    """By which address somebody comes, and by which port of his own. The server sees only his: if two come by the same port to two
    public addresses of one machine they are one connection for it. So each address has every second port."""
    at = random.randrange(len(DOORS))
    if len(DOORS) == 1:
        return *DOORS[at], None
    while True:
        port = random.randrange(32768, 61000, 2) + at
        with socket.socket() as one:
            try:
                one.bind(("", port))
                return *DOORS[at], ("", port)
            except OSError:
                pass  # somebody has it, or had it a moment ago


def hears(who, host, oldest, begun):
    """Whoever comes gets what is at least as new as what anybody had got by the same address before he came. Gives what is wrong."""
    number, now = int(who[1:]), time.monotonic()
    if number < oldest:
        return f"{who} after {oldest}"
    newer = [first for other, first in versions.items() if int(other[1:]) > number]
    if newer and begun > min(newer):
        late.append(begun - min(newer))
    newest[host] = max(newest[host], number)
    versions.setdefault(who, now)


def minute(now, there):
    global said, longest, waited
    waited = max(waited, longest)
    print(f"    minute {(now - begun) / 60:.0f}: {there} are there, {came:,} have come, {answers:,} {WHAT}; the longest wait of this minute {longest:.2f} s", flush=True)
    said, longest = now, 0.0


def news():
    if versions and not wrong:
        print(f"    {len(versions)} versions of the server have answered, and nobody got an older one than somebody before him{' who came by the same address' * (len(DOORS) > 1)}")
    if len(DOORS) > 1:
        print(f"    {len(late)} times somebody got an older one than somebody else had got by the other address before he came" + (f", up to {max(late):.2f} s later" if late else ""))


def total():
    if lost and lost is not wrong:
        print(f"    {len(lost)} times one of them lost his connection or got none, or his server had lost the database")
        print("    at", " ".join(one.split()[0] for one in lost))
        whys = collections.Counter(re.sub(r"\d+", "N", re.sub(r", -?\d+ s after.*|^\S+ port \S+ ", "", one))[:150] for one in lost)
        print("    why:", "; ".join(f"{many} {why}" for why, many in whys.most_common(8)))
    print(f"    {came:,} clients in {MINUTES:g} minutes, {MANY} at a time: {answers:,} {WHAT}, " + (f"{RIGHT}, {'and nobody lost a connection; ' * (not lost)}the longest wait was {max(waited, longest):.2f} s" if not wrong else f"{len(wrong)} wrong: {wrong[:5]}"))
    sys.exit(bool(wrong))


# --- those of a usual server: each has a thread


class Visit:
    """What one of them gets, and how long nothing comes."""

    def __init__(self, number):
        self.last, self.by, self.number = time.monotonic(), "?", number

    def tell(self, piece=None, by=None, asked=0, **_):
        global longest
        now = time.monotonic()
        longest = max(longest, now - self.last)
        if now - self.last > 12:
            print(f"    WAITED until {time.strftime('%T', time.gmtime())} port {by or self.by}: {now - self.last:.2f} s for {f'a connection, and asked {asked} times' if asked else 'an answer'}", flush=True)
        self.last, self.by = now, by or self.by


def fetch(visit, until):
    global answers
    host, door, own = comes()
    line = http.client.HTTPConnection(host, timeout=PATIENCE)
    line.sock = socket.socket()
    own and line.sock.bind(own)
    line.sock.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 1 << 15)  # little waits here: a silence shall be heard
    line.sock.settimeout(PATIENCE)
    line.sock.connect((host, int(door or 80)))
    visit.tell(by=line.sock.getsockname()[1])
    due = time.monotonic()
    while True:
        name, sum = random.choice(FILES)
        line.request("GET", f"/{name}")
        got, size = hashlib.sha256(), 0
        with line.getresponse() as answer:
            if answer.status != 200:
                return f"for {name} the server says {answer.status}"
            while data := answer.read1(1 << 14):
                visit.tell(data)
                got.update(data)
                size += len(data)
                due = max(due, time.monotonic()) + len(data) / 1e6
                time.sleep(max(0, due - time.monotonic()))
                visit.last = time.monotonic()  # that was no wait for the server
        if got.hexdigest() != sum:
            return f"{name} is another file, of {size} bytes"
        with turn:
            answers += 1
        if time.monotonic() > until:
            return line.close()
        if line.sock is None:
            return "the server has hung up after a file"


def ask(visit, until):
    global answers
    end = crowd.answers(ADDRESS, random.randrange(len(crowd.QUESTIONS)), random.randrange(40, 300), visit.tell)
    if end != "whole":
        return end
    with turn:
        answers += 1


def put(visit, until):
    """Whoever is told that a row is there finds it there at the end, and once."""
    global answers
    host, door, own = comes()
    line = http.client.HTTPConnection(host, int(door or 3000), timeout=PATIENCE, source_address=own)
    begun, oldest, version, row = time.monotonic(), newest[host], None, 0  # before he asks for a connection: on a bad network it takes some seconds
    line.connect()
    line.auto_open = 0  # who is cut off does not come again
    again = struct.unpack_from("I", line.sock.getsockopt(socket.IPPROTO_TCP, socket.TCP_INFO, 104), 100)[0]
    visit.tell(by=line.sock.getsockname()[1], asked=1 + again)
    while not row or time.monotonic() < until:
        takes = random.choice([0] * 60 + [0.3] * 10 + [2, 4, 8])
        visit.last = time.monotonic() + takes  # the time that it takes is no wait
        line.request("POST", "/rpc/put", json.dumps({"who": visit.number, "number": row + 1, "takes": takes}), {"Content-Type": "application/json"})
        with line.getresponse() as answer:
            said = answer.read()
        visit.tell(row)
        if answer.status != 200:  # as when it has lost the database
            raise ConnectionError(f"for row {row + 1} the server says {answer.status} {said[:200]!r}")
        row += 1
        written[visit.number] = row
        who = json.loads(said)
        with turn:
            answers += 1
            if who != version:
                if why := version and f"{who} after {version}" or hears(who, host, oldest, begun):
                    return why
                version = who
        time.sleep(random.uniform(0, 0.2))
    line.close()


def place(go):
    global came
    while time.monotonic() < END:
        with turn:
            came += 1
            visit = Visit(came)
        where = wrong
        try:
            why = go(visit, min(time.monotonic() + random.uniform(*STAY), END))
        except Exception as error:
            why, where = f"broken off: {error!r}, {time.monotonic() - visit.last:.0f} s after it had got something", lost
        if why:
            with turn:
                where.append(f"{time.strftime('%T', time.gmtime())} port {visit.by}: {why}")
                print("    LOST at", where[-1], flush=True)
            time.sleep(1)


if KIND != "sums":
    turn = threading.Lock()
    WHAT, RIGHT = {"files": ("files", "each with the right checksum"), "answers": ("answers", "each of them whole"), "rows": ("rows", "each of them said to be there")}[KIND]
    STAY, written = (3, 20) if KIND == "rows" else (5, 60), {}
    if KIND == "files":
        FILES = [(line.split()[1].rpartition("/")[2], line.split()[0]) for line in open(sys.argv[5])]
    elif KIND == "answers":
        import crowd
    places = [threading.Thread(target=place, args=({"files": fetch, "answers": ask, "rows": put}[KIND],)) for _ in range(MANY)]
    for one in places:
        one.start()
        time.sleep(2 / MANY)  # not all at the same moment
    while there := sum(one.is_alive() for one in places):
        time.sleep(0.2)
        if time.monotonic() > said + 60:
            minute(time.monotonic(), there)
    if KIND == "rows":
        with open(sys.argv[5], "w") as file:
            file.writelines(f"{who}|{rows}|{rows}|{rows}\n" for who, rows in sorted(written.items()))
        news()
    total()

# --- those of our own server, all in one thread

from split import PORT, answer

WHAT, RIGHT = "answers", "each with the right sum"
select = selectors.DefaultSelector()


class Comer:
    def __init__(self, now):
        global came
        came += 1
        self.sock = socket.socket()
        self.sock.setblocking(False)
        self.host, door, own = comes()
        own and self.sock.bind(own)
        self.sock.connect_ex((self.host, int(door or PORT)))
        self.begun, self.oldest, self.version = now, newest[self.host], None
        self.until, self.last = min(now + random.uniform(5, 60), END), now
        self.sent, self.total, self.ahead, self.got, self.unsaid = 0, 0, [], b"", b""
        select.register(self.sock, 3, self)

    def over(self, why=None):
        global left, rests
        left += 1
        if why:
            rests = time.monotonic() + 1  # as the others do: a server that is not there is not asked without end
            wrong.append(f"{time.strftime('%T', time.gmtime())} {self.name()}: {why} after {self.sent} questions")
        select.unregister(self.sock)
        self.sock.close()
        all.remove(self)

    def name(self):
        try:
            return "%s:%s" % self.sock.getsockname()
        except OSError:
            return "?"

    def go(self, events, now):
        global answers, longest
        try:
            if events & 1:
                data = self.sock.recv(1 << 18)
                if not data:
                    return self.over("the server has hung up")
                *lines, self.got = (self.got + data).split(b"\n")
                for line in lines:
                    number, total = self.ahead.pop(0)
                    if line + b"\n" != answer(line.split(b" ", 2)[1], number, total):
                        return self.over(f"{line[:60]!r}, not number {number} with {total}")
                    if (who := line.split(b" ", 2)[1].decode()) != self.version and who[:1] == "v" and who[1:].isdigit():
                        if why := self.version and f"{who} after {self.version}" or hears(who, self.host, self.oldest, self.begun):
                            return self.over(why)
                        self.version = who
                    answers += 1
                    longest, self.last = max(longest, now - self.last), now
            while now < self.until and len(self.ahead) < 8:
                number = random.randrange(1 << 30)
                self.sent, self.total = self.sent + 1, self.total + number
                self.ahead.append((self.sent, self.total))
                self.unsaid += b"%d\n" % number
            if self.unsaid and events & 2:
                self.unsaid = self.unsaid[self.sock.send(self.unsaid) :]
        except BlockingIOError:
            pass
        except OSError as error:
            return self.over(error.strerror)
        if now >= self.until and not self.ahead:
            return self.over()
        select.modify(self.sock, 3 if self.unsaid else 1, self)


all, rests = [], 0.0
while time.monotonic() < END or all:
    now = time.monotonic()
    while len(all) < MANY and rests < now < END:
        all.append(Comer(now))
    for key, events in select.select(0.1):
        key.data.go(events, time.monotonic())
    if now > said + 60:
        for one in [one for one in all if now - one.last > PATIENCE]:
            one.over(f"nothing for {PATIENCE} s")
        minute(now, len(all))
news()
total()
