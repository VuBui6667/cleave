"""What a packet costs, for cost.sh.

cost.py clients ADDRESS:PORT SECONDS   in the container crowd: 16 connections from the beginning, and 16 new ones for each
                                       measurement that is not about them. A word on standard input is one measurement.
cost.py programs                       on a worker, as root: each eBPF program in its kernel, how often it ran, and for how long
"""
import ctypes, json, selectors, socket, struct, sys, time

MANY, SMALL, BIG = 16, b"GET /small HTTP/1.1\r\nHost: box\r\n\r\n", b"GET /big HTTP/1.1\r\nHost: box\r\n\r\n"


def programs():
    """Each program's number, name, runs and nanoseconds. The kernel counts only while kernel.bpf_stats_enabled is 1."""
    call = ctypes.CDLL(None, use_errno=True).syscall
    number, found = 0, []
    while True:
        asked = ctypes.create_string_buffer(struct.pack("<III", number, 0, 0), 128)
        if call(321, 11, asked, 12):  # the next one after this
            return found
        number = struct.unpack_from("<I", asked, 4)[0]
        fd = call(321, 13, ctypes.create_string_buffer(struct.pack("<III", number, 0, 0), 128), 12)
        if fd < 0:
            continue
        info = ctypes.create_string_buffer(256)
        if not call(321, 15, ctypes.create_string_buffer(struct.pack("<IIQ", fd, 232, ctypes.addressof(info)), 128), 16):
            nanoseconds, runs = struct.unpack_from("<QQ", info, 192)
            found.append([number, info.raw[64:80].split(b"\0")[0].decode(), runs, nanoseconds])
        socket.close(fd)


def connect(address):
    host, port = address.rsplit(":", 1)
    one = socket.create_connection((host, int(port)), timeout=10)
    one.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    return one


def length(head):
    return next(int(line.split(b":")[1]) for line in head.split(b"\r\n") if line.lower().startswith(b"content-length:"))


def measure(some, asked, seconds):
    """Each asks again as soon as it has its answer. Gives how long each answer took, and how many bytes came in which time."""
    for one in some:
        one.setblocking(False)
    wait, took, came = selectors.DefaultSelector(), [], 0
    state = {}
    begin = time.perf_counter()
    for one in some:
        wait.register(one, selectors.EVENT_READ)
        one.send(asked)
        state[one] = [time.perf_counter(), b"", None]
    room, end = bytearray(1 << 20), begin + seconds
    while state:
        for key, _ in wait.select(10) or sys.exit("nobody has answered for 10 s"):
            one, now = key.fileobj, state[key.fileobj]
            many = one.recv_into(room) or sys.exit("somebody was cut off")
            came += many
            if now[2] is None:
                now[1] += bytes(room[:many])
                head, found, rest = now[1].partition(b"\r\n\r\n")
                if not found:
                    continue
                now[2], many = length(head), len(rest)
            now[2] -= many
            if now[2] <= 0:
                last = time.perf_counter()
                took.append(last - now[0])
                if last < end:
                    one.send(asked)
                    state[one] = [time.perf_counter(), b"", None]
                else:
                    wait.unregister(one)
                    del state[one]
    return sorted(took), came, time.perf_counter() - begin


def clients(address, seconds):
    old = [connect(address) for _ in range(MANY)]
    measure(old, SMALL, 1)
    print("ready", flush=True)
    for line in sys.stdin:
        some = old if line.startswith("old") else [connect(address) for _ in range(MANY)]
        what = BIG if line.split()[1] == "big" else SMALL
        took, came, whole = measure(some, what, float(seconds))
        print(json.dumps({"answers": len(took) / whole, "half": took[len(took) // 2] * 1e6, "most": took[len(took) * 99 // 100] * 1e6, "bits": came * 8 / whole}), flush=True)
        for one in some if some is not old else []:
            one.close()


if sys.argv[1] == "programs":
    print(json.dumps(programs()))
else:
    clients(*sys.argv[2:])
