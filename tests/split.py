#!/usr/bin/env python3
"""`cleave split` and `cleave drain`, all of them, with real connections and without Virtax.

A set of namespaces plays the machine, and a server runs in it that holds something for each of its clients: a sum
of all numbers that this client has ever sent. Memory cannot be copied here. But when the played `vx` makes a copy,
the server's own state and that of its connections, as the kernel has it, are taken at the capture and set up in
other namespaces: so there are two of it, each with every client, as there are with Virtax.

The clients send number after number, and each checks every byte of every answer. From the wrong half, or from both,
or from one that has lost or heard twice even one number, the answers do not fit.

    sudo tests/split.py [PROGRAM [WORLD...]]        WORLD*20 is twenty times the same, for what happens now and then
    tests/split.py serve WHO            only the server, for lab/, where there is a Virtax
    tests/split.py crowd ADDRESS[:PORT] MANY SECONDS [LATER [LEFT]]
                                        only the clients, and what they got; LATER more come after a while. With LEFT
                                        only so many of the first are served at the end, and the others hear nothing

Every world is one thing that may happen, and they run at the same time.
"""

import collections, concurrent.futures, contextlib, ctypes, fcntl, glob, json, os, pickle, random, re, resource, select, selectors, shutil, signal, socket, struct, subprocess, sys, tempfile
import threading, time, types, uuid

HERE = os.path.dirname(os.path.realpath(__file__))
sys.path.insert(0, HERE)
from repair import RECEIVED, set_up, take

ME = os.path.realpath(__file__)
ORIGINAL, OUTSIDE, PORT = "10.9.0.2", "10.9.0.1", 7000
OTHER, DATA = "10.9.0.100", 7432  # another machine of the cluster, and what it serves
DOOR = ("10.7.0.1", 20000)  # the public address, and the original's public port
JOURNALS = "/var/lib/cleave"


# --- the server, which is the first process of its machine


def answer(who, number, total):
    """Says by whom it is, and is long enough that some of it is always on its way."""
    return b"%d %s %d " % (number, who, total) + b"%x" % (total * 0x9E3779B97F4A7C15) * (number % 97) + b"\n"


class Server:
    def __init__(self, who, come=()):
        self.who, self.all, self.asleep = who, {}, False
        self.select = selectors.DefaultSelector()
        self.left, self.data, self.beside = [], None, None
        come, data, beside, begun = come or ((), None, None, None)
        for state, number, total, heard, unsaid, work in come:
            sock, unsent = set_up(state)
            self.keep(sock, [number, total, heard, unsent + unsaid, work])
        if data:  # it goes on with that one as well
            state, heard, unsaid, asked = data
            sock, unsent = set_up(state)
            names = {"%s:%s" % one.getpeername(): one for one in self.all}
            self.has_data(sock, heard, unsent + unsaid, [(names.get(name), *more) for name, *more in asked])
            if beside:
                sock, unsent = set_up(beside)
                self.has_beside(sock)
                sock.sendall(unsent)
        elif os.path.exists(f"{PLAY}/data"):
            self.connects()
        if begun:
            self.begins(*begun)
        self.door = socket.create_server(("0.0.0.0", PORT), backlog=4096)  # or else 2,000 busy clients keep new ones out
        self.select.register(self.door, 1, "door")
        self.other = socket.create_server(("0.0.0.0", PORT + 1), backlog=64)  # who comes by this one is not divided
        self.select.register(self.other, 1, "door")
        self.log("serves", os.getpid())

    def log(self, *what):
        with open(f"{PLAY}/log-{self.who.decode()}", "a") as log:
            print(*what, file=log)

    def keep(self, sock, state):
        sock.setblocking(False)
        self.all[sock] = state
        self.select.register(sock, 3 if state[3] else 1, "client")

    def connects(self):
        """It has all that it knows from another machine, and one connection to that: always by the same port. Perhaps it
        has a second one beside it, to another door there, and by the same port as well."""
        with open(f"{PLAY}/data") as file:
            port, *more = map(int, file.read().split())
        socks = []
        for door in (DATA, *more):
            socks.append(sock := socket.socket())
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            sock.bind(("", port))
            sock.settimeout(30)
            sock.connect((OTHER, door))
        self.has_data(socks[0], b"", b"", [])
        for sock in socks[1:]:
            self.has_beside(sock)

    def has_beside(self, sock):
        sock.setblocking(False)  # or Python waits for something to read where there is nothing, when its state is taken
        self.beside = sock
        self.select.register(sock, 1, "beside")

    def begins(self, to, own=None):
        """It connects to somebody, and does everything else until he answers."""
        sock = socket.socket()
        sock.setblocking(False)
        if own:
            sock.bind(own)
        sock.connect_ex(to)
        self.log("begins", *sock.getsockname())
        self.select.register(sock, 2, "begun")
        return sock.getsockname()

    def hears_begun(self, sock, events):
        """Once he does it says something, and he says something."""
        try:
            if error := sock.getsockopt(socket.SOL_SOCKET, socket.SO_ERROR):
                raise OSError(error, os.strerror(error))
            if events & 2:
                sock.sendall(b"begun 1 1\n")
                self.select.modify(sock, 1, "begun")
            elif not sock.recv(100):
                raise OSError(0, "end")
            else:
                self.log("begun", "answered")
        except OSError as error:
            self.log("begun", error.strerror)
            self.select.unregister(sock)
            sock.close()

    def has_data(self, sock, heard, unsaid, asked):
        sock.setblocking(False)
        self.data = types.SimpleNamespace(sock=sock, heard=heard, unsaid=unsaid, asked=asked)
        self.select.register(sock, 3 if unsaid else 1, "data")

    def hears_data(self, events):
        data = self.data
        try:
            if events & 1:
                got = data.sock.recv(1 << 16)
                if not got:
                    raise OSError("end")
                *lines, data.heard = (data.heard + got).split(b"\n")
                for _ in lines:
                    sock, *what = data.asked.pop(0)
                    if sock in self.all:
                        self.all[sock][3] += answer(self.who, *what)
                        self.select.modify(sock, 3, "client")
            if data.unsaid:
                data.unsaid = data.unsaid[data.sock.send(data.unsaid) :]
            self.select.modify(data.sock, 3 if data.unsaid else 1, "data")
        except BlockingIOError:
            pass
        except OSError as error:
            self.log("lost", error)
            self.select.unregister(data.sock)
            self.data = None

    def hears_beside(self):
        """Whatever it hears there it says again."""
        try:
            got = self.beside.recv(100)
            self.beside.sendall(got)
        except OSError:
            got = b""
        if not got:
            self.select.unregister(self.beside)
            self.beside = None

    def let_in(self, door):
        """All who wait there: if it were one each time, a thousand busy clients would keep the last ones out for long."""
        door.setblocking(False)
        while True:
            try:
                self.keep(door.accept()[0], [0, 0, b"", b"", []])
            except BlockingIOError:
                return

    def orders(self):
        """What the test wants of it."""
        for order in glob.glob(f"{PLAY}/order-{self.who.decode()}-*"):
            what = order.rsplit("-", 1)[1]
            if what == "point":  # everything as it is now, and who waits at the door is in it as well
                begun = None
                # And what it has just begun, if everybody is held: before that everything goes on meanwhile.
                if os.path.exists(f"{PLAY}/begins") and all_are_held():
                    address, door = open(f"{PLAY}/begins").read().split()
                    begun = (address, int(door)), self.begins((address, int(door)))
                while not self.asleep and select.select([self.door], [], [], 0)[0]:
                    self.keep(self.door.accept()[0], [0, 0, b"", b"", []])
                state = [(take(sock), *state) for sock, state in self.all.items()]
                data = self.data
                if data:
                    asked = [("%s:%s" % sock.getpeername() if sock in self.all else None, *more) for sock, *more in data.asked]
                    data = take(data.sock), data.heard, data.unsaid, asked
                with open(f"{PLAY}/point.new", "wb") as file:
                    pickle.dump((state, data, self.beside and take(self.beside), begun), file)
                os.rename(f"{PLAY}/point.new", f"{PLAY}/point")
            elif what == "sleep":
                self.asleep = True
                self.select.unregister(self.door)
            elif what == "wake":
                self.asleep = False
                self.select.register(self.door, 1, "door")
            elif what == "ask":  # it is a client itself, of somebody who takes his time
                self.asks = socket.create_connection((OUTSIDE, 7500))
                self.asks.sendall(b"what?")
                self.select.register(self.asks, 1, "asks")
            elif what == "over":  # what it has begun itself
                [begun] = [key.fileobj for key in self.select.get_map().values() if key.data == "begun"]
                self.select.unregister(begun)
                begun.close()
            elif what == "hangup":
                self.asks.close()
            elif what == "data":
                self.connects()
            elif what == "write":
                self.file = open(f"{PLAY}/file", "w")
            elif what == "add":
                self.file = open(f"{PLAY}/file", "a")
            elif what == "save":
                self.save()
            elif what == "note":
                self.notes = open(f"{JOURNALS}/notes", "a")
                print(self.who.decode(), file=self.notes, flush=True)
            elif what == "end":  # the connection of somebody who has never asked anything
                self.over(next(sock for sock, state in self.all.items() if not state[0]), "it is told to")
            elif what == "map":  # it writes a file by way of its memory, and has closed it
                libc = ctypes.CDLL(None, use_errno=True)
                libc.mmap.restype, libc.mmap.argtypes = ctypes.c_void_p, [ctypes.c_void_p, ctypes.c_size_t, *[ctypes.c_int] * 3, ctypes.c_long]
                with open(f"{PLAY}/store", "w+b") as file:
                    file.truncate(4096)
                    self.store = libc.mmap(None, 4096, 3, 1, file.fileno(), 0)
                self.unmap = lambda: libc.munmap(ctypes.c_void_p(self.store), ctypes.c_size_t(4096))
            elif what == "unmap":
                self.unmap()
            elif what == "child" and not os.fork():  # it has all clients as well, and a file that only it writes
                with open(f"{PLAY}/of-the-child", "w"):
                    while os.path.exists(order) or os.path.exists(f"{PLAY}/of-the-child"):
                        time.sleep(0.01)
                os._exit(0)
            os.unlink(order)

    def save(self):
        """It writes a file on its own disk, and has closed it at once."""
        with open(f"{JOURNALS}/saved", "w") as file:
            file.write(self.who.decode())

    def go(self):
        if self.who != b"original" and os.path.exists(f"{PLAY}/wakes-slowly"):
            time.sleep(3.5)  # its memory comes from the disk
            self.log("awake", time.monotonic())
        while True:
            self.orders()
            self.work()
            if self.who == b"original" and os.path.exists(f"{PLAY}/saves"):
                self.save()
            for key, events in self.select.select(0.005):
                if key.data == "asks":
                    self.log("heard", key.fileobj.recv(100))
                    self.select.unregister(key.fileobj)
                    continue
                if key.data == "data":
                    self.hears_data(events)
                    continue
                if key.data == "beside":
                    self.hears_beside()
                    continue
                if key.data == "begun":
                    self.hears_begun(key.fileobj, events)
                    continue
                if key.data == "door":
                    self.let_in(key.fileobj)
                    continue
                try:
                    self.serve(key.fileobj, self.all[key.fileobj], events)
                except OSError as error:
                    self.over(key.fileobj, error.strerror)

    def serve(self, sock, state, events):
        if events & 1:
            data = sock.recv(1 << 16)
            if not data:
                return self.over(sock, "end")
            *lines, state[2] = (state[2] + data).split(b"\n")
            for line in lines:
                state[0] += 1
                state[1] += int(line)
                if self.data:
                    self.data.asked.append((sock, state[0], state[1]))
                    self.data.unsaid += b"%s:%d %d %d\n" % (sock.getpeername()[0].encode(), sock.getpeername()[1], state[0], state[1])
                    self.select.modify(self.data.sock, 3, "data")
                elif state[4] or os.path.exists(f"{PLAY}/works"):
                    took = float(open(f"{PLAY}/works").read()) if os.path.exists(f"{PLAY}/works") else 0
                    state[4].append((time.monotonic() + took, "%s:%s" % sock.getpeername(), state[0], state[1]))
                else:
                    state[3] += answer(self.who, state[0], state[1])
        if state[3]:
            try:
                state[3] = state[3][sock.send(state[3]) :]
            except BlockingIOError:
                pass
        self.select.modify(sock, 3 if state[3] else 1, "client")

    def tells(self, *what):
        """It is done, and only now it connects to the other machine, to say so there."""
        try:
            with socket.create_connection((OTHER, DATA), timeout=60) as there:
                there.sendall(b"%s %d %d\n" % (what[0].encode(), *what[1:]))
                self.log("told", there.recv(10))
        except OSError as error:
            self.log("told", error)

    def work(self):
        """What takes a while changes something on another machine, and is answered then. If the client has gone meanwhile
        it is done as well. Not while everybody is held: a copy of a machine has what its threads have begun, this one not."""
        if self.who == b"original" and os.path.exists(f"{PLAY}/tells") and all_are_held() and not os.path.exists(f"{PLAY}/point"):
            return
        for sock, work in [(None, self.left), *((sock, state[4]) for sock, state in self.all.items())]:
            while work and work[0][0] <= time.monotonic():  # one after the other, as they were asked for
                one = work.pop(0)
                if os.path.exists(f"{PLAY}/tells"):
                    threading.Thread(target=self.tells, args=one[1:], daemon=True).start()
                with open(f"{PLAY}/done", "a") as done:
                    print(*one[1:], file=done)
                if sock:
                    self.all[sock][3] += answer(self.who, *one[2:])
                    self.select.modify(sock, 3, "client")

    def over(self, sock, why):
        try:
            peer = "%s:%s" % sock.getpeername()
        except OSError:
            peer = "?"
        self.log("over", peer, why)
        self.select.unregister(sock)
        self.left += self.all[sock][4]
        del self.all[sock]
        sock.close()


def run(*words, check=True, **more):
    done = subprocess.run([str(word) for word in words], capture_output=True, text=True, **more)
    if check and done.returncode:
        raise RuntimeError(f"{' '.join(map(str, words))}: {done.stdout}{done.stderr}")
    return done.stdout.strip()


def all_are_held():
    """Everything is made ready once the machine keeps its address, and then it is asked again whom it has."""
    if not os.path.exists(f"{PLAY}/calls"):
        return False
    with open(f"{PLAY}/calls") as calls:
        asked = [line for line in calls if re.search(" clients (keep|choose|again) ", line)]
    return bool(asked) and " clients keep " not in asked[-1]


def hardware(address):
    return "02:00:" + ":".join(f"{int(part):02x}" for part in address.split("."))


def machine(id, address, point=None):
    """The first process of a machine or of a copy, in namespaces of its own."""
    run("ip", "link", "set", "lo", "up")
    run("mount", "-t", "sysfs", "none", "/sys")
    disk, come = f"{PLAY}/disk-{id}", ()  # it is still there when the machine starts again
    if point or os.path.exists(f"{PLAY}/new-disk"):
        shutil.rmtree(disk, ignore_errors=True)
    os.makedirs(disk, exist_ok=True)
    run("mount", "--bind", disk, JOURNALS)
    if point:  # a copy has the disk, the addresses of the loopback, and only later its own
        run("cp", "-a", f"{PLAY}/disk/.", JOURNALS)
        for mark in glob.glob(f"{JOURNALS}/split-*/mark"):  # a disk that is really copied has nothing on it that is newer
            os.utime(mark)
        for own in open(f"{PLAY}/loopback").read().split():
            run("ip", "addr", "add", own, "dev", "lo")
        for way in open(f"{PLAY}/ways").read().splitlines():
            run("ip", "route", "add", *way.split(), "dev", "lo")
        come = pickle.load(open(point, "rb"))
    with open(f"{PLAY}/boot-{id}", "w") as file:  # each start of a kernel has a number of its own, and a copy has the original's
        file.write(open(f"{PLAY}/boot").read() if point else f"{uuid.uuid4()}\n")
    run("mount", "--bind", f"{PLAY}/boot-{id}", "/proc/sys/kernel/random/boot_id")
    open(f"{PLAY}/up-{id}", "w").close()  # only now somebody finds here what a machine has
    while not os.path.exists("/sys/class/net/eth0") or not os.path.exists(f"{PLAY}/runs-{id}"):
        time.sleep(0.005)
    run("ip", "link", "set", "eth0", "address", hardware(address), "up")
    # A copy that has started again has only its own.
    run("ip", "addr", "add", f"{ORIGINAL if point or id == 'mch_0' else address}/24", "dev", "eth0")
    if point:  # what the original's kernel had been told the copy's knows as well
        with open(f"{PLAY}/told-the-kernel") as file:
            free, is_hushed = file.read().split("\n")
        with open(KEPT_FREE, "w") as file:
            file.write(free + "\n")
        if is_hushed:
            last = max(glob.glob(f"{JOURNALS}/split-*/keeps"))
            run(CLEAVE, "clients", "keep", ORIGINAL, os.path.dirname(last))
    run("ip", "route", "add", "default", "via", OUTSIDE)
    while not point and os.path.exists(f"{PLAY}/serves-late"):
        time.sleep(0.01)
    if id == "mch_0":
        with open(f"{PLAY}/runs", "w") as file:  # what is new is there before it runs
            file.write(version())
    server = Server(running().encode() if id == "mch_0" else id.encode(), come)
    if point:  # it wakes as the original, and then its init gives it its own address, as Virtax's does

        def renamed():
            run("ip", "addr", "flush", "dev", "eth0")
            if os.path.exists(f"{PLAY}/begins-between"):  # its server has no way to anybody by the card just now
                other, door = open(f"{PLAY}/begins-between").read().split()
                server.begins((other, int(door)))
            run("ip", "addr", "add", f"{address}/24", "dev", "eth0")
            if os.path.exists(f"{PLAY}/begins-double"):  # by the port of one that it has had for long, but by its own address
                other, door, port = open(f"{PLAY}/begins-double").read().split()
                server.log("kept free:", open(KEPT_FREE).read().strip())
                server.begins((other, int(door)), (address, int(port)))
            run("ip", "route", "add", "default", "via", OUTSIDE)

        def is_renamed():
            try:
                renamed()
            except RuntimeError:
                # It may be removed in that very moment, and its card goes first.
                if "eth0" in dict(map(reversed, socket.if_nameindex())):
                    raise

        threading.Timer(0.05, is_renamed).start()
    server.go()


# --- what the played vx wants of the machines


def pid(id):
    return open(f"{PLAY}/pid-{id}").read()


def inside(id, *words):
    return ["nsenter", "--target", pid(id), "--mount", "--net", "--pid", "--", *words]


KEPT_FREE = "/proc/sys/net/ipv4/ip_local_reserved_ports"


def kept_free(id):
    """The ports that nobody in it gets who does not ask for one."""
    return run(*inside(id, "cat", KEPT_FREE))


def hushes(id):
    """Whether a copy of it would be born silent."""
    return " hush " in run(*inside(id, "tc", "filter", "show", "dev", "eth0", "egress"), check=False)


def is_up(tap, what, since):
    """Whether one of the valve's programs is on this tap since then."""
    pin = f"/sys/fs/bpf/cleave/{tap}-{what}"
    return os.path.exists(pin) and os.stat(pin).st_mtime > since - 0.1


def start(id, address, *point, is_elsewhere=False):
    tap, at = run(CLEAVE, "tap", id), elsewhere() if is_elsewhere else []
    words = ["unshare", "--net", "--mount", "--pid", "--fork", "--kill-child", "--mount-proc", "--propagation", "private"]
    with open(f"{PLAY}/said-{id}", "w") as said:
        outer = subprocess.Popen([*words, ME, "machine", id, address, *point], stdout=said, stderr=said, start_new_session=True)
    while not (first := run("pgrep", "-P", outer.pid, check=False)):
        time.sleep(0.005)
    with open(f"{PLAY}/pid-{id}", "w") as file:
        file.write(first)
    for _ in range(400):  # until it has a network of its own
        if os.path.exists(f"/proc/{first}/ns/net") and os.stat(f"/proc/{first}/ns/net").st_ino != os.stat("/proc/self/ns/net").st_ino:
            break
        time.sleep(0.005)
    # Its tap is there before it runs, and with Virtax there is time enough for a fence, or for the valve of an original
    # that starts again. How much of it there is here, where all worlds have a few processors together, says nothing: so
    # it runs once that is up. But a test may want that a copy speaks before anybody knows of its tap.
    name, since = tap, time.time()
    if early := point and not is_elsewhere and os.path.exists(f"{PLAY}/speaks-early"):
        os.unlink(f"{PLAY}/speaks-early")
        name = "early"
    # A number that no card has had yet, for it keeps that when it comes here from there.
    number = ["index", 100000 + os.getpid()] if is_elsewhere else []
    run(*at, "ip", "link", "add", name, *number, "type", "veth", "peer", "name", "eth0", "netns", first)
    silent = json.load(open(f"{PLAY}/state"))["machine"][id].get("egress") == {"silent": True}
    plug(name, tap, address, *at, silent=silent)
    is_elsewhere_now()
    if point:  # Virtax tells everybody where a machine is. This one would not answer the original, whose address it has as well
        run(*inside("mch_0", "ip", "neigh", "replace", address, "lladdr", hardware(address), "dev", "eth0"), check=False)
    if point and not is_elsewhere:  # there nobody can put a fence around it
        early or wait(lambda: is_up(tap, "copy_out", since), 5)
    elif journals() and not is_elsewhere:
        wait(lambda: is_up(tap, "original_out", since), 3)
    open(f"{PLAY}/runs-{id}", "w").close()
    if early:
        wait(lambda: open(f"/sys/class/net/{name}/statistics/rx_packets").read() != "0\n")
        run("ip", "link", "set", name, "name", tap)


def plug(name, tap, address, *there, silent=False):
    """Connects a machine to the network. Virtax lets none speak by another address than its own, and one that is silent not
    at all."""
    chain = f"add table netdev {tap}; add chain netdev {tap} says {{ type filter hook ingress device {name} priority 0; }}"
    chain += f"; add rule netdev {tap} says ip saddr != {address} drop"
    if silent:
        chain += f"; add chain netdev {tap} silent {{ type filter hook ingress device {name} priority -1; }}; add rule netdev {tap} silent ip version 4 drop"
    run(*there, "nft", chain)
    run(*there, "ip", "link", "set", name, "master", "wire", "up")


# What `ethtool -K between tx off` does.
WITH_SUMS = """
import array, fcntl, socket, struct
value = array.array("B", struct.pack("II", 0x17, 0))
fcntl.ioctl(socket.socket(), 0x8946, struct.pack("16sP", b"between", value.buffer_info()[0]))
"""


def elsewhere():
    """How to run something on the other worker, which is made when it is needed."""
    there = f"{PLAY}/elsewhere"
    if not os.path.exists(there):
        words = ["unshare", "--net", "--mount", "--propagation", "private", "sleep", "infinity"]
        other = subprocess.Popen(words, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        wait(lambda: os.stat(f"/proc/{other.pid}/ns/net").st_ino != os.stat("/proc/self/ns/net").st_ino)
        wait(lambda: open(f"/proc/{other.pid}/comm").read() == "sleep\n")
        run("ip", "link", "add", "between", "type", "veth", "peer", "name", "between", "netns", other.pid)
        run("ip", "link", "set", "between", "master", "wire", "up")
        at = ["nsenter", "--target", other.pid, "--net", "--mount"]
        for kind, where in (("sysfs", "/sys"), ("bpf", "/sys/fs/bpf"), ("tmpfs", JOURNALS)):
            run(*at, "mount", "-t", kind, "none", where)
        for words in (["link", "add", "wire", "type", "bridge"], ["addr", "add", "10.5.0.1/24", "dev", "wire"], ["link", "set", "wire", "up"], ["link", "set", "between", "master", "wire", "up"]):
            run(*at, "ip", *words)
        for who in ([], at):  # and, as with a card, every sum is on the wire
            run(*who, sys.executable, "-c", WITH_SUMS)
        with open(there, "w") as file:
            file.write(str(other.pid))
    return ["nsenter", "--target", open(there).read(), "--net", "--mount"]


def move(id, back=False):
    """To another worker: its card goes there, and nothing of it is left here. Or back again."""
    tap, other, since = run(CLEAVE, "tap", id), elsewhere(), time.time()
    with open(f"{PLAY}/moved", "w") as moved:
        print(time.monotonic(), file=moved)
    run(*other * back, "ip", "link", "set", tap, "netns", os.getpid() if back else other[2])
    if back and id == "mch_0" and journals():  # it goes on there once all is ready for it
        wait(lambda: is_up(tap, "original_out", since), 3)
    address = json.load(open(f"{PLAY}/state"))["machine"][id]["address"]
    plug(tap, tap, address, *other * (not back))
    is_elsewhere_now()


def is_elsewhere_now():
    """Nobody goes on looking for a machine where it was, or where another one was that had its address. Virtax knows where
    each of them is, and a bridge only where it has last heard somebody."""
    if os.path.exists(f"{PLAY}/elsewhere"):
        for who in ([], elsewhere()):
            run(*who, "ip", "link", "set", "between", "type", "bridge_slave", "fdb_flush")


def play(what, id, *words):
    match what:
        case "move":
            move(id, back=words == ("worker-0",))
        case "exec":
            if " take " in f" {' '.join(words)} " and os.path.exists(f"{PLAY}/does-not-take"):
                if not (only := open(f"{PLAY}/does-not-take").read()):
                    sys.exit("Error: it does not, as the test wants it to")
                if only in words:
                    sys.exit("error: the machine's worker, or init in the machine, does not answer")
            if " go-far " in f" {' '.join(words)} " and os.path.exists(f"{PLAY}/told-slowly"):
                time.sleep(0.4)
            if " go-far " in f" {' '.join(words)} " and os.path.exists(f"{PLAY}/told-too-slowly"):
                os.unlink(f"{PLAY}/told-too-slowly")
                time.sleep(6)
            if " rest " in f" {' '.join(words)} " and os.path.exists(f"{PLAY}/rests-slowly"):
                os.unlink(f"{PLAY}/rests-slowly")
                time.sleep(1.5)
            if not os.path.exists(f"{PLAY}/up-{id}"):
                sys.exit("error: the machine does not answer yet")
            with open(os.environ["PLAY_INPUT"], "rb") as given:
                sys.exit(subprocess.run(inside(id, *words), stdin=given).returncode)
        case "capture":
            order(id, "point")
            run("rm", "-rf", f"{PLAY}/disk")
            shutil.copytree(f"/proc/{pid(id)}/root{JOURNALS}", f"{PLAY}/disk")
            shutil.copyfile(f"{PLAY}/boot-{id}", f"{PLAY}/boot")
            own = json.loads(run(*inside(id, "ip", "-j", "-4", "addr", "show", "lo")))[0]["addr_info"]
            with open(f"{PLAY}/loopback", "w") as file:
                file.write(" ".join(f"{one['local']}/{one['prefixlen']}" for one in own if one["local"] != "127.0.0.1"))
            with open(f"{PLAY}/ways", "w") as file:
                file.write(run(*inside(id, "ip", "route", "show", "dev", "lo")))
            with open(f"{PLAY}/told-the-kernel", "w") as file:
                file.write(kept_free(id) + "\n" + "hush" * hushes(id))
        case "create":  # it is told that there will be a machine, and then there is one
            if not os.fork():
                os.setsid()
                for one in range(3):  # or whoever ordered it would wait for the end of what it says
                    os.dup2(os.open(os.devnull, os.O_RDWR), one)
                time.sleep(0.2)
                start(id, words[0], f"{PLAY}/point", is_elsewhere=words[1] == "worker-1")
                os._exit(0)
        case "start" if not os.fork():
            os.setsid()
            for one in range(3):
                os.dup2(os.open(os.devnull, os.O_RDWR), one)
            start(id, words[0], is_elsewhere=len(words) > 1)
            os._exit(0)
        case "open":
            tap = run(CLEAVE, "tap", id)
            wait(lambda: subprocess.run(["nft", "delete", "chain", "netdev", tap, "silent"], capture_output=True).returncode == 0)
            if os.path.exists(f"{PLAY}/another-tap"):
                run("ip", "link", "set", tap, "down")
                run("ip", "link", "set", tap, "name", "was-it")
                run("ip", "link", "set", "was-it", "up")
                run("ip", "link", "add", tap, "type", "dummy")
        case "leads":  # a public port, at the ingress node: this is what Virtax's own program does there
            leads(id, *words)
        case "pause" | "resume":
            os.kill(int(pid(id)), signal.SIGSTOP if what == "pause" else signal.SIGCONT)
        case "stop" if id.startswith("mch_"):  # a copy is switched off, before its server could say anything
            stop(id, at_once=id not in ("mch_0", "mch_other"))
        case "remove" if id.startswith("mch_"):
            stop(id, at_once=True)


def stop(id, at_once=False):
    """At once: as if its power was gone. It says nothing any more, not even that what it had is over."""
    at_once and unplug(id)
    try:
        os.kill(int(pid(id)), signal.SIGKILL)
    except (OSError, ValueError):
        pass
    for what in "runs", "up":
        if os.path.exists(f"{PLAY}/{what}-{id}"):
            os.unlink(f"{PLAY}/{what}-{id}")
    unplug(id)  # connections that nobody holds any more would keep its network for minutes


def unplug(id):
    tap = run(CLEAVE, "tap", id)
    run("ip", "link", "del", tap, check=False)
    if os.path.exists(f"{PLAY}/elsewhere"):
        run(*elsewhere(), "ip", "link", "del", tap, check=False)


def leads(id, port=None, to=None, is_told=False):
    late = f"{PLAY}/late-at-the-edge"
    if to and os.path.exists(late) and not is_told:  # until then nobody is led, or to where somebody else was before
        with open(late) as file:
            seconds, *before = file.read().split()
        os.remove(late)
        leads(id, port, *before, is_told=True)
        if not os.fork():
            os.setsid()
            for one in range(3):  # or whoever ordered it would wait for that
                os.dup2(os.open(os.devnull, os.O_RDWR), one)
            time.sleep(float(seconds))
            leads(id, port, to, is_told=True)
            os._exit(0)
        return
    there = ["nsenter", "--target", open(f"{PLAY}/edge").read(), "--net", "--"]
    # For Virtax it is one and the same whether it is known and whether it is done. So it is not known before it is done.
    if os.path.exists(f"{PLAY}/public/{id}"):
        os.unlink(f"{PLAY}/public/{id}")
    run(*there, "nft", f"add table ip {id}; delete table ip {id}")
    if to:  # Virtax looks at each packet alone, whatever has come before it
        address, own = to.split(":")
        comes = f"chain comes {{ type filter hook prerouting priority -300; ip daddr {DOOR[0]} tcp dport {port} ip daddr set {address} tcp dport set {own}; }}"
        goes = f"chain goes {{ type filter hook postrouting priority 300; ip saddr {address} tcp sport {own} ip saddr set {DOOR[0]} tcp sport set {port}; }}"
        run(*there, "nft", f"table ip {id} {{ {comes}; {goes}; }}")
        with open(f"{PLAY}/public/{id}", "w") as file:
            file.write(f"{DOOR[0]}:{port} {to}")


def version():
    """Who serves in the machine once it starts: the original, until there is something new."""
    return open(f"{PLAY}/version").read().strip() if os.path.exists(f"{PLAY}/version") else "original"


def running():
    return open(f"{PLAY}/runs").read()


def order(id, what):
    who = running() if id == "mch_0" else id
    name = f"{PLAY}/order-{who}-{what}"
    open(name, "w").close()
    while os.path.exists(name):
        time.sleep(0.002)


# --- the clients, outside


class Client:
    wide = b""  # as many zeros before each number, which make what they send longer
    most = 8  # so many numbers are sent before the first is answered
    every = 0.0  # and if it is not as fast as they can: the next ones so many seconds later

    def __init__(self, all, address=ORIGINAL, port=PORT, source=None, own=0):
        # Asked again after 1, 3, 7 and 15 seconds: with many worlds at a time it takes ten until everybody is let go.
        self.begun = time.time()
        self.sock = socket.create_connection((address, port), timeout=30, source_address=(source or "", own))
        self.met = time.time()
        self.sock.setblocking(False)
        self.name = "%s:%s" % self.sock.getsockname()
        self.sent, self.total, self.ahead, self.got = 0, 0, [], b""
        self.answers, self.by, self.over, self.wrong, self.longest, self.when = 0, b"", None, None, 0.0, None
        self.last = time.monotonic()
        self.unsaid, self.leaves, self.next = b"", False, time.monotonic() + random.random() * self.every
        all.append(self)

    def go(self):
        if self.leaves:
            self.sock.close()
            self.over = "it left"
            return
        try:
            while len(self.ahead) < self.most and not self.unsaid and (not self.every or self.next <= time.monotonic()):
                for _ in range(self.most - len(self.ahead) if self.every else 1):
                    number = random.randrange(1 << 30)
                    self.sent, self.total = self.sent + 1, self.total + number
                    self.ahead.append((self.sent, self.total))
                    self.unsaid += self.wide + b"%d\n" % number
                self.next = time.monotonic() + self.every
            if self.unsaid:
                self.unsaid = self.unsaid[self.sock.send(self.unsaid) :]
        except BlockingIOError:
            pass
        except OSError as error:
            self.over = error.strerror
            return
        try:
            data = self.sock.recv(1 << 18)
        except BlockingIOError:
            return
        except OSError as error:
            self.over = error.strerror
            return
        if not data:
            self.over = "end"
        self.got += data
        *lines, self.got = self.got.split(b"\n")
        for line in lines:
            by = line.split(b" ", 2)[1]
            number, total = self.ahead.pop(0)
            if line + b"\n" != answer(by, number, total):
                self.wrong = self.wrong or f"{line[:60]!r}, not number {number} with {total}"
            now = time.monotonic()
            if now - self.last > self.longest:
                self.longest, self.when = now - self.last, time.time()
            self.last, self.answers, self.by = now, self.answers + 1, by


class Clients(threading.Thread):
    def __init__(self, many, address=ORIGINAL, port=PORT, source=None, own=0):
        super().__init__(daemon=True)
        self.all, self.pause = [], threading.Event()
        for _ in range(many):
            Client(self.all, address, port, source, own)
        self.start()

    def run(self):
        while True:
            for one in [] if self.pause.is_set() else list(self.all):
                if not one.over:
                    one.go()
            time.sleep(0.002)

    def by(self):
        """Who serves them by now, from answers that they get from here on."""
        before = {one: one.answers for one in self.all if not one.over}
        until = time.monotonic() + 10
        while any(one.answers < before[one] + 10 and not one.over for one in before) and time.monotonic() < until:
            time.sleep(0.01)
        return {one.name: "over" if one.over else one.by.decode() if one.answers >= before[one] + 10 else "nobody" for one in before}

    def wrong(self):
        return [f"{one.name}: {one.wrong or one.over}" for one in self.all if one.wrong or one.over]


class Comers(threading.Thread):
    """One after the other comes from outside, asks something and leaves, for as long as this goes on."""

    def __init__(self, come, patience=30):
        super().__init__(daemon=True)
        self.patience, self.slow = patience, []
        self.come, self.all, self.wrong, self.longest, self.slowest, self.is_over = come, [], [], 0.0, "", False
        self.since = self.begun = time.monotonic()
        self.start()

    def run(self):
        self.come.out_there(self.go)

    def go(self):
        while not self.is_over:
            self.begun = begun = time.monotonic()
            try:
                name = "nobody"
                with socket.create_connection(DOOR, timeout=self.patience) as sock:
                    name = "%s:%s" % sock.getsockname()
                    sock.sendall(b"7\n")
                    line = sock.makefile("rb").readline()
                by = line.split(b" ", 2)[1]
                if line != answer(by, 1, 7):
                    self.wrong.append(f"{line[:60]!r} after {len(self.all)}")
                self.all.append(by.decode())
            except (OSError, IndexError) as error:
                self.wrong.append(f"{error!r} after {len(self.all)}, by then {self.all[-1:]}")
            if time.monotonic() - begun > 0.5:
                self.slow.append(f"{time.monotonic() - begun:.1f} s at {begun - self.since:.1f} s")
            if time.monotonic() - begun > self.longest:
                self.longest, self.slowest = time.monotonic() - begun, f"{name}, {begun - self.since:.1f} s after the first, by {self.all[-1:]}"
            time.sleep(0.05)

    def end(self):
        """By whom they were served, one after the other."""
        self.is_over = True
        self.join()
        return [who for at, who in enumerate(self.all) if who != self.all[at - 1] or not at]


# --- what the worlds are made of


BAD = False
# What the original may send to the outside.
SENDS = [{"action": "allow", "to": "10.9.0.0/16", "ports": []}, {"action": "deny", "to": "0.0.0.0/0", "protocol": "tcp", "ports": [25, {"from": 8000, "to": 8099}]}]


def result(what, right, but):
    global BAD
    print(f"ok   {what}" if right else f"BAD  {what}: {but}", flush=True)
    if not right and not BAD and glob.glob(f"{JOURNALS}/*.log"):  # later nobody knows any more how it was
        BAD = True
        print(*(open(one).read() for one in glob.glob(f"{JOURNALS}/*.log")), cleave("show")[1], sep="\n")
        print("".join(line[:200].rstrip() + "\n" for line in open(f"{PLAY}/calls").readlines()[-25:]), flush=True)
    BAD |= not right


def same(what, one, other):
    result(what, one == other, f"{one!r}, not {other!r}")


def has(what, text, part):
    result(what, part in text, f"no {part!r} in {text!r}")


def world(many=8):
    run("ip", "link", "add", "wire", "address", hardware(OUTSIDE), "type", "bridge")
    run("ip", "addr", "add", f"{OUTSIDE}/24", "dev", "wire")
    run("ip", "link", "set", "wire", "up")
    # Virtax itself says who has an address, whatever two machines say of it.
    run("ip", "neigh", "add", ORIGINAL, "lladdr", hardware(ORIGINAL), "dev", "wire", "nud", "permanent")
    with open(f"{PLAY}/state", "w") as state:
        first = {"mch_0": {"name": "web", "address": ORIGINAL, "on": "worker-0", "phase": "running", "egress": SENDS}}
        json.dump({"made": 0, "machine": first, "disk": {}, "point": {}, "network": {}}, state)
    start("mch_0", ORIGINAL)
    for _ in range(1000):
        if os.path.exists(f"{PLAY}/log-original"):
            break
        time.sleep(0.01)
    time.sleep(0.05)
    return Clients(many)


def edge():
    """The ingress node, by which those come who are on another network. Gives how to run something there, and what makes
    clients outside."""
    alone = lambda *more: subprocess.Popen(["unshare", "--net", *more, "sleep", "infinity"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    node, away = alone("--mount", "--propagation", "private"), alone()
    of = lambda who: f"/proc/{who}/ns/net"
    wait(lambda: os.stat(of(node.pid)).st_ino != os.stat(of("self")).st_ino != os.stat(of(away.pid)).st_ino)
    wait(lambda: all(open(f"/proc/{one.pid}/comm").read() == "sleep\n" for one in (node, away)))
    there = ["nsenter", "--target", node.pid, "--net", "--mount", "--"]
    outside = ["nsenter", "--target", away.pid, "--net", "--"]
    for kind, where in (("sysfs", "/sys"), ("bpf", "/sys/fs/bpf"), ("tmpfs", JOURNALS)):
        run(*there, "mount", "-t", kind, "none", where)
    run("ip", "link", "add", "edge", "type", "veth", "peer", "name", "inside", "netns", node.pid)
    run("ip", "addr", "add", "10.6.0.1/24", "dev", "edge")
    run("ip", "link", "set", "edge", "up")
    run("ip", "route", "add", "10.7.0.0/24", "via", "10.6.0.2")
    run(*there, "ip", "link", "add", "outside", "type", "veth", "peer", "name", "eth0", "netns", away.pid)
    for card, address in (("inside", "10.6.0.2/24"), ("outside", f"{DOOR[0]}/24")):
        run(*there, "ip", "addr", "add", address, "dev", card)
        run(*there, "ip", "link", "set", card, "up")
    run(*there, "ip", "route", "add", "10.9.0.0/24", "via", "10.6.0.1")
    for last in range(2, 6):
        run(*outside, "ip", "addr", "add", f"10.7.0.{last}/24", "dev", "eth0")
    run(*outside, "ip", "link", "set", "eth0", "up")
    for who in ([], there):
        run(*who, "sh", "-c", "echo 1 >/proc/sys/net/ipv4/ip_forward")
    with open(f"{PLAY}/edge", "w") as file:
        file.write(str(node.pid))
    os.makedirs(f"{PLAY}/public", exist_ok=True)
    leads("prt_0", DOOR[1], f"{ORIGINAL}:{PORT}")
    with open(f"{PLAY}/state") as state:
        known = json.load(state)
    known["port"] = {"prt_0": {"name": "web", "address": DOOR[0], "port": DOOR[1], "range": "ports", "protocol": "tcp", "from": ["10.7.0.0/16"], "to": {"machine": "mch_0", "net": "eth0", "port": PORT}}}
    with open(f"{PLAY}/state", "w") as state:
        json.dump(known, state)

    def out_there(what):
        with open(of("self")) as home, open(of(away.pid)) as other:
            os.setns(other)  # a socket stays in the network in which it was made
            try:
                return what()
            finally:
                os.setns(home)

    def clients(many, **more):
        return out_there(lambda: Clients(many, *DOOR, **more))

    clients.out_there = out_there
    clients.outside = " ".join(map(str, outside))
    clients.there = there
    clients.words = " ".join(map(str, ["env", "CLEAVE_CARD=outside", f"CLEAVE_PUBLIC={PLAY}/public", *there]))
    return clients


def other_edge():
    """Another ingress node, which does not serve that address, and knows none of its public ports. Gives how to run something
    there."""
    node = subprocess.Popen(["unshare", "--net", "--mount", "--propagation", "private", "sleep", "infinity"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    wait(lambda: os.stat(f"/proc/{node.pid}/ns/net").st_ino != os.stat("/proc/self/ns/net").st_ino)
    wait(lambda: open(f"/proc/{node.pid}/comm").read() == "sleep\n")
    there = ["nsenter", "--target", str(node.pid), "--net", "--mount", "--"]
    for kind, where in (("sysfs", "/sys"), ("bpf", "/sys/fs/bpf"), ("tmpfs", JOURNALS)):
        run(*there, "mount", "-t", kind, "none", where)
    run(*there, "ip", "link", "add", "outside", "type", "dummy")
    run(*there, "ip", "addr", "add", "10.7.1.1/24", "dev", "outside")
    run(*there, "ip", "link", "set", "outside", "up")
    os.makedirs(f"{PLAY}/public-there", exist_ok=True)
    open(f"{PLAY}/other-edge", "w").close()
    return there


def cleave(*words, die_at=None, die_after=None, timeout=160):
    """It may be killed at a step, or the one who stays with what it has done."""
    env = os.environ | ({"CLEAVE_DIE_AT": die_at} if die_at else {}) | ({"CLEAVE_DIE_AFTER": die_after} if die_after else {})
    done = subprocess.run([CLEAVE, *map(str, words)], capture_output=True, text=True, env=env, timeout=timeout)
    return done.returncode, done.stdout + done.stderr


def split(*words, **more):
    return cleave("split", "web", "--port", PORT, *words, **more)


def vx(*words):
    return subprocess.run([f"{HERE}/vx.py", *words], capture_output=True, text=True).stdout


def made(kind):
    return sorted(one["name"] for one in json.loads(vx(kind, "list"))[f"{kind}s"])


def copy(cut=1):
    """The one that has been given somebody, if the journal is still there."""
    if os.path.exists(f"{JOURNALS}/{cut}.json"):
        with open(f"{JOURNALS}/{cut}.json") as journal:
            copy.last = json.load(journal)["work"]["split"]["copy"]
    return copy.last


def net(id):
    return json.loads(vx("machine", "get", id))["shape"]["devices"][0]


def shown():
    """The connections that the valve sends to a copy."""
    return sorted(line.split()[0] for line in cleave("show")[1].splitlines() if line.startswith("  10."))


def known(id):
    """Of whom the kernel of a machine still knows something, and, as it writes them: the state of the connection, what
    waits in each direction, its clock, how often something was said again, and who holds it."""
    end = lambda text: "%s:%d" % (socket.inet_ntoa(int(text[:8], 16).to_bytes(4, sys.byteorder)), int(text[9:], 16))
    rows = [line.split() for line in open(f"/proc/{pid(id)}/net/tcp").readlines()[1:]]
    return {end(row[2]): " ".join((*row[3:7], row[9])) for row in rows if row[3] != "0A"}


def journals():
    return sorted(os.path.basename(one) for one in glob.glob(f"{JOURNALS}/*.json"))


def settled():
    for tick in range(600):
        if not journals():
            break
        if tick % 200 == 199:  # that is long
            try:
                who = known(copy.last)
            except (AttributeError, OSError):  # it was never there, or is gone
                who = None
            print(f"after {(tick + 1) // 20} s the copy has {who or 'nobody'}, and the load is {os.getloadavg()[0]:.0f}", flush=True)
        time.sleep(0.05)
    for log in glob.glob(f"{JOURNALS}/*.log"):
        print(open(log).read(), end="")
    left = [made(kind) for kind in ("machine", "disk", "point", "network")]
    rest = [one for one in os.listdir(JOURNALS) if not one.endswith(".lock")]
    show = [line for line in cleave("show")[1].splitlines() if line.startswith(("cut", "10."))]
    same("nothing is left of it", [left, rest, show], [[["web"], [], [], []], [], []])
    own = json.loads(run(*inside("mch_0", "ip", "-j", "-4", "addr", "show", "lo")))[0]["addr_info"]
    ways = run(*inside("mch_0", "ip", "route", "show", "dev", "lo"))
    same("nor in the machine", [os.listdir(f"/proc/{pid('mch_0')}/root{JOURNALS}"), len(own), ways, kept_free("mch_0"), hushes("mch_0")], [[], 1, "", "", False])


def count(by):
    counted = {}
    for who in by.values():
        counted[who] = counted.get(who, 0) + 1
    return counted


def log(who):
    return open(f"{PLAY}/log-{who}").read()


def wait(what, seconds=10):
    until = time.monotonic() + seconds
    while not what() and time.monotonic() < until:
        time.sleep(0.02)
    return what()


# --- the worlds


def world_whole():
    print("== it divides, and comes together again")
    clients = world(10)
    same("all are the original's", count(clients.by()), {"original": 10})
    others = Clients(3, port=PORT + 1)
    ended, said = split()
    same("it is done", ended, 0)
    has("and says so", said, "divided: whoever comes from now on goes to one of the two")
    same("whoever copies the machine now gets one that speaks", [hushes("mch_0"), hushes(copy())], [False, False])
    by = clients.by()
    same("half of them goes on with the copy", count(by), {"original": 5, copy(): 5})
    same("who is connected to another port is not meant", count(others.by()), {"original": 3})
    same("and nobody has noticed", clients.wrong() + others.wrong(), [])
    ports = sorted((int(name.split(":")[1]), who) for name, who in by.items())
    same("one here, one there", [who for _, who in ports], ["original", copy()] * 5)
    moved = sorted(name for name, who in by.items() if who == copy())
    gone = lambda who: sorted(line.split()[1] for line in log(who).splitlines() if line.startswith("over"))
    same("for the original those are gone", gone("original"), moved)
    stay = {one.name for one in clients.all + others.all} - set(moved)
    same("and for the copy the others", gone(copy()), sorted(stay))
    has("who asks hears of it", cleave("settle")[1], "stands, 5 connections at the copy " + copy())
    same("and it is no error", cleave("settle")[0], 0)
    news = Clients(40)
    counted = count(news.by())
    result("new ones go to both", min(counted.get("original", 0), counted.get(copy(), 0)) >= 8 and len(counted) == 2, counted)
    has("the copy itself is not divided", cleave("split", copy(), "--port", PORT)[1], f"{copy()} is the copy of mch_0 in cut 1")
    same("it may send to the outside what the original may", net(copy())["egress"], SENDS)
    own = net(copy())["address"]
    talk = f"import socket; s = socket.socket(); s.settimeout(1); s.bind(('%s', 0)); s.connect(('{OUTSIDE}', 9))"
    speaks = lambda by: run(*inside(copy(), "python3", "-c", talk % by), check=False) or subprocess.run(
        inside(copy(), "python3", "-c", talk % by), capture_output=True, text=True).stderr.splitlines()[-1]
    has("the copy speaks by its own address", speaks(own), "refused")
    has("and by the original's only on what it was given", speaks(ORIGINAL), "timed out")

    draining = subprocess.Popen([CLEAVE, "drain", "1"], stdout=subprocess.PIPE, text=True)
    wait(lambda: "new ones go" not in cleave("show")[1])
    late = Clients(12)
    same("while it ends new ones go to the original", count(late.by()), {"original": 12})
    time.sleep(1.5)
    same("whoever is there stays", [draining.poll(), clients.by() == by, clients.wrong() + news.wrong() + late.wrong()], [None, True, []])
    for one in clients.all + news.all:
        if one.by == copy().encode():
            one.leaves = True
    draining.wait(12)
    has("and when they have gone, the copy goes", draining.stdout.read(), "the copy is removed")
    settled()
    stay = [one.over for one in clients.all + news.all + late.all if one.by == b"original"]
    same("the others go on", set(stay), {None})


def world_whole_beside():
    print("== it divides while somebody else is about to have a copy of the same machine")
    clients = world(6)
    place = f"{JOURNALS}/split-1"
    run(*inside("mch_0", "sh", "-c", f"mkdir {place} && echo '[]' >{place}/leave"))
    run(*inside("mch_0", CLEAVE, "clients", "keep", ORIGINAL, place))
    same("the other one's copy would be born silent", hushes("mch_0"), True)
    same("it is done", split()[0], 0)
    same("and still would be, though this one has its copy and lets it speak", [hushes("mch_0"), hushes(copy())], [True, False])
    run(*inside("mch_0", CLEAVE, "clients", "release", ORIGINAL, place))
    same("until nothing comes of the other one", hushes("mch_0"), False)
    run(*inside("mch_0", "rm", "-r", place))
    same("nobody has noticed", [count(clients.by()), clients.wrong()], [{"original": 3, copy(): 3}, []])
    same("it ends", cleave("drain", "1", "--within", "0")[0], 0)
    settled()


ASTRAY = "10.9.0.88"  # the other worker's own address, by which it takes part in the network of the machines


def goes_astray(id, what, *at):
    """What the other machine says to the copy comes by its worker's address, as long as that does not know where the copy
    is. Only its first word comes as it should. What the copy says to that address the worker leads back. All of that is
    done outside the copy, whose own network has only what really comes, and goes."""
    tap = run(CLEAVE, "tap", id)
    comes = f"chain comes {{ type filter hook forward priority 0; oifname {tap} ip saddr {OTHER} tcp sport {DATA} tcp flags & syn == 0 counter ip saddr set {ASTRAY}; }}"
    goes = f"chain goes {{ type filter hook forward priority 1; iifname {tap} ip daddr {ASTRAY} ip daddr set {OTHER}; }}"
    run(*inside(id, "ip", "neigh", "replace", ASTRAY, "lladdr", hardware(OTHER), "dev", "eth0"))
    run(*at, "nft", f"table bridge astray {{ {comes}; {goes}; }}")
    talk = f"import socket; one = socket.create_connection(('{OTHER}', {DATA}), 9); one.sendall(b'{what}\\n'); print(one.recv(9))"
    asks = subprocess.Popen(inside(id, "python3", "-c", talk), stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    heard = lambda: int(run(*at, "nft", "list", "chain", "bridge", "astray", "comes").split("counter packets ")[1].split()[0])
    came = wait(lambda: heard() > 1)
    time.sleep(0.5)
    run(*at, "nft", "delete table bridge astray")
    return came, asks.communicate(timeout=12)[0].splitlines()[-1]


def forgets(id, client):
    """A machine has nothing any more with this client, who does not hear it."""
    address, port = client.split(":")
    run(*inside(id, "nft", "table ip forgets { chain goes { type filter hook output priority 0; tcp flags & rst == rst drop; }; }"))
    run(*inside(id, "ss", "-K", "dst", address, "dport", "=", port))
    run(*inside(id, "nft", "delete table ip forgets"))


def world_astray():
    print("== the copy begins something at once with a machine whose worker does not know yet where it is")
    told, clients = [], world(6)
    hears(another(), told)
    same("it is done", split()[0], 0)
    clients.by()
    one = next(one for one in clients.all if one.by.decode() == copy(1))
    forgets(copy(1), one.name)
    same("a client whom the copy does not know any more hears so at once", [wait(lambda: bool(one.over), 4), one.over], [True, "Connection reset by peer"])
    clients.all.remove(one)
    same("it hears the answer later, and does not break off", goes_astray(copy(1), "near"), (True, "b'well'"))
    same("nor when it is reached from another worker", [split("--to", "worker-1")[0], goes_astray(copy(2), "far", *elsewhere())], [0, (True, "b'well'")])
    same("each has been heard once", [words for words, _ in told], [["near"], ["far"]])
    time.sleep(11)
    came, said = goes_astray(copy(2), "late", *elsewhere())
    has("whoever is still unknown later hears so", said, "reset")
    same("and the clients have noticed nothing", clients.wrong(), [])
    for cut in (1, 2):
        same("it can end", cleave("drain", cut, "--within", 0)[0], 0)
    wait(lambda: not journals(), 20)
    same("nothing is left of it", [journals(), made("machine"), hushes("mch_0")], [[], ["other", "web"], False])


def world_known_before():
    print("== the other machine believes in a connection with somebody who had the copy's address and port before")
    told, clients = [], world(6)
    hears(another(), told)

    def begins(id):
        """Says how long it takes, and stays."""
        talk = f"import socket, time; sock = socket.socket(); sock.setsockopt(1, 2, 1); sock.bind(('', 45000)); at = time.monotonic(); sock.settimeout(30); sock.connect(('{OTHER}', {DATA})); print(time.monotonic() - at, flush=True); time.sleep(60)"
        it = subprocess.Popen(inside(id, "python3", "-c", talk), stdout=subprocess.PIPE, text=True)
        return it, float(it.stdout.readline())

    for cut, words in enumerate(([], ["--to", "worker-1"]), 1):
        since = time.monotonic()
        same("it is done", split(*words)[0], 0)
        before, _ = begins(copy(cut))
        forgets(copy(cut), f"{OTHER}:{DATA}")
        before.kill(), before.wait()
        now, took = begins(copy(cut))
        result("it is told that this is over, and then hears the copy", took < 3, f"{took:.1f} s, and {time.monotonic() - since:.1f} s since the command began")
        now.kill(), now.wait()
    same("and the clients have noticed nothing", clients.wrong(), [])


def world_tells_all():
    print("== a copy is taken away whose server has begun something itself, and would begin it again at once")
    told, clients = [], world(8)
    there = another()
    hears(there, told)
    has = lambda own: there(lambda: run("ss", "-Htn", "state", "established", "dst", own)).splitlines()
    again = f"import socket\nwhile True:\n    try:\n        one = socket.create_connection(('{OTHER}', {DATA}), 30); one.recv(1)\n    except OSError:\n        pass"
    for words in [], ["--to", "worker-1"]:
        same("it is done", split(*words)[0], 0)
        its = copy()
        own = net(its)["address"]
        server = subprocess.Popen(inside(its, "python3", "-c", again), stderr=subprocess.DEVNULL)
        same("it has something open with the other machine", wait(lambda: len(has(own)) == 1), True)
        clients.by()
        for one in [one for one in clients.all if one.by.decode() == its]:
            one.leaves = True
            wait(lambda: one.over)
            clients.all.remove(one)
        same("it can end", cleave("drain", 1, "--within", 5)[0], 0)
        same("it is gone", [wait(lambda: not journals(), 20), made("machine")], [True, ["other", "web"]])
        same("and the other machine does not believe in it any more", has(own), [])
        server.wait()
    same("the other clients have noticed nothing", clients.wrong(), [])


BEFORE, AFTER = ("journal", "ready", "held", "captured", "created", "fenced", "checked"), ("given", "ended")


def killed(step, stands):
    print(f"== it is killed at: {step}")
    clients = world(6)
    _, said = split(die_at=step)
    has("it is killed", said, f"killed at: {step}")
    if not stands:
        settled()
        same(f"{step}: everybody goes on with the original", count(clients.by()), {"original": 6})
    else:
        wait(lambda: log("original").count("over") == 3)
        same(f"{step}: it is divided all the same", count(clients.by()), {"original": 3, copy(): 3})
        wait(lambda: "new ones go" in cleave("show")[1])
        same("new ones go to both", len(count(Clients(20).by())), 2)
        same("the copy may speak to the outside", wait(lambda: net(copy())["egress"]), SENDS)
        for one in clients.all:
            one.leaves = True
        same("and it can end", cleave("drain", 1, "--within", 1)[0], 0)
        settled()
    if not stands:
        same("nobody has noticed", clients.wrong(), [])


for _step in BEFORE:
    globals()[f"world_killed_{_step}"] = lambda step=_step: killed(step, False)
for _step in AFTER:
    globals()[f"world_killed_{_step}"] = lambda step=_step: killed(step, True)


def world_one_client():
    print("== only one leaves, and the first copy speaks before there is a fence")
    clients = world(5)
    open(f"{PLAY}/speaks-early", "w").close()
    name = clients.all[2].name
    ended, said = split("--peer", name, "--first", f"echo so >{PLAY}/first", "--then", f"echo and so >>{PLAY}/first; hostname >>{PLAY}/first; false")
    same("it is done", ended, 0)
    same("what the copy had to do first is done, and what the original had to do then", open(f"{PLAY}/first").read().split("\n")[:2], ["so", "and so"])
    has("if that fails, it is said", said, "what the original was to do then")
    same("and it is not done again", json.load(open(f"{JOURNALS}/1.json"))["work"]["split"]["then"], None)
    has("a copy that has spoken is not taken", said, "the fence was late: another copy")
    by = clients.by()
    same("this one, and nobody else", [one for one, who in by.items() if who != "original"], [name])
    same("new ones all go to the original", count(Clients(12).by()), {"original": 12})
    same("the client can be ended from here", cleave("drain", 1, "--within", 0)[0], 0)
    settled()
    result("and hears it, and nobody else", clients.all[2].over and not any(one.over for one in clients.all if one.name != name), "no")


def world_silent():
    print("== a Virtax whose copies can be silent: it speaks before there is a fence, and nobody hears it")
    clients = world()
    for file in ("knows-silent", "speaks-early"):
        open(f"{PLAY}/{file}", "w").close()
    ended, said = split()
    same("it is done", ended, 0)
    same("no other copy is needed", "the fence was late" in said, False)
    calls = [line.split(maxsplit=1)[1] for line in open(f"{PLAY}/calls")]
    of = lambda words: [at for at, call in enumerate(calls) if call.startswith(words)]
    same("one is made, and it is silent", [("eth0=silent" in calls[at]) for at in of("machine create")], [True])
    opened = [calls[at].split()[4] for at in of(f"machine egress {copy()} eth0")]
    same("it may speak to its network for the decision, and after it to whom the original may", opened, ["--none", "--rule"])
    by = clients.by()
    same("half of them are with it", count(by), {"original": 4, copy(): 4})
    time.sleep(0.3)
    same("they stay with who answers them", [clients.by() == by, clients.wrong()], [True, []])

    print("== and one of its nodes cannot do it yet: as before")
    open(f"{PLAY}/old-node", "w").close()
    before = len(of("machine create"))
    ended, said = split()
    calls = [line.split(maxsplit=1)[1] for line in open(f"{PLAY}/calls")]
    same("it is done", ended, 0)
    same("it is asked for one that is silent, and then for one that may say nothing to the outside", [calls[at].split("--egress ")[1].split()[0] for at in of("machine create")[before:]], ["eth0=silent", "eth0=none"])
    same("nobody has lost anything", [clients.wrong(), any(one.over for one in clients.all)], [[], False])


def world_another_tap():
    print("== the copy's tap is another one by now than that which has the fence")
    clients = world(4)
    for file in ("knows-silent", "another-tap"):
        open(f"{PLAY}/{file}", "w").close()
    ended, said = split()
    has("nobody is given to it", said if ended else "it is done", "is another device than the one the fence is on")
    settled()
    same("all are the original's", [count(clients.by()), clients.wrong()], [{"original": 4}, []])


def world_in_turn():
    print("== somebody else is just pinning something")
    clients = world(4)
    pins = "/sys/fs/bpf/cleave"
    os.makedirs(pins, exist_ok=True)
    before = sorted(os.listdir(pins))
    turn = os.open(pins, os.O_RDONLY)
    fcntl.flock(turn, fcntl.LOCK_EX)
    begun = subprocess.Popen([CLEAVE, "split", "web", "--port", str(PORT)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(3)
    same("a split waits until that is done", [begun.poll(), sorted(os.listdir(pins))], [None, before])
    os.close(turn)
    same("and then it is done", begun.wait(40), 0)
    same("nobody has noticed", [count(clients.by()), clients.wrong()], [{"original": 2, copy(): 2}, []])


def world_one_number():
    print("== somebody else is just choosing the number of a split")
    clients = world(4)
    os.makedirs(JOURNALS, exist_ok=True)
    gate = os.open(f"{JOURNALS}/0.lock", os.O_RDWR | os.O_CREAT, 0o600)
    fcntl.flock(gate, fcntl.LOCK_EX)
    begun = subprocess.Popen([CLEAVE, "split", "web", "--port", str(PORT)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(3)
    same("nobody takes one until that is done", [begun.poll(), journals()], [None, []])
    os.close(gate)
    same("and then it is done", begun.wait(40), 0)
    same("nobody has noticed", [count(clients.by()), clients.wrong()], [{"original": 2, copy(): 2}, []])


def world_refused():
    print("== it is refused, and nothing has been")
    clients = world(4)
    for words, why in (
        (["--port", 7077], "nobody listens on port 7077"),
        (["--port", PORT, "--peer", "10.9.0.77"], "that client is not connected"),
        (["--port", PORT, "--take", "1/9"], "1/9 of 4 connections is nobody"),
        (["--port", PORT, "--take", "3/2"], "a part is more than nothing"),
    ):
        ended, said = cleave("split", "web", *words)
        has(f"{' '.join(map(str, words))}", said if ended else "it is done", why)
    order("mch_0", "write")
    ended, said = split()
    has("a server that writes a file", said if ended else "it is done", f"writes {PLAY}/file: from then on each of the two")
    settled()
    with open(f"{PLAY}/slow-machine-capture", "w") as file:
        file.write("1.5")
    os.rename(f"{PLAY}/file", f"{PLAY}/file-no-more")
    order("mch_0", "add")
    threading.Timer(1, order, ("mch_0", "write")).start()
    ended, said = split()
    has("one that begins to write while everything is made ready", said if ended else "it is done", f"writes {PLAY}/file: from then on each of the two")
    settled()
    order("mch_0", "add")
    order("mch_0", "map")
    ended, said = split()
    has("one that writes a file by way of its memory", said if ended else "it is done", f"writes {PLAY}/store: from then on each of the two")
    order("mch_0", "unmap")
    settled()
    another = subprocess.Popen(inside("mch_0", "sh", "-c", f"exec 5<>{PLAY}/database; exec sleep 1000"))
    open(f"{PLAY}/does-not-take", "w").close()
    ended, said = split("--patience", 2)
    has("a copy that does not take them", said if ended else "it is done", "nothing has changed: everybody stays connected to the original")
    has("whoever only adds to one is told", said, f"adds to {PLAY}/file, {PLAY}/said-mch_0: each machine has its own")
    has("and of who else writes in the machine", said, "sleep in this machine write files as well")
    another.kill()
    os.unlink(f"{PLAY}/does-not-take")
    with open(f"{PLAY}/slow-machine-create", "w") as file:
        file.write("25")
    begun = time.time()
    ended, said = split("--patience", 1)
    has("a copy that comes too late", said if ended else "it is done", "the copy was not ready within 1 s")
    # On a slow machine the time may be over before anybody has asked for one.
    asked = [at for at in (float(line.split()[0]) for line in open(f"{PLAY}/calls") if " machine create " in line) if at > begun]
    result("and Virtax is not waited for any more", not asked or time.time() - asked[0] < 20, [begun, asked, time.time()])
    settled()
    with open(f"{PLAY}/slow-machine-create", "w") as file:
        file.write("6")
    late = subprocess.Popen([CLEAVE, "split", "web", "--port", str(PORT), "--patience", "1"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, process_group=0)
    wait(lambda: "owned by nobody" in cleave("show")[1])
    late.send_signal(signal.SIGTSTP)  # Ctrl-Z
    same("and nobody waits longer when somebody presses Ctrl-Z meanwhile", wait(lambda: "nobody" not in clients.by().values(), 5), True)
    late.send_signal(signal.SIGCONT)
    has("which says so too", late.communicate(timeout=30)[0], "the copy was not ready within 1 s")
    settled()
    same("all are the original's", count(clients.by()), {"original": 4})
    same("nobody has noticed", clients.wrong(), [])
    result("nor waited for long", max(one.longest for one in clients.all) < 4, [one.longest for one in clients.all])


def keepers():
    """Those who would go on if the command were killed."""
    return [int(one) for one in run("pgrep", "-f", "settle --until-done", check=False).split()]


def leave_nobody():
    """Whoever would go on is killed as soon as he is there."""

    def go():
        wait(keepers, 30)
        for one in keepers():
            os.kill(one, signal.SIGKILL)

    threading.Thread(target=go, daemon=True).start()


def world_nobody_decides():
    print("== whoever could decide is gone, or stands still, while nobody speaks")
    clients = world(6)

    def held():
        """A command that is slow with the copy, and holds the clients by now."""
        with open(f"{PLAY}/slow-machine-create", "w") as file:
            file.write("8")
        words = [CLEAVE, "split", "web", "--port", str(PORT), "--patience", "2"]
        begun = subprocess.Popen(words, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, process_group=0)
        same("they are held", wait(lambda: "owned by nobody" in cleave("show")[1]), True)
        return begun

    begun = held()
    for one in keepers():
        os.kill(one, signal.SIGKILL)
    begun.kill()
    begun.communicate()
    same("both are killed", [begun.returncode, wait(lambda: not keepers()), journals()], [-signal.SIGKILL, True, ["1.json"]])
    same("and all go on with the original by themselves", wait(lambda: set(clients.by().values()) == {"original"}, 6), True)
    has("which owns them again", cleave("show")[1], "owned by the original")
    same("what is left is cleared away", cleave("settle")[0], 0)
    settled()
    begun = held()
    stopped = [begun.pid, *keepers()]
    for one in stopped:
        os.kill(one, signal.SIGSTOP)
    same("nor does it matter that they stand still", wait(lambda: set(clients.by().values()) == {"original"}, 6), True)
    time.sleep(6)  # by now the copy is there
    for one in stopped:
        os.kill(one, signal.SIGCONT)
    has("who goes on then hears that it is too late", begun.communicate(timeout=30)[0], "nothing has changed: everybody stays connected to the original")
    settled()
    same("all are the original's", count(clients.by()), {"original": 6})
    same("nobody has noticed", clients.wrong(), [])
    result("nor waited for long", max(one.longest for one in clients.all) < 5, [one.longest for one in clients.all])


def works(seconds):
    """From now on each request takes so long."""
    with open(f"{PLAY}/works.new", "w") as file:
        file.write(str(seconds))
    os.rename(f"{PLAY}/works.new", f"{PLAY}/works")
    time.sleep(0.5)


def twice():
    """What has been done twice since the last time, once everything is done."""
    longest = float(open(f"{PLAY}/works").read())
    os.unlink(f"{PLAY}/works")
    time.sleep(longest + 0.5)
    done = open(f"{PLAY}/done").read().splitlines()
    os.unlink(f"{PLAY}/done")
    same("everything is done", len(done) > 5, True)
    return len(done) - len(set(done))


def others(before):
    """Those leave, and others come."""
    for one in before:
        for client in one.all:
            client.leaves = True
    time.sleep(0.2)
    return Clients(6)


def world_finish():
    print("== the server answers everybody first, and nothing is done twice")
    Client.most = 1  # who asks waits for the answer
    clients = world(6)

    works(0.3)
    same("without that it divides", split()[0], 0)
    result("and what was under way is done twice", twice() > 2, "less")
    same("it comes together again", cleave("drain", 1, "--within", 1)[0], 0)
    settled()
    clients = others([clients])

    works(0.3)
    more, begun = [], subprocess.Popen([CLEAVE, "split", "web", "--port", str(PORT), "--finish", "3"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    while begun.poll() is None:  # others come meanwhile, and ask as well, or have asked for half of something and leave
        more.append(Clients(1))
        with socket.create_connection((ORIGINAL, PORT)) as half:
            half.sendall(b"1")
        time.sleep(0.05)
    said = begun.communicate()[0]
    same("with it it divides as well", begun.returncode, 0)
    has("and says how long that took", said, "everybody has his answer, and may ask again in a moment: that took ")
    took = int(re.search(r"that took (\d+) ms", said + "that took 9999 ms")[1])
    result("which is no longer than a request, and nobody who has gone is waited for", took < 2000, f"{took} ms")
    same("nothing is done twice", twice(), 0)
    same("everybody is served", {who for one in (clients, *more) for who in one.by().values()}, {"original", copy()})
    same("nobody has noticed", [wrong for one in (clients, *more) for wrong in one.wrong()], [])
    longest = max(one.longest for all in (clients, *more) for one in all.all)
    result("nor waited for long", longest < 8, longest)
    same("it comes together again", cleave("drain", 1, "--within", 1)[0], 0)
    settled()
    clients = others([clients, *more])

    works(8)
    ended, said = split("--finish", 1)
    same("if that takes too long it does not divide", ended, 1)
    has("and says who waits", said, "after 1 s these have no answer yet: 10.9.0.1:")
    has("and that nothing is different", said, "nothing has changed: everybody stays connected to the original")
    settled()
    same("nothing is done twice", twice(), 0)

    first = socket.create_server((OUTSIDE, 7500))
    order("mch_0", "ask")
    asks = first.accept()[0]
    ended, said = split("--finish", 1)
    same("nor if the server itself waits for somebody", ended, 1)
    has("and it says for whom", said, "after 1 s the server itself has none from 10.9.0.1:7500")
    asks.sendall(b"that")
    settled()

    order("mch_0", "sleep")
    waits = Clients(1)
    ended, said = split("--finish", 1)
    same("nor if somebody has asked at the door", ended, 1)
    has("who is named", said, f"after 1 s these have no answer yet: {waits.all[0].name}")
    order("mch_0", "wake")
    settled()
    same("then he is served", waits.by(), {waits.all[0].name: "original"})


def world_finish_unasked():
    print("== a server that is somebody's client answers everybody first without being told")
    Client.most = 1  # who asks waits for the answer
    clients = world(6)
    first = socket.create_server((OUTSIDE, 7500))
    order("mch_0", "ask")
    asks = first.accept()[0]
    asks.sendall(b"that")

    works(0.3)
    ended, said = split()
    same("it divides", ended, 0)
    has("and it is said that nobody waits in vain", said, "so that nothing is done twice there everybody has his answer first, within 3 s")
    same("nothing is done twice", twice(), 0)
    same("it comes together again", cleave("drain", 1, "--within", 1)[0], 0)
    settled()
    clients = others([clients])

    works(10)  # it is listened to for three seconds, and then waited for as long
    ended, said = split()
    same("if that takes too long it does not divide", ended, 1)
    has("and says how it would", said, "with --finish 0 nobody is waited for, and what is under way may be done twice")
    settled()
    same("nothing is done twice", twice(), 0)

    works(0.3)
    ended, said = split("--finish", 0)
    same("then it does", ended, 0)
    has("and it is said again", said, "what is under way there may be done twice, by each of the two")
    result("and true", twice() > 2, "less")
    same("nobody has noticed", clients.wrong(), [])
    same("it comes together again", cleave("drain", 1, "--within", 1)[0], 0)
    settled()


def world_finish_turns():
    print("== a server that asks nobody turns to somebody just before it is copied")
    Client.most = 1
    clients = world(6)
    first = socket.create_server((OUTSIDE, 7500))
    works(0.3)
    with open(f"{PLAY}/slow-point-wait", "w") as file:  # the first copy of its memory
        file.write("2")
    begun = subprocess.Popen([CLEAVE, "split", "web", "--port", str(PORT)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    result("it has begun", wait(lambda: not os.path.exists(f"{PLAY}/slow-point-wait"), 20), "nothing comes of it")
    order("mch_0", "ask")
    asked = first.accept()[0]
    asked.sendall(b"that")
    said = begun.communicate(timeout=60)[0]
    same("it divides", [begun.returncode, said[-600:] if begun.returncode else ""], [0, ""])
    has("and everybody has had his answer first", said, "everybody has his answer, and may ask again in a moment")
    same("nothing is done twice", twice(), 0)
    same("nobody has noticed", clients.wrong(), [])
    same("it can end", cleave("drain", 1, "--within", 1)[0], 0)
    settled()


def world_finish_promised():
    print("== a server that asks somebody hangs up just before it is copied, and may ask again in a moment")
    Client.most = 1
    clients = world(6)
    first = socket.create_server((OUTSIDE, 7500))
    order("mch_0", "ask")
    asked = first.accept()[0]
    asked.recv(100)
    asked.sendall(b"that")
    works(0.3)
    with open(f"{PLAY}/slow-point-wait", "w") as file:  # the first copy of its memory
        file.write("2")
    begun = subprocess.Popen([CLEAVE, "split", "web", "--port", str(PORT)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    result("it has begun", wait(lambda: not os.path.exists(f"{PLAY}/slow-point-wait"), 20), "nothing comes of it")
    order("mch_0", "hangup")
    same("the server is connected to nobody any more", asked.recv(1), b"")
    said = begun.communicate(timeout=60)[0]
    same("it divides", [begun.returncode, said[-600:] if begun.returncode else ""], [0, ""])
    has("it was said that everybody has his answer first", said, "so that nothing is done twice there everybody has his answer first, within 3 s")
    has("and so it is", said, "everybody has his answer, and may ask again in a moment")
    same("nothing is done twice", twice(), 0)
    same("nobody has noticed", clients.wrong(), [])
    same("it can end", cleave("drain", 1, "--within", 1)[0], 0)
    settled()


def world_finish_unheard():
    print("== who has begun to ask may end, and silence is not taken for an answer")
    Client.most = 1  # who asks waits for the answer
    clients = world(6)

    def begins(*words, seconds):
        """It listens by now: the first capture has begun, and takes a while."""
        with open(f"{PLAY}/slow-machine-capture", "w") as file:
            file.write(str(seconds))
        begun = subprocess.Popen([CLEAVE, "split", "web", "--port", str(PORT), *map(str, words)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        wait(lambda: not os.path.exists(f"{PLAY}/slow-machine-capture"))
        return begun

    begun = begins("--finish", 4, seconds=0.5)
    slow = socket.create_connection((ORIGINAL, PORT), timeout=30)
    count_all = lambda: sum(one.answers for one in clients.all)
    before, since = -1, time.monotonic()
    while before != count_all() and time.monotonic() < since + 20:  # nobody else may ask any more
        before = count_all()
        slow.sendall(b"0")
        time.sleep(0.4)
    slow.sendall(b"00")
    time.sleep(0.2)
    slow.sendall(b"7\n")
    said = begun.communicate()[0]
    same("somebody is in the middle of asking when nobody may ask any more, and it divides", begun.returncode, 0)
    has("he is answered", slow.recv(100).decode(), " 7 ")
    slow.close()
    same("nobody has noticed", clients.wrong(), [])
    same("it comes together again", cleave("drain", 1, "--within", 1)[0], 0)
    settled()
    for one in clients.all:
        one.leaves = True
    time.sleep(0.2)
    clients = Clients(6)

    begun = begins("--finish", 8, seconds=0.5)
    ended, said = cleave("split", "web", "--port", PORT + 1)
    has("another command is at the same machine, and does nothing", said if ended else "it is done", "nobody is connected to that port")
    said = begun.communicate()[0]
    same("since then nobody has listened, and it does not divide", begun.returncode, 1)
    has("and says so", said, "unheard")
    settled()
    same("everybody goes on with the original", count(clients.by()), {"original": 6})

    first = socket.create_server((OUTSIDE, 7500))
    order("mch_0", "ask")
    asks = first.accept()[0]
    asks.sendall(b"that")
    wait(lambda: "heard b'that'" in open(f"{PLAY}/log-original").read())
    asks.sendall(b"bye")  # the server does not look there any more
    same("the server has asked", asks.recv(100), b"what?")  # or else closing would break the connection off
    asks.close()

    def asks_once(one):
        one.sendall(b"5\n")
        return one.recv(100).split()[1].decode()

    clients.pause.set()  # so that the server has an answer at once, as far as the kernel's clock can tell
    idle = [socket.create_connection((ORIGINAL, PORT), timeout=30) for _ in range(20)]
    for one in idle:
        asks_once(one)
    clients.pause.clear()
    ended, said = split("--finish", 2)
    same("one who has said goodbye to the server, unread, is not waited for", ended, 0)
    has("and who has been silent since he was answered at once is named", said, "who has spoken last cannot be told of these, who have been silent since before that: 10.9.0.1:")
    same("everybody is served", set(clients.by().values()) | {asks_once(one) for one in idle}, {"original", copy()})
    same("nobody has noticed", clients.wrong(), [])
    same("it comes together again", cleave("drain", 1, "--within", 1)[0], 0)
    settled()


def world_finish_killed():
    print("== the command is killed while the server answers everybody")
    clients = world(6)
    for step in ("asked", "finished"):
        has("it is killed", split("--finish", 3, die_at=step)[1], f"killed at: {step}")
        settled()
        same("everybody goes on with the original", count(clients.by()), {"original": 6})
    result("at once", max(one.longest for one in clients.all) < 3, [one.longest for one in clients.all])

    with open(f"{PLAY}/slow-machine-capture", "w") as file:
        file.write("1")
    words = [CLEAVE, "split", "web", "--port", str(PORT), "--finish", "1", "--patience", "2"]
    begun = subprocess.Popen(words, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, env=os.environ | {"CLEAVE_DIE_AT": "asked"})
    wait(keepers)
    for one in keepers():
        os.kill(one, signal.SIGKILL)
    has("both are killed", begun.communicate(timeout=30)[0], "killed at: asked")
    time.sleep(1)
    same("nobody may ask anything", set(clients.by().values()), {"original"})
    longest = max(one.longest for one in clients.all)
    result("until the kernel's own clock says so", 3 < longest < 7, longest)
    same("what is left is cleared away", cleave("settle")[0], 0)
    settled()
    same("nobody has noticed", clients.wrong(), [])


def of_another_version(cut=None, what=b"CUTS", long=32):
    """A list of the valve's is pinned already, and what it says of each is shorter than now: of this one that the copy has it."""
    ask = lambda what, *words: ctypes.CDLL(None, use_errno=True).syscall(321, what, ctypes.create_string_buffer(struct.pack(*words), 32), 32)
    path = ctypes.create_string_buffer(b"/sys/fs/bpf/cleave/" + what)
    os.makedirs("/sys/fs/bpf/cleave", exist_ok=True)
    made = ask(0, "=IIII", 1, 4, long, 16)  # BPF_MAP_CREATE: a hash
    assert made > 0 and not ask(6, "=QI", ctypes.addressof(path), made)  # BPF_OBJ_PIN
    if cut:
        number, value = ctypes.create_string_buffer(struct.pack("=I", cut), 4), ctypes.create_string_buffer(struct.pack("=I", 2), 32)
        assert not ask(2, "=IIQQQ", made, 0, ctypes.addressof(number), ctypes.addressof(value), 0)  # BPF_MAP_UPDATE_ELEM
    os.close(made)


def world_other_version():
    print("== another version was here before")
    clients = world(6)
    of_another_version()
    of_another_version(what=b"LEAVES", long=4)  # not every list is there, then
    with open(f"{JOURNALS}/7.json", "w") as journal:
        journal.write("written by another version")
    ended, said = split()
    same("while something of it is open it does not divide", ended, 1)
    has("and says what to do", said, "where another version was before: remove /sys/fs/bpf/cleave once nothing is open")
    same("everybody goes on with the original", count(clients.by()), {"original": 6})
    os.unlink(f"{JOURNALS}/7.json")
    settled()
    same("then it makes its own lists", split()[0], 0)
    same("and divides", count(clients.by()), {"original": 3, copy(): 3})

    for one in run("pgrep", "-f", "settle --until-done", check=False).split():
        os.kill(int(one), signal.SIGKILL)
    lists = "/sys/fs/bpf/cleave"
    os.rename(f"{lists}/CUTS", f"{lists}/WAS")
    of_another_version(cut=1)
    before = made("machine")
    for words in (["settle"], ["settle", 1], ["drain", 1]):
        ended, said = cleave(*words)
        same(f"what stands since then is not ended by {words[0]}", ended, 1)
        has("which says why", said, "cut 1 is open with another version of Cleave, and only that one can end it")
    same("the copy is there", made("machine"), before)
    os.unlink(f"{lists}/CUTS")
    os.rename(f"{lists}/WAS", f"{lists}/CUTS")
    same("and so are those who are with it", count(clients.by()), {"original": 3, copy(): 3})
    same("nobody has noticed", clients.wrong(), [])
    same("it comes together again", cleave("drain", 1, "--within", 1)[0], 0)
    settled()


def world_careful():
    print("== a child of the server has the clients too, and somebody else writes in the journal")
    clients = world(4)
    order("mch_0", "child")
    ended, said = split()
    has("a child that writes a file", said if ended else "it is done", f"writes {PLAY}/of-the-child: from then on each of the two")
    settled()
    os.unlink(f"{PLAY}/of-the-child")
    time.sleep(0.1)
    journal = os.open(JOURNALS, os.O_RDONLY)
    begun = [CLEAVE, "split", "web", "--port", str(PORT), "--then", f"echo >{PLAY}/then"]
    begun = subprocess.Popen(begun, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    wait(lambda: os.path.exists(f"{JOURNALS}/1.json"))
    fcntl.flock(journal, fcntl.LOCK_EX)
    wait(lambda: os.path.exists(f"{PLAY}/then"))
    ends = subprocess.Popen([CLEAVE, "drain", "1", "--detach"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(1)
    same("neither writes while somebody else is at it", [begun.poll(), ends.poll()], [None, None])
    fcntl.flock(journal, fcntl.LOCK_UN)
    same("and then both do", [begun.wait(20), ends.wait(20)], [0, 0])
    away = json.load(open(f"{JOURNALS}/1.json"))["work"]["split"]
    same("nothing that is written is lost", [away["then"], away["drains"]], [None, True])
    same("nobody has noticed", clients.wrong(), [])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def from_addresses(many, since=101):
    """More addresses from which clients may come. Which half of them somebody new is in follows from the address."""
    all = [f"10.9.0.{number}" for number in random.sample(range(since, since + 2 * many), many)]
    for one in all:
        run("ip", "addr", "add", f"{one}/24", "dev", "wire")
    return all


def of_each(clients, addresses):
    """Which machines have the connections from an address: it should be one."""
    by = clients.by()
    return {one: sorted({who for name, who in by.items() if name.startswith(f"{one}:")}) for one in addresses}


def come_and_come(clients, addresses, over):
    """One connection after the other from these addresses, while the machine divides. The longer that takes the slower
    they come: or else a computer that is slow already gets more to do by it, until nobody is served in time."""
    many = 0
    while not over.is_set():
        for one in addresses:
            try:
                Client(clients.all, source=one)
            except OSError as error:
                result("whoever comes meanwhile gets in", False, error)
            many += 1
            time.sleep(0.01 * (1 + many / 50))


def world_together():
    print("== all connections from one address stay together, those that come meanwhile as well")
    world(0)
    addresses, over = from_addresses(8), threading.Event()
    clients = Clients(0)
    for one in addresses * 3:
        Client(clients.all, source=one)
    come = [threading.Thread(target=come_and_come, args=(clients, [one], over), daemon=True) for one in addresses]
    for one in come:
        one.start()
    time.sleep(0.2)
    ended, said = split("--together")
    before = len(clients.all)
    time.sleep(1)
    over.set()
    for one in come:
        one.join()
    same("it is done", [ended, said[-600:] if ended else ""], [0, ""])
    result("they have come all the time", len(clients.all) > before + 8 and before > 100, [before, len(clients.all)])
    where = of_each(clients, addresses)
    same("each address has one machine", {one: who for one, who in where.items() if len(who) != 1}, {})
    same("half of them the copy", sorted(who[0] for who in where.values()), sorted([copy()] * 4 + ["original"] * 4))
    same("and nobody has noticed", clients.wrong(), [])
    news = Clients(0)
    others = from_addresses(24, 121)
    for one in others * 3 + addresses:
        Client(news.all, source=one)
    there = of_each(news, others)
    same("whoever is new has one machine as well", {one: who for one, who in there.items() if len(who) != 1}, {})
    same("one of the two", {who[0] for who in there.values()}, {"original", copy()})
    same("it divides again", split("--together")[0], 0)
    second = copy(2)
    more = Clients(0)
    for one in (others + addresses) * 2:
        Client(more.all, source=one)
    now, old = of_each(more, others + addresses), where | there
    same("still each has one", {one: who for one, who in now.items() if len(who) != 1}, {})
    moved = {one for one in now if now[one] != old[one]}
    same("only from the original has anybody gone, to the second copy", {(*old[one], *now[one]) for one in moved}, {("original", second)})
    was = [one for one in now if old[one] == ["original"]]
    same("half of those that it had", len(moved), len(was) // 2)
    same("whoever had left before is where he was", of_each(clients, addresses), {one: now[one] for one in addresses})
    same("nobody has heard anything wrong", clients.wrong() + news.wrong() + more.wrong(), [])
    for number in (1, 2):
        same("it ends", cleave("drain", number, "--within", 0)[0], 0)
    settled()
    late = Clients(0)
    for one in addresses:
        Client(late.all, source=one)
    same("then all come to the original", set(late.by().values()), {"original"})


def together_killed(step, stands):
    print(f"== those who stay together, and it is killed at: {step}")
    world(0)
    addresses, clients = from_addresses(12), Clients(0)
    for one in addresses * 2:
        Client(clients.all, source=one)
    has("it is killed", split("--together", die_at=step)[1], f"killed at: {step}")
    if stands:
        wait(lambda: "and to [1]" in cleave("show")[1])  # not before: until then all who are new stay
    else:
        settled()
    for one in addresses:
        Client(clients.all, source=one)
    where = [who[0] if len(who) == 1 else who for who in of_each(clients, addresses).values()]
    same("each has one machine", sorted(where, key=str), sorted([copy()] * 6 + ["original"] * 6 if stands else ["original"] * 12))
    same("nobody has noticed", clients.wrong(), [])
    if stands:
        same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
        settled()


def world_together_undone():
    together_killed("held", False)


def world_together_undone_later():
    print("== the second time that they are divided comes to nothing, and whoever was to leave then stays with his others")
    world(0)
    addresses, clients = from_addresses(32), Clients(0)
    for one in addresses * 2:
        Client(clients.all, source=one)
    same("it is done", split("--together")[0], 0)
    before = of_each(clients, addresses)
    has("the second time it is killed", split("--together", die_at="held")[1], "killed at: held")
    result("and undone", wait(lambda: len(journals()) == 1, 30), journals())
    for one in addresses:
        Client(clients.all, source=one)
    same("each is where he was, with what he begins now", of_each(clients, addresses), before)
    same("half of them the copy", sorted(who[0] for who in before.values()), sorted([copy()] * 16 + ["original"] * 16))
    same("nobody has noticed", clients.wrong(), [])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def world_together_finished():
    together_killed("given", True)


def world_one_address():
    print("== somebody leaves with all that he has, and what he begins later")
    clients = world(4)
    [his] = from_addresses(1)
    own, over = Clients(3, source=his), threading.Event()
    come = threading.Thread(target=come_and_come, args=(own, [his], over), daemon=True)
    come.start()
    same("it is done", split("--peer", his)[0], 0)
    time.sleep(0.5)
    over.set()
    come.join()
    by = own.by()
    for one in own.all:
        if by.get(one.name) == "original":
            print(f"{one.name} began {one.begun:.3f}, was let in {one.met:.3f}, and the original knows {known('mch_0').get(one.name)}")
            print("".join(line for line in open(f"{PLAY}/calls") if abs(float(line.split()[0]) - one.met) < 1.5))
            [place] = glob.glob(f"/proc/{pid('mch_0')}/root{JOURNALS}/split-*")
            for file in ("homes", "leave", "rest", "given"):
                if os.path.exists(f"{place}/{file}"):
                    text = open(f"{place}/{file}").read()
                    print(f"{file}: {one.name in text}, {len(text.split())}: {text[:300]}")
    same("all that is his is at the copy", set(by.values()), {copy()})
    time.sleep(2)
    same("and what he begins when it has been done for a while", count(Clients(4, source=his).by()), {copy(): 4})
    same("nobody else, and nobody new", [count(clients.by()), count(Clients(12).by())], [{"original": 4}, {"original": 12}])
    asked = re.search(r"exec .* mch_0 -- \S* clients rest ", open(f"{PLAY}/calls").read())
    result("the original is to end those as well whom its server takes only now", asked, "it is not asked to")
    same("and nobody has noticed", clients.wrong() + own.wrong(), [])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()
    same("then he comes to the original", set(Clients(3, source=his).by().values()), {"original"})


def world_one_begins():
    print("== somebody leaves with all that he has, and with what he has only begun: he has not heard the answer yet")
    clients = world(4)
    [his] = from_addresses(1)
    own = Clients(3, source=his)
    with open(f"{PLAY}/slow-machine-create", "w") as file:
        file.write("2.5")
    open(f"{PLAY}/calls", "a").close()
    asked = lambda words: len(re.findall(f" {words}", open(f"{PLAY}/calls").read()))
    run("nft", f"table ip deaf {{ chain comes {{ type filter hook input priority 0; ip daddr {his} tcp flags & (syn | ack) == syn | ack drop; }}; }}")
    done = []
    begun = threading.Thread(target=lambda: done.append(split("--peer", his)), daemon=True)
    begun.start()
    all = []
    while not asked("clients again ") and begun.is_alive():
        all.append(threading.Thread(target=Client, args=(own.all,), kwargs={"source": his}, daemon=True))
        all[-1].start()
        time.sleep(0.1)
    same("they are held", wait(lambda: asked("machine create ")), 1)
    run("nft", "delete table ip deaf")
    begun.join()
    same("it is done", done[0][0], 0)
    for one in all:
        one.join()
    result("some have begun before that", len(all) > 5, len(all))
    same("all that is his is at the copy", count(own.by()), {copy(): 3 + len(all)})
    same("and nobody has noticed", clients.wrong() + own.wrong(), [])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def world_again():
    print("== it divides again, and they end one after the other")
    clients = world(12)
    same("it is done", split()[0], 0)
    since = time.monotonic()
    same("and again", split()[0], 0)
    result("without waiting for those who have left before", time.monotonic() - since < 9, time.monotonic() - since)
    counted = count(clients.by())
    same("there are three", sorted(counted.values()), [3, 3, 6])
    news = Clients(60)
    counted = count(news.by())
    result("new ones go to all three", len(counted) == 3 and min(counted.values()) >= 8, counted)
    second = copy(2)
    same("one ends", cleave("drain", 1, "--within", 0)[0], 0)
    same("the other stands", count(news.by()).get(second), counted[second])
    has("and shares with the original", cleave("show")[1], "to the original and to [2]")
    same("it ends too", cleave("drain", 2, "--within", 0)[0], 0)
    settled()
    same("nobody has heard anything wrong", [one.wrong for one in clients.all + news.all if one.wrong], [])


def world_keeper():
    print("== nobody stays with it any more")
    clients = world(6)
    same("it is done", split()[0], 0)
    keeper = lambda: run("pgrep", "-f", "settle --until-done", check=False).split()
    wait(keeper)
    for one in keeper():
        os.kill(int(one), signal.SIGKILL)
    same("it stands", count(clients.by()), {"original": 3, copy(): 3})
    has("who asks hears of it, whoever that is", cleave("settle")[1], "stands, 3 connections at the copy " + copy())
    wait(keeper)
    same("and it is looked after again", len(keeper()), 1)
    for one in keeper():
        os.kill(int(one), signal.SIGKILL)
    # One who has left comes again by the port that he had, and gets to the original. It is not he who left.
    [gone] = [one for one in clients.all if one.by == copy().encode()][:1]
    port, one = gone.sock.getsockname()[1], gone
    again = Clients(0)
    while one.by != b"original":
        one.sock.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
        one.leaves = True
        wait(lambda: one.over)
        one = Client(again.all, own=port)
        again.by()
    same("somebody looks after it", cleave("settle")[0], 0)
    wait(keeper)
    time.sleep(1)
    again.by()
    same("whoever comes later by the port of one who has left stays", one.over, None)
    for one in keeper():
        os.kill(int(one), signal.SIGKILL)
    same("without anybody it can be ended", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


FIN, SYN, RST, ACK = 1, 2, 4, 16


def says(port, flags, other=0, by=OUTSIDE, to=ORIGINAL, door=PORT, number=None, bits=0):
    """A segment comes from a client's port that the client has not sent, with a number out of the blue, or another one."""
    number = port * 7919 + other * 104729 if number is None else number % (1 << 32)
    ends = socket.inet_aton(by), socket.inet_aton(to)
    segment = struct.pack("!HHIIBBHHH", port, door, number, 0, 5 << 4 | bits, flags, 64240, 0, 0)
    total = sum(struct.unpack("!16H", ends[0] + ends[1] + struct.pack("!HH", 6, 20) + segment))
    total = (total & 0xFFFF) + (total >> 16)
    segment = segment[:16] + struct.pack("!H", ~(total + (total >> 16)) & 0xFFFF) + segment[18:]
    with socket.socket(socket.AF_INET, socket.SOCK_RAW, socket.IPPROTO_RAW) as out:
        out.sendto(struct.pack("!BBHHHBBH4s4s", 0x45, 0, 40, 1, 0, 64, 6, 0, *ends) + segment, (to, 0))


def says_nearly(clients, card, to=ORIGINAL, door=PORT):
    """The same with numbers that are just before what the client says now."""
    ahead = {one.sock.getsockname(): None for one in clients}
    with socket.socket(socket.AF_PACKET, socket.SOCK_RAW, socket.htons(3)) as tap:  # it hears what goes out as well
        tap.bind((card, 0))
        tap.settimeout(5)
        while None in ahead.values():
            frame = tap.recv(1 << 16)
            port, other, number = struct.unpack("!HHI", frame[34:42].ljust(8, b"\0"))
            who = socket.inet_ntoa(frame[26:30].ljust(4, b"\0")), port
            if frame[12:14] == b"\x08\x00" and frame[23] == 6 and other == door and ahead.get(who, 0) is None:
                ahead[who] = number
    for before in range(1, 9):  # half of these fall to the copy
        for (own, port), number in ahead.items():
            says(port, SYN, 0, own, to, door, number - 1000 * before)


def says_while_they_wait(says):
    """The same just when they wait for the original's answers, and say nothing themselves."""
    os.kill(int(pid("mch_0")), signal.SIGSTOP)
    time.sleep(0.2)
    for other in range(50, 60):  # half of these fall to the copy, and it has an answer only for the first ones
        says(other)
    time.sleep(0.1)
    os.kill(int(pid("mch_0")), signal.SIGCONT)


def raw(ports):
    """Begins connections by these ports as often as it is called, and never goes on with one."""

    def begin():
        for port in ports:
            says(port, SYN)

    run("nft", "add table ip quiet; add chain ip quiet out { type filter hook output priority 0; }; add rule ip quiet out tcp flags rst drop")
    return begin


def world_gone():
    print("== some never come all the way, and others go without a word")
    clients = world(4)
    [his] = from_addresses(1)
    own = Clients(3, source=his)
    same("it is done", split("--peer", his)[0], 0)
    same("again, for everybody", split()[0], 0)
    first, second = copy(1), copy(2)
    was = shown()
    run(*inside(second, "sh", "-c", "echo 0 >/proc/sys/net/ipv4/tcp_synack_retries"))
    raw(range(20000, 20024))()
    result("some have begun", wait(lambda: len(shown()) > len(was) + 3), [was, shown()])
    same("nothing is kept of those who never come", wait(lambda: shown() == was, 20), True)
    same("everybody else is where he was", [count(own.by()), sorted(count(clients.by()).values())], [{first: 3}, [2, 2]])
    run("nft", f"add rule ip quiet out ip saddr {his} drop")
    since = time.monotonic()
    same("the time that they have is over, whether they hear it or not", cleave("drain", 1, "--within", 1)[0], 0)
    result("and nobody waits much longer", time.monotonic() - since < 22, time.monotonic() - since)
    same("the others go on", [sorted(count(clients.by()).values()), clients.wrong()], [[2, 2], []])
    same("it can end", cleave("drain", 2, "--within", 0)[0], 0)
    settled()


def strays(*to):
    clients = world(12)
    quiet = [socket.create_connection((ORIGINAL, PORT), timeout=10) for _ in range(8)]
    port = lambda sock: sock.getsockname()[1]
    is_here = lambda sock: any(one.endswith(f":{port(sock)}") for one in shown())
    same("it is done", split("--take", "1/2", *to)[0], 0)
    by, at_copy = clients.by(), [is_here(one) for one in quiet]
    result("there are some of each kind in both", {"original", copy()} <= {*by.values()} and any(at_copy), [by, at_copy])
    for other in range(6):  # half of these fall to the copy, whoever has the connection
        for one in clients.all:
            says(port(one.sock), SYN, other)
        time.sleep(0.2)
    says_nearly(clients.all, "wire")
    time.sleep(1)
    says_while_they_wait(lambda other: [says(port(one.sock), SYN, other) for one in clients.all])
    same("whoever waits for an answer gets it", go_on(clients.all), [])
    same("one that begins a connection changes nothing for those who are connected", [clients.by(), clients.wrong()], [by, []])
    # One goes without a word, and knows nothing of it when he comes again. Another one really breaks off.
    lost, broken = [one for one in clients.all if one.by == copy().encode()][:2]
    lost.over = "it is lost"
    name = lost.sock.getsockname()
    lost.sock.setsockopt(socket.IPPROTO_TCP, 19, 1)  # TCP_REPAIR: its end is not said
    lost.sock.close()
    again = Client(clients.all, own=name[1])
    result("who knows nothing of his connection any more begins another one", clients.by()[again.name] in ("original", copy()), again.over)
    broken.sock.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
    its = broken.sock.getsockname()[1]
    broken.leaves = True
    same("one who has broken off is forgotten", wait(lambda: not any(one.endswith(f":{its}") for one in shown()), 15), True)
    for one in quiet:
        says(port(one), RST)
    same("the copy shall go", cleave("drain", 1, "--detach")[0], 0)
    time.sleep(8)
    for one in quiet:
        one.settimeout(5)
        one.sendall(b"1\n")
    said = [one.recv(1 << 16).split()[1].decode() == copy() for one in quiet]
    same("one that breaks off changes nothing for those who only say nothing just now", said, at_copy)
    same("then it goes", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def hears_nothing(what="tcp flags & (syn | ack) == syn"):
    """The copy, of those who come to it. Gives what ends that."""
    run(*inside(copy(), "nft", f"table ip deaf {{ chain comes {{ type filter hook input priority 0; ip saddr != 127.0.0.1 {what} drop; }}; }}"))
    return lambda: run(*inside(copy(), "nft", "delete table ip deaf"))


def told_late(what):
    """As long as this is not removed nobody hears what the next one has found that is asked for this."""
    with open(f"{PLAY}/tells-late.new", "w") as file:
        file.write(what)
    os.rename(f"{PLAY}/tells-late.new", f"{PLAY}/tells-late")


def begin_there(all, many, **more):
    """So many more begin a connection, and wait for it. Gives those who wait."""
    each = [threading.Thread(target=lambda: Client(all, **more), daemon=True) for _ in range(many)]
    for one in each:
        one.start()
    return each


def world_asks_again():
    print("== the copy hears nothing of some who begin, and says for the second time that it does not know them. Before that is heard it does")
    clients, news, found = world(4), Clients(0), f"{PLAY}/found"
    same("it divides", split()[0], 0)
    told_late("clients still")
    same("the copy has said whom it has", wait(lambda: os.path.exists(found), 20), True)
    hears = hears_nothing()
    each = begin_there(news.all, 16)
    time.sleep(0.5)
    waits = sum(one.is_alive() for one in each)
    result("then some begin, of whom it hears nothing", 0 < waits < 16, waits)
    told_late("clients still")
    os.unlink(found)
    same("it has said so again", wait(lambda: os.path.exists(found), 20), True)
    hears()
    for one in each:
        one.join(8)
    same("now it hears them", len(news.all), 16)
    os.unlink(found)
    time.sleep(1)
    same("they are with the copy, and stay there", [count(news.by()), go_on(news.all), news.wrong()], [{"original": 16 - waits, copy(): waits}, [], []])
    same("nobody has noticed", [count(clients.by()), clients.wrong()], [{"original": 2, copy(): 2}, []])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def world_stray():
    print("== segments come that no client has sent")
    strays()


def world_stray_elsewhere():
    print("== the same, and the copy is on another worker")
    strays("--to", "worker-1")


def believed(quiet, door, says):
    """Whoever has said nothing for a while is said to have gone, and to have come again: he has not. Gives who serves him."""
    for one in quiet:
        own, port = one.getsockname()
        says(port, FIN, 1, own, *door)
        says(port, RST, 2, own, *door)
        says(port, SYN, 3, own, *door)
        says(port, SYN, 4, own, *door, bits=8)  # it is said to have been decided at the edge whose he is
        says(port, SYN, 5, own, *door)
    time.sleep(0.5)
    said = []
    for one in quiet:
        one.settimeout(5)
        try:
            one.sendall(b"1\n")
            said.append((one.recv(1 << 16) or b"nobody over").split()[1].decode())
        except OSError as error:
            said.append(error.strerror or "nobody")
    return said


def world_stray_believed():
    print("== segments come that say that a client has gone, and is there again")
    world(4)
    quiet = [socket.create_connection((ORIGINAL, PORT), timeout=10) for _ in range(8)]
    same("it is done", split("--take", "1/1")[0], 0)
    same("whoever has said nothing meanwhile is still the copy's", believed(quiet, (ORIGINAL, PORT), says), [copy()] * 8)
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def world_direct_believed():
    print("== the same, and they come from outside")
    world(0)
    come, quiet = edge(), []
    for _ in range(8):
        come.out_there(lambda: quiet.append(socket.create_connection(DOOR, timeout=10)))
    same("it is done", split("--take", "1/1", "--to", "worker-1", "--edge", come.words)[0], 0)
    says_there = lambda *words, **more: come.out_there(lambda: says(*words, **more))
    same("whoever has said nothing meanwhile is still the copy's", believed(quiet, DOOR, says_there), [copy()] * 8)
    same("and so he is when he has said something", believed(quiet, DOOR, says_there), [copy()] * 8)
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def world_comes_after():
    print("== a terminal is closed while nobody speaks, and then Virtax does not answer for a while")
    clients = world(4)
    with open(f"{PLAY}/slow-machine-create", "w") as file:
        file.write("20")
    begun = subprocess.Popen([CLEAVE, "split", "web", "--port", str(PORT)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, process_group=0)
    same("they are held", wait(lambda: "owned by nobody" in cleave("show")[1], 20), True)
    open(f"{PLAY}/outage", "w").close()
    os.killpg(begun.pid, signal.SIGKILL)
    begun.wait()
    same("all are the original's", count(clients.by()), {"original": 4})
    result("at once, and not when the time is over", max(one.longest for one in clients.all) < 8, [one.longest for one in clients.all])
    time.sleep(1.5)
    same("it is not settled as long as Virtax does not answer", journals(), ["1.json"])
    os.unlink(f"{PLAY}/outage")
    same("and is tried again until it is", wait(lambda: not journals(), 30), True)
    has("who asks then hears where it was looked", cleave("settle")[1], f"nothing is open in {JOURNALS}")
    settled()
    same("nobody has noticed", clients.wrong(), [])


def world_comes_late():
    print("== what a killed command had ordered is there only when somebody has tidied up after it")
    clients = world(4)
    with open(f"{PLAY}/late-machine-capture", "w") as file:
        file.write("network list")  # the last thing for which he looks
    begun = subprocess.Popen([CLEAVE, "split", "web", "--port", str(PORT)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, process_group=0)
    same("it is ordered", wait(lambda: not os.path.exists(f"{PLAY}/late-machine-capture"), 20), True)
    begun.kill()
    begun.wait()
    same("whoever comes after it is done", wait(lambda: not journals(), 30), True)
    has("what was ordered had come meanwhile", open(f"{PLAY}/calls").read(), " point remove ")
    settled()
    same("all are the original's", [count(clients.by()), clients.wrong()], [{"original": 4}, []])


def world_killed_meanwhile():
    print("== the command is killed while Virtax does something for it")
    clients = world(4)
    with open(f"{PLAY}/slow-machine-capture", "w") as file:
        file.write("8")
    begun = subprocess.Popen([CLEAVE, "split", "web", "--port", str(PORT)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    same("it is ordered", wait(lambda: not os.path.exists(f"{PLAY}/slow-machine-capture"), 20), True)
    since = time.monotonic()
    begun.kill()
    begun.wait()
    same("whoever comes after it is done", wait(lambda: not journals(), 30), True)
    time.sleep(max(0, since + 9 - time.monotonic()))
    print("and what was ordered does not come after that")
    settled()
    same("all are the original's", [count(clients.by()), clients.wrong()], [{"original": 4}, []])


def world_nobody_reads():
    print("== nobody hears any more what it says")
    clients = world(4)
    hears, says = os.pipe()
    os.close(hears)
    ended = subprocess.run([CLEAVE, "split", "web", "--port", str(PORT)], stdout=says, stderr=says, timeout=80).returncode
    os.close(says)
    same("it is done all the same", [ended, count(clients.by())], [0, {"original": 2, copy(): 2}])
    same("nobody has noticed", clients.wrong(), [])


def world_refuses():
    print("== what Cleave has put into the copy says that it cannot be done")
    clients = world(4)
    with open(f"{PLAY}/refuses", "w") as file:
        file.write(" take ")
    ended, said = split()
    same("that holds, and it is not asked again", ended, 1)
    has("and it says why", said, "the test does not want it")
    settled()
    same("all are the original's", [count(clients.by()), clients.wrong()], [{"original": 4}, []])


def world_told_twice():
    print("== they have a while, and then it is asked again that they go")
    clients = world(4)
    same("it is done", split()[0], 0)
    since = time.monotonic()
    same("they have 3 s", cleave("drain", 1, "--within", 3, "--detach")[0], 0)
    same("and still have, when somebody waits for it", cleave("drain", 1)[0], 0)
    result("no less and no more", 3 <= time.monotonic() - since < 20, time.monotonic() - since)
    settled()
    same("the others go on", sum(not one.over for one in clients.all), 2)


def world_together_meanwhile():
    print("== one copy of those who are together goes just when another one comes")
    world(0)
    addresses, clients = from_addresses(12), Clients(0)
    for one in addresses:
        Client(clients.all, source=one)
    same("it is done", split("--together")[0], 0)
    with open(f"{PLAY}/slow-machine-create", "w") as file:
        file.write("4")
    second = subprocess.Popen([CLEAVE, "split", "web", "--port", str(PORT), "--together"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    wait(lambda: not os.path.exists(f"{PLAY}/slow-machine-create"))
    same("the first ends", cleave("drain", 1, "--within", 0, "--detach")[0], 0)
    same("while the second is made", second.poll(), None)
    said = second.communicate(timeout=30)[0]
    same("which is done", [second.returncode, said[-600:] if second.returncode else ""], [0, ""])
    news, others = Clients(0), from_addresses(12, 141)
    for one in others * 4:
        Client(news.all, source=one)
    there = of_each(news, others)
    same("whoever is new has one machine", {one: who for one, who in there.items() if len(who) != 1}, {})
    same("one of the two", {who[0] for who in there.values()}, {"original", copy(2)})
    same("it ends too", cleave("drain", 2, "--within", 0)[0], 0)
    settled()


def world_full():
    print("== there are as many copies as there can be")
    clients = world(40)
    for number in range(1, 8):
        same(f"copy {number}", split("--take", "1/20")[0], 0)
    ended, said = split("--take", "1/20")
    has("one more is refused before anybody waits", said if ended else "it is done", f"port {PORT} is shared with 7 copies already")
    same("nobody has noticed", [clients.wrong(), len(journals())], [[], 7])
    same("one goes", cleave("drain", 3, "--within", 0)[0], 0)
    same("and there is room", split("--take", "1/20")[0], 0)


def world_rests():
    print("== the copy is paused for a while")
    clients = world(6)
    same("it is done", split()[0], 0)
    vx("machine", "pause", copy())
    result("nobody new is sent to it", wait(lambda: "new ones go" not in cleave("show")[1]), cleave("show")[1])
    has("who asks hears of it", cleave("settle")[1], "waits for its copy, which does not run now, 3 connections")
    same("they go to the original", count(Clients(12).by()), {"original": 12})
    vx("machine", "resume", copy())
    result("then they are again", wait(lambda: "new ones go" in cleave("show")[1]), cleave("show")[1])
    same("and who was there goes on", [count(clients.by()), clients.wrong()], [{"original": 3, copy(): 3}, []])
    same("new ones go to both", len(count(Clients(20).by())), 2)
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def world_starts_again():
    print("== the copy starts again, and has forgotten everybody")
    clients = world(6)
    same("it is done", split()[0], 0)
    run(*inside(copy(), "ip", "addr", "del", f"{ORIGINAL}/32", "dev", "lo"))
    result("nobody new is sent to it", wait(lambda: "new ones go" not in cleave("show")[1]), cleave("show")[1])
    has("who asks hears of it", cleave("settle")[1], "is over: its copy does not run, or has started again")
    same("new ones go to the original", count(Clients(12).by()), {"original": 12})
    result("whoever was there hears that it is over", wait(lambda: sum(bool(one.over) for one in clients.all) == 3, 15), [one.over for one in clients.all])
    same("it can be ended", cleave("drain", 1)[0], 0)
    settled()


def world_copy_dies():
    print("== the copy dies")
    clients = world(6)
    same("it is done", split()[0], 0)
    vx("machine", "stop", copy())
    same("whoever comes just then gets in all the same", count(Clients(12).by()), {"original": 12})
    result("nobody new is sent to it", wait(lambda: "new ones go" not in cleave("show")[1]), cleave("show")[1])
    same("they go to the original", count(Clients(12).by()), {"original": 12})
    has("who asks hears of it", cleave("settle")[1], "is over: its copy does not run")
    same("it can be ended", cleave("drain", 1)[0], 0)
    settled()
    result("whoever was there hears that it is over", wait(lambda: sum(bool(one.over) for one in clients.all) == 3, 15), [one.over for one in clients.all])
    same("the others go on", count(clients.by()).get("original"), 3)


def is_here(id):
    return os.path.exists(f"/sys/class/net/{run(CLEAVE, 'tap', id)}")


def world_elsewhere():
    print("== the copy moves to another worker, and everybody goes on")
    Client.wide = b"0" * 4000  # and so what they say is longer than a frame, too
    clients = world(10)
    same("where the machine is it cannot go", [split("--to", "worker-0")[0], journals()], [1, []])
    ended, said = split("--to", "worker-1")
    same("it is done", [ended, said[-600:] if ended else ""], [0, ""])
    has("and says so", said, "the copy runs on worker-1")
    same("so it does", [json.loads(vx("machine", "get", copy()))["on"], is_here(copy())], ["worker-1", False])
    by = clients.by()
    same("half of them goes on with the copy", count(by), {"original": 5, copy(): 5})
    news = Clients(40)
    counted = count(news.by())
    result("new ones go to both", min(counted.get("original", 0), counted.get(copy(), 0)) >= 8 and len(counted) == 2, counted)
    same("nobody has noticed", clients.wrong() + news.wrong(), [])
    result("nor waited for long", max(one.longest for one in clients.all) < 5, max(one.longest for one in clients.all))
    result("no more ways than connections", cleave("show")[1].count("stands for") <= 5 + counted[copy()], cleave("show")[1])
    # One who has left comes again by the port that he had.
    [gone] = [one for one in clients.all if one.by == copy().encode()][:1]
    port = gone.sock.getsockname()[1]
    gone.sock.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
    gone.leaves = True
    wait(lambda: gone.over)
    where = set()
    for _ in range(12):
        again = Clients(0)
        one = Client(again.all, own=port)
        where |= set(again.by().values())
        same("whoever comes again by the port that he had is served", one.wrong, None)
        one.sock.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
        one.leaves = True
        wait(lambda: one.over)
    same("by one or the other", where, {"original", copy()})
    result("nor are there more ways by that", cleave("show")[1].count("stands for") <= 5 + counted[copy()], cleave("show")[1])
    # A way is a port of the original's, to which anybody else may speak as well.
    way = int(next(line for line in cleave("show")[1].splitlines() if "stands for" in line).split(":")[1].split()[0])
    talk = "import socket; s = socket.socket(); s.settimeout(3); s.bind(('', %d)); s.connect(('%s', %d))"
    has("and it does not take that for the copy's", subprocess.run(["python3", "-c", talk % (PORT, ORIGINAL, way)], capture_output=True, text=True).stderr, "refused")
    same("it can end", cleave("drain", 1, "--within", 1)[0], 0)
    settled()
    same("the others go on", {one.over for one in clients.all + news.all if one.by == b"original"}, {None})


def world_comes_back():
    print("== there is less to do: the copy comes back from the other worker, and then it ends")
    clients = world(10)
    same("it is done", split("--to", "worker-1")[0], 0)
    same("some are served there", [count(clients.by()), is_here(copy())], [{"original": 5, copy(): 5}, False])
    for there, here in (("worker-0", True), ("worker-1", False), ("worker-0", True)):
        same(f"it moves to {there}", [vx("machine", "move", copy(), "--to", there), is_here(copy())], ["", here])
        same("everybody goes on", count(clients.by()), {"original": 5, copy(): 5})
        same("and new ones go to both", len(count(Clients(20).by())), 2)
    same("nobody has noticed", clients.wrong(), [])
    result("nor waited for long", max(one.longest for one in clients.all) < 5, max(one.longest for one in clients.all))
    same("it can end", cleave("drain", 1, "--within", 1)[0], 0)
    settled()
    same("the others go on", {one.over for one in clients.all if one.by == b"original"}, {None})


def at_the_edge(come, *words, **more):
    return run(*come.there, f"{JOURNALS}/edge", "edge", *words, env=os.environ | {"CLEAVE_CARD": "outside"}, **more)


def left_at_the_edge(come):
    """What is pinned there, and which public ports there are."""
    pins = run(*come.there, "sh", "-c", "ls /sys/fs/bpf/cleave 2>/dev/null || :").split()
    return [pins, [one["name"] for one in json.loads(vx("port", "list"))["ports"]]]


def go_on(clients, seconds=1.0):
    """Those who do not."""
    before = {one: one.answers for one in clients}
    time.sleep(seconds)
    return [one.name for one in clients if one.over or one.wrong or one.answers < before[one] + 10]


def divided(come, *words, many=12):
    clients = come(many)
    ended, said = split("--to", "worker-1", "--edge", come.words, *words)
    same("it is done", [ended, said[-900:] if ended else ""], [0, ""])
    has("and says so", said, "from outside need the original no more")
    clients.by()  # each has had an answer since
    return clients


def hush(come, clients, there=None, port=None):
    """By the port that they know they can say nothing from now on, and hear nothing. Gives what ends that, and says how
    much they have heard by others."""
    there, port = there or come.out_there, port or DOOR[1]
    ports = "{ " + ", ".join(one.name.split(":")[1] for one in clients) + " }"
    comes = f"chain comes {{ type filter hook input priority 0; tcp sport {port} tcp dport {ports} drop; tcp dport {ports} counter; }}"
    goes = f"chain goes {{ type filter hook output priority 0; tcp dport {port} tcp sport {ports} drop; }}"
    # First they hear nothing, and ask: so whoever serves them has said something that he has to say again.
    there(lambda: run("nft", f"table ip hush {{ {comes}; }}"))
    time.sleep(0.2)
    there(lambda: run("nft", f"table ip hush {{ {goes}; }}"))

    def speak():
        heard = there(lambda: run("nft", "list", "chain", "ip", "hush", "comes"))
        there(lambda: run("nft", "delete table ip hush"))
        return int(heard.split("counter packets ")[1].split()[0])

    return speak


def begin_again():
    """The original is started again, with another disk, and serves."""
    vx("machine", "start", "mch_0")
    result("it serves again", wait(lambda: log("original").count("serves") == 2), log("original"))


def world_direct():
    print("== those who come from outside go to the copy without the original, and without its worker")
    inner = world(6)
    come = edge()
    clients = divided(come)
    same("half of all go on with the copy", count(clients.by() | inner.by()), {"original": 9, copy(): 9})
    was = shown()
    news = come(40)
    counted = count(news.by())
    result("new ones go to both", min(counted.get("original", 0), counted.get(copy(), 0)) >= 8 and len(counted) == 2, counted)
    same("and to the copy without the original's worker", [one for one in shown() if one not in was], [])
    same("nobody has noticed", clients.wrong() + news.wrong() + inner.wrong(), [])
    those = [one for one in clients.all + news.all if one.by == copy().encode()]
    # Nothing of the original's is here any more, and nobody looks after it.
    keeper = run("pgrep", "-f", "settle --until-done").split()
    for one in keeper:
        os.kill(int(one), signal.SIGSTOP)
    vx("machine", "stop", "mch_0")
    same("the original is gone, and they go on", go_on(those), [])
    begun = time.monotonic()
    late = come(12)
    took = time.monotonic() - begun
    same("whoever comes gets in all the same", count(late.by()), {copy(): 12})
    result("when he asks for the second time", took < 12 * 1.5, took)
    for one in keeper:
        os.kill(int(one), signal.SIGCONT)
    result("then it is known", wait(lambda: "all new ones" in at_the_edge(come, "show"), 20), at_the_edge(come, "show"))
    begun = time.monotonic()
    late = come(20)
    took = time.monotonic() - begun
    same("and they get in", count(late.by()), {copy(): 20})
    result("at once", took < 0.5, took)
    time.sleep(7)  # whoever looks after it has nothing to do by now but to look
    begin_again()
    result("the original is started again", wait(lambda: "a part of the new ones" in at_the_edge(come, "show"), 15), at_the_edge(come, "show"))
    same("new ones go to both", len(count(come(20).by())), 2)
    same("nobody has noticed", go_on(those + late.all), [])
    # It has another disk now, on which this program is not. Somebody else comes after, and finds that.
    for one in run("pgrep", "-f", "settle --until-done").split():
        os.kill(int(one), signal.SIGKILL)
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()
    same("nor at the edge", left_at_the_edge(come), [[], ["web"]])


def world_direct_ends():
    print("== they have come directly, and then the copy ends")
    world(0)
    come = edge()
    clients = divided(come)
    news = come(40)
    counted = count(news.by())
    same("it stands", cleave("settle")[0], 0)
    has("who asks hears how many are there", cleave("settle")[1], f"stands, {6 + counted[copy()]} connections at the copy")
    same("the copy shall go", cleave("drain", 1, "--detach")[0], 0)
    same("new ones go to the original", count(come(20).by()), {"original": 20})
    those = [one for one in clients.all + news.all if one.by == copy().encode()]
    same("whoever is there stays", go_on(those, 5), [])
    for one in those:
        one.leaves = True
    settled()
    same("nor at the edge", left_at_the_edge(come), [[], ["web"]])
    same("the others go on", [one.over for one in clients.all + news.all if one not in those and one.over], [])
    print("== and once more, for those who do not go by themselves")
    clients = divided(come)
    ended, said = cleave("drain", 1, "--within", 0)
    same("it can end", ended, 0)
    same("nobody is there again who has gone", "connection" in said.partition("nobody at the copy")[2], False)
    settled()
    same("nor at the edge", left_at_the_edge(come), [[], ["web"]])


def world_direct_lost():
    print("== the copy is gone, and whoever looks after it has just begun, and knows nobody yet")
    world(0)
    come = edge()
    clients = divided(come)
    those = [one for one in clients.all if one.by == copy().encode()]
    has("they are led there", at_the_edge(come, "show"), f"{len(those)} are led to")
    for one in run("pgrep", "-f", "settle --until-done").split():
        os.kill(int(one), signal.SIGKILL)
    same("nobody looks after it", wait(lambda: not run("pgrep", "-f", "settle --until-done", check=False)), True)
    vx("machine", "stop", copy())
    cleave("settle")
    # Until then whatever they say gets to nobody.
    result("soon nobody is led there any more", wait(lambda: ": 0 are led to" in at_the_edge(come, "show"), 20), at_the_edge(come, "show"))
    same("new ones go to the original", count(come(12).by()), {"original": 12})
    same("the others go on", go_on([one for one in clients.all if one not in those]), [])
    ends_well(come)


def world_direct_breaks():
    print("== they have said that nothing more comes, and the copy has not: they break off what they hear of it")
    world(0)
    come = edge()
    clients = divided(come)
    news = come(12)  # of those the original's worker knows nothing
    news.by()
    those = [one for one in clients.all + news.all if one.by == copy().encode()]
    ports = "{ " + ", ".join(one.name.split(":")[1] for one in those) + " }"
    comes = f"chain comes {{ type filter hook input priority 0; tcp dport {ports} drop; }}"
    come.out_there(lambda: run("nft", f"table ip deaf {{ {comes}; }}"))
    time.sleep(0.3)
    for one in those:
        one.leaves = True
    wait(lambda: all(one.over for one in those))
    time.sleep(0.5)
    left = lambda: {one.name for one in those} & set(known(copy()))
    same("the copy has something to say to them yet", len(left()), len(those))
    run("nft", f"table ip strays {{ chain heard {{ type filter hook prerouting priority 0; ip daddr {ORIGINAL} tcp flags & rst == rst counter; }}; }}")
    come.out_there(lambda: run("nft", "delete table ip deaf"))
    same("and hears that they are gone", [wait(lambda: not left(), 8), left()], [True, set()])
    has("which nobody says to the original", run("nft", "list table ip strays"), "counter packets 0 ")
    same("the others go on", go_on([one for one in clients.all + news.all if one not in those]), [])
    same("it can end", cleave("drain", 1)[0], 0)
    settled()


def world_direct_again():
    print("== one who came directly has left, and comes again by the port that he had")
    world(0)
    come = edge()
    clients = divided(come)
    where, end = set(), [one for one in clients.all if one.by == copy().encode()][:4]
    for number in range(30):
        one = end[number % 4]
        # Once it breaks off, and once it goes as it should, and the server says so first.
        how = struct.pack("ii", 1, 0)
        one.sock.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, how)
        own = one.sock.getsockname()
        one.leaves = True
        wait(lambda: one.over)
        again = come(1, own=own[1])
        where |= set(again.by().values())
        same("he is served", again.wrong(), [])
        end[number % 4] = again.all[0]
    same("by one or the other", where, {"original", copy()})
    same("nobody has noticed", go_on([one for one in clients.all if not one.leaves] + end), [])
    # It is said again who is there, and that changes nothing.
    time.sleep(35)
    same("nor later", go_on([one for one in clients.all if not one.leaves] + end), [])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def world_direct_forgotten():
    print("== the ingress node starts again, and knows nothing any more")
    world(0)
    come = edge()
    clients = divided(come)
    news = come(20)
    news.by()
    began = [one for one in news.all if one.by == copy().encode()]
    # Those who say something before it is told again are lost to it: they have begun there.
    news.pause.set()
    # Whoever stays with the split says there who is with the copy as soon as he has begun, and that is not to be now.
    time.sleep(3)
    keeper = run("pgrep", "-f", "settle --until-done").split()
    for one in keeper:
        os.kill(int(one), signal.SIGSTOP)
    # The copy goes on speaking to the others, by a port that they do not know, before they have said anything.
    speak = hush(come, [one for one in clients.all if one.by == copy().encode()])
    run(*come.there, "sh", "-c", "rm /sys/fs/bpf/cleave/*")
    time.sleep(1.5)
    heard = speak()
    result("they have heard the copy by a port that they do not know", heard > 0, heard)
    same("whoever was there before goes on by way of the original's worker", go_on(clients.all, 6), [])
    for one in keeper:
        os.kill(int(one), signal.SIGCONT)
    result("it is told again", wait(lambda: " are led to" in at_the_edge(come, "show"), 40), at_the_edge(come, "show"))
    time.sleep(1)
    news.pause.clear()
    same("everybody goes on", go_on(clients.all + news.all), [])
    same("and new ones go to both", len(count(come(20).by())), 2)
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def world_direct_alone():
    print("== the original's worker starts again, and knows nothing any more")
    world(0)
    open(f"{PLAY}/new-disk", "w").close()  # nor does the machine, which gets another disk
    come = edge()
    clients = divided(come)
    news = come(20)
    here = count(news.by())[copy()] + 6
    those = [one for one in clients.all + news.all if one.by == copy().encode()]
    for one in run("pgrep", "-f", "settle --until-done").split():
        os.kill(int(one), signal.SIGKILL)
    vx("machine", "stop", "mch_0")
    run("sh", "-c", "rm /sys/fs/bpf/cleave/*")
    same("whoever is with the copy goes on", [len(those), go_on(those)], [here, []])
    late = come(6)
    same("and others get in", count(late.by()), {copy(): 6})
    # By the original's address the copy knows somebody who does not come from outside.
    inner = f"import socket, time; one = socket.create_connection(('{ORIGINAL}', {PORT})); time.sleep(100)"
    subprocess.Popen(inside(copy(), "python3", "-c", inner), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    result("somebody is there from within", wait(lambda: any(name.startswith(f"{ORIGINAL}:") for name in known(copy()))), known(copy()))
    said, many, knows = cleave("settle")[1], f"stands, {here + 6} connections at the copy", known(copy())
    has("it is found again", said, "this worker has started again")
    theirs = ", ".join(how for name, how in knows.items() if name in {one.name for one in clients.all if one.by == b"original"})
    has(f"who asks hears how many are there, less the original's that it waits for ({theirs or 'none'})", said if many in said else f"{said}{knows}", many)
    has("and so does whoever asks once more", cleave("settle")[1], many)
    result("that the original is gone is known", wait(lambda: "all new ones" in at_the_edge(come, "show"), 15), at_the_edge(come, "show"))
    has("and only the copy's are led to it", at_the_edge(come, "show"), f": {here + 6} are led to")
    begin_again()
    result("the original is there as well", wait(lambda: "a part of the new ones" in at_the_edge(come, "show"), 15), at_the_edge(come, "show"))
    same("new ones go to both", len(count(come(20).by())), 2)
    same("nobody has noticed", go_on(those + late.all), [])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    wait(lambda: not journals(), 20)
    same("nothing is left of it", [journals(), made("machine"), left_at_the_edge(come)], [[], ["web"], [[], ["web"]]])


def world_direct_together():
    print("== whoever is of one address stays together, and comes directly all the same")
    world(0)
    come = edge()
    of_each = lambda: [come(3, source=f"10.7.0.{last}") for last in (2, 3, 4, 5)]
    by = lambda all: {name: who for clients in all for name, who in clients.by().items()}
    where = lambda all: {(name.split(":")[0], who) for name, who in by(all).items()}
    clients = of_each()
    ended, said = split("--to", "worker-1", "--edge", come.words, "--together")
    same("it is done", [ended, said[-900:] if ended else ""], [0, ""])
    has("and says so", said, "6 connections from outside need the original no more")
    at = where(clients)
    same("two addresses are with the copy", [count(by(clients)), len(at)], [{"original": 6, copy(): 6}, 4])
    same("whoever comes later goes where the others are", where(of_each()), at)
    vx("machine", "stop", "mch_0")
    result("the original is gone, and that is known", wait(lambda: "all new ones" in at_the_edge(come, "show"), 15), at_the_edge(come, "show"))
    same("now they all go to the copy", count(come(12, source="10.7.0.4").by()), {copy(): 12})
    same("nobody has noticed", go_on([one for some in clients for one in some.all if one.by == copy().encode()]), [])


def world_direct_beside():
    print("== there is another copy, of which nobody has said anything at the edge")
    world(0)
    come = edge()
    clients = come(12)
    same("it is divided", split()[0], 0)
    ended, said = split("--to", "worker-1", "--edge", come.words)
    same("and once more", [ended, said[-900:] if ended else ""], [0, ""])
    near, far = copy(1), copy(2)
    same("everybody goes on", count(clients.by()), {"original": 3, near: 6, far: 3})
    was, news = shown(), come(40)
    same("whoever comes from outside goes where it is decided there", set(news.by().values()), {"original", far})
    same("and nowhere else on the way", [one for one in shown() if one not in was], [])
    inner = Clients(40)
    same("the others go to all of them", set(inner.by().values()), {"original", near, far})
    same("nobody has noticed", clients.wrong() + news.wrong() + inner.wrong(), [])
    for cut in (1, 2):
        same("it can end", cleave("drain", cut, "--within", 0)[0], 0)
    settled()
    same("nor at the edge", left_at_the_edge(come), [[], ["web"]])


def world_direct_refuses():
    print("== the original runs, and nobody serves there")
    world(0)
    come = edge()
    clients = divided(come)
    those = [one for one in clients.all if one.by == copy().encode()]
    begins = f"tcp dport {PORT} tcp flags & (syn | ack) == syn"
    run(*inside("mch_0", "nft", f"add table ip shut; add chain ip shut comes {{ type filter hook input priority 0; }}; add rule ip shut comes {begins} reject with tcp reset"))
    same("nobody hears that", count(come(8).by()), {copy(): 8})
    run(*inside("mch_0", "nft", "delete table ip shut"))
    same("new ones go to both once somebody serves there", len(count(come(20).by())), 2)
    open(f"{PLAY}/serves-late", "w").close()
    vx("machine", "stop", "mch_0")
    vx("machine", "start", "mch_0")
    result("it is started again, and that is not enough", wait(lambda: is_here("mch_0") and "all new ones" in at_the_edge(come, "show"), 20), at_the_edge(come, "show"))
    time.sleep(5)
    begun = time.monotonic()
    late = come(12)
    took = time.monotonic() - begun
    same("nor is it later", count(late.by()), {copy(): 12})
    result("and nobody waits for it", took < 0.5, took)
    os.unlink(f"{PLAY}/serves-late")
    result("then somebody serves there", wait(lambda: "a part of the new ones" in at_the_edge(come, "show"), 15), at_the_edge(come, "show"))
    same("and new ones go to both", len(count(come(20).by())), 2)
    same("nobody has noticed", go_on(those + late.all), [])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()
    same("nor at the edge", left_at_the_edge(come), [[], ["web"]])


def world_direct_stray():
    print("== segments come from outside that no client has sent, and others come twice")
    world(0)
    come = edge()
    clients = divided(come)
    by, port = clients.by(), lambda one: one.sock.getsockname()[1]
    begin = lambda ports, other=0: come.out_there(lambda: [says(one, SYN, other, "10.7.0.2", *DOOR) for one in ports])
    for other in range(6):  # half of these fall to the copy, whoever has the connection
        begin([port(one) for one in clients.all], other)
        time.sleep(0.2)
    come.out_there(lambda: says_nearly(clients.all, "eth0", *DOOR))
    time.sleep(0.5)
    says_while_they_wait(lambda other: begin([port(one) for one in clients.all], other))
    same("whoever waits for an answer gets it", go_on(clients.all), [])

    def lost():
        """Who is lost, and what the two machines and the ingress node know of him."""
        gone, said = [one for one in clients.all if one.over or one.wrong], (log("original") + log(copy())).splitlines()
        ends = {id: known(id) for id in ("mch_0", copy())} if gone else {}
        return [(one.name, one.by, one.over, one.wrong, {id: all.get(one.name) for id, all in ends.items()}, [line for line in said if one.name in line]) for one in gone]

    same("nobody is lost by them", lost(), [])
    # Somebody else looks after it from now on, and the first that he does is to say at the edge who is with the copy.
    for one in run("pgrep", "-f", "settle --until-done").split():
        os.kill(int(one), signal.SIGKILL)
    same("it stands", cleave("settle")[0], 0)
    same("nor by whoever comes after", lost(), [])
    time.sleep(3)
    same("nor by what he says at the edge", [lost(), at_the_edge(come, "show") if lost() else ""], [[], ""])
    same("one that begins a connection changes nothing for those who are connected", [clients.by(), clients.wrong()], [by, []])
    led = lambda: int(at_the_edge(come, "show").split(" are led to")[0].rsplit(" ", 1)[1])
    come.out_there(lambda: raw([]))
    was = led()
    begin(range(20000, 20024))
    time.sleep(0.5)
    now = led()
    result("some of those who begin are the copy's", 3 < now - was < 21, [was, now])
    begin(range(20000, 20024))
    time.sleep(0.5)
    same("whoever says it twice, and has been answered, is no other's then", led(), now)
    same("nobody has noticed", go_on(clients.all), [])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def heard(come, clients):
    """Writes down what goes by at the ingress node for these clients. Gives what ends that, and says what one of them has
    heard and said before his connection was broken off, and just after."""
    file, ports = f"{PLAY}/heard.pcap", " or ".join("port " + one.name.split(":")[1] for one in clients)
    words = ["tcpdump", "-Z", "root", "-i", "any", "-s", "100", "-B", "65536", "-w", file, ports]
    tap = subprocess.Popen([str(word) for word in (*come.there, *words)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    wait(lambda: os.path.exists(file))

    def end(lost):
        tap.terminate()
        tap.wait()
        for one in lost:
            lines = run("tcpdump", "-nn", "-tt", "-S", "-r", file, "port", one.name.split(":")[1]).splitlines()
            broken = next((at for at, line in enumerate(lines) if "Flags [R" in line), len(lines))
            begins = [line for line in lines[:broken] if "Flags [S" in line]
            print(f"--- {one.name}", *begins[-6:], "...", *lines[max(0, broken - 40) : broken + 12], sep="\n    ")
        os.unlink(file)

    return end


def world_direct_storm():
    print("== many are connected, and for each of the original's many segments come that he has not sent")
    world(0)
    come = edge()
    clients = divided(come, many=96)
    clients.by()
    those = [one for one in clients.all if one.by == b"original"]
    end = heard(come, those)
    for other in range(40):  # half of these fall to the copy
        come.out_there(lambda: [says(one.sock.getsockname()[1], SYN, other, "10.7.0.2", *DOOR) for one in those])
        time.sleep(0.1)
    lost = go_on(those)
    end([one for one in those if one.name in lost][:3])
    same("nobody is lost by them", [len(those), lost], [48, []])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def world_direct_seems():
    print("== somebody seems to begin by the original's worker, and has nothing to say just now")
    world(0)
    come = edge()
    clients = divided(come)
    those = [one for one in clients.all if one.by == b"original"]
    speak = hush(come, those)
    for other in range(6):  # half of these fall to the copy
        for one in those:
            says(one.sock.getsockname()[1], SYN, other, "10.7.0.2")
    seem = [one.name for one in those if any(line.endswith(one.name) for line in shown())]
    result("the original's worker takes some of them for the copy's", len(seem) > 0, seem)
    # Whoever looks after it from now on says first at the edge who is with the copy.
    for one in run("pgrep", "-f", "settle --until-done").split():
        os.kill(int(one), signal.SIGKILL)
    same("it stands", cleave("settle")[0], 0)
    time.sleep(3)
    speak()
    wait(lambda: not go_on(clients.all), 15)
    same("they are the original's all the same", [go_on(clients.all), {one.by for one in those}], [[], {b"original"}])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def world_direct_too_late():
    print("== the original answers somebody, and he is the copy's by then")
    world(0)
    come = edge()
    divided(come)
    answers = "tcp flags & (syn | ack) == (syn | ack)"
    run(*inside(copy(), "nft", f"add table ip mute; add chain ip mute goes {{ type filter hook output priority 0; }}; add rule ip mute goes {answers} drop"))
    # The original must not know that nobody hears it: its kernel does not answer again if the first try has failed.
    tap = run(CLEAVE, "tap", "mch_0")
    run("nft", f"add table netdev mute; add chain netdev mute goes {{ type filter hook ingress device {tap} priority 1; }}; add rule netdev mute goes {answers} drop")
    run(*come.there, "nft", f"add table ip late; add chain ip late comes {{ type filter hook prerouting priority -200; }}; add rule ip late comes ip saddr {ORIGINAL} {answers} counter")

    def begin():
        one = socket.socket()
        one.setblocking(False)
        one.connect_ex(DOOR)
        return one

    all = come.out_there(lambda: [begin() for _ in range(12)])
    time.sleep(1.5)  # by now they have asked twice
    run("nft", "delete table netdev mute")
    time.sleep(2.5)  # and now the original has answered once more
    late = run(*come.there, "nft", "list", "table", "ip", "late").split("counter packets ")[1].split()[0]
    result("the original has answered late", int(late) > 0, late)
    run(*inside(copy(), "nft", "delete table ip mute"))
    by = set()
    for one in all:
        one.settimeout(10)
        one.sendall(b"1\n")
        by.add(one.recv(1 << 16).split()[1].decode())
    same("they are served by the copy", by, {copy()})
    for one in all:
        one.close()
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def world_direct_orders():
    print("== the edge is told what was right a moment ago")
    world(0)
    come = edge()
    divided(come)
    doors = json.load(open(f"{JOURNALS}/1.json"))["work"]["split"]["direct"]["doors"]
    keeper = run("pgrep", "-f", "settle --until-done").split()
    for one in keeper:
        os.kill(int(one), signal.SIGSTOP)  # nobody else tells it anything meanwhile

    def tell(since, **what):
        order = {"since": since, "doors": doors, "with": [], "gone": [], "shared": True, "alone": False}
        order |= {how: [{"address": one.name, "door": "%s:%d" % DOOR} for one in who] for how, who in what.items()}
        at_the_edge(come, "set", input=json.dumps(order))

    clock = lambda: int(at_the_edge(come, "now"))
    before = clock()
    news = come(30)
    by = news.by()
    those = [one for one in news.all if one.by == copy().encode()]
    same("there are some of each kind", set(by.values()), {"original", copy()})
    tell(before, **{"with": news.all})
    same("whoever has begun since then is not led to the copy by it", [news.by(), news.wrong()], [by, []])
    tell(before, gone=those)
    same("nor away from it", [news.by(), news.wrong()], [by, []])
    # Of some it is not known here any more that they are the copy's, and it goes on speaking to them.
    speak = hush(come, those)
    tell(clock(), gone=those)
    time.sleep(1.5)
    tell(clock(), **{"with": those})
    speak()
    same("nobody hears it from somebody whom he does not know", go_on(news.all, 4), [])
    for one in keeper:
        os.kill(int(one), signal.SIGCONT)
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()
    same("nor at the edge", left_at_the_edge(come), [[], ["web"]])


def world_direct_refused():
    print("== not everybody could come directly")
    world(0)
    same("nobody comes from outside", split("--to", "worker-1", "--edge", "false")[0], 1)
    come = edge()
    has("the command does not work", split("--to", "worker-1", "--edge", "false")[1], "bringing cleave to where `false` leads")
    has("it is no ingress node", split("--to", "worker-1", "--edge", come.words.replace("CLEAVE_CARD=outside", "NOT=so"))[1], "this is no ingress node of Virtax's")
    has("another node has none of its addresses", split("--to", "worker-1", "--edge", "env CLEAVE_CARD=lo")[1], "those from outside may come by ingress-0 as well")
    has("the copy goes nowhere", split("--edge", come.words)[1], "--to")
    same("nothing is left of it", journals(), [])


def by_the_old_way():
    """This Virtax cannot bring a point to another worker beforehand: so the copy is made beside the original, and moves."""
    open(f"{PLAY}/keeps-nothing", "w").close()


def direct_killed(step, is_there=False):
    print(f"== they are to come directly{' to a copy that is made on the other worker' * is_there}, and it is killed at: {step}")
    world(0)
    come = edge()
    clients = come(12)
    if step == "doors":  # as a rule the copy has a door before it has anybody
        open(f"{PLAY}/fail-port-allocate", "w").close()
    has("it is killed", split("--to", "worker-1", "--edge", come.words, *["--there"] * is_there, die_at=step)[1], f"killed at: {step}")
    result("somebody does it", wait(lambda: ": 6 are led to" in at_the_edge(come, "show"), 20), at_the_edge(come, "show"))
    same("everybody goes on", count(clients.by()), {"original": 6, copy(): 6})
    same("new ones go to both", len(count(come(20).by())), 2)
    same("there is one more door", left_at_the_edge(come)[1], ["web", json.load(open(f"{JOURNALS}/1.json"))["name"]])
    same("nobody has noticed", clients.wrong(), [])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()
    same("nor at the edge", left_at_the_edge(come), [[], ["web"]])


for _step in ("given", "doors", "led", "moved", "direct"):
    globals()[f"world_direct_{_step}"] = lambda step=_step: direct_killed(step)
for _step in ("given", "speaks", "led", "direct"):
    globals()[f"world_direct_there_{_step}"] = lambda step=_step: direct_killed(step, True)


def direct_undone(step):
    print(f"== the same before anybody is given to it: {step}")
    world(0)
    come = edge()
    clients = come(12)
    # Beside the original it is told of the ways only when it has somebody.
    has("it is killed", split("--to", "worker-1", "--edge", come.words, *["--there"] * (step == "taught"), die_at=step)[1], f"killed at: {step}")
    settled()
    same("everybody goes on with the original", [count(clients.by()), clients.wrong()], [{"original": 12}, []])
    same("whoever waited there for an order has gone, with what he had brought", [wait(lambda: not left_at_the_edge(come)[0], 5), left_at_the_edge(come)], [True, [[], ["web"]]])
    same("and it can be done", split("--to", "worker-1", "--edge", come.words)[0], 0)
    same("then half of them are with the copy", [count(clients.by()), clients.wrong()], [{"original": 6, copy(): 6}, []])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


for _step in ("held", "created", "taught", "checked"):
    globals()[f"world_direct_undone_{_step}"] = lambda step=_step: direct_undone(step)


def narrow_way():
    """To another network, by which only packets of at most 1300 bytes go. The outside passes them on, and says so.
    Gives what makes clients there."""
    away = subprocess.Popen(["unshare", "--net", "sleep", "infinity"])
    of = lambda who: f"/proc/{who}/ns/net"
    wait(lambda: os.stat(of(away.pid)).st_ino != os.stat(of("self")).st_ino)
    there = ["nsenter", "--target", away.pid, "--net", "--"]
    run("ip", "link", "add", "narrow", "mtu", 1300, "type", "veth", "peer", "name", "eth0", "netns", away.pid)
    run("ip", "addr", "add", "10.8.0.1/24", "dev", "narrow")
    run("ip", "link", "set", "narrow", "up")
    run(*there, "ip", "addr", "add", "10.8.0.2/24", "dev", "eth0")
    run(*there, "ip", "link", "set", "eth0", "up")
    run(*there, "ip", "route", "add", "default", "via", "10.8.0.1")
    with open("/proc/sys/net/ipv4/ip_forward", "w") as forward:
        forward.write("1")

    def clients(many):
        with open(of("self")) as home, open(of(away.pid)) as other:
            os.setns(other)  # a socket stays in the network in which it was made
            try:
                return Clients(many)
            finally:
                os.setns(home)

    return clients


def narrow(*to):
    world(2)
    come = narrow_way()
    clients = come(6)
    same("who comes by a narrow way is served", count(clients.by()), {"original": 6})
    ended, said = split(*to)
    same("it is done", [ended, said[-600:] if ended else ""], [0, ""])
    by = count(clients.by())
    result("of those who were there some go on with the copy", by.get(copy(), 0) >= 2 and len(by) == 2, by)
    # The machines are to learn anew how much goes through.
    for id in ["mch_0", copy()]:
        run(*inside(id, "ip", "route", "flush", "cache"))
    news = come(20)
    by = count(news.by())
    result("new ones as well", by.get(copy(), 0) >= 4 and len(by) == 2, by)
    # The first answers are short. Long ones fill packets that do not go through.
    everybody = clients.all + news.all
    wait(lambda: all(one.answers > 300 for one in everybody), 10)
    same("and everybody gets long answers too", [f"{one.name} by {one.by.decode()}: {one.answers}" for one in everybody if one.answers <= 300], [])
    same("nobody has noticed", clients.wrong() + news.wrong(), [])
    longest = max(one.longest for one in news.all)
    result("nor do the new ones wait", longest < 1, longest)


def world_narrow():
    print("== to some of the clients goes a narrow way, and a router says so")
    narrow()


def world_narrow_elsewhere():
    print("== the same, and the copy moves to another worker")
    narrow("--to", "worker-1")


def world_served_first():
    print("== the copy needs a while until it answers, and only then does it move")
    clients = world(6)
    open(f"{PLAY}/wakes-slowly", "w").close()
    same("it is done", split("--to", "worker-1")[0], 0)
    moved = float(open(f"{PLAY}/moved").read())
    awake = [float(line.split()[1]) for line in log(copy()).splitlines() if line.startswith("awake")]
    later = moved - awake[0] if awake else "before them"
    result("it has moved soon after its first answers", bool(awake) and 0 < later < 1.5, later)
    same("everybody goes on", count(clients.by()), {"original": 3, copy(): 3})
    same("nobody has noticed", clients.wrong(), [])


def world_nobody_asks():
    print("== nobody wants anything of the copy, and it moves all the same")
    world(0)
    idle = [socket.create_connection((ORIGINAL, PORT)) for _ in range(4)]
    ended, said = split("--to", "worker-1")
    same("it is done", [ended, said[-900:] if ended else ""], [0, ""])
    given, moved = (float(re.search(rf"([\d.]+) s  {what}", said)[1]) for what in ("given to the copy", "the copy runs on"))
    result("after a moment, for somebody might have asked", 0.5 < moved - given < 4, said)
    for one in idle:
        one.settimeout(5)
        one.sendall(b"7\n")
    same("all can ask", count({n: one.recv(100).split()[1].decode() for n, one in enumerate(idle)}), {"original": 2, copy(): 2})


def world_half_asked():
    print("== some begin to ask something and never come to an end, and the copy moves all the same")
    world(0)
    those, over = [socket.create_connection((ORIGINAL, PORT)) for _ in range(4)], threading.Event()

    def say():
        while not over.wait(0.05):
            for one in those:
                one.sendall(b"0")

    saying = threading.Thread(target=say, daemon=True)
    saying.start()
    ended, said = split("--to", "worker-1")
    same("it is done", [ended, said[-900:] if ended else ""], [0, ""])
    given, moved = (float(re.search(rf"([\d.]+) s  {what}", said)[1]) for what in ("given to the copy", "the copy runs on"))
    result("after a while, for it might have answered", 4 < moved - given < 8, said)
    over.set(), saying.join()
    for one in those:
        one.settimeout(5)
        one.sendall(b"\n")
    same("all can ask", count({n: one.recv(100).split()[1].decode() for n, one in enumerate(those)}), {"original": 2, copy(): 2})


def world_idle_too():
    print("== some want nothing of the copy, and it moves as soon as all others have been served")
    clients = world(6)
    idle = [socket.create_connection((ORIGINAL, PORT)) for _ in range(4)]
    ended, said = split("--take", "1/1", "--to", "worker-1")
    same("it is done", [ended, said[-900:] if ended else ""], [0, ""])
    given, moved = (float(re.search(rf"([\d.]+) s  {what}", said)[1]) for what in ("given to the copy", "the copy runs on"))
    result("nobody waits for those", moved - given < 3.5, said)
    same("nobody has noticed", [count(clients.by()), clients.wrong()], [{copy(): 6}, []])
    for one in idle:
        one.settimeout(5)
        one.sendall(b"7\n")
    same("and those can ask later", count({n: one.recv(100).split()[1].decode() for n, one in enumerate(idle)}), {copy(): 4})


def world_told_slowly():
    print("== somebody begins just while the copy is told of the ways")
    world(0)
    addresses, clients, news, took, done = from_addresses(4), Clients(0), Clients(0), [], []
    for one in addresses * 2:
        Client(clients.all, source=one)
    clients.by()
    for name in ("told-slowly", "calls"):
        open(f"{PLAY}/{name}", "a").close()
    splits = threading.Thread(target=lambda: done.append(split("--together", "--to", "worker-1")), daemon=True)
    splits.start()
    wait(lambda: " go-far " in open(f"{PLAY}/calls").read(), 20)

    def come(source):
        begun = time.monotonic()
        Client(news.all, source=source)
        took.append(time.monotonic() - begun)

    each = [threading.Thread(target=come, args=(one,), daemon=True) for one in addresses * 3]
    for one in each:
        one.start()
    time.sleep(0.2)
    same("the copy hears nothing of them yet", [who for who, how in known(copy()).items() if how.startswith("03")], [])
    for one in each + [splits]:
        one.join(40)
    result("half of them have to say it again, and that is enough", 0.9 < max(took) < 2.9, [sorted(took), cleave("show")[1]])
    same("it is done", done[0][0], 0)
    same("they are where the others from there are", of_each(news, addresses), of_each(clients, addresses))
    same("nobody has noticed", clients.wrong() + news.wrong(), [])


def world_told_too_slowly():
    print("== telling the copy of the ways takes longer than anybody new should wait")
    world(0)
    addresses, clients, done = from_addresses(4), Clients(0), []
    for one in addresses * 2:
        Client(clients.all, source=one)
    clients.by()
    for name in ("told-too-slowly", "calls"):
        open(f"{PLAY}/{name}", "a").close()
    splits = threading.Thread(target=lambda: done.append(split("--together", "--to", "worker-1")), daemon=True)
    splits.start()
    wait(lambda: " go-far " in open(f"{PLAY}/calls").read(), 20)
    news, longest = comes_new(addresses * 3)
    result("whoever comes waits for three seconds at most, and says it again", 1.9 < longest < 4.9, longest)
    where = of_each(clients, addresses)
    same("nobody has been told yet, and they are where the others from there are", [len(done), of_each(news, addresses)], [0, where])
    splits.join(60)
    same("then it is done", done[0][0] if done else "it still goes on", 0)
    same("in a second try", open(f"{PLAY}/calls").read().count(" go-far "), 2)
    same("and the copy is elsewhere", [json.loads(vx("machine", "get", copy()))["on"], is_here(copy())], ["worker-1", False])
    later = comes_new(addresses)[0]
    same("where they all go on, and who comes now", [of_each(one, addresses) for one in (clients, news, later)], [where] * 3)
    same("nobody has noticed", clients.wrong() + news.wrong() + later.wrong(), [])


def comes_new(addresses):
    """From one after the other. Gives them, and how long one of them has waited until he was let in."""
    news, longest = Clients(0), 0.0
    for one in addresses:
        begun = time.monotonic()
        Client(news.all, source=one)
        longest = max(longest, time.monotonic() - begun)
    return news, longest


def far_nobody(step):
    print(f"== the copy goes to another worker, and all of Cleave is killed at: {step}")
    world(0)
    addresses, clients = from_addresses(4), Clients(0)
    for one in addresses * 2:
        Client(clients.all, source=one)
    clients.by()
    leave_nobody()
    has("it is killed", split("--together", "--to", "worker-1", die_at=step)[1], f"killed at: {step}")
    same("nobody is left", keepers(), [])
    news, longest = comes_new(addresses * 3)
    result("whoever comes waits for three seconds at most, and says it again", 0.9 < longest < 4.9, longest)
    where = of_each(clients, addresses)
    same("half of them are the copy's", sorted(count(clients.by()).items()), sorted({"original": 4, copy(): 4}.items()))
    same("and whoever comes is where the others from there are", of_each(news, addresses), where)
    same("the copy is still here", is_here(copy()), True)
    same("somebody comes to help", cleave("settle")[0], 0)
    there = lambda: [json.loads(vx("machine", "get", copy()))["on"], is_here(copy())]
    same("and it goes there", [wait(lambda: there() == ["worker-1", False], 30), there()], [True, ["worker-1", False]])
    later = comes_new(addresses)[0]
    same("where they all go on, and who comes now", [of_each(one, addresses) for one in (clients, news, later)], [where] * 3)
    same("nobody has noticed", clients.wrong() + news.wrong() + later.wrong(), [])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


for _step in ("understands", "understood"):
    globals()[f"world_far_nobody_{_step}"] = lambda step=_step: far_nobody(step)


def far_killed(step):
    print(f"== the copy goes to another worker, and it is killed at: {step}")
    clients = world(6)
    has("it is killed", split("--to", "worker-1", die_at=step)[1], f"killed at: {step}")
    late, over = Clients(0), threading.Event()

    def come():
        while not over.wait(0.01):
            Client(late.all, ORIGINAL, PORT, None)

    coming = threading.Thread(target=come, daemon=True)
    coming.start()  # so that somebody comes at whatever is done once more
    there = lambda: [json.loads(vx("machine", "get", copy()))["on"], is_here(copy())]
    wait(lambda: there() == ["worker-1", False] and "new ones go" in cleave("show")[1])
    same(f"{step}: it is there all the same", there(), ["worker-1", False])
    same("everybody goes on", count(clients.by()), {"original": 3, copy(): 3})
    same("new ones go to both", len(count(Clients(20).by())), 2)
    same("nobody has noticed", clients.wrong(), [])
    wait(lambda: json.load(open(f"{JOURNALS}/1.json"))["work"]["split"]["to"] is None)
    same("it does not go there again", json.load(open(f"{JOURNALS}/1.json"))["work"]["split"]["to"], None)
    over.set(), coming.join()
    same("so does everybody who has come meanwhile", [set(late.by().values()) - {"original", copy()}, late.wrong()], [set(), []])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


for _step in ("given", "understands", "understood", "far", "moved"):
    globals()[f"world_far_{_step}"] = lambda step=_step: far_killed(step)


def there_killed(step, all_of_it=False):
    print(f"== the copy is made on another worker, and {'all of Cleave' if all_of_it else 'it'} is killed at: {step}")
    clients = world(6)
    if all_of_it:
        leave_nobody()
        clients.by(), clients.pause.set()  # so none of them says anything by himself
    has("it is killed", split("--to", "worker-1", "--there", die_at=step)[1], f"killed at: {step}")
    if all_of_it:
        same("nobody is left", keepers(), [])
        same("the copy finds out by itself that it may speak by its own address", wait(lambda: not hushes(copy()), 4), True)
        clients.pause.clear()
        same("everybody goes on", count(clients.by()), {"original": 3, copy(): 3})
        same("somebody comes to help", cleave("settle")[0], 0)
    result("the original's are told", wait(lambda: log("original").count("over") == 3), log("original")[-300:])
    same("everybody goes on all the same", count(clients.by()), {"original": 3, copy(): 3})
    same("it has always been there", [json.loads(vx("machine", "get", copy()))["on"], is_here(copy()), " move " in open(f"{PLAY}/calls").read()], ["worker-1", False, False])
    result("new ones go to both", wait(lambda: "new ones go" in cleave("show")[1]) and len(count(Clients(20).by())) == 2, cleave("show")[1])
    same("the copy may speak to the outside", wait(lambda: net(copy())["egress"]), SENDS)
    result("and by its own address", wait(lambda: " hush " not in run(*inside(copy(), "tc", "filter", "show", "dev", "eth0", "egress")), 10), "it is silent")
    same("nobody has noticed", clients.wrong(), [])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


for _step in ("given", "speaks"):
    globals()[f"world_there_{_step}"] = lambda step=_step: there_killed(step)
    globals()[f"world_there_nobody_{_step}"] = lambda step=_step: there_killed(step, True)


def there_undone(step):
    print(f"== the copy is made on another worker, and it is killed before anybody is given to it: {step}")
    clients = world(6)
    has("it is killed", split("--to", "worker-1", "--there", die_at=step)[1], f"killed at: {step}")
    settled()
    same("everybody goes on with the original", [count(clients.by()), clients.wrong()], [{"original": 6}, []])


for _step in ("created", "taught", "checked"):
    globals()[f"world_there_{_step}"] = lambda step=_step: there_undone(step)


def world_there_nobody_taught():
    print("== the copy is made on another worker, and all of Cleave is killed before it is decided that this has anybody")
    clients = world(6)
    leave_nobody()
    has("it is killed", split("--to", "worker-1", "--there", die_at="taught")[1], "killed at: taught")
    same("nobody is left", keepers(), [])
    same("everybody goes on with the original", wait(lambda: set(clients.by().values()) == {"original"}, 6), True)
    time.sleep(2)
    its = next(one["id"] for one in json.loads(vx("machine", "list"))["machines"] if one["name"] != "web")
    listens = run(*inside(its, "pgrep", "-f", "once-heard"), check=False)
    same("somebody in the copy listens, and it stays silent", [bool(listens), hushes(its)], [True, True])
    same("nobody has told it that there are no such connections", len(set(clients.by()) & set(known(its))), 3)
    same("somebody comes to help", cleave("settle")[0], 0)
    settled()
    same("and nobody has noticed", [count(clients.by()), clients.wrong()], [{"original": 6}, []])


def there_early(take, its):
    print(f"== a copy on another worker says something to those whom it is to have, long before that is decided: {take} of them" + ("" if its == 6 else ", and the original still speaks to the others"))
    world(0)
    asks = [socket.create_connection((ORIGINAL, PORT)) for _ in range(6)]
    for one in asks:
        one.sendall(b"7\n")
        one.settimeout(8)
    same("each has his answer", {one.recv(100).split()[1] for one in asks}, {b"original"})
    # So each of the two has something that it says again and again.
    run("nft", f"table ip deaf {{ chain comes {{ type filter hook input priority 0; ip saddr {ORIGINAL} tcp sport {PORT} drop; }}; }}")
    for one in asks:
        one.sendall(b"8\n")
    time.sleep(0.1)
    ended, said = split("--take", take, "--to", "worker-1", "--there", "--first", "sleep 2.5")
    run("nft", "delete table ip deaf")
    same("it is done", [ended, said[-900:] if ended else ""], [0, ""])
    same("it was made there", [said.count("the copy runs on worker-1"), "beside the original" in said], [1, False])
    for one in asks:
        one.sendall(b"9\n")
    heard = []
    for one in asks:
        text = b""
        while text.count(b"\n") < 2:
            text += one.recv(200) or b"over\nover\n"
        heard.append(text.split(b"\n")[-2].split()[1].decode())
    same("nobody has told it that there is no such connection", count(dict(enumerate(heard))), {copy(): 6} if its == 6 else {"original": 6 - its, copy(): its})
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


world_there_early = lambda: there_early("1/1", 6)
world_there_early_half = lambda: there_early("1/2", 3)


def world_there_not_reached():
    print("== a copy on another worker is there, and nothing that is said to it from here arrives")
    world(0)
    come = edge()
    clients, comers = come(8), Comers(come)
    at = elsewhere()
    run(*at, "nft", "add table netdev deaf; add chain netdev deaf comes { type filter hook ingress device between priority -5; }; add rule netdev deaf comes ip protocol icmp drop")
    ended, said = replace(come)
    has("nobody is given to that one", said, "no copy on worker-1, so it is made beside the original: it is not reached from here")
    is_replaced(ended, said, clients, comers, "original", slack=5)
    same("the other one goes there later", [json.loads(vx("machine", "get", copy()))["on"], len(made("machine"))], ["worker-1", 3])
    ends_well(come)


def world_there_not_awake():
    print("== a copy on another worker is there, and does not wake up: there is time enough for one that is made here")
    world(0)
    come = edge()
    clients, comers = come(8), Comers(come)
    with open(f"{PLAY}/does-not-take", "w") as file:
        file.write("--hushed")
    ended, said = replace(come)
    has("nobody is given to that one", said, "no copy on worker-1, so it is made beside the original: the copy does not answer")
    is_replaced(ended, said, clients, comers, "original", slack=5)
    ends_well(come)


def world_there_no_room():
    print("== there is no room for a copy on the other worker: it is made beside the original, and goes there as soon as there is")
    clients = world(6)
    with open(f"{PLAY}/no-room", "w") as file:
        file.write("worker-1")
    ended, said = split("--to", "worker-1", "--there")
    same("it is divided all the same", [ended, said[-900:] if ended else ""], [0, ""])
    has("and it says why", said, "no copy on worker-1, so it is made beside the original: vx machine create")
    has("and where it is", said, "the copy stays where it is, and whoever is with it needs this worker still")
    same("half of them are with it", [count(clients.by()), is_here(copy())], [{"original": 3, copy(): 3}, True])
    os.unlink(f"{PLAY}/no-room")
    result("it goes there", wait(lambda: not is_here(copy()), 45), cleave("show")[1])
    same("nobody has noticed", [count(clients.by()), clients.wrong()], [{"original": 3, copy(): 3}, []])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def there_with_much_memory(takes, said_so, is_made_there, is_tried=True):
    clients = world(6)
    with open(f"{PLAY}/much-memory", "w") as file:
        file.write(takes)
    ended, said = split("--to", "worker-1", "--there")
    same("it is done", [ended, said[-900:] if ended else ""], [0, ""])
    has("it is tried before anybody has to wait", said, said_so)
    same("and whoever has tried it is gone", len(made("machine")), 2)
    calls = open(f"{PLAY}/calls").read()
    same("once" if is_tried else "nobody has", [calls.count(" machine create "), calls.count("--force")], [2, 1] if is_tried else [1, 0])
    if not is_made_there:
        with open(f"{PLAY}/state") as state:
            points = json.load(state)["point"].values()
        same("nothing of its memory is kept on the other worker", [one["on"] for one in points if one.get("on")], [])
    same("where it is made", [f" machine move {copy()}" in calls, json.loads(vx("machine", "get", copy()))["on"]], [not is_made_there, "worker-1"])
    same("nobody has noticed", [count(clients.by()), clients.wrong()], [{"original": 3, copy(): 3}, []])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def world_there_much():
    print("== a machine with much memory: one copy of it on the other worker shows that it begins soon")
    there_with_much_memory("0", "a copy on worker-1 answers after", True)


def world_there_much_slowly():
    print("== a machine with so much memory that no copy begins soon on the other worker: it is made beside the original")
    there_with_much_memory("2.5", ": it is made here, and moves", False)


def world_there_too_much():
    print("== a machine with more memory still: that is not tried at all")
    there_with_much_memory("0 4", "it has more than 2 GiB of memory: its copy is made here, and moves", False, is_tried=False)


def world_there_too_late():
    print("== a copy on another worker does not answer in time")
    world(0)
    come = edge()
    clients = come(8)
    with open(f"{PLAY}/slow-machine-create", "w") as file:
        file.write("4")
    ended, said = split("--to", "worker-1", "--there", "--edge", come.words, "--patience", 2)
    same("that is said", [ended, "the copy was not ready within 2 s" in said], [1, True])
    settled()
    same("everybody goes on with the original", [count(clients.by()), clients.wrong()], [{"original": 8}, []])
    same("whoever waited for an order has gone", [wait(lambda: not left_at_the_edge(come)[0], 5), left_at_the_edge(come)], [True, [[], ["web"]]])


def world_cannot_move():
    print("== there is no room for the copy on the other worker, and later it dies there")
    world(0)
    addresses, clients = from_addresses(6), Clients(0)
    for one in addresses * 2:
        Client(clients.all, source=one)
    open(f"{PLAY}/fail-machine-move", "w").close()
    open(f"{PLAY}/told-slowly", "w").close()  # and somebody comes while the copy is told of the ways
    over = threading.Event()
    come = [threading.Thread(target=come_and_come, args=(clients, [one], over), daemon=True) for one in addresses]
    for one in come:
        one.start()
    ended, said = split("--together", "--to", "worker-1")
    time.sleep(0.5)
    over.set()
    for one in come:
        one.join()
    same("it is divided all the same", ended, 0)
    has("and says where the copy is", said, "the copy stays where it is, and whoever is with it needs this worker still")
    each = lambda: sorted((who[0] if len(who) == 1 else who for who in of_each(clients, addresses).values()), key=str)
    same("there it is", [is_here(copy()), each()], [True, sorted([copy()] * 3 + ["original"] * 3)])
    same("it can go later", vx("machine", "move", copy(), "--to", "worker-1"), "")
    for one in addresses:
        Client(clients.all, source=one)
    same("each still has one machine", each(), sorted([copy()] * 3 + ["original"] * 3))
    same("nobody has noticed", [is_here(copy()), clients.wrong()], [False, []])
    vx("machine", "stop", copy())
    result("nobody new is sent to a copy that has died there", wait(lambda: "new ones go" not in cleave("show")[1], 12), cleave("show")[1])
    news = Clients(0)
    for one in addresses:
        Client(news.all, source=one)
    same("they go to the original", count(news.by()), {"original": 6})
    same("it can be ended", cleave("drain", 1)[0], 0)
    settled()


def world_moves_later():
    print("== there is no room for the copy on the other worker, and later there is")
    world(0)
    come = edge()
    clients, comers = come(8), Comers(come)
    by_the_old_way()
    open(f"{PLAY}/fail-machine-move", "w").close()
    ended, said = replace(come)
    is_replaced(ended, said, clients, comers, "original")
    has("nobody says that the worker is not needed", said, "nobody needs the original any more, only its worker, on which the copy still is")
    has("who asks hears of it", cleave("settle")[1], "is still on worker-0")
    same("there it is", is_here(copy()), True)
    result("it goes as soon as it can", wait(lambda: not is_here(copy()), 45), cleave("settle")[1])
    result("which is written down", wait(lambda: "still on" not in cleave("settle")[1], 10), cleave("settle")[1])
    same("nobody has noticed", [count(clients.by()), clients.wrong()], [{copy(): 8}, []])
    vx("machine", "move", copy(), "--to", "worker-0")
    time.sleep(35)
    same("whoever moves it back wants it there", is_here(copy()), True)
    ends_well(come)


def world_said_again():
    print("== the first segment of a connection is said several times")
    world(2)
    same("it is done", split()[0], 0)
    hears = socket.socket(socket.AF_INET, socket.SOCK_RAW, socket.IPPROTO_TCP)
    answers = {port: set() for port in range(20000, 20024)}
    begin = raw(answers)
    for _ in range(5):
        begin()
        time.sleep(0.1)
    until = time.monotonic() + 1
    while time.monotonic() < until:  # the others go on all the while
        said = hears.recv(1 << 16)[20:]
        by, to, begins = struct.unpack("!HHI", said[:8])
        if by == PORT and to in answers and said[13] == 0x12:  # each of the two begins at a number of its own
            answers[to].add(begins)
    same("each time by the same one", [len(all) for all in answers.values()], [1] * len(answers))


def world_half_over():
    print("== somebody has said all, and has yet to hear most of it, when the copy shall go")
    clients = world(2)
    same("it is done", split()[0], 0)
    who, late = None, None
    while who != copy():
        late = socket.socket()
        late.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4096)
        late.settimeout(20)
        late.connect((ORIGINAL, PORT))
        late.sendall(b"1\n")
        who = late.recv(1 << 16).split()[1].decode()
    late.sendall(b"1\n" * 2000)
    time.sleep(0.5)  # it is all said, and waits for him
    late.shutdown(socket.SHUT_WR)
    done = []
    drain = threading.Thread(target=lambda: done.append(cleave("drain", 1)[0]), daemon=True)
    drain.start()
    time.sleep(11)  # until the copy asks ever more seldom whether he has room for more
    heard = 0
    try:
        while data := late.recv(1 << 16):
            heard += len(data)
        end = "the end"
    except OSError as error:
        end = error
    same("he hears it to the end", [heard > 20000, end], [True, "the end"])
    for one in clients.all:
        one.leaves = True
    drain.join(30)
    same("then it goes", done, [0])


def world_half_over_silent():
    print("== somebody has said all, and the server takes its time with the answer, when the copy shall go")
    world(2)
    same("it is done", split()[0], 0)
    who = None
    while who != copy():
        late = socket.create_connection((ORIGINAL, PORT), timeout=20)
        late.sendall(b"1\n")
        who = late.recv(1 << 16).split()[1].decode()
    os.kill(int(pid(copy())), signal.SIGSTOP)
    late.sendall(b"1\n")
    late.shutdown(socket.SHUT_WR)
    same("it is to go", cleave("drain", 1, "--detach")[0], 0)
    time.sleep(8)  # nobody says anything, for longer than last words may take then
    os.kill(int(pid(copy())), signal.SIGCONT)
    try:
        heard = [late.recv(1 << 16), late.recv(1 << 16)]
    except OSError as error:
        heard = [error]
    same("he hears the answer, and the end", heard, [answer(who.encode(), 2, 2), b""])


def asked():
    """What Cleave does in the machine, one thing after the other: how to ask for it, and where it keeps its notes."""
    shutil.copy(CLEAVE, f"{PLAY}/cleave")
    os.mkdir(f"{PLAY}/here")
    return lambda *words: run(*inside("mch_0", f"{PLAY}/cleave", "clients", *words)), f"{PLAY}/here"


def world_just_come():
    print("== somebody who leaves has just begun one more connection, and the server has not taken it yet")
    clients, ask, here = world(2), *asked()
    [his] = from_addresses(1)
    own, at = Clients(1, source=his), ("--address", ORIGINAL, "--port", PORT)
    own.by()  # or else the server may not have taken this one either
    chosen = json.loads(ask("choose", here, *at, "--peer", his))
    same("he leaves", [chosen["all"], len(chosen["leave"]), chosen["homes"]], [3, 1, [his]])
    order("mch_0", "sleep")
    waits = socket.create_connection((ORIGINAL, PORT), source_address=(his, 0))
    name, said = "%s:%s" % waits.getsockname(), ask("again", here, *at)
    same("and that one with him", [len(json.loads(said)), name in said], [2, True])
    gone = lambda: [line.split()[1] for line in log("original").splitlines() if line.startswith("over")]
    ask("leave", here, *at)
    same("the original ends the other one, once they have left", [len(wait(gone)), name in gone()], [1, False])
    rest = subprocess.Popen(inside("mch_0", f"{PLAY}/cleave", "clients", "rest", here))
    time.sleep(0.3)
    order("mch_0", "wake")
    same("and this one when it takes him", [rest.wait(12), wait(lambda: name in gone())], [0, True])
    own.all.clear()  # they have been ended here, and there is no copy that has them
    same("nobody has noticed", clients.wrong() + own.wrong(), [])


def world_comes_waiting():
    print("== somebody waits at the door of the copy as he did at the original's")
    _, ask, here = world(0), *asked()
    [his] = from_addresses(1)
    own, at = Clients(1, source=his), ("--address", ORIGINAL, "--port", PORT)
    own.by()  # or else the server may not have taken this one either
    ask("choose", here, *at, "--peer", his)
    order("mch_0", "sleep")
    waits = socket.create_connection((ORIGINAL, PORT), source_address=(his, 0))
    same("he leaves with both", len(json.loads(ask("again", here, *at))), 2)
    early = inside("mch_0", f"{PLAY}/cleave", "clients", "take", here, "--address", ORIGINAL, "--own", "10.9.0.99", "--patience", "1")
    has("nobody has come before the copy has its own address too", subprocess.run(early, capture_output=True, text=True).stderr, "does not get its address")
    same("and has come with both", ask("take", here, "--address", ORIGINAL, "--own", ORIGINAL, "--patience", 5), "[2,0,[]]")
    ask("rest", here)
    order("mch_0", "wake")
    waits.sendall(b"7\n")
    same("the other one is let in as well", waits.recv(100), answer(b"original", 1, 7))
    same("nobody has noticed", [set(own.by().values()), own.wrong()], [{"original"}, []])


def world_not_accepted():
    print("== somebody was waiting at the door when the machine was copied")
    clients, ask, here = world(2), *asked()
    clients.by()  # or else the server may not have taken these either
    order("mch_0", "sleep")
    waits = socket.create_connection((ORIGINAL, PORT))
    name = "%s:%s" % waits.getsockname()
    chosen = json.loads(ask("choose", here, "--address", ORIGINAL, "--port", PORT, "--take", "1/2"))
    same("one that nobody has accepted is not chosen", [chosen["all"], len(chosen["leave"])], [2, 1])
    gone = lambda: [line.split()[1] for line in log("original").splitlines() if line.startswith("over")]
    same("one is taken", ask("take", here, "--address", ORIGINAL, "--own", ORIGINAL, "--patience", 5), "[1,0,[]]")
    wait(lambda: len(gone()) == 1)
    same("the other is over", len(gone()), 1)
    rest = subprocess.Popen(inside("mch_0", f"{PLAY}/cleave", "clients", "rest", here))
    time.sleep(0.3)
    order("mch_0", "wake")
    same("the one at the door as well, once it is let in", [rest.wait(12), wait(lambda: name in gone())], [0, True])


def crowd(address, many, seconds, later=0, left=None):
    """In lab/: in the middle of it the machine divides. With PACE=2 each of them asks for two things in a second, and not as
    fast as it can."""
    if pace := int(os.environ.get("PACE") or 0):
        Client.most, Client.every = pace, 1.0
    since = time.monotonic()
    address, port = address.split(":") if ":" in address else (address, PORT)
    all = [Clients(many, address, int(port))]
    while time.monotonic() < since + seconds:
        if later and time.monotonic() > since + seconds * 2 / 3:
            begun = time.monotonic()
            all.append(Clients(0, address, int(port)))
            with concurrent.futures.ThreadPoolExecutor(later) as each:  # nobody waits for the others
                list(each.map(lambda _: Client(all[-1].all, address, int(port)), range(later)))
            print(f"{later} more came at once, and each was connected within {time.monotonic() - begun:.2f} s")
            later = 0
        time.sleep(0.1)
    if left is not None:
        served = [one for one, who in zip(all[0].all, all[0].by().values()) if who != "nobody"]
        longest = max(one.longest for one in served) if served else 0
        result(f"{len(served)} of the first {many} are served, and the longest wait of theirs was {longest:.2f} s", len(served) == left, f"not {left}")
        same("each with the right sum", [one.wrong for one in all[0].all if one.wrong], [])
        del all[0]
    for clients in all:
        deaf = [name for name, who in clients.by().items() if who == "nobody"]  # who gets nothing any more waits too
        now, is_there = time.monotonic(), [one for one in clients.all if not one.over]
        longest = max([one.longest for one in clients.all] + [now - one.last for one in is_there])
        print(
            f"{len(clients.all)} clients: {len(is_there)} still connected, {sum(one.answers for one in clients.all)} answers, "
            f"{min(one.answers for one in clients.all)} or more each, each with the right sum; the longest wait was {longest:.2f} s"
            if not clients.wrong()
            else f"wrong: {clients.wrong()[:5]} and {len(clients.wrong())} in all"
        )
        if heard := sorted(one.last - since for one in is_there if one.name in deaf):
            print(f"who gets no answers any more got the last one {heard[0]:.1f} to {heard[-1]:.1f} s after the first came, {heard[len(heard) // 2]:.1f} s in the middle")
        right = not clients.wrong() and len(is_there) == len(clients.all) and not deaf
        result("everybody has got everything", right, f"no: {len(deaf)} get no answers any more, {deaf[:5]}")


def one_after_the_other(address, seconds):
    """In lab/: for so long one comes after the other, and hears by the answer which version it is that serves him."""
    global DOOR
    host, port = address.split(":")
    DOOR = (host, int(port))
    comers = Comers(types.SimpleNamespace(out_there=lambda what: what()), patience=60)
    time.sleep(seconds)
    by = comers.end()
    print(f"{len(comers.all)} came one after the other, and were served by {', then by '.join(by)}")
    print(f"the longest that one of them waited was {comers.longest:.2f} s; more than half a second: {', '.join(comers.slow) or 'nobody'}")
    result("nobody was refused", not comers.wrong, comers.wrong[:5])


def at_the_door(address, many):
    """In lab/: they come while the server accepts nobody, and each asks something."""
    host, port = address.split(":")
    since = time.monotonic()
    all = [socket.create_connection((host, int(port)), timeout=60) for _ in range(many)]
    for one in all:
        one.sendall(b"7\n")
    said = [one.makefile("rb").readline() for one in all]
    print(f"{many} waited at the door for {time.monotonic() - since:.1f} s, and then were served by {sorted({one.split()[1].decode() for one in said if one})}")
    right = [bool(one) and one == answer(one.split()[1], 1, 7) for one in said]
    result("each of them was let in, and has the right answer", all and right == [True] * many, said)


def stray(address, door):
    """In lab/, on the clients' machine: for each of their connections come segments that they have not sent."""
    there = f"{int.from_bytes(socket.inet_aton(address), sys.byteorder):08X}:{door:04X}"
    rows = [line.split() for line in open("/proc/net/tcp")]
    ports = [int(row[1].split(":")[1], 16) for row in rows if row[2] == there and row[3] == "01"]
    if not ports:
        sys.exit(f"nobody here is connected to {address}:{door}")
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as one:
        one.connect((address, door))
        own = one.getsockname()[0]
    for other in range(6):
        for port in ports:
            says(port, SYN, other, own, address, door)
        time.sleep(0.5)
    for port in ports:
        says(port, RST, 0, own, address, door)
    print(f"{7 * len(ports)} segments that nobody has sent, for {len(ports)} connections")


# --- all worlds, each with its own network, mounts and processes, of which nothing stays


def replace(come, new="second", **more):
    """The new version is a name by which whoever serves there answers."""
    words = ["--new", f"echo {new} >{PLAY}/version; echo {new} >>{PLAY}/done"] if new else []
    return cleave("replace", "web", "--port", PORT, "--to", "worker-1", "--edge", come.words, *words, *more.pop("words", ()), **more)


def nobody_there():
    """For how long whoever began was not heard, the longest time: from when everybody was held until the copy knew the ways."""
    longest, held = 0.0, None
    for line in open(f"{PLAY}/calls"):
        at = float(line.split()[0])
        if " clients again " in line:
            held = at
        elif " clients rest " in line and held:
            longest, held = max(longest, at - held), None
    return longest


def is_replaced(ended, said, clients, comers, *before, slack=3.2, cut=1, new="second"):
    same("it is done", [ended, said[-900:] if ended else ""], [0, ""])
    has("and says so", said, "it serves: whoever comes from now on goes to it")
    same("whoever was there is with the copy", count(clients.by()), {copy(cut): len(clients.all)} if clients.all else {})
    time.sleep(1)
    same("one after the other got the old, the copy, and the new one", comers.end(), [*before, copy(cut), new])
    same("nobody was refused", comers.wrong, [])
    # Then he may find nobody once more, as the copy moves, and by then he asks every two seconds.
    # Linux asks after 1, 2, 4 and 8 s: whoever asks just before somebody is there waits for as long again.
    result("nor waited for long", comers.longest < max(nobody_there() + slack, 2 * nobody_there() + 1), f"{comers.longest}, {comers.slowest}, nobody was there for {nobody_there()}: {said}")
    same("nobody has noticed", clients.wrong(), [])


def stage(cut=1):
    """How far it is, as the journal has it."""
    try:
        with open(f"{JOURNALS}/{cut}.json") as journal:
            return re.search(r'"stage":\s*\{?\s*"(\w+)"', journal.read())[1]
    except (OSError, TypeError):
        return None


def replace_slowly(come, *more, seconds=3):
    """The same, and it goes on for a while when the new version comes. Gives what waits for its end."""
    words = ["--port", PORT, "--to", "worker-1", "--edge", come.words, "--new", f"sleep {seconds}; echo second >{PLAY}/version", *more]
    begun = subprocess.Popen([CLEAVE, "replace", "web", *map(str, words)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    result("what is new is on its way", wait(lambda: stage() == "new", 40), stage())

    def end():
        said = begun.communicate(timeout=160)[0]
        return begun.returncode, said

    return end


def ends_well(come, *others):
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    wait(lambda: not journals(), 20)
    same("nothing is left of it", [journals(), made("machine"), left_at_the_edge(come)], [[], [*others, "web"], [[], ["web"]]])


def in_network(process, what):
    """Does this in the network of a process: a socket stays in the one in which it was made."""
    with open("/proc/self/ns/net") as home, open(f"/proc/{process}/ns/net") as its:
        os.setns(its)
        try:
            return what()
        finally:
            os.setns(home)


def another(is_elsewhere=False):
    """Another machine of the cluster. Gives what runs something there."""
    it = subprocess.Popen(["unshare", "--net", "sleep", "infinity"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    wait(lambda: os.stat(f"/proc/{it.pid}/ns/net").st_ino != os.stat("/proc/self/ns/net").st_ino)
    tap, at = run(CLEAVE, "tap", "mch_other"), elsewhere() if is_elsewhere else []
    run(*at, "ip", "link", "add", tap, "type", "veth", "peer", "name", "eth0", "netns", it.pid)
    for words in (
        ["link", "set", "lo", "up"],
        ["link", "set", "eth0", "address", hardware(OTHER), "up"],
        ["addr", "add", f"{OTHER}/24", "dev", "eth0"],
        ["neigh", "add", ORIGINAL, "lladdr", hardware(ORIGINAL), "dev", "eth0", "nud", "permanent"],
    ):
        run("nsenter", "--target", it.pid, "--net", "ip", *words)
    plug(tap, tap, OTHER, *at)
    with open(f"{PLAY}/state") as file:
        state = json.load(file)
    state["machine"]["mch_other"] = {"name": "other", "address": OTHER, "on": f"worker-{int(is_elsewhere)}", "phase": "running"}
    with open(f"{PLAY}/state", "w") as file:
        json.dump(state, file)

    def there(what):
        return in_network(it.pid, what)

    return there


class Data:
    """Another machine, which has what the servers know: one connection for each of them, and everything that is asked by
    it is done one after the other, and takes its time. So there is always something under way."""

    def __init__(self, there, takes=0.002, port=45000, has_two=False):
        self.takes, self.all, self.beside, self.done = takes, [], [], []
        self.door = there(lambda: socket.create_server((OTHER, DATA)))
        with open(f"{PLAY}/data", "w") as file:
            file.write(f"{port} {DATA + 1}" if has_two else str(port))
        threading.Thread(target=self.go, args=(self.door, self.all, self.serve), daemon=True).start()
        if has_two:
            second = there(lambda: socket.create_server((OTHER, DATA + 1)))
            threading.Thread(target=self.go, args=(second, self.beside, self.echo), daemon=True).start()
        order("mch_0", "data")

    def go(self, door, all, serve):
        while True:
            sock, peer = door.accept()
            all.append(one := types.SimpleNamespace(sock=sock, port=peer[1], many=0, over=None, longest=0.0, last=time.monotonic()))
            threading.Thread(target=serve, args=(one,), daemon=True).start()

    def echo(self, one):
        """Says something, and once it has come back it says the next thing."""
        try:
            while not one.over:
                one.sock.sendall(b"%6d" % one.many)
                if int(one.sock.recv(6, socket.MSG_WAITALL) or b"-1") != one.many:
                    one.over = "end"
                one.many += 1
                time.sleep(0.005)
        except OSError as error:
            one.over = error.strerror

    def serve(self, one):
        try:
            for line in one.sock.makefile("rb"):
                time.sleep(self.takes)
                self.done.append(line)
                one.many += 1
                one.longest, one.last = max(one.longest, time.monotonic() - one.last), time.monotonic()
                one.sock.sendall(b"%d\n" % one.many)
            one.over = "end"
        except OSError as error:
            one.over = error.strerror

    def goes_on(self, *clients, by=0, is_late=False):
        """What the original had asked is done, once each, and the copy goes on by the same connection."""
        its = self.all[by]
        before = its.many
        same("the copy has the connection that the original had", [wait(lambda: its.many > before + 20), its.over], [True, None])
        # One after the other comes, asks for one thing, and after a minute or so there may be one by the same port again.
        done = [line for line in self.done if not (by or is_late) or not line.endswith(b" 1 7\n")]
        same("nothing has been done twice", [line for line, often in collections.Counter(done).items() if often > 1], [])
        those = [(one.name, number) for all in clients for one in all.all for number in range(1, one.answers + 1)]
        done = {(who, int(number)) for who, number, _ in (line.decode().split() for line in list(self.done))}
        same("nor has anybody an answer to what has not been done", [one for one in those if one not in done][:5], [])


def world_replace():
    print("== something new is put in the place of the machine, and nobody notices")
    world(0)
    come = edge()
    clients, comers = come(12), Comers(come)
    ended, said = replace(come)
    is_replaced(ended, said, clients, comers, "original")
    for what in ("nobody needs the original any more", "it is told to stop", "it has stopped, and is started again"):
        has("it says how far it is", said, what)
    done = [line.split(" ", 1)[1].strip() for line in open(f"{PLAY}/calls")]
    done = [{"machine stop mch_0": "stops"}.get(one, "writes it to the disk" if one.endswith("-- sh -c sync") else "gets it" if "echo second" in one else None) for one in done]
    same("it starts afresh, and what is new is on the disk before it is stopped", [one for one in done if one], ["stops", "gets it", "writes it to the disk", "stops"])
    has("who asks hears of it", cleave("settle")[1], "ends when nobody is connected to its copy, 12 connections at the copy")
    news = come(12)
    same("whoever comes gets what is new", count(news.by()), {"second": 12})
    ends_well(come)
    result("the others hear that it is over", wait(lambda: all(one.over for one in clients.all), 15), [one.over for one in clients.all])
    ended, said = replace(come, "third")
    same("and then it can be done again", [ended, said[-900:] if ended else ""], [0, ""])
    same("in the same way", [count(news.by()), count(come(6).by()), news.wrong()], [{copy(): 12}, {"third": 6}, []])


def world_replace_ends():
    print("== those who were there before leave, and then the copy goes by itself")
    world(0)
    come = edge()
    clients, comers = come(4), Comers(come)
    is_replaced(*replace(come), clients, comers, "original")
    begun = time.monotonic()
    for one in clients.all:
        one.leaves = True
    time.sleep(20)
    same("not at once", [len(journals()), len(made("machine"))], [1, 2])
    result("but after a minute", wait(lambda: not journals(), 60), cleave("settle")[1])
    result("and not before", time.monotonic() - begun > 45, time.monotonic() - begun)
    same("nothing is left of it", [made("machine"), left_at_the_edge(come)], [["web"], [[], ["web"]]])
    same("what is new goes on", count(come(6).by()), {"second": 6})


def world_replace_nobody():
    print("== nobody is connected, and then somebody may come at any time")
    world(0)
    come = edge()
    ended, said = replace(come, "first")
    same("with nobody there it is done as well", [ended, said[-900:] if ended else ""], [0, ""])
    ends_well(come)
    # Whoever is not heard asks again every second: so he does it when the copy is reached as another machine is, has never
    # said anything, and has the address of an earlier one, which was elsewhere.
    open(f"{PLAY}/rests-slowly", "w").close()
    tell, clients, comers = witness(come), come(0), Comers(come)
    tell.watch(comers)
    ended, said = replace(come)
    is_replaced(ended, said, clients, comers, "first")
    if ended or comers.longest > nobody_there() + 3.2:
        tell(said + comers.slowest)
    ends_well(come)


def world_replace_nobody_writes():
    print("== nobody is connected, and the server writes a file: whoever came just then would have it written in the copy")
    world(0)
    come = edge()
    order("mch_0", "write")
    ended, said = replace(come)
    same("that is refused as well", [ended, f"writes {PLAY}/file: from then on each of the two" in said], [1, True])
    settled()
    same("the original goes on", count(come(4).by()), {"original": 4})
    ended, said = replace(come, words=["--apart"])
    same("unless it is said that this is right", [ended, said[-900:] if ended else ""], [0, ""])
    ends_well(come)


def world_replace_saves():
    print("== the server writes a file again and again, and has it open for a moment only")
    world(0)
    come = edge()
    open(f"{PLAY}/saves", "w").close()
    ended, said = replace(come)
    same("that is refused as well", [ended, f"writes {JOURNALS}/saved: from then on each of the two" in said], [1, True])
    os.unlink(f"{PLAY}/saves")
    time.sleep(0.1)
    run(*inside("mch_0", "rm", f"{JOURNALS}/saved"))
    settled()
    same("the original goes on", count(come(4).by()), {"original": 4})
    open(f"{PLAY}/saves", "w").close()
    ended, said = replace(come, words=["--apart"])
    same("unless it is said that this is right", [ended, said[-900:] if ended else ""], [0, ""])
    order(copy(), "save")
    ends_well(come)


def world_replace_wrote():
    print("== the copy has written a file, and the original does not have that: it is switched off, and not removed")
    world(0)
    come = edge()
    order("mch_0", "save")
    order("mch_0", "note")
    clients, comers = come(6), Comers(come)
    is_replaced(*replace(come), clients, comers, "original")
    first, its = copy(), made("machine")
    order(first, "save")
    order(first, "note")  # to this one it only adds something, and that is nowhere else either
    its.remove("web")
    ended, said = cleave("drain", 1, "--within", 0)
    kept = f"the copy {first} of mch_0 is switched off, and kept: what it has written the original does not have: {JOURNALS}/notes, {JOURNALS}/saved. `vx machine remove {first} --disks all` removes it"
    same("it ends, and the files are named", [ended, kept in said], [0, True])
    off = json.loads(vx("machine", "get", first))
    same("it is switched off, and has its disks", [off["phase"], made("disk")], ["stopped", its * 2])
    both = [open(f"{PLAY}/disk-{first}/{one}").read() for one in ("saved", "notes")]
    same("on which they are", both, [first, f"original\n{first}\n"])
    same("nothing else is left", [journals(), made("machine"), made("point"), left_at_the_edge(come)], [[], [*its, "web"], [], [[], ["web"]]])
    has("who asks hears of it", cleave("settle")[1], kept)
    ended, said = replace(come, "third")
    same("it can be done again", [ended, said[-900:] if ended else ""], [0, ""])
    has("and whoever does hears of it too", said, kept)
    second = copy()
    with open(f"{PLAY}/refuses", "w") as file:
        file.write(" clients wrote ")
    ended, said = cleave("drain", 1, "--within", 0)
    has("one that cannot say what it has written is kept too", said, f"the copy {second} of mch_0 is switched off, and kept: whether it has written something is not known: the test does not want it")
    for one in first, second:
        vx("machine", "remove", one, "--disks", "all")
    same("once they are removed nobody says so any more", ["kept" in cleave("settle")[1], glob.glob(f"{JOURNALS}/*.kept"), made("disk")], [False, [], []])


def world_replace_begun():
    print("== somebody has only begun, and is never heard of again")
    world(0)
    come = edge()
    clients, comers = come(8), Comers(come)
    run("ip", "route", "add", "blackhole", "10.77.0.7")  # nobody is there, and nobody says so
    says(4001, SYN, by="10.77.0.7")
    end = replace_slowly(come)
    for _ in range(5):  # that one is the copy's, and says it again, as TCP does: the original has only just started again
        says(4002, SYN, by="10.77.0.7")
        if wait(lambda: "4002" in cleave("show")[1], 1):
            break
    has("the valve knows of him", cleave("show")[1], "10.77.0.7:4002")
    is_replaced(*end(), clients, comers, "original")
    same("the copy still waits for him", "10.77.0.7:4002" in known(copy()), True)
    has("and nobody counts him", cleave("settle")[1], " 8 connections at the copy")
    ends_well(come)


def world_replace_hangs_up():
    print("== the original's server ends a connection while everybody is held, and nobody hears that")
    world(0)
    come = edge()
    clients, idle = come(8), []
    come.out_there(lambda: idle.append(socket.create_connection(DOOR, timeout=10)))
    with open(f"{PLAY}/slow-machine-create", "w") as file:
        file.write("1.5")
    begun = subprocess.Popen(
        [CLEAVE, "replace", "web", "--port", str(PORT), "--to", "worker-1", "--edge", come.words, "--new", f"echo second >{PLAY}/version"],
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
    )
    result("they are held", wait(lambda: not os.path.exists(f"{PLAY}/slow-machine-create"), 30), "nothing comes of it")
    order("mch_0", "end")
    said = begun.communicate(timeout=200)[0]
    same("it is done", [begun.returncode, said[-900:] if begun.returncode else ""], [0, ""])
    idle[0].sendall(b"7\n")
    same("he is with the copy, which knows nothing of that", idle[0].recv(100).split()[1].decode(), copy())
    same("and so is everybody else", [count(clients.by()), clients.wrong()], [{copy(): 8}, []])
    idle[0].close()
    ends_well(come)


def witness(come):
    """Hears what goes by the edge, by the worker and at the copy. Gives what tells all that is known of those who are
    named in a text."""

    def hear(where, card, *there):
        words = [*there, "tcpdump", "-i", card, "-s", 120, "-U", "-w", f"{PLAY}/{where}.pcap", "tcp or ip proto 4 or arp"]
        subprocess.Popen(list(map(str, words)), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    copy.last = ""

    def hear_the_copy():
        if wait(lambda: copy() and os.path.exists(f"{PLAY}/pid-{copy.last}"), 30):
            hear("copy", "any", *inside(copy.last))

    hear("outside", "outside", *come.there)
    hear("inside", "inside", *come.there)
    hear("worker", "any")
    threading.Thread(target=hear_the_copy, daemon=True).start()
    seen = []

    def watch(comers):
        """What there is while somebody waits, and not only afterwards."""
        while not comers.is_over and time.monotonic() - comers.begun < 3.6:
            time.sleep(0.05)
        if comers.is_over:
            return
        copy()
        elsewhere = f"{PLAY}/elsewhere"
        there = ["nsenter", "--target", open(elsewhere).read(), "--net"] if os.path.exists(elsewhere) else ["true"]
        for where, words in (
            ("the valve", [CLEAVE, "show"]),
            ("whom the bridge knows", ["bridge", "fdb", "show"]),
            ("and the one elsewhere", [*there, "bridge", "fdb", "show"]),
            ("the worker's neighbours", ["ip", "neigh"]),
            ("the copy's", inside(copy.last, "ip", "neigh")),
            ("its addresses", inside(copy.last, "ip", "-o", "-4", "addr")),
            ("its ways out", inside(copy.last, "ip", "route")),
            ("its connections", inside(copy.last, "ss", "-tan")),
            ("what it has dropped", inside(copy.last, "nstat", "-asz")),
            ("the tables", ["bpftool", "map", "dump", "pinned", "/sys/fs/bpf/cleave/FLOWS"]),
            ("the cuts", ["bpftool", "map", "dump", "pinned", "/sys/fs/bpf/cleave/CUTS"]),
            ("the ways", ["bpftool", "map", "dump", "pinned", "/sys/fs/bpf/cleave/WAYS"]),
        ):
            seen.append(f"-- {where}\n" + run(*words, check=False)[-5000:])

    def tell(said):
        print(*seen, sep="\n")
        print(*(open(one).read() for one in glob.glob(f"{JOURNALS}/*.log")), sep="\n")
        steps = ("go-far", "machine move", "port ", "may-be-direct", "clients rest", "clients leave")
        print("".join(line[:200].rstrip() + "\n" for line in open(f"{PLAY}/calls") if any(step in line for step in steps))[-4000:])
        all = subprocess.run(list(map(str, [*come.there, "bpftool", "map", "dump", "pinned", "/sys/fs/bpf/cleave/EDGE_WITH"])), capture_output=True, text=True)
        for name, port in sorted(set(re.findall(r"(10\.7\.0\.\d+:(\d+))", said)))[:3]:
            print(name, "at the copy:", known(copy()).get(name))
            print(*(line for line in cleave("show")[1].splitlines() if name in line), sep="\n")
            print("at the edge:", "%04x" % int(port), re.sub(r"\s+", " ", all.stdout + all.stderr)[:6000])
            for where in ("outside", "inside", "worker", "copy"):
                heard = lambda *more: run("tcpdump", "-ettnnr", f"{PLAY}/{where}.pcap", f"(port {port} or ip proto 4 or arp)", *more, check=False)
                print(where, heard(), sep="\n") if len(heard()) < 9000 else print(where, heard()[:5000], "...", heard("and tcp[13] & 7 != 0")[-4000:], "...", heard()[-2000:], sep="\n")

    tell.watch = lambda comers: threading.Thread(target=watch, args=(comers,), daemon=True).start()
    return tell


def world_replace_rush():
    print("== one after the other comes, and stays, just when everybody leaves")
    world(0)
    come = edge()
    tell, clients, comers, those = witness(come), come(4), Comers(come), []

    def ask(sock, number):
        sock.sendall(b"7\n")
        line = b""
        while not line.endswith(b"\n"):
            line += sock.recv(1000) or b"over\n"
        return next((who for who in ("original", copy.last or "") if line == answer(who.encode(), number, 7 * number)), line)

    def rush():
        took = 0
        while took < 0.5:  # or else he has had to wait for the copy, and those before him have not
            begun = time.monotonic()
            those.append(socket.create_connection(DOOR, timeout=10))
            ask(those[-1], 1)
            took = time.monotonic() - begun
            time.sleep(0.02)

    copy.last = ""
    rushes = threading.Thread(target=lambda: come.out_there(rush), daemon=True)
    rushes.start()
    ended, said = replace(come, timeout=200)
    rushes.join(5)
    if ended:
        tell(said)
    result("many have come", len(those) > 10 and not rushes.is_alive(), len(those))
    copy()
    same("all of them are with the copy", count({one: ask(one, 2) for one in those}), {copy(): len(those)})
    is_replaced(ended, said, clients, comers, "original")
    ends_well(come)


def world_replace_busy():
    print("== the same, and all of them speak all the time")
    world(0)
    come = edge()
    tell, clients, comers = witness(come), come(4), Comers(come)

    def rush():
        took = 0
        while took < 0.5:
            begun = time.monotonic()
            Client(clients.all, *DOOR)
            took = time.monotonic() - begun
            time.sleep(0.03)

    rushes = threading.Thread(target=lambda: come.out_there(rush), daemon=True)
    rushes.start()
    ended, said = replace(come, timeout=200)
    rushes.join(5)
    if ended:
        tell(said)
    result("many have come", len(clients.all) > 10 and not rushes.is_alive(), len(clients.all))
    is_replaced(ended, said, clients, comers, "original")
    if comers.longest > nobody_there() + 3.2:
        tell(comers.slowest)
    ends_well(come)


def world_replace_unheard():
    print("== what is new serves, and the edge does not hear of it")
    world(0)
    come = edge()
    come.words = come.words.replace("nsenter", f"sh -c 'test ! -e {PLAY}/deaf && exec \"$@\"' sh nsenter", 1)
    clients, comers = come(8), Comers(come)
    end = replace_slowly(come, "--within", 12)
    wait(lambda: stage() not in ("new", "stops"), 20)
    open(f"{PLAY}/deaf", "w").close()
    ended, said = end()
    same("that is an error", ended, 1)
    has("and it says why", said, "it serves, but the edge does not hear of it after 12 s")
    same("and nothing else", "whoever comes from now on goes to it" in said, False)
    same("everybody is served by the copy", [count(clients.by()), count(come(8).by())], [{copy(): 8}, {copy(): 8}])
    os.unlink(f"{PLAY}/deaf")
    same("then it hears of it", wait(lambda: count(come(4).by()) == {"second": 4}, 15), True)
    is_replaced(0, "it serves: whoever comes from now on goes to it", clients, comers, "original")
    ends_well(come)


def is_known_late(title, *before):
    def late():
        print(f"== the copy has a public port, and for 7 s the ingress node {title}")
        world(0)
        come = edge()
        clients, comers = come(6), Comers(come)
        with open(f"{PLAY}/late-at-the-edge", "w") as file:
            file.write(" ".join(["7", *before]))
        ended, said = replace(come)
        has("nobody is led there before", said, "Virtax's ingress node does not know yet that")
        is_replaced(ended, said, clients, comers, "original")
        ends_well(come)

    return late


def world_replace_other_node():
    print("== the cluster has another ingress node, with a public address of its own, by which nobody comes to this machine")
    world(0)
    come = edge()
    there = other_edge()
    clients, comers = come(6), Comers(come)
    ended, said = replace(come)
    same("that one has to be named as well", [ended, "those from outside may come by ingress-1 as well" in said], [1, True])
    words = " ".join(["env", "CLEAVE_CARD=outside", f"CLEAVE_PUBLIC={PLAY}/public-there", *there])
    is_replaced(*replace(come, words=("--edge", words)), clients, comers, "original")
    ends_well(come)
    same("nor at the other", run(*there, "sh", "-c", "ls /sys/fs/bpf/cleave 2>/dev/null || :").split(), [])


def shares_its_port(process):
    """What the kernel says of that for each connection of a process."""
    holder, all = os.pidfd_open(process), []
    for one in os.listdir(f"/proc/{process}/fd"):
        mine = ctypes.CDLL(None).syscall(438, holder, int(one), 0)  # pidfd_getfd
        try:
            with socket.socket(fileno=mine) as sock:
                sock.getpeername()
                all.append(sock.getsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR))
        except (OSError, ValueError):
            pass  # it is something else, or closed by now
    os.close(holder)
    return all


def world_replace_out_of_reach():
    print("== they are asked something, so that they come to the copy without the original, and have no network for 5 s")
    world(0)
    come = edge()
    clients = come(6)
    same("they are connected", count(clients.by()), {"original": 6})
    with open(f"{PLAY}/cuts", "w") as file:
        file.write(f"""#!/bin/sh
            cut() {{
                if mkdir {PLAY}/cut 2>/dev/null; then
                    {come.outside} nft "table ip deaf {{ chain comes {{ type filter hook input priority 0; drop; }}; chain goes {{ type filter hook output priority 0; drop; }}; }}"
                    setsid sh -c "sleep 5; {come.outside} nft delete table ip deaf; rmdir {PLAY}/cut/still" >/dev/null 2>&1 </dev/null &
                    mkdir {PLAY}/cut/still
                fi
            }}
            case "$*" in
                *"edge set"*) cut ;;
                *"edge await"*)  # the second line is the order
                    {{ IFS= read -r one; printf '%s\n' "$one"; ! IFS= read -r one || {{ cut; printf '%s\n' "$one"; }}; }} | "$@"
                    exit ;;
            esac
            exec "$@"
        """)
    os.chmod(f"{PLAY}/cuts", 0o755)
    come.words = come.words.replace("nsenter", f"{PLAY}/cuts nsenter", 1)
    clients.pause.set()  # or else they would say something by themselves
    time.sleep(0.5)
    ended, said = replace(come)
    same("it is done", [ended, said[-900:] if ended else ""], [0, ""])
    has("nobody has answered at first", said, "and 6 go on by way of it for now")
    same("they have their network again", wait(lambda: not os.path.isdir(f"{PLAY}/cut/still"), 10), True)
    clients.pause.clear()
    same("and their connections as well", [count(clients.by()), clients.wrong()], [{copy(): 6}, []])
    # Without that the server could not listen there again before the last of them has gone.
    same("each may share its port with who listens there, as before", shares_its_port(int(pid(copy()))), [1] * 6)
    ends_well(come)


def world_replace_comes_unheard():
    print("== it is replaced once more. All are with the copy, and the edge is told so 1.5 s late. Somebody comes, and does not hear that he may")
    world(0)
    come = edge()
    with open(f"{PLAY}/slow", "w") as file:
        file.write(f"""#!/bin/sh
            case "$*" in *"edge set"*)
                cat >{PLAY}/order-$$; exec <{PLAY}/order-$$
                if grep -q '"alone":true' {PLAY}/order-$$ && rmdir {PLAY}/once 2>/dev/null; then
                    {come.outside} nft "table ip deaf {{ chain comes {{ type filter hook input priority 0; tcp flags & (syn | ack) == syn | ack drop; }}; }}"
                    mkdir {PLAY}/now
                    sleep 1.5
                    setsid sh -c "sleep 1; {come.outside} nft delete table ip deaf" >/dev/null 2>&1 </dev/null &
                fi ;;
            esac
            exec "$@"
        """)
    os.chmod(f"{PLAY}/slow", 0o755)
    come.words = come.words.replace("nsenter", f"{PLAY}/slow nsenter", 1)
    first = come(4)
    same("it is replaced", [replace(come)[0], count(first.by())], [0, {copy(): 4}])
    second, heard = come(4), []
    same("and what is new serves", count(second.by()), {"second": 4})

    def comes():
        wait(lambda: os.path.isdir(f"{PLAY}/now"), 60)
        begun = time.monotonic()
        try:
            with socket.create_connection(DOOR, timeout=25) as sock:
                sock.sendall(b"7\n")
                heard.append(sock.makefile("rb").readline().split(b" ", 2)[1].decode())
        except (OSError, IndexError) as error:
            heard.append(repr(error))
        heard.append(time.monotonic() - begun)

    late = threading.Thread(target=lambda: come.out_there(comes))
    os.mkdir(f"{PLAY}/once")
    late.start()
    ended, said = replace(come, "third")
    late.join()
    same("it is done", [ended, said[-900:] if ended else ""], [0, ""])
    same("he is served by the copy", heard[0], copy(2))
    result("as soon as he hears it, when he asks for the third time", 2.5 < heard[1] < 4.5, heard)
    same("nobody has noticed", [count(first.by()), count(second.by()), first.wrong(), second.wrong()], [{copy(): 4}, {copy(2): 4}, [], []])
    all_end(come)


def world_replace_asks_again():
    print("== the copy hears nothing of some who begin, and has said so for the second time. Before the edge is told to forget them it hears them")
    world(0)
    come, news = edge(), Clients(0)
    with open(f"{PLAY}/slow", "w") as file:
        file.write(f"""#!/bin/sh
            case "$*" in
            *"edge set"*) echo set >>{PLAY}/told ;;
            *"edge now"*)  # so it begins to tell the edge who is where
                if [ -e {PLAY}/begun ]; then
                    echo now >>{PLAY}/begun
                    if [ "$(wc -l <{PLAY}/begun)" = 3 ]; then
                        touch {PLAY}/found
                        while [ -e {PLAY}/found ]; do sleep 0.05; done
                    fi
                fi ;;
            esac
            exec "$@"
        """)
    os.chmod(f"{PLAY}/slow", 0o755)
    come.words = come.words.replace("nsenter", f"{PLAY}/slow nsenter", 1)
    clients = come(4)
    end = replace_slowly(come, seconds=40)
    told = lambda: len(open(f"{PLAY}/told").readlines())
    before = told()
    same("the edge is told now and then who is where", wait(lambda: told() > before, 20), True)
    time.sleep(1)
    hears = hears_nothing()
    open(f"{PLAY}/begun", "w").close()
    each = come.out_there(lambda: begin_there(news.all, 4, address=DOOR[0], port=DOOR[1]))
    result("some begin, and it is to be told for the third time", wait(lambda: os.path.exists(f"{PLAY}/found"), 30), told() - before)
    same("nobody has heard them", [one.is_alive() for one in each], [True] * 4)
    hears()
    for one in each:
        one.join(20)
    same("now the copy does", len(news.all), 4)
    os.unlink(f"{PLAY}/found")
    time.sleep(1)
    same("they are with it, and stay there", [count(news.by()), go_on(news.all), news.wrong()], [{copy(): 4}, [], []])
    ended, said = end()
    same("it is done", [ended, said[-900:] if ended else ""], [0, ""])
    same("nobody has noticed", [count(clients.by()), clients.wrong(), count(news.by()), news.wrong()], [{copy(): 4}, [], {copy(): 4}, []])
    ends_well(come)


def world_replace_ends_unheard():
    print("== somebody has heard that he may come, and the copy hears nothing more of him when nobody new is to come to it any more")
    world(0)
    come = edge()
    ended, said = replace(come, words=("--within", 5, "--ready", f"test -e {PLAY}/ready"))
    same("what is new is there, and not ready", [ended, "nobody serves there after 5 s" in said], [1, True])
    hears = hears_nothing("tcp flags & syn != syn")
    late = come(1)
    same("he believes that he is connected, and the copy does not know", [len(late.all), [how[:2] for how in known(copy()).values()]], [1, ["03"]])
    same("it may end", cleave("drain", 1, "--detach")[0], 0)
    time.sleep(5)
    same("and does not yet", [journals(), len(made("machine"))], [["1.json"], 2])
    hears()
    same("then it hears him, and he is served there", [count(late.by()), go_on(late.all), late.wrong()], [{copy(): 1}, [], []])
    same("whoever comes now is the original's", count(come(4).by()), {"second": 4})
    for one in late.all:
        one.leaves = True
    result("when he has left it ends", wait(lambda: not journals(), 40), cleave("settle")[1])
    same("nothing is left of it", [made("machine"), left_at_the_edge(come)], [["web"], [[], ["web"]]])


world_replace_known_late = is_known_late("does not know that")
world_replace_known_otherwise = is_known_late("leads whoever comes by it to where it led before", f"{ORIGINAL}:1")


def world_replace_late():
    print("== what is new does not serve")
    world(0)
    come = edge()
    clients, comers = come(8), Comers(come)
    open(f"{PLAY}/serves-late", "w").close()
    ended, said = replace(come, words=("--within", 5))
    same("that is an error", ended, 1)
    has("and it says why", said, "nobody serves there after 5 s")
    same("everybody is served by the copy", [count(clients.by()), count(come(8).by())], [{copy(): 8}, {copy(): 8}])
    has("who asks hears of it", cleave("settle")[1], "waits until the original serves")
    os.unlink(f"{PLAY}/serves-late")
    result("then somebody serves there", wait(lambda: "ends when nobody" in cleave("settle")[1], 20), cleave("settle")[1])
    same("and gets whoever comes", wait(lambda: count(come(4).by()) == {"second": 4}, 10), True)
    vx("machine", "stop", "mch_0")
    result("it falls again, and that is known", wait(lambda: "waits until the original serves" in cleave("settle")[1], 20), cleave("settle")[1])
    same("whoever comes is the copy's again", wait(lambda: count(come(4).by()) == {copy(): 4}, 10), True)
    same("nobody has noticed", clients.wrong(), [])
    comers.is_over = True
    ends_well(come)


def world_replace_ready():
    print("== somebody serves there, but it is not ready")
    world(0)
    come = edge()
    clients, comers = come(8), Comers(come)
    ended, said = replace(come, words=("--within", 8, "--ready", f"test -e {PLAY}/ready"))
    same("that is an error", [ended, "nobody serves there after 8 s" in said], [1, True])
    same("whoever comes goes to the copy", count(come(8).by()), {copy(): 8})
    open(f"{PLAY}/ready", "w").close()
    result("then it is ready", wait(lambda: "ends when nobody" in cleave("settle")[1], 20), cleave("settle")[1])
    is_replaced(0, "it serves: whoever comes from now on goes to it", clients, comers, "original")
    ends_well(come)


def by_the_same_port(is_beside=False):
    def comes():
        print("== somebody comes by the port of another one, who had gone before the edge was told of him" + (". The copy is made beside the original" if is_beside else ""))
        world(0)
        if is_beside:
            by_the_old_way()
        come = edge()
        # Or else nobody could come by the same port for a minute.
        come.out_there(lambda: run("sh", "-c", "echo 1 >/proc/sys/net/ipv4/tcp_tw_reuse"))
        with open(f"{PLAY}/slowly", "w") as file:  # what it is told gets there a while after it was found out
            file.write(f'#!/bin/sh\ncase "$*" in *" edge set"*) sleep 1.5 ;; esac\nexec {come.words} "$@"\n')
        os.chmod(f"{PLAY}/slowly", 0o755)
        come.words = f"{PLAY}/slowly"
        clients, over, short, long, wrong = come(8), threading.Event(), {}, {}, []

        def ask(port, stays=0.0):
            with socket.socket() as sock:
                sock.settimeout(10)
                sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
                sock.bind(("10.7.0.3", port))
                sock.connect(DOOR)
                sock.sendall(b"7\n")
                by = sock.makefile("rb").readline().split(b" ", 2)[1].decode()
                time.sleep(stays)
            return by

        def go(asked, port, stays):
            while not over.is_set():
                port += 1
                try:
                    asked[port] = ask(port, stays)
                except (OSError, IndexError) as error:
                    wrong.append(f"{error!r} at {port}")
                time.sleep(0.03)

        # Some go at once, and others while it is on its way there.
        ways = [(short, 20000, 0.0)] + [(long, 30000 + 1000 * one, 1.0) for one in range(8)]
        those = [threading.Thread(target=lambda way=way: come.out_there(lambda: go(*way)), daemon=True) for way in ways]
        for one in those:
            one.start()
        ended, said = replace(come)
        over.set()
        for one in those:
            one.join()
        same("it is done", [ended, said[-900:] if ended else ""], [0, ""])
        same("nobody was refused", wrong, [])
        at_the_copy = lambda asked: [port for port, by in asked.items() if by == copy()]
        again = lambda asked: count(come.out_there(lambda: {port: ask(port) for port in at_the_copy(asked)}))
        result("of both kinds some came to the copy", all(len(at_the_copy(asked)) > 8 for asked in (short, long)), [count(short), count(long)])
        # One of them may have been there just as it was found out.
        old = again(short).get(copy(), 0)
        result("whoever comes by the port of somebody who went before gets what is new", old < 3, old)
        result("the edge forgets those who went meanwhile", wait(lambda: ": 8 are led to" in at_the_edge(come, "show"), 15), at_the_edge(come, "show"))
        same("then all get what is new", list(again(long)), ["second"])
        same("nobody has noticed", [count(clients.by()), clients.wrong()], [{copy(): 8}, []])
        ends_well(come)

    return comes


world_replace_same_port = by_the_same_port()
world_replace_same_port_beside = by_the_same_port(is_beside=True)


def world_replace_unsure():
    print("== somebody serves there, and now and then the answer that says so gets lost")
    world(0)
    come = edge()
    clients, comers = come(8), Comers(come)
    ended, said = replace(come)
    for _ in range(3):
        with open(f"{PLAY}/cut-short.new", "w") as file:
            file.write("/proc/net/tcp")
        os.rename(f"{PLAY}/cut-short.new", f"{PLAY}/cut-short")
        same("he is asked", wait(lambda: not os.path.exists(f"{PLAY}/cut-short"), 20), True)
        time.sleep(3)
    is_replaced(ended, said, clients, comers, "original")
    ends_well(come)


def world_replace_unknown():
    print("== whoever stays with it is another one now, and does not hear from the copy")
    world(0)
    come = edge()
    clients, comers = come(8), Comers(come)
    ended, said = replace(come, words=("--within", 5, "--ready", f"test -e {PLAY}/ready"))
    same("what is new is there, and not ready", [ended, "nobody serves there after 5 s" in said], [1, True])
    with open(f"{PLAY}/mute.new", "w") as file:
        file.write(f"{copy()} still")  # whom it has: everything else it says
    os.rename(f"{PLAY}/mute.new", f"{PLAY}/mute")
    for one in run("pgrep", "-f", "settle --until-done").split():
        os.kill(int(one), signal.SIGKILL)
    # As long as he is there he holds it, and nobody takes over.
    same("he is gone", wait(lambda: not run("pgrep", "-f", "settle --until-done", check=False)), True)
    cleave("settle")
    asked = lambda: sum(f" {copy()} " in line and " clients still " in line for line in open(f"{PLAY}/calls"))
    before = asked()
    result("he asks it", wait(lambda: asked() > before + 1, 30), [before, asked()])
    same("whoever comes is the copy's all the same", count(come(8).by()), {copy(): 8})
    has("and the edge has not been told anything else", at_the_edge(come, "show"), "all new ones")
    os.unlink(f"{PLAY}/mute")
    open(f"{PLAY}/ready", "w").close()
    result("then it is heard again, and what is new is ready", wait(lambda: "ends when nobody" in cleave("settle")[1], 30), cleave("settle")[1])
    is_replaced(0, "it serves: whoever comes from now on goes to it", clients, comers, "original")
    ends_well(come)


def world_replace_fails():
    print("== what is new does not get there")
    world(0)
    come = edge()
    clients, comers = come(8), Comers(come)
    ended, said = replace(come, None, words=("--new", "echo there is no such thing >&2; exit 3"))
    same("that is an error", ended, 1)
    has("and it says why", said, "there is no such thing")
    same("the original has not been stopped", vx("machine", "list").count("running"), 2)
    same("whoever comes goes to the copy", count(come(8).by()), {copy(): 8})
    ended, said = replace(come)
    has("the same command goes on from there", said, "cut 1 goes on where it was")
    is_replaced(ended, said, clients, comers, "original")
    ends_well(come)


# The kernel of a real copy remembers how far its clients are. The connections of ours are new to theirs: what was lost it
# says again after one second, and then after three.
SAYS_AGAIN = 4.4


def has_not_waited(what, *all):
    """For the original, while it started. If somebody has: when, and what was done then."""
    longest = max(all, key=lambda one: one.longest)
    # Linux takes the time for which he was held for how long an answer takes: if more than one segment was on its way it
    # says the second one again only after as long again.
    was_held = nobody_there()
    limit, said = max(was_held + SAYS_AGAIN, 2 * was_held + 1), ""
    if longest.longest >= limit and getattr(longest, "when", None):
        end = longest.when
        calls = [line[:230].rstrip() for line in open(f"{PLAY}/calls") if end - longest.longest - 1 < float(line.split()[0]) < end + 1]
        stands = [one for one in cleave("show")[1].splitlines() if longest.name in one]
        said = "\n".join([f"{longest.name} until {end:.3f}, and nobody was there for {was_held:.2f} s", *calls, *stands, *went_by(longest.name, stands, end - longest.longest - 0.05, end + 0.02)])
    result(what, longest.longest < limit, f"{[one.longest for one in all]}\n{said}")


def went_by(name, stands, begin, end):
    """What was written down on the worker of those who come from another machine: of one, also under the port by which
    the copy knows him."""
    ports = {name.split(":")[1], *(one.split()[0].split(":")[1] for one in stands if " stands for " in one)}
    lines = run("tcpdump", "-nn", "-tt", "-S", "-r", f"{PLAY}/inner.pcap", " or ".join([f"(icmp and host {OTHER})", *(f"port {one}" for one in ports)]), check=False).splitlines()
    lines = [line[:210] for line in lines if re.match(r"\d+\.\d+ ", line) and begin < float(line.split()[0]) < end]
    return lines if len(lines) < 240 else [*lines[:120], "...", *lines[-120:]]


def world_replace_inner():
    print("== some come from another machine, and go along")
    world(0)
    come, there = edge(), another()
    clients, inner, comers = come(4), there(lambda: Clients(2)), Comers(come)
    is_replaced(*replace(come), clients, comers, "original")
    same("those are with the copy too", [count(inner.by()), inner.wrong()], [{copy(): 2}, []])
    has_not_waited("and have not waited longer than the others", *inner.all)
    same("and who comes from there now gets what is new", count(there(lambda: Clients(4)).by()), {"second": 4})
    same("it has started afresh, and once more with what is new", open(f"{PLAY}/calls").read().count(" machine start "), 2)
    ends_well(come, "other")
    same("nor is anything left at the other machine", [len(glob.glob("/sys/fs/bpf/cleave/*edge*")), len(glob.glob("/sys/fs/bpf/cleave/EDGE*"))], [0, 0])


def keeps(many=12, inner=3, is_elsewhere=False, **more):
    """A server that is itself connected to another machine, those who come from outside, and those who come from there."""
    world(0)
    come, there = edge(), another(is_elsewhere)
    words = ["tcpdump", "-Z", "root", "-i", "any", "-s", "100", "-B", "32768", "-w", f"{PLAY}/inner.pcap", f"host {OTHER} or host 10.9.0.101 or icmp"]
    subprocess.Popen(words, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    data = Data(there, **more)
    come.inner, come.at_other = lambda many: there(lambda: Clients(many)), there
    return come, data, come(many), there(lambda: Clients(inner)), Comers(come)


def world_replace_keeps():
    print("== the server has everything from another machine, and the copy goes on with that connection")
    come, data, clients, inner, comers = keeps()
    ended, said = replace(come)
    is_replaced(ended, said, clients, comers, "original")
    has("it says to whom the server is connected", said, f"is itself connected to {OTHER}:{DATA}: that goes along, as it is")
    has("and that this goes along", said, "and 1 beside them with machines of the cluster")
    has("and that the original starts afresh before it is given something new", said, "it has started afresh")
    same("nobody had to wait for an answer first", "everybody has his answer" in said, False)
    has("nor need these the original any more", said, ", nor 4 with other machines")
    same("those who come from there are with the copy too", [count(inner.by()), inner.wrong()], [{copy(): 3}, []])
    data.goes_on(clients, inner)
    has_not_waited("neither has waited for the original while it started", data.all[0], *inner.all)
    news = come(6)
    same("what is new has a connection of its own", [count(news.by()), wait(lambda: data.all[-1].many > 20)], [{"second": 6}, True])
    same("by another port, though it wanted the same", [one.port == data.all[0].port for one in data.all], [True] + [False] * (len(data.all) - 1))
    has("who asks hears how many clients there are", cleave("settle")[1], " 15 connections at the copy")
    ends_well(come, "other")
    same("the other end hears that it is over", wait(lambda: data.all[0].over), "end")
    before = data.all[-1].many
    same("and what is new goes on", [wait(lambda: data.all[-1].many > before + 20), count(news.by()), news.wrong()], [True, {"second": 6}, []])


def hears(there, told):
    """Another machine, which is told what has been done, and by whom."""
    door = there(lambda: socket.create_server((OTHER, DATA)))

    def go():
        while True:
            sock, peer = door.accept()
            with contextlib.suppress(ConnectionError), sock:  # or it is broken off
                if line := sock.makefile("rb").readline():
                    told.append((line.decode().split(), peer[0]))
                    sock.sendall(b"well")

    threading.Thread(target=go, daemon=True).start()


def world_replace_works():
    print("== the server has nothing open with others, but is at work for its clients, and tells another machine once it is done")
    world(0)
    come, there, told = edge(), another(), []
    hears(there, told)
    clients = come(12)
    for file, what in ("works", "8"), ("tells", ""):  # or it is told of something before that takes so long
        with open(f"{PLAY}/{file}.new", "w") as one:
            one.write(what)
        os.rename(f"{PLAY}/{file}.new", f"{PLAY}/{file}")  # the server looks for it all the time
    time.sleep(0.5)  # each of them has asked for something that takes eight seconds
    os.unlink(f"{PLAY}/works")
    comers = Comers(come)
    # And it takes a while to get what is new there, in which the original would have time to do it as well.
    words = ["--new", f"sleep 8; echo second >{PLAY}/version"]
    ended, said = replace(come, None, words=words)
    is_replaced(ended, said, clients, comers, "original")
    has("the original starts afresh before it is given something new", said, "it has started afresh")
    names, begun = {one.name for one in clients.all}, time.monotonic()
    by_all = wait(lambda: {who for (who, *_), _ in told} >= names, 45)
    sockets = open(f"/proc/{pid(copy())}/net/tcp").read() if copy() else ""
    result("the other machine is told by each of them", by_all, "\n".join([str(told), said, cleave("show")[1], sockets, log(copy())]))
    result("and soon", time.monotonic() - begun < 10, f"only after {time.monotonic() - begun:.1f} s: {said}\n{sockets}")
    often = collections.Counter((who, number) for (who, number, _), _ in told if who in names)
    same("and of nothing twice", sorted(one for one, times in often.items() if times > 1)[:5], [])
    same("nor by the original", [one for one in told if one[0][0] in names and one[1] == ORIGINAL][:3], [])
    ends_well(come, "other")


def world_replace_works_alone():
    print("== the same, and everything that could decide is killed as soon as there is a copy: nobody puts a fence around it")
    world(0)
    come, there, told = edge(), another(), []
    hears(there, told)
    clients = come(12)
    for file, what in ("works", "14"), ("tells", ""):  # or it is told of something before that takes so long
        with open(f"{PLAY}/{file}.new", "w") as one:
            one.write(what)
        os.rename(f"{PLAY}/{file}.new", f"{PLAY}/{file}")  # the server looks for it all the time
    time.sleep(0.5)
    os.unlink(f"{PLAY}/works")
    leave_nobody()
    has("the command is killed", replace(come, words=("--patience", 3), die_at="created")[1], "killed at: created")
    same("nobody is left", keepers(), [])
    with open(f"{PLAY}/state") as state:
        [it] = [one for one in json.load(state)["machine"] if one not in ("mch_0", "mch_other")]
    names = {one.name for one in clients.all}
    same("the original does the work, and tells the other machine", wait(lambda: {who for (who, *_), _ in told} >= names, 40), True)

    def tries():
        """It is said again and again by the copy's own address, and nobody answers."""
        rows = [line.split() for line in open(f"/proc/{pid(it)}/net/tcp").readlines()[1:]]
        original = "%08X" % int.from_bytes(socket.inet_aton(ORIGINAL), sys.byteorder)
        return [row[1] for row in rows if row[3] == "02" and not row[1].startswith(original)]

    result("the copy has done it as well, and would tell it too", wait(tries, 20), log(it))
    time.sleep(3)
    same("but nobody hears it", [one for one in told if one[1] != ORIGINAL][:5], [])
    often = collections.Counter((who, number) for (who, number, _), _ in told)
    same("so nothing is told twice", sorted(one for one, times in often.items() if times > 1)[:5], [])
    same("what is left is cleared away", cleave("settle")[0], 0)
    same("nothing is left of it", [wait(lambda: not journals(), 30), made("machine")], [True, ["other", "web"]])
    same("nor in the machine", [kept_free("mch_0"), hushes("mch_0")], ["", False])
    same("all are the original's, and nobody has noticed", [count(clients.by()), clients.wrong()], [{"original": 12}, []])


def world_replace_keeps_begins_double():
    print("== the server begins one more in the copy, by the port of the one that it has: both would be the same one for the other machine")
    come, data, clients, inner, comers = keeps()
    [port] = {one.port for one in data.all}
    begins(OTHER, f"{DATA} {port}", "begins-double")
    ended, said = replace(come)
    is_replaced(ended, said, clients, comers, "original")
    result("no other one can get that port by chance", str(port) in re.findall(r"kept free: (.*)", log(copy()))[0].split(","), log(copy()))
    said = log(copy()).splitlines()
    [at] = [at for at, line in enumerate(said) if line.startswith("begins")]
    same("and that one is over at once, before anybody goes on", said[at + 1], "begun Connection reset by peer")
    same("those who come from there are with the copy", [count(inner.by()), inner.wrong()], [{copy(): 3}, []])
    data.goes_on(clients, inner)
    same("the other machine has never heard of it", [line for line in data.done if line.startswith(b"begun")], [])
    ends_well(come, "other")


def begins(address, door, when="begins"):
    """The server connects to somebody just before its machine is copied, when it has been asked already what it has. Or in
    the copy, while that gets its own address."""
    with open(f"{PLAY}/{when}", "w") as file:
        file.write(f"{address} {door}")


def begins_more(is_elsewhere=False, is_between=False):
    def more():
        if is_between:
            print("== the server begins one more of these in the copy, just when that has no way to anybody: it gets its own address")
        else:
            print(f"== the server begins one more of these when it has been asked what it has, and is not copied yet{', and that is on another worker' * is_elsewhere}")
        come, data, clients, inner, comers = keeps(is_elsewhere=is_elsewhere)
        begins(OTHER, DATA, "begins-between" if is_between else "begins")
        ended, said = replace(come, words=("--worker", " ".join(map(str, elsewhere()))) if is_elsewhere else ())
        is_replaced(ended, said, clients, comers, "original")
        has("it goes along as well", said, "and 2 beside them with machines of the cluster")
        has("and that is said", said, "the server has begun 1 connection since then")
        result("the copy goes on with it, and has an answer", wait(lambda: "begun answered" in log(copy())), log(copy()))
        [own] = [int(line.split()[2]) for line in log(copy()).splitlines() if line.startswith("begins")]
        late = [one for one in data.all if one.port == own]
        same("the other machine has it once, by the port that the server has taken", [len(late), "begun" in log("original")], [1, False])
        same("those who come from there are with the copy too", [count(inner.by()), inner.wrong()], [{copy(): 3}, []])
        data.goes_on(clients, inner)
        for file in glob.glob(f"{PLAY}/begins*"):
            os.unlink(file)
        ends_well(come, "other")
        same("the other end hears that it is over", wait(lambda: late[0].over), "end")

    return more


world_replace_keeps_begins = begins_more()
world_replace_keeps_begins_elsewhere = begins_more(True)
world_replace_keeps_begins_between = begins_more(is_between=True)


def hears_of_the_last(own, number):
    """Somebody begins a connection to the other machine by this port, and with a number that it has heard long ago. Gives
    whether it says how far it has heard the one before, or nothing."""
    with socket.socket(socket.AF_INET, socket.SOCK_RAW, socket.IPPROTO_TCP) as hears:
        hears.settimeout(3)
        says(own, SYN, by=ORIGINAL, to=OTHER, door=DATA, number=number - 1000)
        until = time.monotonic() + 3
        with contextlib.suppress(TimeoutError):
            while time.monotonic() < until:
                source, dest, _, heard, _, flags = struct.unpack("!HHIIBB", hears.recv(100)[20:34])
                if (source, dest, flags & (SYN | ACK)) == (DATA, own, ACK):
                    return (heard - number) % (1 << 32) in (0, 1)  # the end is counted as well


def ends_there(waits=False):
    """One of those with another machine is over, and the original begins another one by its port."""

    def ends():
        print(f"== one of these is over, {'and both ends still remember it' if waits else 'and nobody between the two has seen that'}. What is new begins another one by its port")
        come, data, clients, inner, comers = keeps(is_elsewhere=True)
        there = come.at_other
        begins(OTHER, DATA)
        ended, said = replace(come, words=("--worker", " ".join(map(str, elsewhere()))))
        os.unlink(f"{PLAY}/begins")
        is_replaced(ended, said, clients, comers, "original")
        result("the copy has begun one, and has an answer", wait(lambda: "begun answered" in log(copy())), log(copy()))
        [own] = [int(line.split()[2]) for line in log(copy()).splitlines() if line.startswith("begins")]
        is_known = lambda: f"  {ORIGINAL}:{own}={OTHER}:{DATA}" in cleave("show")[1].splitlines()
        same("it is the copy's", is_known(), True)
        both = lambda *words: [there(lambda: run(*words)), run(*inside(copy(), *words))]
        its = f"sport = :{own} or dport = :{own}"
        both("nft", f"table ip unseen {{ chain goes {{ type filter hook output priority 0; tcp sport {own} drop; tcp dport {own} drop; }}; }}")
        if waits:
            [one] = [one for one in data.all if one.port == own]
            number = take(one.sock)[RECEIVED][0]
            order(copy(), "over")
            one.sock.shutdown(socket.SHUT_WR)
            both("nft", "delete table ip unseen")
            states = lambda: [said.split()[:1] for said in both("ss", "-Htan", its)]
            result("both wait for what may be left of it", wait(lambda: states() == [["TIME-WAIT"]] * 2, 20), states())
        else:
            both("ss", "-K", its)
            same("neither of the two has it any more", both("ss", "-Htn", its), ["", ""])
            both("nft", "delete table ip unseen")
        same("nobody else knows that", is_known(), True)
        result("after a while the original's worker does", wait(lambda: not is_known(), 20), cleave("show")[1])
        if waits:
            heard = in_network(pid("mch_0"), lambda: hears_of_the_last(own, number))
            same("whoever begins by its port hears that the other end has not forgotten it", heard, True)
        again = f"import socket, time; sock = socket.socket(); sock.setsockopt(1, 2, 1); sock.bind(('', {own})); at = time.monotonic(); sock.settimeout(30); sock.connect(('{OTHER}', {DATA})); sock.sendall(b'again 1 1\\n'); sock.recv(100); print(time.monotonic() - at)"
        took = float(run(*inside("mch_0", "python3", "-c", again)))
        result("it has an answer at once", took < 0.9, took)
        data.goes_on(clients, inner)
        ends_well(come, "other")

    return ends


world_replace_keeps_ends_unseen = ends_there()
world_replace_keeps_ends_waiting = ends_there(waits=True)


def world_replace_begins_first():
    print("== the first that the server ever begins with another machine it begins just then")
    world(0)
    come, there, heard = edge(), another(), []
    door = there(lambda: socket.create_server((OTHER, DATA)))

    def one():
        sock, _ = door.accept()
        try:
            while got := sock.recv(100):
                heard.append(got)
                sock.sendall(got)
            heard.append("end")
        except OSError as error:
            heard.append(error.strerror)

    threading.Thread(target=one, daemon=True).start()
    clients, comers = come(6), Comers(come)
    begins(OTHER, DATA)
    ended, said = replace(come)
    is_replaced(ended, said, clients, comers, "original")
    has("it goes along", said, "and 1 beside them with machines of the cluster")
    has("and the original starts afresh before it is given something new", said, "it has started afresh")
    has("nor does this need the original any more", said, ", nor 1 with other machines")
    result("the copy goes on with it, and has an answer", wait(lambda: "begun answered" in log(copy())), log(copy()))
    os.unlink(f"{PLAY}/begins")
    ends_well(come, "other")
    same("the other end hears that it is over", [wait(lambda: len(heard) > 1), heard], [True, [b"begun 1 1\n", "end"]])


def world_replace_begins_unled():
    print("== the server begins a connection to a machine on a worker that nobody has named, when everybody is held already")
    world(0)
    come, there = edge(), another(True)
    door = there(lambda: socket.create_server((OTHER, DATA)))

    def answers():
        sock, _ = door.accept()
        sock.sendall(sock.recv(100))

    threading.Thread(target=answers, daemon=True).start()
    clients, comers = come(6), Comers(come)
    begins(OTHER, DATA)
    ended, said = replace(come)
    has("that is not done", said if ended else "it is done", "nothing has changed: everybody stays connected to the original")
    has("it says what is missing", said, 'other on worker-1: connected to this machine, and nobody would lead them to the copy')
    wait(lambda: not journals(), 20)
    same("nothing is left of it", [journals(), made("machine")], [[], ["other", "web"]])
    same("everybody is where he was", [count(clients.by()), clients.wrong(), comers.end(), comers.wrong], [{"original": 6}, [], ["original"], []])
    result("and the server is connected to it", wait(lambda: "begun answered" in log("original")), log("original"))


def world_begins():
    print("== the server connects to somebody just before its machine is copied: nobody would answer the copy")
    clients = world(6)
    begins(OUTSIDE, 7500)
    same("it divides", split()[0], 0)
    result("the copy's server hears at once that this one is over", wait(lambda: "begun Connection reset by peer" in log(copy()), 2), log(copy()))
    has("and the original's has its answer", log("original"), "begun Connection refused")
    same("nobody has noticed", [count(clients.by()), clients.wrong()], [{"original": 3, copy(): 3}, []])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def world_replace_keeps_elsewhere():
    print("== the same, and the other machine is on another worker")
    come, data, clients, inner, comers = keeps(is_elsewhere=True)
    ended, said = replace(come, words=("--worker", " ".join(map(str, elsewhere()))))
    is_replaced(ended, said, clients, comers, "original")
    has("nor need these the original any more", said, ", nor 4 with other machines")
    same("those who come from there are with the copy too", [count(inner.by()), inner.wrong()], [{copy(): 3}, []])
    data.goes_on(clients, inner)
    has_not_waited("neither has waited for the original while it started", data.all[0], *inner.all)
    ends_well(come, "other")


def world_replace_keeps_unled():
    print("== the same, and nobody would lead it there")
    come, data, clients, inner, comers = keeps(is_elsewhere=True)
    ended, said = replace(come)
    same("that is not done", [ended, journals(), made("machine")], [1, [], ["other", "web"]])
    has("it says what is missing", said, 'other on worker-1: connected to this machine, and nobody would lead them to the copy. Say how to run something as root on their worker, such as --worker "ssh worker-1"')
    same("everybody is where he was", [count(clients.by()), count(inner.by()), clients.wrong() + inner.wrong()], [{"original": 12}, {"original": 3}, []])
    same("one after the other as well", [comers.end(), comers.wrong], [["original"], []])


def on():
    return json.loads(vx("machine", "get", "mch_0"))["on"]


def world_replace_keeps_returns():
    print("== the original is started on another worker, as there is more room, and comes back")
    come, data, clients, inner, comers = keeps()
    open(f"{PLAY}/starts-elsewhere", "w").close()
    is_replaced(*replace(come), clients, comers, "original")
    same("it is where it was", [on(), open(f"{PLAY}/calls").read().count("machine move mch_0 --to worker-0")], ["worker-0", 2])
    same("those who come from there are with the copy too", [count(inner.by()), inner.wrong()], [{copy(): 3}, []])
    data.goes_on(clients, inner)
    news = come(6)
    same("what is new has a connection of its own", [count(news.by()), wait(lambda: data.all[-1].many > 20)], [{"second": 6}, True])
    same("by another port, though it wanted the same", data.all[-1].port != data.all[0].port, True)
    ends_well(come, "other")
    clients, inner, comers, by = come(6), come.inner(3), Comers(come), len(data.all) - 1
    is_replaced(*replace(come), clients, comers, "second")
    data.goes_on(clients, inner, by=by)
    ends_well(come, "other")


def world_replace_returns_not():
    print("== it is started on another worker, and there is no room any more where it was")
    world(0)
    come = edge()
    clients, comers = come(12), Comers(come)
    open(f"{PLAY}/starts-elsewhere", "w").close()
    with open(f"{PLAY}/no-room", "w") as file:
        file.write("worker-0")
    is_replaced(*replace(come), clients, comers, "original")
    same("it is served from there", [on(), count(come(6).by())], ["worker-1", {"second": 6}])
    ends_well(come)
    ended, said = replace(come)
    same("whoever wants to replace it here once more hears that", [ended, "the machine runs on worker-1, and this has to run there" in said], [1, True])


def world_replace_keeps_led():
    print("== the other machine is to be divided itself, while it is led to the copy")
    come, data, clients, inner, comers = keeps()
    is_replaced(*replace(come), clients, comers, "original")
    ended, said = cleave("split", "other", "--port", DATA)
    same("that is not done", [ended, journals()], [1, ["1.json"]])
    has("and it says why", said, "led to the copy of that")
    data.goes_on(clients, inner)
    # Somebody else's copy, to which it is not connected, is still there when that one has gone.
    door = {"known": "10.9.0.77:1", "copy": "10.9.0.78:1", "port": 1}
    others = {"since": 0, "doors": [door], "with": [], "gone": [], "shared": False, "alone": False, "taps": []}
    say = lambda what: subprocess.run([CLEAVE, "edge", what], input=json.dumps(others), capture_output=True, text=True, check=True)
    say("set")
    ends_well(come, "other")
    same("later that is no reason any more", "led to the copy" in cleave("split", "other", "--port", DATA)[1], False)
    say("forget")


def world_replace_keeps_installed():
    print("== another version of the program is put in its place while the copy is there")
    global CLEAVE
    before, CLEAVE = CLEAVE, f"{PLAY}/cleave"
    shutil.copy(before, CLEAVE)
    os.environ["CLEAVE"] = CLEAVE
    come, data, clients, inner, comers = keeps()
    is_replaced(*replace(come), clients, comers, "original")
    shutil.copy(before, f"{CLEAVE}.new")
    os.rename(f"{CLEAVE}.new", CLEAVE)
    data.goes_on(clients, inner)
    for one in clients.all + inner.all:
        one.leaves = True
    result("whoever stays with it ends it all the same, once they have left", wait(lambda: not journals(), 75), cleave("settle")[1])
    same("nothing is left of it", [made("machine"), left_at_the_edge(come)], [["other", "web"], [[], ["web"]]])


def is_replaced_again(is_elsewhere=False):
    def again():
        print(f"== what was replaced is replaced again, and has a connection by another port since the first time{', to another worker' * is_elsewhere}")
        come, data, clients, inner, comers = keeps(is_elsewhere=is_elsewhere)
        more = {"words": ("--worker", " ".join(map(str, elsewhere())))} if is_elsewhere else {}
        is_replaced(*replace(come, **more), clients, comers, "original")
        ends_well(come, "other")
        clients, inner, comers, by = come(6), come.inner(3), Comers(come), len(data.all) - 1
        same("its connection goes by another port than it has", data.all[by].port != data.all[0].port, True)
        time.sleep(0.5)
        data.all[by].longest = 0.0  # nobody has asked for a while
        is_replaced(*replace(come, **more), clients, comers, "second")
        same("those who come from there are with the copy too", [count(inner.by()), inner.wrong()], [{copy(): 3}, []])
        data.goes_on(clients, inner, by=by)
        has_not_waited("neither has waited for the original while it started", data.all[by], *inner.all)
        ports = [one.port for one in data.all if not one.over]
        same("no two of them have the same port", len(ports), len(set(ports)))
        news = come(4)
        same("what is new has one of its own", [count(news.by()), wait(lambda: data.all[-1].many > 20)], [{"second": 4}, True])
        ends_well(come, "other")
        same("the other end hears that it is over", wait(lambda: data.all[by].over), "end")
        before = data.all[-1].many
        same("and what is new goes on", [wait(lambda: data.all[-1].many > before + 20), news.wrong()], [True, []])

    return again


world_replace_keeps_again = is_replaced_again()
world_replace_keeps_again_elsewhere = is_replaced_again(True)


def world_replace_keeps_started():
    print("== somebody else has started again what was replaced, and nobody was there who would have changed its port")
    come, data, clients, inner, comers = keeps()
    is_replaced(*replace(come), clients, comers, "original")
    ends_well(come, "other")
    same("its connection goes by another port than it has", data.all[-1].port != data.all[0].port, True)
    many = len(data.all)
    vx("machine", "stop", "mch_0")
    vx("machine", "start", "mch_0")
    result("it has connected again", wait(lambda: len(data.all) > many, 20), len(data.all))
    same("by the port that it has", data.all[-1].port, data.all[0].port)
    clients, inner, comers = come(6), come.inner(3), Comers(come)
    same("it is served", count(clients.by()), {"second": 6})
    data.all[-1].longest = 0.0
    is_replaced(*replace(come), clients, comers, "second")
    same("those who come from there are with the copy too", [count(inner.by()), inner.wrong()], [{copy(): 3}, []])
    data.goes_on(clients, inner, by=many)
    ends_well(come, "other")


def world_replace_keeps_divided():
    print("== what was replaced is divided, and has a connection by another port since then")
    come, data, clients, inner, comers = keeps()
    is_replaced(*replace(come), clients, comers, "original")
    ends_well(come, "other")
    clients = come(6)
    same("it is served", count(clients.by()), {"second": 6})
    ended, said = split("--to", "worker-1", "--edge", come.words)
    same("it divides", [ended, said[-900:] if ended else ""], [0, ""])
    has("everybody has had his answer first, also the server", said, "everybody has his answer, and may ask again in a moment")
    same("nobody has noticed", clients.wrong(), [])
    ends_well(come, "other")


# Something in the machine that is no server of its: another one says something to it all the time, by a connection of
# its own, and it asks its kernel again and again whether that has come about, as one does who has just begun it.
LISTENS = """import socket, time
sock = socket.create_connection(("%s", %d))
print("listens", flush=True)
while not (error := sock.getsockopt(socket.SOL_SOCKET, socket.SO_ERROR)):
    sock.recv(100)
    time.sleep(0.01)
print("hears", error, flush=True)
"""
# And something that asks another one, and waits for the answer before it asks again. So nothing that it says later tells
# its kernel that something has been lost.
ASKS = """import socket, time
sock = socket.create_connection(("%s", %d))
while sock.sendall(b"x") or sock.recv(1):
    time.sleep(0.002)
"""


def world_replace_keeps_nobody_decides():
    print("== whoever could decide is killed when the original has just been silenced, and not been asked yet what it has")
    come, data, clients, inner, comers = keeps()
    door = come.at_other(lambda: socket.create_server((OTHER, DATA + 5)))
    listens = subprocess.Popen(inside("mch_0", sys.executable, "-c", LISTENS % (OTHER, DATA + 5)), stdout=subprocess.PIPE, text=True)
    same("something else in the machine listens to somebody", listens.stdout.readline(), "listens\n")

    def speaks():
        with contextlib.suppress(OSError):
            while True:
                theirs.sendall(b"x")
                time.sleep(0.01)

    theirs = door.accept()[0]
    threading.Thread(target=speaks, daemon=True).start()
    asks = subprocess.Popen(inside("mch_0", sys.executable, "-c", ASKS % (OTHER, DATA + 5)))
    asked, gaps = door.accept()[0], [0.0]

    def answers():
        last = time.monotonic()
        with contextlib.suppress(OSError):
            while asked.recv(1):
                gaps.append(time.monotonic() - last)
                last = time.monotonic()
                asked.sendall(b"y")

    threading.Thread(target=answers, daemon=True).start()

    leave_nobody()
    has("the command is killed", replace(come, words=("--patience", 3), die_at="silent")[1], "killed at: silent")
    same("nobody is left", keepers(), [])
    goes_on = lambda: [set(clients.by().values()), set(inner.by().values())] == [{"original"}, {"original"}]
    same("and all go on with the original by themselves", wait(goes_on, 15), True)
    data.goes_on(clients, inner)
    # Whoever has just begun a connection would take that for a machine that is not there.
    same("nobody in it has heard that there is no way to somebody", select.select([listens.stdout], [], [], 0)[0], [])
    # The kernel gives them back after four seconds. Who says it again after ever longer times is not heard for seven.
    wait(lambda: len(gaps) > gaps.index(max(gaps)) + 20)
    result("and what it asked just then was heard as soon as it might be", 3.5 < max(gaps) < 5.5, max(gaps))
    for one in (listens, asks):
        one.kill()
    for one in (door, theirs, asked):
        one.close()
    same("what is left is cleared away", cleave("settle")[0], 0)
    same("nothing is left of it", wait(lambda: not journals(), 30), True)
    same("nobody has noticed", clients.wrong() + inner.wrong() + comers.wrong, [])


def world_replace_keeps_undone():
    print("== the same, and nothing comes of it")
    come, data, clients, inner, comers = keeps()
    open(f"{PLAY}/does-not-take", "w").close()
    ended, said = replace(come, words=("--patience", 2))
    same("it is not done", [ended, "nothing has changed: everybody stays connected to the original" in said], [1, True])
    for step in ("held", "captured", "checked"):
        if step == "checked":
            os.unlink(f"{PLAY}/does-not-take")
        has("then somebody is killed", replace(come, die_at=step)[1], f"killed at: {step}")
        same("nothing is left of it", wait(lambda: not journals(), 30), True)
    same("nor in the machine", [kept_free("mch_0"), hushes("mch_0")], ["", False])
    same("all are the original's", [count(clients.by()), count(inner.by())], [{"original": 12}, {"original": 3}])
    same("nobody has noticed", clients.wrong() + inner.wrong() + comers.wrong, [])
    data.goes_on(clients, inner)
    same("which has never had another connection", len(data.all), 1)


def world_replace_keeps_fails():
    print("== the same, and what is new does not get there at first")
    come, data, clients, inner, comers = keeps()
    ended, said = replace(come, None, words=("--new", "echo there is no such thing >&2; exit 3"))
    same("that is an error", [ended, "there is no such thing" in said], [1, True])
    started = lambda: open(f"{PLAY}/calls").read().count(" machine start ")
    same("the original has started afresh", started(), 1)
    same("everybody is served by the copy", [count(clients.by()), count(inner.by()), count(come(4).by())], [{copy(): 12}, {copy(): 3}, {copy(): 4}])
    is_replaced(*replace(come), clients, comers, "original")
    same("and then it starts only once more", started(), 2)
    data.goes_on(clients, inner)
    ends_well(come, "other")


def world_replace_keeps_lost():
    print("== the same, and the copy is gone when the original has started afresh")
    come, data, clients, inner, comers = keeps()
    end = replace_slowly(come)
    vx("machine", "stop", copy())
    # It was switched off, and told nobody: whoever only waits hears nothing, until he says something. To the other machine
    # nobody answers even then, as what is new has begun one by the same port, which is known there by another.
    others = clients.all + inner.all
    for one in others:
        try:
            one.over or one.sock.sendall(b"is there anybody\n")
        except OSError:
            pass
    result("the others hear soon that it is over", wait(lambda: all(one.over for one in others), 20), [one.over for one in others])
    ended, said = end()
    same("that is an error", [ended, "the copy is gone, and who was there with it" in said], [1, True])
    same("the original has whoever comes", wait(lambda: count(come(4).by()) == {"original": 4}, 20), True)
    same("with a connection of its own", [wait(lambda: data.all[-1].many > 20), len(data.all)], [True, 2])
    ends_well(come, "other")


def gives_up(is_lost):
    def gives():
        print(f"== it gives up before the original has started again, and then {'the copy is gone' if is_lost else 'it is told to end'}: what the server had with another machine is the copy's by then")
        come, data, clients, inner, comers = keeps()
        speak = hush(come, clients.all[:1])
        begins(OTHER, DATA)
        ended, said = replace(come, timeout=200)
        same("it does not go on without him who does not come", [ended, "they have not come to the copy without the original yet" in said], [1, True])
        same("the original has not been stopped, and its connection stands", [os.path.exists(f"{PLAY}/done"), "lost" in log("original")], [False, False])
        if is_lost:
            vx("machine", "stop", copy())
            same("the original has whoever comes", wait(lambda: count(come(4).by()) == {"original": 4}, 25), True)
        else:
            same("it is told to end", cleave("drain", 1, "--detach")[0], 0)
            same("whoever comes is the original's, and is served", count(come(4).by()), {"original": 4})
            time.sleep(1)
            same("so were all who came one after the other", [comers.end(), comers.wrong], [["original", copy(), "original"], []])
            data.goes_on(clients, inner, is_late=True)
        same("the original's server has heard that its connection is over", "lost end" in log("original"), True)
        same("and so is what it had begun when nobody heard it any more", wait(lambda: "begun Connection reset by peer" in log("original"), 3), True)
        os.unlink(f"{PLAY}/begins")
        speak()
        ends_well(come, "other")

    return gives


world_replace_keeps_waits = gives_up(False)
world_replace_keeps_waits_lost = gives_up(True)


def world_replace_keeps_unseen():
    print("== another machine is not heard any more, and nobody can tell whether it comes to the copy without the original")
    come, data, clients, inner, comers = keeps()
    speak = hush(come, inner.all[:1], come.at_other, PORT)
    ended, said = replace(come, timeout=200)
    is_replaced(ended, said, clients, comers, "original")
    has("it is not waited for, and that is said", said, f"that they come there is not proved: {inner.all[0].name}")
    speak()
    # It has asked for so long that it asks ever more seldom.
    same("and it is there when it says something again", wait(lambda: count(inner.by()) == {copy(): 3}, 70), True)
    data.goes_on(clients, inner)
    ends_well(come, "other")


def world_replace_keeps_not_free():
    print("== the ports of what goes along cannot be kept free in the machine")
    come, data, clients, inner, comers = keeps()
    run(*inside("mch_0", "sh", "-c", f"mount --bind {KEPT_FREE} {KEPT_FREE} && mount -o remount,bind,ro {KEPT_FREE}"))
    ended, said = replace(come)
    same("then there is no copy", [ended, "keeping the ports of these free" in said], [1, True])
    same("nothing is left of it", [wait(lambda: not journals(), 30), made("machine")], [True, ["other", "web"]])
    same("everybody is where he was", [count(clients.by()), count(inner.by()), clients.wrong() + inner.wrong()], [{"original": 12}, {"original": 3}, []])
    same("one after the other as well", [comers.end(), comers.wrong], [["original"], []])


def world_replace_keeps_two():
    print("== the server has two connections by the same port, and each goes by another one when it is replaced once more")
    come, data, clients, inner, comers = keeps(has_two=True)
    is_replaced(*replace(come), clients, comers, "original")
    data.goes_on(clients, inner)
    before = data.beside[0].many
    same("and by the other one as well", [wait(lambda: data.beside[0].many > before + 20), data.beside[0].over], [True, None])
    ends_well(come, "other")
    clients, inner, comers = come(6), come.inner(3), Comers(come)
    result("both have another port than before", wait(lambda: len(data.beside) > 1) and 45000 not in (data.all[-1].port, data.beside[-1].port), [one.port for one in data.all + data.beside])
    by, one = len(data.all) - 1, data.beside[-1]
    is_replaced(*replace(come), clients, comers, "second")
    data.goes_on(clients, inner, by=by)
    before = one.many
    result("and so does the other one", wait(lambda: one.many > before + 20) and not one.over, [before, one.many, one.over])
    ends_well(come, "other")


def world_replace_waits():
    print("== somebody does not come to the copy without the original")
    world(0)
    come = edge()
    clients, comers = come(6), Comers(come)
    speak = hush(come, clients.all[:1])
    ended, said = replace(come, timeout=200)
    same("that is an error", ended, 1)
    has("and it says why, and who", said, f"they have not come to the copy without the original yet: {clients.all[0].name}")
    same("the original has not been stopped", [os.path.exists(f"{PLAY}/done"), vx("machine", "list").count("running")], [False, 2])
    talk = f"import socket; s = socket.socket(); s.settimeout(2); s.connect(('{OUTSIDE}', 9))"
    speaks = lambda id: subprocess.run(inside(id, "python3", "-c", talk), capture_output=True, text=True).stderr.splitlines()[-1]
    has("it says nothing to anybody any more: what it does goes on in the copy", speaks("mch_0"), "timed out")
    has("which may speak", speaks(copy()), "refused")
    beside = Clients(2, port=PORT + 1)
    same("whoever comes by another port is served there", [count(beside.by()), beside.wrong()], [{"original": 2}, []])
    speak()
    # He may be cut off, and that is said only now.
    done, before = replace(come, words=("--without", PORT + 1)), clients.all[0].answers
    # He has said by then that he is there. What he has asked he asks again when TCP does, which waits twice as long each time.
    result("whoever has heard nothing for so long goes on", wait(lambda: clients.all[0].answers > before, 130), clients.all[0].answers)
    is_replaced(*done, clients, comers, "original")
    has("and what is new may speak as well", speaks("mch_0"), "refused")


def world_replace_beside():
    print("== somebody is connected by a port that nobody has named, and would be cut off")
    world(0)
    come = edge()
    clients, comers, beside = come(6), Comers(come), Clients(2, port=PORT + 1)
    ended, said = replace(come)
    same("that is not done", [ended, journals(), made("machine")], [1, [], ["web"]])
    has("it says by which port", said, f"(port {PORT + 1}). Name it as well, --port {PORT},{PORT + 1}, or say --without {PORT + 1}")
    same("and who that is", [one.name in said for one in beside.all], [True, True])
    same("everybody is where he was", [count(clients.by()), count(beside.by()), clients.wrong() + beside.wrong()], [{"original": 6}, {"original": 2}, []])
    go = lambda these: ([setattr(one, "leaves", True) for one in these.all], wait(lambda: all(one.over for one in these.all)))
    go(beside)

    print("== he comes while everything is made ready")
    with open(f"{PLAY}/slow-machine-capture", "w") as file:
        file.write("1.5")
    # Nobody has been there when it was first looked who is.
    late, ready = [], lambda: wait(lambda: not os.path.exists(f"{PLAY}/slow-machine-capture"), 20) and late.append(Clients(1, port=PORT + 1))
    threading.Thread(target=ready, daemon=True).start()
    ended, said = replace(come)
    has("that is not done either", said if ended else "it is done", "nothing has changed: everybody stays connected to the original")
    has("for the same reason", said, f"by another port, and would be cut off when the original is stopped: {late[0].all[0].name}")
    settled()
    same("everybody is where he was", [count(clients.by()), count(late[0].by()), clients.wrong() + late[0].wrong()], [{"original": 6}, {"original": 1}, []])
    go(late[0])

    print("== he comes when all the others are at the copy, and the original is not stopped yet")
    speak = hush(come, clients.all[:1])
    words = ["--port", PORT, "--to", "worker-1", "--edge", come.words, "--new", f"echo second >{PLAY}/version"]
    begun = subprocess.Popen([CLEAVE, "replace", "web", *map(str, words)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    result("they are", wait(lambda: stage() == "leaves" and made("machine") != ["web"] and "the copy" in cleave("show")[1], 20), stage())
    beside = Clients(1, port=PORT + 1)
    speak()
    waits = f"still at the original, by a port that nobody has named: {beside.all[0].name}"
    result("the original waits for him", wait(lambda: waits in open(f"{JOURNALS}/1.log").read(), 30), open(f"{JOURNALS}/1.log").read())
    time.sleep(3)
    same("he is served there, and it is not stopped", [count(beside.by()), beside.wrong(), stage()], [{"original": 1}, [], "leaves"])
    go(beside)
    said = begun.communicate(timeout=160)[0]
    is_replaced(begun.returncode, said, clients, comers, "original")
    ends_well(come)


def world_replace_beside_cut_off():
    print("== somebody is connected by another port, and may be cut off")
    world(0)
    come = edge()
    clients, comers, beside = come(6), Comers(come), Clients(2, port=PORT + 1)
    is_replaced(*replace(come, words=("--without", PORT + 1)), clients, comers, "original")
    same("he is", wait(lambda: all(one.over for one in beside.all)), True)
    ends_well(come)


def world_replace_before():
    print("== the command is killed when the original is about to say nothing more, and nobody is held yet")
    world(0)
    come, clients = edge(), Clients(4)
    [his] = from_addresses(1)
    own = Clients(3, source=his)
    open(f"{PLAY}/kill-machine-egress", "w").close()
    same("it is killed", [replace(come)[0], os.path.exists(f"{PLAY}/kill-machine-egress")], [-9, False])
    same("nothing is left of it", wait(lambda: not journals(), 30), True)
    same("the next one has the same number", [split("--peer", his)[0], journals()], [0, ["1.json"]])
    same("and whoever stays is served", [go_on(clients.all), count(clients.by())], [[], {"original": 4}])
    same("he who leaves as well", [count(own.by()), clients.wrong() + own.wrong()], [{copy(): 3}, []])
    same("it can end", cleave("drain", 1, "--within", 0)[0], 0)
    settled()


def world_replace_half_brought():
    print("== whoever brings the program into the machine is killed in the middle of that")
    world(0)
    come = edge()
    clients, comers = come(8), Comers(come)
    open(f"{PLAY}/half-input", "w").close()
    same("it is killed", [replace(come)[0], os.path.exists(f"{PLAY}/half-input")], [-9, False])
    same("nothing is left of it", [wait(lambda: not journals(), 30), run(*inside("mch_0", "ls", JOURNALS))], [True, ""])
    is_replaced(*replace(come), clients, comers, "original")
    ends_well(come)


def world_replace_not_settled():
    print("== what a killed command has left is still in the way, and somebody asks for something new")
    world(0)
    come = edge()
    clients, comers = come(8), Comers(come)
    with open(f"{PLAY}/mute", "w") as file:
        file.write("mch_0 -c")  # so nothing can be tidied up there
    has("it is killed", replace(come, die_at="journal")[1], "killed at: journal")
    ended, said = replace(come)
    same("that is said", [ended, "cut 1 of this machine is not settled yet" in said], [1, True])
    os.unlink(f"{PLAY}/mute")
    same("then nothing is left of it", wait(lambda: not journals(), 30), True)
    is_replaced(*replace(come), clients, comers, "original")
    ends_well(come)


def world_replace_meanwhile():
    print("== somebody comes from another machine just before the original is stopped")
    world(0)
    come, there = edge(), another()
    clients, comers = come(8), Comers(come)
    end = replace_slowly(come)
    inner = there(lambda: Clients(1))
    same("he is served by the copy", count(inner.by()), {copy(): 1})
    is_replaced(*end(), clients, comers, "original")
    same("and stays there", [count(inner.by()), inner.wrong()], [{copy(): 1}, []])
    ends_well(come, "other")


def world_replace_meanwhile_here():
    print("== somebody comes from the worker itself just before the original is stopped, and nobody can lead him")
    world(0)
    come = edge()
    clients, comers = come(8), Comers(come)
    end = replace_slowly(come)
    here = Clients(1)
    same("he is served by the copy", count(here.by()), {copy(): 1})
    result("what is new is there", wait(lambda: version() == "second", 30), version())
    time.sleep(6)  # so long it would not take until it is stopped
    same("the original waits for him", [stage(), vx("machine", "list").count("running"), here.wrong()], ["new", 2, []])
    here.all[0].leaves = True
    is_replaced(*end(), clients, comers, "original")
    ends_well(come)


def fill(what, number):
    """A list of the valve's that has eight bytes for whose it is, and twelve for what, is as full as it can be. Gives what
    makes room again."""
    ask = lambda what, *words: ctypes.CDLL(None, use_errno=True).syscall(321, what, ctypes.create_string_buffer(struct.pack(*words), 32), 32)
    path = ctypes.create_string_buffer(b"/sys/fs/bpf/cleave/" + what)
    is_open = ask(7, "=QII", ctypes.addressof(path), 0, 0)  # BPF_OBJ_GET
    assert is_open > 0, what
    key, value = ctypes.create_string_buffer(8), ctypes.create_string_buffer(12)
    all = [struct.pack("!IHH", 1, one % 65536, one // 65536) for one in range(number)]
    for one in all:
        key.raw = one
        if ask(2, "=IIQQQ", is_open, 0, ctypes.addressof(key), ctypes.addressof(value), 0):  # BPF_MAP_UPDATE_ELEM
            break
    else:
        raise RuntimeError("there is still room")

    def empty():
        for one in all:
            key.raw = one
            ask(3, "=IIQ", is_open, 0, ctypes.addressof(key))  # BPF_MAP_DELETE_ELEM
        os.close(is_open)

    return empty


def world_replace_full():
    print("== the valve has room for nobody else while everybody goes to the copy")
    world(0)
    come = edge()
    clients, comers = come(8), Comers(come)
    end = replace_slowly(come, seconds=8)
    empty, late = fill(b"FARS", 1 << 17), Clients(0)
    coming = threading.Thread(target=lambda: [Client(late.all) for _ in range(4)], daemon=True)
    coming.start()  # from here, so nobody can lead them
    time.sleep(1.5)
    same("nobody is let in, not by the original either", len(late.all), 0)
    empty()
    coming.join(10)
    same("once there is room the copy has them", [count(late.by()), late.wrong()], [{copy(): 4}, []])
    for one in late.all:
        one.leaves = True
    is_replaced(*end(), clients, comers, "original")
    ends_well(come)


def world_replace_pretends():
    print("== somebody says that it was decided at the edge that he is the original's, while everybody goes to the copy")
    world(0)
    come = edge()
    clients, comers = come(8), Comers(come)
    run("ip", "route", "add", "blackhole", "10.77.0.7")
    end = replace_slowly(come)
    for _ in range(5):  # he says it again, as TCP does: the original has only just started again
        says(4003, SYN, by="10.77.0.7", bits=8)
        if wait(lambda: "10.77.0.7:4003" in cleave("show")[1], 1):
            break
    has("he is the copy's all the same", cleave("show")[1], "10.77.0.7:4003")
    same("and the original has not heard of him", "10.77.0.7:4003" in known("mch_0"), False)
    same("but the copy", "10.77.0.7:4003" in known(copy()), True)
    is_replaced(*end(), clients, comers, "original")
    ends_well(come)


def world_replace_lost():
    print("== the copy is gone just before the original is stopped")
    world(0)
    come = edge()
    clients = come(8)
    end = replace_slowly(come)
    vx("machine", "stop", copy())
    ended, said = end()
    same("that is an error", [ended, "the copy is gone, and who was there with it" in said], [1, True])
    has("and it says who has them now", said, "Whoever comes goes to the original")
    same("the original goes on", vx("machine", "list").count("running"), 1)
    same("and has whoever comes", wait(lambda: count(come(4).by()) == {"original": 4}, 20), True)
    result("the others hear that it is over", wait(lambda: all(one.over for one in clients.all), 40), [one.over for one in clients.all])
    ended, said = replace(come)
    same("there is nothing to go on with", [ended, "and there is nothing to go on with" in said], [1, True])
    ends_well(come)
    ended, said = replace(come)
    same("and then it can be done", [ended, said[-900:] if ended else "", count(come(4).by())], [0, "", {"second": 4}])


def world_replace_lost_late():
    print("== the original is to be stopped, and then whoever does so is killed, and the copy is gone")
    world(0)
    come = edge()
    clients = come(8)
    ended, said = replace(come, None, words=("--new", "exit 3"))
    same("what is new does not get there", [ended, stage()], [1, "waits"])
    for one in run("pgrep", "-f", "settle --until-done").split():
        os.kill(int(one), signal.SIGKILL)
    same("nobody stays with it", wait(lambda: not run("pgrep", "-f", "settle --until-done", check=False)), True)
    vx("machine", "stop", copy())
    with open(f"{JOURNALS}/1.json") as journal:
        cut = json.load(journal)
    cut["work"]["split"]["next"]["stage"] = "stops"
    with open(f"{JOURNALS}/1.json", "w") as journal:
        json.dump(cut, journal)
    cleave("settle")
    result("whoever comes after him sees that", wait(lambda: stage() == "waits", 30), stage())
    same("and the original goes on", vx("machine", "list").count("running"), 1)
    same("with whoever comes", wait(lambda: count(come(4).by()) == {"original": 4}, 20), True)
    result("the others hear that it is over", wait(lambda: all(one.over for one in clients.all), 40), [one.over for one in clients.all])
    ends_well(come)


def given_up(has_what_is_new):
    """Somebody gives it up while the original is stopped: before it gets what is new, or with that."""
    world(0)
    come = edge()
    clients = come(8)
    words = ["--new", f"echo second >{PLAY}/version", "--port", PORT, "--to", "worker-1", "--edge", come.words]
    begun = subprocess.Popen([CLEAVE, "replace", "web", *map(str, words)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    if has_what_is_new:
        result("what is new is there", wait(lambda: os.path.exists(f"{PLAY}/version") and open(f"{PLAY}/version").read() == "second\n", 40), stage())
    result("it is stopped", wait(lambda: stage() in ("stops", "starts"), 40), stage())
    same("it can end just then", cleave("drain", 1, "--within", 0, "--detach")[0], 0)
    same("the command says so", ["somebody else" in begun.communicate(timeout=30)[0], begun.returncode], [True, 1])
    wait(lambda: not journals(), 40)
    same("nothing is left of it", [journals(), made("machine"), left_at_the_edge(come)], [[], ["web"], [[], ["web"]]])
    runs = "second" if has_what_is_new else "original"
    same(f"and the original runs, {'with' if has_what_is_new else 'without'} what is new", [vx("machine", "list").count("running"), wait(lambda: count(come(4).by()), 10)], [1, {runs: 4}])
    result("the others hear that it is over", wait(lambda: all(one.over for one in clients.all), 15), [one.over for one in clients.all])


def world_replace_given_up():
    print("== somebody gives it up while the original is stopped")
    given_up(True)


def world_replace_given_up_first():
    print("== somebody gives it up while the original starts afresh")
    given_up(False)


def world_replace_alone():
    print("== the command is killed, and it goes on without it")
    world(0)
    come = edge()
    clients, comers = come(8), Comers(come)
    same("it is killed", replace(come, die_at="given")[0], -9)
    result("somebody goes on", wait(lambda: "ends when nobody" in cleave("settle")[1], 45), cleave("settle")[1])
    is_replaced(0, "it serves: whoever comes from now on goes to it", clients, comers, "original")
    ends_well(come)


def its_worker_dies(*others):
    """Whatever ran on the original's worker is gone, with all that only its memory knew, and Virtax starts it again."""
    for one in run("pgrep", "-f", "settle --until-done", check=False).split():
        os.kill(int(one), signal.SIGKILL)
    same("nobody stays with it", wait(lambda: not run("pgrep", "-f", "settle --until-done", check=False)), True)
    for one in ("mch_0", *others):
        vx("machine", "stop", one)
    run("sh", "-c", "rm /sys/fs/bpf/cleave/*")
    for one in ("mch_0", *others):
        vx("machine", "start", one)
        result("it runs again", wait(lambda: os.path.exists(f"{PLAY}/runs-{one}"), 10), one)


def finds(id, cut=1, **lists):
    """What is on such a machine's disk: the program, and this of what had been written last."""
    with open(f"{JOURNALS}/{cut}.json") as journal:
        place = json.load(journal)["work"]["split"]["place"]
    script = f"mkdir -p {place}; cat >{place}/cleave; chmod 700 {place}/cleave"
    script += "".join(f"; printf '%s' '{text}' >{place}/{name}" for name, text in lists.items())
    with open(CLEAVE, "rb") as program:
        subprocess.run(inside(id, "sh", "-c", script), stdin=program, check=True)


def world_replace_dark():
    print("== nobody needs the original any more, and just before it is stopped its worker loses its power")
    world(0)
    come = edge()
    clients, comers = come(8), Comers(come)
    has("the command is killed", replace(come, die_at="direct")[1], "killed at: direct")
    its_worker_dies()
    same("it was not stopped yet", stage(), "leaves")
    finds("mch_0", rest="10.7.0.")
    result("somebody goes on", wait(lambda: "ends when nobody" in cleave("settle")[1], 150), cleave("settle")[1])
    is_replaced(0, "it serves: whoever comes from now on goes to it", clients, comers, "original")
    ends_well(come)


def keeps_dark(is_started=False):
    def dark():
        print(f"== {'the original has just been started again with what is new' if is_started else 'nobody needs the original any more'}, and its worker loses its power. What is new wants the port that the copy has with another machine")
        come, data, clients, inner, comers = keeps(is_elsewhere=True)
        words = ("--worker", " ".join(map(str, elsewhere())))
        if is_started:
            late = f"{PLAY}/serves-late"
            open(late, "w").close()
            all = ["--port", PORT, "--to", "worker-1", "--edge", come.words, "--new", f"echo second >{PLAY}/version", *words]
            command = subprocess.Popen([CLEAVE, "replace", "web", *map(str, all)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            result("it does not serve yet", wait(lambda: stage() == "started", 60), stage())
            command.kill()
            command.wait()
            its_worker_dies()
            finds("mch_0")
            os.unlink(late)  # it begins its connection while nobody looks after it
        else:
            has("the command is killed", replace(come, words=words, die_at="direct")[1], "killed at: direct")
            its_worker_dies()
            finds("mch_0", rest="10.7.0.")
        result("somebody goes on", wait(lambda: "ends when nobody" in cleave("settle")[1], 150), cleave("settle")[1])
        is_replaced(0, "it serves: whoever comes from now on goes to it", clients, comers, "original")
        same("those who come from there are with the copy too", [count(inner.by()), inner.wrong()], [{copy(): 3}, []])
        data.goes_on(clients, inner)
        news = come(4)
        same("what is new has a connection of its own", [count(news.by()), wait(lambda: data.all[-1].many > 20)], [{"second": 4}, True])
        same("by another port, though it wanted the same", data.all[-1].port != data.all[0].port, True)
        ends_well(come, "other")
        same("the other end hears that it is over", wait(lambda: data.all[0].over), "end")
        before = data.all[-1].many
        same("and what is new goes on", [wait(lambda: data.all[-1].many > before + 20), news.wrong()], [True, []])

    return dark


world_replace_keeps_dark = keeps_dark()
world_replace_keeps_dark_started = keeps_dark(True)


def world_replace_dark_both():
    print("== whom the copy has is decided, and before it is on its own worker that of the original loses its power")
    world(0)
    by_the_old_way()
    come = edge()
    come(8)
    same("the command is killed", replace(come, die_at="given")[0], -9)
    its_worker_dies(copy())
    finds("mch_0")
    finds(copy(), boot="another", leave="10.7.0.", rest="10.7.0.")
    moved = lambda: open(f"{PLAY}/calls").read().count(" machine move ")
    before = moved()
    result("it can be settled", wait(lambda: cleave("settle")[0] == 0, 20), cleave("settle"))
    result("whoever stays with it sees that the copy is gone", wait(lambda: stage() == "waits", 30), stage())
    same("and a copy that has nobody any more is not moved", moved() - before, 0)
    same("the original has whoever comes", wait(lambda: count(come(4).by()) == {"original": 4}, 20), True)
    ends_well(come)
    ended, said = replace(come)
    same("and then it can be done", [ended, said[-900:] if ended else "", count(come(4).by())], [0, "", {"second": 4}])


def world_replace_inner_late():
    print("== the command is killed, and one more comes from another machine just before the edge is told by whoever goes on")
    world(0)
    come, there = edge(), another()
    clients, inner, comers = come(4), there(lambda: Clients(2)), Comers(come)
    with open(f"{PLAY}/slow-machine-start", "w") as file:
        file.write("8")  # so long nobody hears anything by the original's tap
    # He has looked who is there, and says it to the copy first.
    with open(f"{PLAY}/waits", "w") as file:
        file.write("may-be-direct")
    # What is new is there already: he goes on to stop the original at once, long before he leads anybody again.
    with open(f"{PLAY}/version", "w") as file:
        file.write("second")
    same("it is killed", replace(come, None, die_at="given")[0], -9)
    result("somebody goes on", wait(lambda: os.path.exists(f"{PLAY}/waited"), 30), cleave("settle")[1])
    late = there(lambda: Clients(2))
    same("they get to the copy by way of the original", count(late.by()), {copy(): 2})
    os.unlink(f"{PLAY}/waited")
    result("it is done", wait(lambda: "ends when nobody" in cleave("settle")[1], 150), cleave("settle")[1])
    is_replaced(0, "it serves: whoever comes from now on goes to it", clients, comers, "original")
    same("all from there are with the copy", [count(inner.by()), count(late.by()), inner.wrong() + late.wrong()], [{copy(): 2}, {copy(): 2}, []])
    has_not_waited("and nobody has waited for the original", *inner.all, *late.all)
    ends_well(come, "other")


def wants(port):
    """By which port the server begins its connection with the other machine when it starts the next time."""
    with open(f"{PLAY}/data", "w") as file:
        file.write(str(port))


def all_end(come, *others):
    for one in journals():
        same("it can end", cleave("drain", one.removesuffix(".json"), "--within", 0, "--detach")[0], 0)
    wait(lambda: not journals(), 40)
    same("nothing is left of them", [journals(), made("machine"), left_at_the_edge(come)], [[], [*others, "web"], [[], ["web"]]])
    same("nor in the machine", os.listdir(f"/proc/{pid('mch_0')}/root{JOURNALS}"), [])


class Version:
    """Those who came while the machine was so, and what its server has with the other machine."""

    def __init__(self, come, data, clients, inner, by=0, cut=1):
        self.data, self.clients, self.inner, self.by, self.cut = data, clients, inner, by, cut

    def goes_on(self):
        who = {copy(self.cut): len(self.clients.all)}, {copy(self.cut): len(self.inner.all)}
        same(f"those of cut {self.cut} are with its copy", [count(self.clients.by()), count(self.inner.by()), self.clients.wrong() + self.inner.wrong()], [*who, []])
        self.data.goes_on(self.clients, self.inner, by=self.by, is_late=True)


def next_version(come, data, cut):
    """Some more come, for whom the next copy is."""
    clients, inner = come(6), come.inner(3)
    version = Version(come, data, clients, inner, len(data.all) - 1, cut)
    time.sleep(0.5)
    data.all[version.by].longest = 0.0  # nobody has asked for a while
    return version, Comers(come)


def world_replace_over():
    print("== it is replaced again and again while those stay who came before: each of the older ones goes on with its own")
    come, data, clients, inner, comers = keeps()
    wants(45001)
    is_replaced(*replace(come), clients, comers, "original")
    versions, before = [Version(come, data, clients, inner)], "second"
    for cut, new in (2, "third"), (3, "fourth"):
        version, comers = next_version(come, data, cut)
        wants(45000 + cut)
        ended, said = replace(come, new)
        is_replaced(ended, said, version.clients, comers, before, cut=cut, new=new)
        has("it says that the others stay", said, f"is still with the copy of cut {cut - 1}, and stays there")
        has_not_waited("nobody has waited for the original while it started", data.all[version.by], *version.inner.all)
        versions, before = [*versions, version], new
        for one in versions:
            one.goes_on()
    same("all of them are there at once", journals(), ["1.json", "2.json", "3.json"])
    for one in versions[0].clients.all + versions[0].inner.all:
        one.leaves = True
    result("the first copy goes with the last who came by it, and at once", wait(lambda: "1.json" not in journals(), 40), cleave("settle")[1])
    for one in versions[1:]:
        one.goes_on()
    same("whoever comes gets what is new", count(come(4).by()), {"fourth": 4})
    vx("machine", "stop", "mch_0")
    same("if that does not run any more he gets the version before it, and no older one", wait(lambda: count(come(8).by()) == {copy(3): 8}, 25), True)
    vx("machine", "start", "mch_0")
    same("and then what is new again", wait(lambda: count(come(4).by()) == {"fourth": 4}, 25), True)
    for one in versions[1:]:
        one.goes_on()
    all_end(come, "other")


def world_replace_over_undone():
    print("== it is replaced once more, and nothing comes of it: so the first copy is still what there was before")
    world(0)
    come = edge()
    clients, comers = come(6), Comers(come)
    is_replaced(*replace(come), clients, comers, "original")
    news, comers = come(4), Comers(come)
    open(f"{PLAY}/does-not-take", "w").close()
    ended, said = replace(come, "third", words=("--patience", 2))
    os.unlink(f"{PLAY}/does-not-take")
    same("it says so", [ended, "nothing has changed: everybody stays connected to the original" in said], [1, True])
    same("everybody is where he was", [count(clients.by()), count(news.by()), clients.wrong() + news.wrong(), journals()], [{copy(1): 6}, {"second": 4}, [], ["1.json"]])
    same("and whoever came meanwhile", [comers.end(), comers.wrong], [["second"], []])
    vx("machine", "stop", "mch_0")
    same("if the new one does not run any more whoever comes is the first copy's", wait(lambda: count(come(8).by()) == {copy(1): 8}, 25), True)
    vx("machine", "start", "mch_0")
    same("and then the new one's again", wait(lambda: count(come(4).by()) == {"second": 4}, 25), True)
    news, comers = come(4), Comers(come)
    is_replaced(*replace(come, "third"), news, comers, "second", cut=2, new="third")
    same("nobody has noticed", [count(clients.by()), clients.wrong()], [{copy(1): 6}, []])
    all_end(come)


def world_replace_over_same_port():
    print("== it is to be replaced once more, and has a connection by the port that the first copy still has with the same machine")
    come, data, clients, inner, comers = keeps()
    is_replaced(*replace(come), clients, comers, "original")
    first = Version(come, data, clients, inner)
    second, comers = next_version(come, data, 1)
    ended, said = replace(come, "third")
    same("that is not done", [ended, "has a connection of the same two ends still" in said], [1, True])
    same("nothing is left of it", wait(lambda: journals() == ["1.json"], 30), True)
    first.goes_on()
    same("everybody is where he was", [count(second.clients.by()), count(second.inner.by()), second.clients.wrong() + second.inner.wrong()], [{"second": 6}, {"second": 3}, []])
    same("and whoever came meanwhile", [comers.end(), comers.wrong], [["second"], []])
    ends_well(come, "other")
    comers = Comers(come)
    is_replaced(*replace(come, "third"), second.clients, comers, "second", new="third")
    second.goes_on()
    all_end(come, "other")


def over_silent(is_known_so=False):
    """What an older copy has is by one port, and known to the other machine by the same or by another one."""

    def silent():
        print(f"== while everybody is held the server begins something by the port that an older copy has with the same machine{', which knows that one by another' * is_known_so}")
        come, data, clients, inner, comers = keeps()
        new, by = ("third", "second") if is_known_so else ("second", "original")
        if is_known_so:
            is_replaced(*replace(come), clients, comers, "original")
            ends_well(come, "other")
            older, comers = next_version(come, data, 1)
            same("its connection goes by another port than it has", data.all[older.by].port != 45000, True)
        else:
            older = Version(come, data, clients, inner)
        wants(45001)
        is_replaced(*replace(come, new), older.clients, comers, by, new=new)
        later, comers = next_version(come, data, 2)
        wants(45002)
        slow = f"{PLAY}/slow-machine-create"
        with open(slow, "w") as file:
            file.write("1.5")
        all = ["--port", PORT, "--to", "worker-1", "--edge", come.words, "--new", f"echo last >{PLAY}/version"]
        command = subprocess.Popen([CLEAVE, "replace", "web", *map(str, all)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        result("they are held", wait(lambda: not os.path.exists(slow), 30), "nothing comes of it")
        begins = f"import socket; sock = socket.socket(); sock.setsockopt(1, 2, 1); sock.bind(('', 45000)); sock.settimeout(30); sock.connect(('{OTHER}', {DATA})); sock.sendall(b'twice 1 1\\n'); sock.recv(100)"
        subprocess.Popen(inside("mch_0", "python3", "-c", begins), stderr=subprocess.DEVNULL)
        said = command.communicate(timeout=200)[0]
        is_replaced(command.returncode, said, later.clients, comers, new, cut=2, new="last")
        same("the other machine has not heard of it", [line for line in data.done if line.startswith(b"twice")], [])
        older.goes_on()
        later.goes_on()
        all_end(come, "other")

    return silent


world_replace_over_silent = over_silent()
world_replace_over_silent_known = over_silent(True)


def world_replace_over_dark():
    print("== it is replaced once more, and its worker loses its power. What is new wants the port that the first copy has")
    come, data, clients, inner, comers = keeps(is_elsewhere=True)
    words = ("--worker", " ".join(map(str, elsewhere())))
    wants(45001)
    is_replaced(*replace(come, words=words), clients, comers, "original")
    first = Version(come, data, clients, inner)
    second, comers = next_version(come, data, 2)
    wants(45000)
    has("the command is killed", replace(come, "third", words=words, die_at="direct")[1], "killed at: direct")
    its_worker_dies()
    finds("mch_0", 2, rest="10.7.0.")
    # Nobody has said yet what the first copy has.
    cleave("settle", 2)
    same("the original could start", wait(lambda: stage(2) == "starts", 100), True)
    time.sleep(4)
    same("and waits until that is known", stage(2), "starts")
    result("somebody goes on with both", wait(lambda: cleave("settle")[1].count("ends when nobody") == 2, 150), cleave("settle")[1])
    is_replaced(0, "it serves: whoever comes from now on goes to it", second.clients, comers, "second", cut=2, new="third")
    first.goes_on()
    second.goes_on()
    same("what is new has a connection of its own", [count(come(4).by()), wait(lambda: data.all[-1].many > 20)], [{"third": 4}, True])
    same("by another port than the first copy's, though it wanted the same", data.all[-1].port != 45000, True)
    all_end(come, "other")


def world_replace_over_ends():
    print("== those of the first copy are told to go while the machine is replaced once more")
    come, data, clients, inner, comers = keeps()
    wants(45001)
    is_replaced(*replace(come), clients, comers, "original")
    second, comers = next_version(come, data, 2)
    wants(45002)
    with open(f"{PLAY}/slow-machine-create", "w") as file:
        file.write("1.5")
    all = ["--port", PORT, "--to", "worker-1", "--edge", come.words, "--new", f"echo third >{PLAY}/version"]
    command = subprocess.Popen([CLEAVE, "replace", "web", *map(str, all)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    result("the others are held", wait(lambda: not os.path.exists(f"{PLAY}/slow-machine-create"), 30), "nothing comes of it")
    same("it is told so", cleave("drain", 1, "--within", 0, "--detach")[0], 0)
    said = command.communicate(timeout=200)[0]
    is_replaced(command.returncode, said, second.clients, comers, "second", cut=2, new="third")
    result("the first copy is gone", wait(lambda: "1.json" not in journals(), 30), cleave("settle")[1])
    second.goes_on()
    all_end(come, "other")


def world_replace_over_ends_between():
    print("== the same, while the machine does not run: what is left of the first copy in it can only be taken away later")
    world(0)
    come = edge()
    clients, comers = come(6), Comers(come)
    is_replaced(*replace(come), clients, comers, "original")
    news, comers = come(4), Comers(come)
    with open(f"{PLAY}/slow-machine-start", "w") as file:
        file.write("4")
    all = ["--port", PORT, "--to", "worker-1", "--edge", come.words, "--new", f"echo third >{PLAY}/version"]
    command = subprocess.Popen([CLEAVE, "replace", "web", *map(str, all)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    result("the machine starts again", wait(lambda: stage(2) == "starts", 40), stage(2))
    same("the first copy is told to go", cleave("drain", 1, "--within", 0, "--detach")[0], 0)
    time.sleep(2)
    same("it waits for the machine", ["1.json" in journals(), stage(2)], [True, "starts"])
    said = command.communicate(timeout=200)[0]
    is_replaced(command.returncode, said, news, comers, "second", cut=2, new="third")
    result("and then it is gone", wait(lambda: "1.json" not in journals(), 30), cleave("settle")[1])
    all_end(come)


def world_replace_over_clears():
    print("== the first copy is cleared away, which takes a while, and just then the machine is stopped for the next one")
    world(0)
    come = edge()
    clients, comers = come(6), Comers(come)
    is_replaced(*replace(come), clients, comers, "original")
    news, comers = come(4), Comers(come)
    journal = lambda: open(f"{JOURNALS}/1.json").read()
    place = re.search(r"split-\d+", journal())[0]
    all = ["--port", PORT, "--to", "worker-1", "--edge", come.words, "--new", f"echo third >{PLAY}/version"]
    command = subprocess.Popen([CLEAVE, "replace", "web", *map(str, all)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    result("the others are with their copy", wait(lambda: '"past":true' in journal().replace(" ", ""), 60), stage(2))
    for file, takes in ("slow-machine-remove", 6), ("slow-machine-start", 6):
        with open(f"{PLAY}/{file}", "w") as one:
            one.write(str(takes))
    same("the first copy is told to go", cleave("drain", 1, "--within", 0, "--detach")[0], 0)
    result("it is gone", wait(lambda: "1.json" not in journals(), 90), cleave("settle")[1])
    cleared = [line for line in open(f"{PLAY}/calls") if "clients release" in line and place in line]
    same("and what it had in the machine is cleared away there", len(cleared) > 0, True)
    said = command.communicate(timeout=200)[0]
    is_replaced(command.returncode, said, news, comers, "second", cut=2, new="third")
    all_end(come)


def looks_late():
    """A `vx` that says as late as the test wants it whether the machine runs, once all that belongs to a cut has been
    removed. By then that may not be so any more."""
    with open(f"{PLAY}/looks-late", "w") as file:
        file.write(f"""#!/bin/sh
            [ "$1 $2" != "network list" ] || echo >>{PLAY}/looked
            if [ "$1 $2" = "machine list" ] && [ "$(cat {PLAY}/looked 2>/dev/null | wc -l)" = 2 ]; then
                echo >>{PLAY}/looked
                {HERE}/vx.py "$@" >{PLAY}/seen.new; mv {PLAY}/seen.new {PLAY}/seen
                while [ ! -e {PLAY}/may-say ]; do sleep 0.05; done
                exec cat {PLAY}/seen
            fi
            exec {HERE}/vx.py "$@"
        """)
    os.chmod(f"{PLAY}/looks-late", 0o755)
    return os.environ | {"CLEAVE_VX": f"{PLAY}/looks-late"}


def is_gone_over(is_between=False, looks=None):
    """There are two copies when the first one is removed, and whoever does that is killed as soon as its machine is gone.
    The third one gets its address and its port. Then somebody settles what is left of the first."""
    world(0)
    come = edge()
    with open(f"{PLAY}/same-again", "w"):
        pass
    clients, comers = come(6), Comers(come)
    is_replaced(*replace(come, die_after="gone"), clients, comers, "original")
    at = lambda cut: re.search(r'"copy": ?"([\d.]+:\d+)"', open(f"{JOURNALS}/{cut}.json").read())[1]
    first, address = at(1), net(copy())["address"]
    clients, comers = come(4), Comers(come)
    is_replaced(*replace(come, "third"), clients, comers, "second", cut=2, new="third")
    news, comers = come(3), Comers(come)
    # There may be two who stay with it, one of them waiting for the end of the other.
    for one in run("pgrep", "-f", "settle --until-done 1$").split():
        if b"CLEAVE_DIE_AT=gone" not in open(f"/proc/{one}/environ", "rb").read():
            os.kill(int(one), signal.SIGKILL)
    same("the first copy is told to go", cleave("drain", 1, "--within", 0, "--detach")[0], 0)
    result("somebody is killed", wait(lambda: "killed at: gone" in open(f"{JOURNALS}/1.log").read(), 60), "nobody was")
    same("its copy is gone, and it is not settled", [made("machine"), journals()], [[json.loads(vx("machine", "get", copy(2)))["name"], "web"], ["1.json", "2.json"]])
    all = ["--port", PORT, "--to", "worker-1", "--edge", come.words, "--new", f"sleep 14; echo fourth >{PLAY}/version"]
    command = subprocess.Popen([CLEAVE, "replace", "web", *map(str, all)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    result("the others are with their copy", wait(lambda: stage(3) == "new", 60), stage(3))
    same("that is where the first one was", [at(3), net(copy(3))["address"]], [first, address])
    late = come(5)
    same("whoever comes is with it", count(late.by()), {copy(3): 5})
    if is_between:
        with open(f"{PLAY}/slow-machine-start", "w") as file:
            file.write("12" if looks else "4")
        result("the machine is stopped", wait(lambda: stage(3) == "starts", 90), stage(3))
    if looks:
        settles = subprocess.Popen([CLEAVE, "settle", "1"], env=looks(), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        phase = lambda: next(one["phase"] for one in json.load(open(f"{PLAY}/seen"))["machines"] if one["id"] == "mch_0")
        same("and that is seen", [wait(lambda: os.path.exists(f"{PLAY}/seen"), 30), phase()], [True, "stopped"])
        result("before that is said it runs again", wait(lambda: stage(3) == "started", 60), stage(3))
        open(f"{PLAY}/may-say", "w").close()
        same("whoever settles it comes to an end", settles.wait(timeout=60), 0)
    asked = time.monotonic()
    # A machine that has just begun to start again may not answer yet, and then whoever has asked for it hears that.
    result("the first one is over", wait(lambda: cleave("settle", 1)[0] == 0 and "1.json" not in journals(), 60), cleave("settle", 1)[1])
    result("soon", time.monotonic() - asked < 30, time.monotonic() - asked)
    same("whoever has come is with it still", [count(late.by()), late.wrong()], [{copy(3): 5}, []])
    said = command.communicate(timeout=200)[0]
    is_replaced(command.returncode, said, news, comers, "third", cut=3, new="fourth")
    same("nobody has noticed", go_on(late.all + news.all + clients.all), [])
    all_end(come)


def world_replace_over_gone():
    print("== whoever removes the first copy is killed when that is gone, and another copy gets its address and its port")
    is_gone_over()


def world_replace_over_gone_between():
    print("== the same, and that is settled when the machine has just been stopped for the third one")
    is_gone_over(is_between=True)


def is_stopped_late(at, what):
    """Virtax does late what it was told by somebody who has been killed since, or whom it has not heard at once."""

    def late():
        print(f"== the original has been started, and is stopped by an order that comes late: {what}")
        world(0)
        come = edge()
        clients, comers = come(6), Comers(come)
        all = ["--port", PORT, "--to", "worker-1", "--edge", come.words, "--new", f"sleep 2; echo second >{PLAY}/version"]
        command = subprocess.Popen([CLEAVE, "replace", "web", *map(str, all)], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        result(what, wait(lambda: stage() == at, 60), stage())
        vx("machine", "stop", "mch_0")
        said = command.communicate(timeout=200)[0]
        has("it is started once more", open(f"{JOURNALS}/1.log").read(), "has been stopped since: it is started once more")
        is_replaced(command.returncode, said, clients, comers, "original")
        same("and not more often than that", open(f"{PLAY}/calls").read().count(" machine start mch_0"), 3)
        ends_well(come)

    return late


world_replace_stopped_late = is_stopped_late("new", "it is about to get what is new")
world_replace_stopped_later = is_stopped_late("started", "it has what is new, and does not serve yet")


def world_replace_over_gone_started():
    print("== the same, and whoever settles it hears so late that the machine does not run that it does by then")
    is_gone_over(is_between=True, looks=looks_late)


def world_replace_over_at_once():
    print("== it is replaced once more as soon as it serves, before the edge has heard of that")
    world(0)
    come = edge()
    clients, comers = come(6), Comers(come)
    has("the command is killed", replace(come, die_at="led")[1], "killed at: led")
    result("it serves", wait(lambda: '"started":1' in open(f"{JOURNALS}/1.json").read().replace(" ", ""), 150), stage())
    # Whoever is to tell the edge is held up a little.
    keeper = [int(one) for one in run("pgrep", "-f", "settle --until-done", check=False).split()]
    for one in keeper:
        os.kill(one, signal.SIGSTOP)
    threading.Timer(3, lambda: [os.kill(one, signal.SIGCONT) for one in keeper]).start()
    ended, said = replace(come, "third")
    same("that is done", [ended, "who came before the last time is still with the copy of cut 1" in said], [0, True])
    same("one after the other got what was newest", comers.end(), ["original", copy(1), *(["second"] if "second" in comers.all else []), copy(2), "third"])
    same("nobody was refused", [comers.wrong, count(clients.by()), clients.wrong()], [[], {copy(1): 6}, []])
    all_end(come)


def world_replace_over_leaves():
    print("== it is replaced once more just when the first copy goes, since all of them have left")
    world(0)
    come = edge()
    clients, comers = come(6), Comers(come)
    is_replaced(*replace(come), clients, comers, "original")
    news, comers = come(4), Comers(come)
    with open(f"{PLAY}/slow-machine-remove", "w") as file:
        file.write("4")
    for one in clients.all:
        one.leaves = True
    result("it goes", wait(lambda: '"cleared":true' in open(f"{JOURNALS}/1.json").read().replace(" ", ""), 75), cleave("settle")[1])
    is_replaced(*replace(come, "third"), news, comers, "second", new="third")
    all_end(come)


def world_replace_over_fails():
    print("== it is replaced once more, and what is new does not get there: the same command goes on with the second copy, not the first")
    world(0)
    come = edge()
    clients, comers = come(6), Comers(come)
    is_replaced(*replace(come), clients, comers, "original")
    news, comers = come(4), Comers(come)
    ended, said = replace(come, None, words=("--new", "echo there is no such thing >&2; exit 3"))
    same("that is an error", [ended, "there is no such thing" in said], [1, True])
    ended, said = replace(come, "third")
    is_replaced(ended, said, news, comers, "second", cut=2, new="third")
    has("it says so", said, "cut 2 goes on where it was")
    same("there is no third copy, and nobody has noticed", [journals(), count(clients.by()), clients.wrong()], [["1.json", "2.json"], {copy(1): 6}, []])
    all_end(come)


def world_replace_over_kept_free():
    print("== an older copy is gone, and what is taken away in the machine is only what belongs to it")
    world(0)
    ask, here = asked()
    ask("keep", ORIGINAL, here)
    for name, what in ("reserved", "\n"), ("boot", "another"):  # the machine has started again since then
        with open(f"{here}/{name}", "w") as file:
            file.write(what)
    run(*inside("mch_0", "sh", "-c", f"echo 45001 >{KEPT_FREE}"))  # for a copy that is about to be made
    ask("release", ORIGINAL, here)
    same("the ports of the next copy are still kept free", kept_free("mch_0"), "45001")


def is_killed_over(at, after=False):
    def killed():
        print(f"== it is replaced once more, and {'whoever stays with it' if after else 'the command'} is killed at: {at}")
        come, data, clients, inner, comers = keeps()
        wants(45001)
        is_replaced(*replace(come), clients, comers, "original")
        first = Version(come, data, clients, inner)
        second, comers = next_version(come, data, 2)
        wants(45002)
        if after:
            ended, said = replace(come, "third", die_after=at)
        else:
            has("it is killed", replace(come, "third", die_at=at)[1], f"killed at: {at}")
            ended, said = 0, "it serves: whoever comes from now on goes to it"
            result("somebody goes on", wait(lambda: cleave("settle")[1].count("ends when nobody") == 2, 150), cleave("settle")[1])
        is_replaced(ended, said, second.clients, comers, "second", cut=2, new="third")
        first.goes_on()
        second.goes_on()
        all_end(come, "other")

    return killed


for at in ("given", "past", "speaks", "led"):
    globals()[f"world_replace_over_killed_{at}"] = is_killed_over(at)
for at in ("left", "new", "stopped", "guarded", "started"):
    globals()[f"world_replace_over_killed_{at}"] = is_killed_over(at, True)


def is_killed_at(at, has_data=False):
    def killed():
        print(f"== whoever stays with it is killed at: {at}{', and the server has everything from another machine' * has_data}")
        if has_data:
            come, data, clients, inner, comers = keeps()
        else:
            world(0)
            come = edge()
            clients, comers = come(8), Comers(come)
        ended, said = replace(come, die_after=at)
        is_replaced(ended, said, clients, comers, "original")
        result("what is new has been put there once or twice", open(f"{PLAY}/done").read().count("second") in (1, 2), open(f"{PLAY}/done").read())
        if has_data:
            same("those of the other machine are there too", [count(inner.by()), inner.wrong()], [{copy(): 3}, []])
            data.goes_on(clients, inner)
            ends_well(come, "other")
        else:
            ends_well(come)

    return killed


for at in ("left", "new", "stopped", "started", "up"):
    globals()[f"world_replace_killed_{at}"] = is_killed_at(at)
for at in ("left", "stopped", "guarded", "started", "new"):
    globals()[f"world_replace_keeps_killed_{at}"] = is_killed_at(at, True)


WORLDS = [name.removeprefix("world_") for name in list(globals()) if name.startswith("world_")]


def main():
    global CLEAVE, PLAY
    CLEAVE = os.environ.get("CLEAVE", "")
    PLAY = os.environ.get("PLAY", "")
    match sys.argv[1:]:
        case ["play", *words]:
            return play(*words)
        case ["machine", *words]:
            return machine(*words)
        case ["serve", who]:
            os.makedirs(PLAY := "/tmp/play", exist_ok=True)
            return Server(who.encode()).go()
        case ["crowd", address, *numbers]:
            crowd(address, *map(int, numbers))
            sys.exit(BAD)
        case ["comers", address, seconds]:
            one_after_the_other(address, int(seconds))
            sys.exit(BAD)
        case ["door", address, many]:
            at_the_door(address, int(many))
            sys.exit(BAD)
        case ["stray", address, door]:
            return stray(address, int(door))
        case ["in", name]:
            run("ip", "link", "set", "lo", "up")
            for kind, where in (("sysfs", "/sys"), ("bpf", "/sys/fs/bpf"), ("tmpfs", JOURNALS)):
                run("mount", "-t", kind, "none", where)
            try:
                globals()[f"world_{name}"]()
            except BaseException:
                print(cleave("show")[1], *(open(one).read() for one in glob.glob(f"{JOURNALS}/*.[jl]*")), sep="\n")
                print("".join(open(f"{PLAY}/calls").readlines()[-60:]), flush=True)
                raise
            finally:
                if BAD:
                    print(*(open(one).read() for one in glob.glob(f"{JOURNALS}/*.log")), sep="\n")
                for one in glob.glob(f"{PLAY}/said-*"):
                    text = "".join(line for line in open(one) if line.strip() and not line.startswith("unshare: sigprocmask"))
                    if text:
                        print(f"BAD  {one}: {text}")
            sys.exit(BAD or bool(text))
    os.makedirs(JOURNALS, exist_ok=True)
    # Many come in some of these worlds, and often a program may have no more than 1024 files open unless it asks.
    most = resource.getrlimit(resource.RLIMIT_NOFILE)[1]
    resource.setrlimit(resource.RLIMIT_NOFILE, (most, most))
    program = os.path.realpath(sys.argv[1] if len(sys.argv) > 1 else f"{HERE}/../target/x86_64-unknown-linux-musl/release/cleave")
    often = [(name, many or "1") for name, _, many in (word.partition("*") for word in sys.argv[2:])]
    worlds = [f"{name}*{one}" if one else name for name, many in often for one in range(int(many))] or WORLDS
    words = ["timeout", "-s", "KILL", "400", "unshare", "--net", "--mount", "--pid", "--fork", "--kill-child", "--mount-proc"]
    # Who only asks whether anything goes wrong has his answer once one world does so, and again with nobody beside it.
    while "FIRST" in os.environ and worlds:
        if any(go([f"{name.partition('*')[0]}*{one}"], words, program, 1) for name in go(worlds, words, program, os.cpu_count(), True) for one in range(3)):
            sys.exit(True)
    bad = go(worlds, words, program, os.cpu_count())
    # With hundreds of them on a small machine one may get no processor for seconds, and then it says nothing of the
    # program. So it has to be well three times with nobody beside it, and which ones these were is said.
    if 0 < len(bad) <= 12 and not sys.argv[2:] and "ONCE" not in os.environ:
        print(f"== once more, three times each and one after the other: {' '.join(bad)}", flush=True)
        again = go([f"{name}*{one}" for name in bad for one in range(3)], words, program, 1)
        print("" if again else f"all well, and these only without others beside them: {' '.join(bad)}")
        sys.exit(bool(again))
    print("" if bad else "all well")
    sys.exit(bool(bad))


def go(ahead, words, program, most, first=False):
    """So many of them at a time. Gives those that were not well. If it is only for the first of these, no more are begun after
    it, and those that were not are left in the list."""
    bad, running, begun = [], {}, {}
    with tempfile.TemporaryDirectory(prefix="cleave-split.") as base:
        while running or ahead and not (first and bad):
            while ahead and len(running) < most and not (first and bad):
                name = ahead.pop(0)
                place = f"{base}/{name.replace('*', '-')}"
                os.mkdir(place)
                env = os.environ | {"PLAY": place, "PLAY_TEST": ME, "CLEAVE_VX": f"{HERE}/vx.py", "CLEAVE": program, "CLEAVE_DISK": JOURNALS}
                out = open(f"{place}/out", "w")
                begun[name] = time.monotonic()
                running[name] = subprocess.Popen([*words, "--propagation", "private", ME, "in", name.partition("*")[0]], stdout=out, stderr=out, env=env)
            for name, one in list(running.items()):
                if one.poll() is not None:
                    del running[name]
                    said = open(f"{base}/{name.replace('*', '-')}/out").read()
                    print(said + f"   ({name}, {time.monotonic() - begun[name]:.0f} s)", flush=True)
                    if one.returncode:
                        print(f"BAD  {name} ended with {one.returncode}: {said.strip().rpartition(chr(10))[2]}")
                        bad.append(name)
            time.sleep(0.05)
    return bad


if __name__ == "__main__":
    main()
