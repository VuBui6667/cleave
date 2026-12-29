#!/usr/bin/env python3
"""The valve, with real TCP connections and without Virtax.

Three network namespaces are the client, the original and the copy; their
devices are on one bridge, where the machines' taps carry the valve. The
original sends numbered records as fast as it can. At a random moment the
connection is held; at another its state is taken out of the kernel (as
checkpoint tools do) and set up in the copy; at a third it is given. The
original does not know and goes on, but marks what it says from then on as
wrong. The client has to get every byte once, from the right half.

    sudo tests/valve.py [CUTS] [--program PATH]

It uses /sys/fs/bpf/cleave: not for a worker where the valve is in use. After
the cuts it leaves out one safeguard after the other, and has to notice; and it
asks of one connection who may speak on it, and what the valve leaves alone.
"""

import argparse, ctypes, fcntl, os, random, socket, struct, subprocess, sys, time

from repair import RECEIVED, SENT, TCP, set_up, take

CLIENT, ORIGINAL, COPY = "10.8.0.1", "10.8.0.2", "10.8.0.3"
RECORD = 16
CHUNK = 4096

arguments = argparse.ArgumentParser()
arguments.add_argument("cuts", nargs="?", type=int, default=200)
arguments.add_argument("--program", default="target/x86_64-unknown-linux-musl/release/cleave")
arguments.add_argument("--seed", type=int, default=None)
arguments = arguments.parse_args()
PROGRAM = os.path.abspath(arguments.program)
if not any(line.split()[1:3] == ["/sys/fs/bpf", "bpf"] for line in open("/proc/mounts")):
    sys.exit("the maps need a place: mount -t bpf none /sys/fs/bpf")
TAG = f"v{os.getpid()}"
libc = ctypes.CDLL(None, use_errno=True)


def run(*words, quiet=False):
    done = subprocess.run(words, capture_output=True, text=True)
    if done.returncode and not quiet:
        raise RuntimeError(f"{' '.join(words)}: {done.stderr.strip()}")
    return done.stdout


def cleave(*words):
    return run(PROGRAM, *map(str, words))


def ip(*words, quiet=False):
    return run("ip", *words, quiet=quiet)


class Inside:
    """Sockets made in here belong to that namespace."""

    home = os.open("/proc/self/ns/net", os.O_RDONLY)

    def __init__(self, name):
        self.there = os.open(f"/run/netns/{TAG}-{name}", os.O_RDONLY)

    def __enter__(self):
        assert libc.setns(self.there, 0) == 0, os.strerror(ctypes.get_errno())

    def __exit__(self, *_):
        assert libc.setns(self.home, 0) == 0


def hardware(address):
    return "02:00:" + ":".join(f"{int(part):02x}" for part in address.split("."))


def machine(name, address, others):
    ns, tap = f"{TAG}-{name}", f"{TAG}{name[:2]}"
    ip("netns", "add", ns)
    ip("link", "add", tap, "type", "veth", "peer", "name", "eth0", "netns", ns)
    ip("link", "set", tap, "master", TAG)
    ip("-n", ns, "link", "set", "lo", "up")
    ip("-n", ns, "link", "set", "eth0", "address", hardware(address), "up")
    ip("-n", ns, "addr", "add", f"{address}/24", "dev", "eth0")
    for other in others:
        ip("-n", ns, "neigh", "add", other, "lladdr", hardware(other), "dev", "eth0")
    return tap, Inside(name)


def tidy():
    for name in ("client", "original", "copy", "another"):
        ip("link", "del", f"{TAG}{name[:2]}", quiet=True)
        ip("netns", "del", f"{TAG}-{name}", quiet=True)
    ip("link", "del", TAG, quiet=True)
    for pin in os.listdir("/sys/fs/bpf/cleave") if os.path.isdir("/sys/fs/bpf/cleave") else []:
        if pin.startswith(TAG):
            os.unlink(f"/sys/fs/bpf/cleave/{pin}")


def segments_in(sock):
    return struct.unpack_from("I", sock.getsockopt(TCP, socket.TCP_INFO, 144), 140)[0]


def records(kind, position, length):
    """What a stream holds at a position: numbered records that say by whom."""
    first, last = position // RECORD, (position + length) // RECORD + 1
    text = b"".join(b"%b%015d" % (kind, number) for number in range(first, last))
    return text[position - first * RECORD :][:length]


class Side:
    """One end: writes records of its kind as fast as they go, and reads."""

    def __init__(self, sock, kind, wrote=0, ahead=b""):
        self.sock, self.kind, self.wrote, self.ahead = sock, kind, wrote, ahead
        self.read = bytearray()
        sock.setblocking(False)

    def more(self):
        self.wrote += CHUNK
        return records(self.kind, self.wrote - CHUNK, CHUNK)

    def go(self):
        try:
            while data := self.sock.recv(1 << 18):
                self.read += data
        except BlockingIOError:
            pass
        try:
            for _ in range(16):
                self.ahead = self.ahead or self.more()
                self.ahead = self.ahead[self.sock.send(self.ahead) :]
        except BlockingIOError:
            pass


class Wrong(Exception):
    pass


def check(what, got, want):
    if got != want:
        at = next(at for at, (one, other) in enumerate(zip(got, want)) if one != other) // RECORD * RECORD
        raise Wrong(f"{what} {got[at:][:32]!r} at {at}, and not {want[at:][:32]!r}")


def cut(number, taps, places, leave_out=None):
    """One connection, one cut: does something, and yields for how long to wait."""
    with places["original"]:
        door = socket.create_server((ORIGINAL, number % 50000 + 5432), reuse_port=True)
    port = door.getsockname()[1]
    with places["client"]:
        sock = socket.create_connection((ORIGINAL, port))
    served, _ = door.accept()
    door.close()
    client, original, copy = Side(sock, b"P"), Side(served, b"O"), None
    sides = SIDES[number] = [client, original]
    flow = f"{ORIGINAL}:{port}={CLIENT}:{sock.getsockname()[1]}"
    try:
        yield random.uniform(0.001, 0.02)
        if leave_out != "the hold":
            cleave("hold", number, taps["original"], flow)
        yield random.uniform(0.002, 0.01)
        heard, segments = len(client.read), segments_in(sock)
        state = take(served)
        # From here on there are two of it, and the original is the wrong one.
        said = original.wrote - len(original.ahead)
        read, unsaid = len(original.read), original.ahead
        original.kind, original.wrote = b"X", said // RECORD * RECORD
        original.ahead = original.more()[said % RECORD :]
        yield random.uniform(0, 0.005)
        with places["copy"]:
            made, unsent = set_up(state)
        # What the kernel had not sent, what the program had not said, and on.
        copy = Side(made, b"C", said + len(unsaid), unsent + unsaid)
        sides.append(copy)
        # Until its clock tells the copy to say again what was not answered.
        yield random.uniform(0, 0.01) if leave_out != "the fence" else 1.5
        if spoke := segments_in(sock) - segments:
            raise Wrong(f"the client has heard {spoke} segments while nobody had the connection")
        if leave_out == "the hold":
            cleave("hold", number, taps["original"], flow)
        cleave("give", number, taps["copy"], COPY)
        deadline = time.monotonic() + 5
        while b"C" not in client.read[heard:] or len(copy.read) < RECORD:
            yield 0.005
            if time.monotonic() > deadline:
                raise Wrong("the client and the copy do not hear each other")
        yield random.uniform(0.005, 0.05)

        got = bytes(client.read)
        by_original = min(said + len(unsaid), len(got))
        by_copy = records(b"C", by_original, len(got) - by_original)
        check("the client got", got, records(b"O", 0, by_original) + by_copy)
        kept = bytes(original.read[:read] + copy.read)
        check("the copy has read on with", kept, records(b"P", 0, len(kept)))
        return len(got) + len(kept)
    finally:
        del SIDES[number]
        for side in sides:
            side.sock.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
            side.sock.close()
        subprocess.run([PROGRAM, "forget", str(number)], capture_output=True)


def late(number, taps, places):
    """The same, and the time for the decision is over at about the moment at which it is made: one of the two goes on, and
    never a bit of each. Gives which of them it was."""
    with places["original"]:
        door = socket.create_server((ORIGINAL, number % 50000 + 5432), reuse_port=True)
    port = door.getsockname()[1]
    with places["client"]:
        sock = socket.create_connection((ORIGINAL, port))
    served, _ = door.accept()
    door.close()
    client, original = Side(sock, b"P"), Side(served, b"O")
    sides = SIDES[number] = [client, original]
    try:
        yield random.uniform(0.001, 0.02)
        within = random.uniform(0.02, 0.3)
        cleave("hold", number, taps["original"], f"{ORIGINAL}:{port}={CLIENT}:{sock.getsockname()[1]}", "--within", int(within * 1000))
        over = time.monotonic() + within
        yield random.uniform(0.002, 0.01)
        heard, state = len(client.read), take(served)
        said, read, unsaid = original.wrote - len(original.ahead), len(original.read), original.ahead
        original.kind, original.wrote = b"X", said // RECORD * RECORD
        original.ahead = original.more()[said % RECORD :]
        with places["copy"]:
            made, unsent = set_up(state)
        copy = Side(made, b"C", said + len(unsaid), unsent + unsaid)
        sides.append(copy)
        # The command itself takes a few milliseconds.
        yield max(0, over - time.monotonic() + random.uniform(-0.12, 0.02))
        done = subprocess.run([PROGRAM, "give", str(number), taps["copy"], COPY], capture_output=True, text=True)
        if done.returncode and "are not held" not in done.stderr:
            raise Wrong(f"the decision: {done.stderr.strip()}")
        winner, before = (original, read) if done.returncode else (copy, 0)
        deadline = time.monotonic() + 5
        while winner.kind not in client.read[heard:] or len(winner.read) < before + RECORD:
            yield 0.005
            if time.monotonic() > deadline:
                raise Wrong(f"the client hears nothing of {winner.kind!r}, which has been given the connection")
        yield random.uniform(0.005, 0.05)
        got = bytes(client.read)
        by_first = min(said + len(unsaid) * (winner is copy), len(got))
        check("the client got", got, records(b"O", 0, by_first) + records(winner.kind, by_first, len(got) - by_first))
        kept = bytes(original.read if winner is original else original.read[:read] + copy.read)
        check("whoever has it has read", kept, records(b"P", 0, len(kept)))
        return "original" if winner is original else "copy"
    finally:
        del SIDES[number]
        for side in sides:
            side.sock.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
            side.sock.close()
        subprocess.run([PROGRAM, "forget", str(number)], capture_output=True)


SIDES = {}
WRONG, RIGHT = 77, 78  # how far a frame may still go: tells the ones that may not come by from the ones that have to


ACK, RST, SYN, FIN = 16, 4, 2, 1


def spoken(address, port, to, to_port, ttl, offset=0, flags=ACK, at=1, heard=1, what=b""):
    """Somebody says something on a connection that need not be theirs."""
    raw = socket.socket(socket.AF_INET, socket.SOCK_RAW, socket.IPPROTO_RAW)
    ends = socket.inet_aton(address), socket.inet_aton(to)
    segment = struct.pack("!HHIIBBHHH", port, to_port, at, heard, 5 << 4, flags, 1, 0, 0) + what
    raw.sendto(struct.pack("!BBHHHBBH4s4s", 0x45, 0, 20 + len(segment), 1, offset, ttl, TCP, 0, *ends) + segment, (to, 0))


def says(code, address, port, to, to_port, ttl):
    """A router on the way says to somebody that something of theirs has not come there: 4 if it was too long."""
    raw = socket.socket(socket.AF_INET, socket.SOCK_RAW, socket.IPPROTO_RAW)
    ends = socket.inet_aton(address), socket.inet_aton(to)
    about = struct.pack("!BBHHHBBH4s4sHHI", 0x45, 0, 1500, 1, 0x4000, 63, TCP, 0, *ends, port, to_port, 1)
    ahead = struct.pack("!BBHHHBBH4s4s", 0x45, 0, 28 + len(about), 1, 0, ttl, socket.IPPROTO_ICMP, 0, *reversed(ends))
    raw.sendto(ahead + struct.pack("!BBHHH", 3, code, 0, 0, 1300) + about, (address, 0))


def answered(address, port, to, to_port):
    """Whether the copy has said something new on this connection, as the valve has it written down (`served`)."""
    path = ctypes.create_string_buffer(b"/sys/fs/bpf/cleave/FLOWS")
    ask = lambda what, *words: libc.syscall(321, what, ctypes.create_string_buffer(struct.pack(*words), 32), 32)
    flows = ask(7, "Q", ctypes.addressof(path))  # BPF_OBJ_GET
    key = ctypes.create_string_buffer(struct.pack("!4s4sHH", *map(socket.inet_aton, (address, to)), port, to_port))
    has = ctypes.create_string_buffer(40)
    if ask(1, "=IxxxxQQ", flows, ctypes.addressof(key), ctypes.addressof(has)):  # BPF_MAP_LOOKUP_ELEM
        raise Wrong("the valve does not know the connection")
    os.close(flows)
    return struct.unpack_from("B", has, 24)[0] != 0


def asks():
    """Somebody asks for a hardware address, which Virtax itself answers. It says who asks where others say how far."""
    raw = socket.socket(socket.AF_PACKET, socket.SOCK_RAW)
    raw.bind(("eth0", 0))
    raw.send(b"\xff" * 6 + b"\2" * 6 + bytes.fromhex("0806 0001 0800 06 04 0001") + bytes([RIGHT]) + bytes(37))


class Ear:
    """Hears what a tap brings to its machine, if it goes that far or carries a mark."""

    def __init__(self, tap, ttl):
        words = [(0x20, 0, 0, 0xFFFFF014), (0x15, 0, 2, 0)]  # a mark?
        words += [(0x30, 0, 0, 22), (0x15, 0, 1, ttl), (6, 0, 0, 0xFFFF), (6, 0, 0, 0)]
        words = ctypes.create_string_buffer(b"".join(struct.pack("HBBI", *word) for word in words))
        self.sock = socket.socket(socket.AF_PACKET, socket.SOCK_RAW)
        self.sock.setsockopt(socket.SOL_SOCKET, 26, struct.pack("HP", 6, ctypes.addressof(words)))  # SO_ATTACH_FILTER
        self.sock.bind((tap, 3))  # ETH_P_ALL: only this one shows what goes out
        self.sock.setblocking(False)

    def heard(self):
        frames = []
        try:
            while True:
                frame, where = self.sock.recvfrom(1 << 16)
                if where[2] == socket.PACKET_OUTGOING:
                    frames.append(frame)
        except BlockingIOError:
            return frames


def refused(why, *words):
    done = subprocess.run([PROGRAM, *map(str, words)], capture_output=True, text=True)
    if not done.returncode or why not in done.stderr:
        raise Wrong(f"{' '.join(map(str, words))}: {done.stderr.strip() or 'it is done'}, and not: {why}")


def manners(number, taps, places):
    """One connection, and who may say and hear what while it changes hands."""
    taps["another"], places["another"] = machine("another", "10.8.0.4", [CLIENT])
    cleave("fence", taps["another"])
    ip("link", "set", taps["another"], "up")
    with places["original"]:
        door = socket.create_server((ORIGINAL, 5431))
    with places["client"]:
        sock = socket.create_connection((ORIGINAL, 5431))
    served, _ = door.accept()
    port = sock.getsockname()[1]
    made = None
    at_client, at_original = Ear(taps["client"], WRONG), Ear(taps["original"], WRONG)
    client_whole, whole, copy_whole = (Ear(taps[name], RIGHT) for name in ("client", "original", "copy"))
    try:
        refused("there is no cut", "give", number, taps["copy"], COPY)
        cleave("hold", number, taps["original"], f"{ORIGINAL}:5431={CLIENT}:{port}")
        refused(f"belongs to cut {number} already", "hold", number + 1, taps["original"], f"{ORIGINAL}:5431={CLIENT}:{port}")
        for end in (sock, served):  # neither hears the other, however often it is said again
            end.setsockopt(socket.IPPROTO_IP, socket.IP_TTL, WRONG)
            end.sendall(b"one of us is not there")
        with places["client"]:  # a later part of something cut up is no segment, whatever is in it
            spoken(CLIENT, port, ORIGINAL, 5431, RIGHT, offset=1)
            says(4, ORIGINAL, 5431, CLIENT, port, RIGHT)
        time.sleep(0.5)
        if len(whole.heard()) != 2:
            raise Wrong("a part of something else, or what a router says, does not come by while a connection is held")
        state = take(served)
        with places["copy"]:  # whose kernel has the connection, or else it would say that there is none
            made = set_up(state)[0]
        begin, said = state[SENT]
        heard = sum((state[RECEIVED][0], len(state[RECEIVED][1]))) & 0xFFFFFFFF
        cleave("give", number, taps["copy"], COPY)
        with places["copy"]:
            for more in (b"", b"!"):  # its kernel says again what nobody has heard, and then the server says more
                spoken(ORIGINAL, 5431, CLIENT, port, RIGHT, at=begin, what=said + more)
                time.sleep(0.1)
                if answered(ORIGINAL, 5431, CLIENT, port) != bool(more):
                    raise Wrong("what the kernel of the copy says again counts as an answer, or what comes then does not")
        client_whole.heard()
        refused("are not held", "give", number, taps["copy"], COPY)
        refused("are not held", "home", number)
        for name in ("original", "another"):  # who has lost it, and who never had it
            with places[name]:
                spoken(ORIGINAL, 5431, CLIENT, port, WRONG)
        time.sleep(1)  # the original says it again too
        with places["copy"]:
            spoken(ORIGINAL, 5431, CLIENT, port, RIGHT)
            asks()
        time.sleep(0.1)
        if len(said := client_whole.heard()) != 2:
            raise Wrong("what the copy may say does not get through: its connection, and who has an address")
        if not any(frame[6:12].hex(":") == hardware(ORIGINAL) for frame in said):
            raise Wrong("what the copy says on the connection does not come from the original's hardware address")
        if frames := at_client.heard():
            raise Wrong(f"{len(frames)} frames have come to the client that are not the copy's, or carry a mark")
        if frames := at_original.heard():
            raise Wrong(f"{len(frames)} frames have come to the original that are not for it")
        whole.heard(), copy_whole.heard()
        with places["client"]:
            for code, whose in ((4, port), (4, port + 1), (1, port)):
                says(code, ORIGINAL, 5431, CLIENT, whose, RIGHT)
        time.sleep(0.1)
        if [len(copy_whole.heard()), len(whole.heard())] != [1, 2]:
            raise Wrong("that something was too long does not come to the copy if it was the copy's, and else to the original")
        with places["client"]:  # whether these come from the client the copy can tell, and nobody else
            for flags in (SYN, RST, SYN, ACK, FIN, SYN):
                spoken(CLIENT, port, ORIGINAL, 5431, RIGHT, flags=flags, at=heard + 5)
        time.sleep(0.1)
        if [len(copy_whole.heard()), len(whole.heard())] != [6, 0]:
            raise Wrong("a stray segment that begins a connection, or breaks one off, takes it from the copy")
        with places["copy"]:
            spoken(ORIGINAL, 5431, CLIENT, port, WRONG, heard=heard)
        with places["client"]:  # by the port of a connection that is over somebody begins another one
            for flags in (RST, SYN, ACK):
                spoken(CLIENT, port, ORIGINAL, 5431, RIGHT, flags=flags, at=heard)
        with places["copy"]:
            spoken(ORIGINAL, 5431, CLIENT, port, WRONG)
        time.sleep(0.1)
        if len(whole.heard()) != 2:
            raise Wrong("whoever begins a connection by the port of one that has left does not come to the original")
        if any(frame[38:46] == struct.pack("!II", 1, 1) for frame in at_client.heard()):  # which only `spoken` says
            raise Wrong("the copy speaks on a connection that is not the one it was given")
        cleave("guard", taps["another"])  # comes before what is there: it hears of what the fence lets nobody have
        cleave("hold", number + 2, taps["another"], f"10.8.0.4:1={CLIENT}:1")
        with places["another"]:
            spoken("10.8.0.4", 1, CLIENT, 1, RIGHT)
        if f"{number + 2} said while held, dropped" not in cleave("show"):
            raise Wrong("the valve does not come first at a tap")
    finally:
        for one in filter(None, (sock, served, door, made)):
            one.close()
        for one in (number, number + 2):
            subprocess.run([PROGRAM, "forget", str(one)], capture_output=True)


def no_sums(tap):
    """The kernel fills in the sum of each segment before it is handed to this device, as before a cable."""
    words = ctypes.create_string_buffer(struct.pack("II", 0x17, 0))  # ETHTOOL_STXCSUM
    with socket.socket() as any:
        fcntl.ioctl(any, 0x8946, struct.pack("16sP", tap.encode(), ctypes.addressof(words)))


def comes(sock, what, since):
    """How long after something else all of this has come."""
    sock.setblocking(True)
    sock.settimeout(10)
    some = b""
    while len(some) < len(what):
        some += sock.recv(1 << 16)
    check("there has come", some, what)
    return time.monotonic() - since


def soon(number, taps, places, given):
    """What is said while a connection is held is said again soon after. TCP alone would wait until some 6 or 8 s are over."""
    for tap in taps.values():
        no_sums(tap)
    with places["original"]:
        door = socket.create_server((ORIGINAL, 5429 + given))
    with places["client"]:
        sock = socket.create_connection((ORIGINAL, 5429 + given))
    served, _ = door.accept()
    ends = [sock, served]
    try:
        sock.sendall(b"hello"), served.sendall(b"hello")
        comes(sock, b"hello", 0), comes(served, b"hello", 0)
        time.sleep(0.1)  # and both have heard that it came
        cleave("hold", number, taps["original"], f"{ORIGINAL}:{5429 + given}={CLIENT}:{sock.getsockname()[1]}")
        if given:
            state = take(served)
            with places["copy"]:
                ends.append(set_up(state)[0])
        sock.sendall(b"are you there?"), ends[-1].sendall(b"are you?")
        time.sleep(4.5)
        cleave("give", number, taps["copy"], COPY) if given else cleave("home", number)
        begun = time.monotonic()
        took = {"machine": comes(ends[-1], b"are you there?", begun), "client": comes(sock, b"are you?", begun)}
        for who, seconds in took.items():
            if seconds > 1:
                raise Wrong(f"the {who} has to wait for {seconds:.1f} s after the connection is {'given' if given else 'home'}")
        return max(took.values())
    finally:
        for one in (*ends, door):
            one.close()
        subprocess.run([PROGRAM, "forget", str(number)], capture_output=True)


def many(cuts, at_once=16):
    """Runs them, some at a time, and gives what each came to."""
    ahead, running, results = list(cuts), {}, []
    while ahead or running:
        while ahead and len(running) < at_once:
            running[ahead.pop()] = 0
        for sides in SIDES.values():
            for side in sides:
                side.go()
        for one in [one for one, until in running.items() if time.monotonic() >= until]:
            try:
                running[one] = time.monotonic() + next(one)
            except (StopIteration, Wrong) as end:
                del running[one]
                results.append(end if isinstance(end, Wrong) else end.value)
    return results


def world(fenced=True):
    ip("link", "add", TAG, "type", "bridge")
    ip("link", "set", TAG, "up")
    taps, places = {}, {}
    everyone = {"client": CLIENT, "original": ORIGINAL, "copy": COPY}
    for name, address in everyone.items():
        others = [other for other in everyone.values() if other != address]
        taps[name], places[name] = machine(name, address, others)
    # The copy has the original's address too, where nobody asks for it.
    ip("-n", f"{TAG}-copy", "addr", "add", f"{ORIGINAL}/32", "dev", "lo")
    ip("-n", f"{TAG}-copy", "neigh", "del", ORIGINAL, "dev", "eth0")
    cleave("guard", taps["original"])
    if fenced:
        cleave("fence", taps["copy"])
    for tap in taps.values():  # and not a frame before the fence
        ip("link", "set", tap, "up")
    return taps, places


def main():
    seed = arguments.seed if arguments.seed is not None else random.randrange(1 << 32)
    random.seed(seed)
    first = 1_000_000 + os.getpid() % 1000 * 1000
    bad = False
    try:
        taps, places = world()
        begun = time.monotonic()
        results = many(cut(first + number, taps, places) for number in range(arguments.cuts))
        wrong = [one for one in results if isinstance(one, Wrong)]
        print(
            f"{arguments.cuts} cuts, {sum(set(results) - set(wrong)) / 1e6:.0f} MB, {time.monotonic() - begun:.0f} s: "
            + (f"{len(wrong)} wrong (seed {seed}), such as: {wrong[0]}" if wrong else "every byte once, from the right half")
        )
        bad |= bool(wrong)
        try:
            manners(first - 3, taps, places)
            print("nobody speaks out of turn, and what is not of a connection comes by")
        except Wrong as wrong:
            print(f"wrong: {wrong}")
            bad = True
        try:
            waited = [soon(first - 5 - given, taps, places, given) for given in (False, True)]
            print(f"what was said meanwhile is said again after {', '.join(f'{one:.2f}' for one in waited)} s")
        except Wrong as wrong:
            print(f"wrong: {wrong}")
            bad = True
        first += arguments.cuts
        results = many(late(first + number, taps, places) for number in range(60))
        wrong = [one for one in results if isinstance(one, Wrong)]
        by = {who: results.count(who) for who in ("original", "copy")}
        print(f"60 decided as the time runs out: {by['copy']} go on with the copy and {by['original']} with the original" + (f", {len(wrong)} wrong, such as: {wrong[0]}" if wrong else ""))
        bad |= bool(wrong) or not all(by.values())
        for leave_out in ("the hold", "the fence"):
            if leave_out == "the fence":
                tidy()
                taps, places = world(fenced=False)
            first += arguments.cuts
            results = many(cut(first + number, taps, places, leave_out) for number in range(10))
            wrong = [one for one in results if isinstance(one, Wrong)]
            print(f"10 without {leave_out}: {len(wrong)} wrong" + (f", such as: {wrong[0]}" if wrong else ""))
            bad |= len(wrong) < 10
    finally:
        tidy()
    sys.exit(bad)


main()
