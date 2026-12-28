"""Takes the state of a TCP connection out of the kernel, as checkpoint tools do, and sets it up somewhere else.

So the tests have a connection twice, as it is when a machine has been copied, without copying memory.
"""

import fcntl, socket, struct

REPAIR, QUEUE, SEQUENCE, OPTIONS, TIMESTAMP, WINDOW = 19, 20, 21, 22, 24, 29
RECEIVED, SENT = 1, 2
TCP = socket.IPPROTO_TCP


def count(sock, which):
    return struct.unpack("i", fcntl.ioctl(sock, which, b"\0" * 4))[0]


def take(sock):
    """The state of a connection, which goes on as if nothing had been."""
    sock.setsockopt(TCP, REPAIR, 1)
    counts = lambda: {"unread": count(sock, 0x541B), "unacked": count(sock, 0x5411), "unsent": count(sock, 0x894B)}
    while True:
        state, whole = counts(), True
        for queue, length in ((RECEIVED, state["unread"]), (SENT, state["unacked"])):
            sock.setsockopt(TCP, QUEUE, queue)
            end = sock.getsockopt(TCP, SEQUENCE) & 0xFFFFFFFF
            data = sock.recv(length, socket.MSG_PEEK) if length else b""
            whole &= len(data) == length
            state[queue] = ((end - length) & 0xFFFFFFFF, data)
        state["window"] = sock.getsockopt(TCP, WINDOW, 20)
        if whole and counts().items() <= state.items():
            break  # or else something has come meanwhile
    sock.setsockopt(TCP, QUEUE, 0)
    info = sock.getsockopt(TCP, socket.TCP_INFO, 104)
    state["options"], scales = info[5], info[6]
    state["scales"] = (scales & 15) | (scales >> 4) << 16
    state["mss"] = sock.getsockopt(TCP, socket.TCP_MAXSEG)
    state["time"] = sock.getsockopt(TCP, TIMESTAMP)
    state["ends"] = (sock.getsockname(), sock.getpeername())
    sock.setsockopt(TCP, REPAIR, -1)
    return state


def set_up(state):
    sock = socket.socket()
    sock.setsockopt(TCP, REPAIR, 1)
    sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    sock.setsockopt(socket.SOL_SOCKET, 32, 16 << 20)  # SO_SNDBUFFORCE
    sock.setsockopt(socket.SOL_SOCKET, 33, 16 << 20)  # SO_RCVBUFFORCE
    sock.bind(state["ends"][0])
    for queue in (RECEIVED, SENT):
        sock.setsockopt(TCP, QUEUE, queue)
        sock.setsockopt(TCP, SEQUENCE, struct.pack("I", state[queue][0]))
    sock.connect(state["ends"][1])
    options = [(2, state["mss"])]
    if state["options"] & 4:
        options.append((3, state["scales"]))
    if state["options"] & 2:
        options.append((4, 0))
    if state["options"] & 1:
        options.append((8, 0))
    sock.setsockopt(TCP, OPTIONS, b"".join(struct.pack("II", *option) for option in options))
    if state["options"] & 1:
        sock.setsockopt(TCP, TIMESTAMP, state["time"])
    sock.setsockopt(TCP, QUEUE, RECEIVED)
    if state["unread"]:
        sock.sendall(state[RECEIVED][1])
    sock.setsockopt(TCP, QUEUE, SENT)
    was_sent = len(state[SENT][1]) - state["unsent"]
    if was_sent:
        sock.sendall(state[SENT][1][:was_sent])
    sock.setsockopt(TCP, QUEUE, 0)
    sock.setsockopt(TCP, WINDOW, state["window"])
    sock.setsockopt(TCP, REPAIR, 0)  # and says something: the fence has work
    sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)  # that took it away, and there may be more by this port
    return sock, state[SENT][1][was_sent:]
