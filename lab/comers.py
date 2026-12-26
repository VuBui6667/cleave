#!/usr/bin/env python3
"""Those who come and go while a machine divides again and again: for long.sh, in a machine of their own.

comers.py ADDRESS MINUTES MANY: so many are always there. Each comes, asks the server of tests/split.py for between five
seconds and a minute, one question after the other, checks every answer, hangs up when the last has come, and somebody
else takes the place. A line for every minute, and one for all of it. It ends with 1 if anybody had a wrong answer, lost
the connection or did not get one.
"""
import random, selectors, socket, sys, time

from split import PORT, answer

ADDRESS, MINUTES, MANY = sys.argv[1], float(sys.argv[2]), int(sys.argv[3])
PATIENCE = 30  # who waits longer than that for a connection or an answer has lost it
select = selectors.DefaultSelector()
came = left = answers = 0
longest, wrong = 0.0, []


class Comer:
    def __init__(self, now):
        global came
        came += 1
        self.sock = socket.socket()
        self.sock.setblocking(False)
        self.sock.connect_ex((ADDRESS, PORT))
        self.until, self.last = min(now + random.uniform(5, 60), END), now
        self.sent, self.total, self.ahead, self.got, self.unsaid = 0, 0, [], b"", b""
        select.register(self.sock, 3, self)

    def over(self, why=None):
        global left
        left += 1
        if why:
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


all, begun = [], time.monotonic()
END, said, waited = begun + MINUTES * 60, begun, 0.0
while time.monotonic() < END or all:
    now = time.monotonic()
    while len(all) < MANY and now < END:
        all.append(Comer(now))
    for key, events in select.select(0.1):
        key.data.go(events, time.monotonic())
    if now > said + 60:
        for one in [one for one in all if now - one.last > PATIENCE]:
            one.over(f"nothing for {PATIENCE} s")
        waited = max(waited, longest)
        print(f"    minute {(now - begun) / 60:.0f}: {len(all)} are there, {came:,} have come, {answers:,} answers; the longest wait of this minute {longest:.2f} s", flush=True)
        said, longest = now, 0.0
print(f"    {came:,} clients in {MINUTES:g} minutes, {MANY} at a time: {answers:,} answers, " + (f"each with the right sum, and nobody lost a connection; the longest wait was {max(waited, longest):.2f} s" if not wrong else f"{len(wrong)} wrong: {wrong[:5]}"))
sys.exit(bool(wrong))
