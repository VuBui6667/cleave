#!/usr/bin/env python3
"""Clients of a server that divides, and what they got: every one on one connection from beginning to end.

    crowd.py answers ADDRESS DIRECTORY MANY PIECES   ask a language model (llama-server) and read its answers
    crowd.py talks ADDRESS DIRECTORY MANY PIECES     ask it, and ask again about its answer, each time by a new connection:
                                                     the server has to remember the talk
    crowd.py ollama ADDRESS DIRECTORY MANY PIECES    the same as answers, of an Ollama server
    crowd.py notebooks ADDRESS DIRECTORY MANY LINES  open a notebook on a Jupyter server, put something into its memory, and
                                                     have it calculate
    crowd.py wall ADDRESS MANY PIECES                the same as answers, each again and again, and what they get is said
                                                     at once, for watch.py
    crowd.py shells ADDRESS DIRECTORY MANY LINES     work in a terminal over SSH, and leave when that many lines are done
    crowd.py rooms ADDRESS DIRECTORY MANY LINES      talk with each other in one room of an IRC server: everybody has to hear
                                                     every line of all others, and to find all of them there at the end
    crowd.py rows ADDRESS DIRECTORY MANY ROWS        have one row after the other written into a database, by a server that is
                                                     before it (PostgREST). Whoever is told that it went wrong asks again
    crowd.py long ADDRESS SECONDS                    one request to the same, whose transaction is open for so long
    crowd.py files ADDRESS DIRECTORY MANY SHA256     fetch the same big file over HTTP, and see if it is that one
    crowd.py secure ADDRESS DIRECTORY MANY SHA256    the same over HTTPS, with curl: HTTP/2 and TLS 1.3
    crowd.py films ADDRESS DIRECTORY MANY SHA256     have a film converted, each for himself, and see if it is that one
    crowd.py asks ADDRESS KIND SECONDS [FILE]        one after the other asks what the server is, for replace.sh. FILE gets
                                                     when each of them came, how long it took, and what he heard
    crowd.py told DIRECTORY FILE FROM                when each piece came, and each of those, in seconds after FROM: for the
                                                     picture on our page
    crowd.py sum DIRECTORY FROM TO [OTHER]           how fast it came before FROM and after TO, and if it was all there;
                                                     and how long the same pieces took in another directory, where
                                                     nothing has divided

Every piece is written down with the time it came, in seconds since the machine where this runs has started. Where the
clients are in more than one machine, two more words are the number of the first client here, and the seconds that this
machine has started later than the first one.

If a file `again` comes into the directory of `answers` or `films`, with an address in it, every second one of them hangs up
and asks once more, there: that is what is done without Cleave.
"""

import hashlib, http.client, json, os, signal, socket, subprocess, sys, threading, time

QUESTIONS = [
    "Explain to a child why the sky is blue.",
    "Write a short story about a lighthouse keeper and a whale.",
    "How do I bake bread without yeast? Give every step.",
    "Describe how a refrigerator works.",
    "Tell me about the history of the bicycle.",
    "What should I pack for a week of hiking in the mountains?",
    "Write a letter to a friend who has moved to another city.",
    "Explain what a database transaction is, with an example.",
    "Give me a plan for learning to play the piano.",
    "Why do cats purr?",
    "Describe a day in the life of a baker.",
    "How does a sailing boat go against the wind?",
]


LATER, AGAIN, TOGETHER = 0.0, None, range(0)


def now():
    return round(time.clock_gettime(time.CLOCK_BOOTTIME) + LATER, 3)


def door(address, port):
    """Whoever comes from outside comes by another port than the server's own."""
    name, _, other = address.partition(":")
    return name, int(other or port)


def answers(address, number, pieces, tell):
    """What the server has read and written so far for each is in its memory only."""
    question = QUESTIONS[number % len(QUESTIONS)]
    prompt = f"<|im_start|>user\n{question}<|im_end|>\n<|im_start|>assistant\n"
    order = {"prompt": prompt, "stream": True, "n_predict": int(pieces), "temperature": 0, "ignore_eos": True, "cache_prompt": False}
    line = http.client.HTTPConnection(*door(address, 8080), timeout=60)
    line.request("POST", "/completion", json.dumps(order), {"Content-Type": "application/json"})
    tell(by=line.sock.getsockname()[1], asks=question)
    done, pieces_got = 0, 0
    for event in line.getresponse():
        if event.startswith(b"data: "):
            event = json.loads(event[6:])
            # The server counts them. Only for a letter that takes several it says nothing meanwhile.
            count = event.get("tokens_predicted", done + 1)
            if not event["stop"] and count != done + 1 and (count <= done or event["content"].isascii()):
                return f"after {done} came {count}"
            done, pieces_got = count, pieces_got + 1
            tell(event["content"])
            if event["stop"]:
                return "whole" if done == int(pieces) else f"it ends after {done} of {pieces}"
            if AGAIN and number % 2 and address != (there := again()) and there:
                line.close()
                tell(lost=pieces_got)
                return answers(there, number, pieces, tell)
    return "it stopped in the middle"


def again():
    try:
        return open(AGAIN).read().strip()
    except FileNotFoundError:
        return None


def talks(address, number, pieces, tell):
    """A server that remembers a talk reads only what is new. Another one has to read all of it again."""

    def post(what, order):
        line = http.client.HTTPConnection(address, 8080, timeout=60)
        line.request("POST", what, json.dumps(order), {"Content-Type": "application/json"})
        return line.sock and line.sock.getsockname()[1], line.getresponse()

    def words(text):
        return json.load(post("/tokenize", {"content": text, "parse_special": True})[1])["tokens"]

    first = QUESTIONS[number % len(QUESTIONS)]
    talk, ports = [], []
    for turn, question in enumerate((f"I am number {number}. {first}", "Tell me more about the first thing.", "And why is that so?")):
        new = words(("<|im_end|>\n" if turn else "") + f"<|im_start|>user\n{question}<|im_end|>\n<|im_start|>assistant\n")
        knows = len(talk)
        talk += new
        order = {"prompt": talk, "stream": True, "n_predict": int(pieces), "temperature": 0, "ignore_eos": True, "return_tokens": True}
        port, answer = post("/completion", order)
        ports.append(port)
        tell(by=ports, asks=first)
        for event in answer:
            if event.startswith(b"data: "):
                event = json.loads(event[6:])
                talk += event.get("tokens", [])
                tell(event["content"])
                if event["stop"]:
                    break
        else:
            return f"answer {turn + 1} stopped in the middle"
        read = event["timings"]["prompt_n"]
        tell(**{f"read-{turn + 1}": [read, len(new), knows]})
        if turn and read > len(new) + 8:
            return f"the server does not know the talk: for question {turn + 1} it has read {read} words, and new were {len(new)}"
    return "whole"


def shells(address, number, lines, tell):
    """A shell knows what it has been told, and counts. Its work takes a processor, and is lost with it."""
    work = f"n=0; while [ $n -lt {lines} ]; do n=$((n+1)); head -c 12000000 /dev/zero | sha256sum >/dev/null; echo \"$n\"; done"
    words = ["ssh", "-tt", "-o", "StrictHostKeyChecking=no", "-o", "UserKnownHostsFile=/dev/null", "-o", "LogLevel=ERROR", "-p", str(door(address, 22)[1]), f"root@{door(address, 22)[0]}"]
    ssh = subprocess.Popen(words, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)

    def says(line):
        ssh.stdin.write(line + "\n")
        ssh.stdin.flush()

    says("stty -echo; PS1=; echo by ${SSH_CLIENT}")
    said = iter(ssh.stdout.readline, "")
    by = next(line for line in said if line.startswith("by "))
    tell(by=int(by.split()[2]), asks="a shell")
    says(f"mine=secret-{number}; {work}")
    done = 0
    for line in said:
        if line.strip().isdigit():
            if int(line) != done + 1:
                return f"after {done} came {line.strip()}"
            done += 1
            tell(line.strip())
            if done == int(lines):
                break
    says("echo it is $mine; exit")
    for line in said:
        if line.startswith("it is "):
            ssh.wait(20)
            return "whole" if line.strip() == f"it is secret-{number}" else f"the shell knows something else: {line.strip()}"
    return f"it stopped after {done}"


class Irc:
    def __init__(self, address, name):
        self.sock = socket.create_connection(door(address, 6667), 30)
        self.rest, self.lines = b"", []
        self.say(f"NICK {name}", f"USER {name} 0 * :{name}")

    def say(self, *lines):
        self.sock.sendall("".join(line + "\r\n" for line in lines).encode())

    def hear(self, until):
        """The lines that come before then, each as who says it, and its words."""
        while True:
            while self.lines:
                words = self.lines.pop(0).decode().split(" ")
                if words[0] == "PING":
                    self.say("PONG " + words[1])
                else:
                    yield words[0].lstrip(":").split("!")[0], words[1:]
            if (left := until - time.monotonic()) <= 0:
                return
            self.sock.settimeout(left)
            try:
                more = self.sock.recv(65536)
            except TimeoutError:
                return
            if not more:
                raise ConnectionError("the server has hung up")
            *self.lines, self.rest = (self.rest + more).split(b"\r\n")


def rooms(address, number, lines, tell):
    """What the server knows of one of them the others get: so these cannot be divided, and have to leave together."""
    lines, name, others = int(lines), f"p{number}", {f"p{one}" for one in TOGETHER if one != number}
    time.sleep(TOGETHER.index(number) * 0.1)  # ngircd lets ten wait at its door, and no more
    irc = Irc(address, name)
    tell(by=irc.sock.getsockname()[1], asks="a room")
    there, heard, stage, said, topic = set(), dict.fromkeys(others, 0), {"done": set(), "bye": set()}, 0, None
    irc.say("JOIN #room", *[f"TOPIC #room :known since {number}"] * (number == TOGETHER[0]))
    until = time.monotonic() + 60

    def hear(seconds, enough):
        nonlocal topic
        if enough():
            return True
        for who, words in irc.hear(time.monotonic() + seconds):
            if words[0] == "PRIVMSG":
                what = words[2].lstrip(":")
                if what in stage:
                    stage[what].add(who)
                elif int(what) != heard[who] + 1:
                    raise ValueError(f"after line {heard[who]} of {who} came {what}")
                else:
                    heard[who] += 1
                    tell(f"{who} {what}")
            elif words[0] == "353":
                there.update(one.lstrip(":@+") for one in words[4:])
            elif words[0] == "JOIN":
                there.add(who)
            elif words[0] in ("332", "TOPIC"):
                topic = " ".join(words[2 if words[0] == "TOPIC" else 3 :]).lstrip(":")
            elif words[0] in ("QUIT", "PART", "KICK") and not stage["bye"]:
                raise ValueError(f"{who} is not in the room any more")
            if enough():
                return True
        return enough()

    if not hear(until - time.monotonic(), lambda: others <= there):
        return f"only {len(there)} have come into the room"
    since = time.monotonic()
    while said < lines:
        said += 1
        irc.say(f"PRIVMSG #room :{said}")
        hear(max(0.001, since + said * 0.2 - time.monotonic()), lambda: False)
    if not hear(60, lambda: min(heard.values()) == lines):
        return f"not every line has come: {heard}"
    irc.say("PRIVMSG #room :done")
    hear(60, lambda: stage["done"] == others)
    there.clear()
    was, topic = topic, None
    irc.say("NAMES #room", "TOPIC #room")
    if not hear(60, lambda: others <= there and topic):
        return f"the server does not know all of them any more, but {sorted(there)}"
    if topic != was or topic != f"known since {TOGETHER[0]}":
        return f"the room is another one: {topic}"
    irc.say("PRIVMSG #room :bye")
    hear(60, lambda: stage["bye"] == others)
    irc.say("QUIT")
    return "whole"


def rows(address, number, many, tell):
    """Each row is told apart by who wants it and by its number: so one can see later which has been written twice."""
    line = http.client.HTTPConnection(*door(address, 3000), timeout=30)
    line.connect()
    line.auto_open = 0  # who is cut off does not come again
    tell(by=line.sock.getsockname()[1], asks="rows")
    wrong = 0
    for one in range(1, int(many) + 1):
        while True:
            line.request("POST", "/rpc/put", json.dumps({"who": number, "number": one}), {"Content-Type": "application/json"})
            with line.getresponse() as answer:
                said = answer.read()
            if answer.status == 200:
                break
            wrong += 1
            tell(wrong=wrong, said=f"{answer.status} {said[:200]!r}")
            time.sleep(0.5)
        if json.loads(said) != one:
            return f"for row {one} it says {said[:80]!r}"
        tell(one)
    return "whole"


def files(address, number, sha256, tell):
    # 5 MB a second, and little that waits here: a silence shall be heard.
    line = http.client.HTTPConnection(address, timeout=60)
    line.sock = socket.socket()
    line.sock.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 1 << 17)
    line.sock.settimeout(60)
    line.sock.connect((line.host, line.port))
    line.request("GET", "/file")
    tell(by=line.sock.getsockname()[1], asks="the file")
    got, since, some = hashlib.sha256(), time.monotonic(), 0
    due = since
    with line.getresponse() as answer:
        while data := answer.read1(1 << 16):
            due = max(due, time.monotonic()) + len(data) / 5e6
            time.sleep(max(0, due - time.monotonic()))
            got.update(data)
            some += len(data)
            if time.monotonic() - since > 0.05:  # not every packet has a line
                tell(some)
                since, some = time.monotonic(), 0
    return "whole" if got.hexdigest() == sha256 else "it is another file"


def films(address, number, sha256, tell):
    """The server has a process for each, which reads the film, makes a smaller one of it, and says it as it comes."""
    line = http.client.HTTPConnection(address, 80, timeout=60)
    line.request("GET", "/cgi-bin/film")
    tell(by=line.sock.getsockname()[1], asks="a film")
    got, rest, first, last = hashlib.sha256(), b"", None, 0
    with line.getresponse() as answer:
        while data := answer.read1(1 << 16):
            got.update(data)
            rest, some = rest + data, 0
            # An MPEG transport stream: packets of 188 bytes, and in some of them which moment of the film it is.
            while len(rest) >= 188:
                packet, rest = rest[:188], rest[188:]
                if packet[3] & 0x20 and packet[4] >= 7 and packet[5] & 0x10:
                    moment = (int.from_bytes(packet[6:10], "big") * 2 + (packet[10] >> 7)) / 90000
                    first = moment if first is None else first
                    some, last = some + moment - first - last, moment - first
            tell(round(some, 3))
            if AGAIN and number % 2 and address != (there := again()) and there:
                line.close()
                tell(lost=round(last))
                return films(there, number, sha256, tell)
    return "whole" if got.hexdigest() == sha256 else f"it is another film, or not all of it: {last:.1f} s"


def secure(address, number, sha256, tell):
    words = ["curl", "-sSk", "--http2", "--tlsv1.3", "--limit-rate", "5M", "-w", "%{stderr}%{local_port} %{http_version}", f"https://{address}/file"]
    curl = subprocess.Popen(words, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    tell(by="?", asks="the file")
    got, since, some = hashlib.sha256(), time.monotonic(), 0
    while data := curl.stdout.read1(1 << 18):
        got.update(data)
        some += len(data)
        if time.monotonic() - since > 0.05:
            tell(some)
            since, some = time.monotonic(), 0
    said = curl.stderr.read().decode().split()
    if curl.wait() or said[1:] != ["2"]:
        return f"curl says {' '.join(said)}"
    tell(by=int(said[0]))
    return "whole" if got.hexdigest() == sha256 else "it is another file"


def ollama(address, number, pieces, tell):
    question = QUESTIONS[number % len(QUESTIONS)]
    order = {"model": "smollm2:135m", "prompt": question, "options": {"num_predict": int(pieces), "temperature": 0, "stop": [], "num_ctx": 2048}}
    line = http.client.HTTPConnection(address, 11434, timeout=60)
    line.request("POST", "/api/generate", json.dumps(order), {"Content-Type": "application/json"})
    tell(by=line.sock.getsockname()[1], asks=question)
    for event in line.getresponse():
        event = json.loads(event)
        tell(event["response"])
        if event["done"]:
            return "whole"
    return "it stopped in the middle"


CELL = """
import hashlib, os
table = os.urandom(50_000_000)
def of(what): return hashlib.sha256(what).hexdigest()
print("table", of(table))
"""
WORK = """
row = table
for number in range(1, %s + 1):
    for _ in range(10):
        row = hashlib.sha256(row).digest() * 700_000
    print(number, flush=True)
print("table", of(table))
"""


def notebooks(address, number, lines, tell):
    """What a notebook has calculated is in the memory of a process of its own, the kernel."""
    import websocket  # of the package websocket-client

    def ask(how, what):
        line = http.client.HTTPConnection(address, 8888, timeout=60)
        line.request(how, what)
        answer = line.getresponse()
        return json.loads(answer.read() or "null") if answer.status < 300 else sys.exit(f"{what}: {answer.status}")

    kernel = ask("POST", "/api/kernels")["id"]
    line = websocket.create_connection(f"ws://{address}:8888/api/kernels/{kernel}/channels", timeout=60)
    tell(by=line.sock.getsockname()[1], asks="a notebook", kernel=kernel)

    def cell(code):
        head = {"msg_id": os.urandom(8).hex(), "msg_type": "execute_request", "username": "", "session": f"{number}", "version": "5.3"}
        content = {"code": code, "silent": False, "store_history": True, "user_expressions": {}, "allow_stdin": False}
        line.send(json.dumps({"header": head, "parent_header": {}, "metadata": {}, "content": content, "channel": "shell"}))
        text = ""
        while True:
            said = json.loads(line.recv())
            if said["parent_header"].get("msg_id") != head["msg_id"]:
                continue
            if said["msg_type"] == "stream":
                *lines, text = (text + said["content"]["text"]).split("\n")
                yield from lines
            elif said["msg_type"] == "error":
                yield f"error: {said['content']['evalue']}"
            elif said["msg_type"] == "execute_reply":
                return

    [table] = list(cell(CELL))
    done = 0
    for text in cell(WORK % lines):
        if text.isdigit():
            if int(text) != done + 1:
                return f"after {done} came {text}"
            done += 1
            tell(text)
        elif text != table:
            return f"it knows something else: {text}, not {table}"
    if done != int(lines):
        return f"it stopped after {done}"
    # By new connections it is the same one.
    is_now = ask("GET", f"/api/kernels/{kernel}")
    if is_now["connections"] != 1:
        return f"the server that new connections come to knows it as {is_now}"
    if list(cell("print('table', of(table))")) != [table]:
        return "its memory is another one"
    ask("DELETE", f"/api/kernels/{kernel}")
    return "whole"


def one(kind, address, place, number, what):
    with open(f"{place}/{number}.seen", "w", buffering=1) as out:

        def tell(piece=None, **facts):
            print(json.dumps(facts or [now(), piece]), file=out)

        tell(asked=now())
        try:
            end = globals()[kind](address, number, what, tell)
        except Exception as error:
            end = f"broken off: {error!r}"
        tell(end=end)


def wall(address, many, pieces):
    turn = threading.Lock()

    def ask(number):
        def tell(piece=None, **facts):
            with turn:
                print(json.dumps({"client": number, **(facts or {"say": piece})}), flush=True)

        for again in range(1000):
            try:
                # The first ones are of different length, so that somebody always comes anew.
                some = pieces if again else pieces * (2 + number % 4) // 5
                end = answers(address, number + 5 * again, some, tell)
            except Exception as error:
                end = f"broken off: {error!r}"
            tell(end=end)
            if end != "whole":
                return

    for number in range(many):
        threading.Thread(target=ask, args=(number,)).start()


def asks(address, kind, seconds, file=os.devnull, versions=2):
    """One after the other asks what the server is, each by a connection of his own."""
    out = open(file, "w", buffering=1)
    said, refused, wrong, longest, begun = [], [], [], 0.0, time.monotonic()
    while time.monotonic() < begun + seconds:
        since, came = time.monotonic(), now()
        try:
            with socket.create_connection(door(address, {"answers": 8080, "rooms": 6667, "rows": 3000, "fronts": 3000}.get(kind, 22)), 30) as line:
                line.settimeout(30)
                if kind == "rooms":
                    line.sendall(b"NICK a%d\r\nUSER asks 0 * :asks\r\n" % (time.monotonic_ns() // 1000 % 10**8))
                    is_ = next(words[0].lstrip(":") for words in map(str.split, line.makefile()) if words[1:2] == ["001"])
                elif kind == "answers":
                    line.sendall(b"GET /v1/models HTTP/1.0\r\n\r\n")
                    is_ = os.path.basename(json.loads(line.makefile("rb").read().split(b"\r\n\r\n", 1)[1])["data"][0]["id"])
                elif kind == "fronts":  # what stands in front says what it is, and passes on what comes from behind
                    line.sendall(b"GET / HTTP/1.0\r\n\r\n")
                    head, said_behind = line.makefile("rb").read().split(b"\r\n\r\n", 1)
                    json.loads(said_behind)["info"]
                    is_ = next(one.split(b":", 1)[1].strip().decode() for one in head.split(b"\r\n") if one.lower().startswith(b"x-front:"))
                elif kind == "rows":
                    line.sendall(b"GET / HTTP/1.0\r\n\r\n")
                    is_ = json.loads(line.makefile("rb").read().split(b"\r\n\r\n", 1)[1])
                    if "info" not in is_:  # he is served, and the server has lost its database for a moment
                        wrong.append(f"{is_.get('message')} at {since - begun:.1f} s")
                        print(came, round(now() - came, 3), "went wrong", sep="\t", file=out)
                        time.sleep(0.2)
                        continue
                    is_ = is_["info"]["version"]
                else:
                    is_ = line.makefile("rb").readline().decode().strip()
            if not said or said[-1][0] != is_:
                said.append([is_, since - begun, 0])
            said[-1][2] += 1
            print(came, round(now() - came, 3), is_, sep="\t", file=out)
        except (OSError, ValueError, LookupError) as error:
            print(came, round(now() - came, 3), "refused", sep="\t", file=out)
            refused.append(f"{error!r} at {since - begun:.1f} s")
        longest = max(longest, time.monotonic() - since)
        time.sleep(0.2)
    print(f"{sum(many for *_, many in said) + len(refused) + len(wrong)} came one after the other, and heard that it is", ", then ".join(is_ for is_, *_ in said))
    print(f"the longest that one of them waited was {longest:.2f} s;", f"{len(refused)} were refused: {refused[0]}, ... {refused[-1]}" if refused else "nobody was refused")
    if wrong:
        print(f"{len(wrong)} of them were told by the server that it went wrong: {wrong[0]}, ... {wrong[-1]}")
    if len(said) != versions:
        print("not first the old one, and then what is new:", ", ".join(f"{many} from {at:.1f} s on {is_!r}" for is_, at, many in said))
    sys.exit(bool(refused) or len(said) != versions)


def read(place):
    all = {}
    for name in sorted(os.listdir(place), key=lambda name: (len(name), name)):
        if name.endswith(".seen"):
            lines = [json.loads(line) for line in open(f"{place}/{name}") if line.endswith("\n")]
            pieces = [line for line in lines if isinstance(line, list)]
            facts = {name: what for line in lines if isinstance(line, dict) for name, what in line.items()}
            all[name] = facts | {"pieces": pieces}
    return all


def told(place, file, begins):
    for number, one in read(place).items():
        for when, _ in one["pieces"]:
            print("piece", round(when - begins, 2), number.removesuffix(".seen"), sep="\t")
        print("end", round(one["pieces"][-1][0] - begins, 2) if one["pieces"] else "", number.removesuffix(".seen"), "whole" if one.get("end") == "whole" else "broken off", sep="\t")
    for line in open(file):
        came, took, heard = line.rstrip("\n").split("\t")
        print("comer", round(float(came) - begins, 2), took, heard, sep="\t")


def total(place, begins, ends, other=None):
    all, others = read(place), read(other) if other else {}
    good, before, after, waits, rests = bool(all), [], [], [], []
    there, later, lost = [], [], 0
    for name, one in all.items():
        times = [when for when, _ in one["pieces"]]
        is_file, is_film = one.get("asks") == "the file", one.get("asks") == "a film"
        unit = "MB" if is_file else "s of film" if is_film else "pieces"

        def speed(which):
            some = [(when, piece / 1e6 if is_file else piece if is_film else 1) for when, piece in one["pieces"] if which(when)]
            return sum(size for _, size in some[1:]) / (some[-1][0] - some[0][0]) if len(some) > 2 and some[-1][0] > some[0][0] else None

        # The first seconds are not like the others: all have only just come.
        was, is_now = speed(lambda when: times[0] + 2 < when < begins), speed(lambda when: when > ends)
        gap = lambda which: max((later - when for when, later in zip(times, times[1:]) if which(when, later)), default=0)
        waits.append(gap(lambda when, later: later > begins and when < ends))
        # An answer comes the slower the longer it is: so the rest is compared with the same rest.
        rest = sum(when > ends for when in times)
        if others and rest > 1:
            same = [when for when, _ in others[name]["pieces"]][-rest:]
            rests.append((times[-1] - times[-rest], same[-1] - same[0]))
        end = one.get("end", "still going on")
        good &= end == "whole"
        lost += one.get("lost", 0)
        if times and times[0] < begins < times[-1]:
            there.append(times[-1] - begins)
        elif times and times[0] > begins:
            later.append((times[0] - one.get("asked", times[0]), is_now or 0))
        usual = gap(lambda when, later: times[0] + 2 < when and later < begins)
        before += [was] * (was is not None)
        after += [is_now] * (is_now is not None)
        show = lambda speed: "   - " if speed is None else f"{speed:5.2f}"
        print(f"port {one.get('by')}: {end}, {len(times)} pieces, {show(was)} {unit} a second before, {show(is_now)} after, longest wait {usual:.2f} s before, {waits[-1]:.2f} s while it divides")
    if wrong := [one for one in all.values() if one.get("wrong")]:
        print(f"{len(wrong)} of them were told {sum(one['wrong'] for one in wrong)} times that it went wrong, and asked again: {wrong[0]['said']}")
    if before and after:
        was, is_now = sum(before) / len(before), sum(after) / len(after)
        print(f"{len(all)} of them: {was:.2f} {unit} a second for each before, {is_now:.2f} after, {is_now / was:.2f} times as many; nobody waited longer than {max(waits):.2f} s")
    if rests:
        here, same = (sum(some) / len(rests) for some in zip(*rests))
        print(f"what was still to come took {here:.1f} s, and {same:.1f} s where nothing divides: {same / here:.2f} times as fast")
    if there:
        print(f"{len(there)} were there when it began, and had everything {sum(there) / len(there):.1f} s after that, the last one {max(there):.1f} s" + f"; {lost} {'s of film' if is_film else 'pieces'} were lost, and had to be made again" * bool(lost))
    if later:
        first, speeds = zip(*later)
        print(f"{len(later)} came later: the first piece after {sum(first) / len(first):.1f} s, then {sum(speeds) / len(speeds):.2f} a second for each")
    sys.exit(not good)


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["sum", place, begins, ends, *other]:
            total(place, float(begins), float(ends), *other)
        case ["asks", address, kind, seconds, *more]:
            asks(address, kind, int(seconds), *more[:1], *map(int, more[1:]))
        case ["told", place, file, begins]:
            told(place, file, float(begins))
        case ["wall", address, many, pieces]:
            signal.signal(signal.SIGINT, signal.SIG_DFL)  # Ctrl-C ends the page, and this without a word
            wall(address, int(many), int(pieces))
        case ["long", address, seconds]:
            line, begun = http.client.HTTPConnection(*door(address, 3000), timeout=float(seconds) + 60), time.monotonic()
            line.request("POST", "/rpc/put", json.dumps({"who": 1000, "number": 1, "takes": float(seconds)}), {"Content-Type": "application/json"})
            with line.getresponse() as answer:
                print(answer.status, answer.read().decode()[:200], f"after {time.monotonic() - begun:.1f} s")
            sys.exit(answer.status != 200)
        case ["answers" | "talks" | "ollama" | "notebooks" | "shells" | "rooms" | "rows" | "files" | "secure" | "films" as kind, address, place, many, what, *first]:
            os.makedirs(place, exist_ok=True)
            begin, LATER = (int(first[0]), float(first[1])) if first else (0, 0.0)
            AGAIN = f"{place}/again"
            numbers = TOGETHER = range(begin, begin + int(many))
            all = [threading.Thread(target=one, args=(kind, address, place, number, what)) for number in numbers]
            for thread in all:
                thread.start()
            for thread in all:
                thread.join()
            open(f"{place}/over", "w").close()
        case _:
            sys.exit(__doc__)
