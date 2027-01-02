#!/usr/bin/env python3
"""The eBPF programs themselves, in every order in which things can happen: sudo tests/orders.py [PROGRAM [PLAY...]]

tests/model.py goes through every state of a model. This goes through every state of the programs: the three that are in
PROGRAM are taken out of it and given to the kernel, and whatever is said goes through them there, one segment after the
other (BPF_PROG_TEST_RUN), with the kernel's own tables. Around them there is a small world: a client, the machine, its copy
on another worker, or beside it at first, what Virtax does between them, and the command, which writes into the tables what `src/` writes there, in
the same order. In each state everything that can happen next is done, and each comes to a state of its own:

  the command does its next step, or is killed, and somebody comes who reads what was decided
  the time for the decision is over
  one of them says something, says it again, or says only how far he has heard the other
  a segment that is on its way arrives, or is lost. Up to two of them are on their way, and arrive in any order
  the original's worker loses its power, once nobody needs the original any more

What one of them says and hears is counted as TCP does it. It goes wrong if

  somebody hears both machines on one connection since the machine was copied
  he is told by one of them that he has said, or heard, what he has not
  his connection is broken off, or he is refused when he begins one
  a segment gets to somebody with a wrong sum, or the hardware address of somebody else
  there is a state from which he cannot be served any more, whatever comes, and the original be stopped and started again
  the same, if the command is killed just then and nobody comes after it

Then the same with one line less in the programs, or one rule less in the command, for each of MISTAKES and RULES: that has
to go wrong. What is not done here: the command's own code (that is what tests/split.py is for),
several connections at once, and whoever begins again by the same port within the moment in which the edge is told who is there.
And one of them is not asked to go well if nobody comes after the command: see NEEDS_SOMEBODY.
"""
import ctypes, os, shutil, socket, struct, subprocess, sys, tempfile, time
from array import array
from collections import deque, namedtuple
from functools import lru_cache

TREE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
MORE = 1  # so much each client still asks
FIN, SYN, RST, ACK, DECIDED = 1, 2, 4, 16, 0x800
NEXT, DROP, REDIRECT = 0xFFFFFFFF, 2, 7
OF_A_COPY = 0xC1EA7E01


def address(text):
    return bytes(map(int, text.split(".")))


def hardware(of):
    return b"\2\0" + of


CLIENT, PUBLIC, MACHINE, COPY, DATABASE = map(address, ("198.51.100.7", "203.0.113.1", "10.0.0.2", "10.0.0.3", "10.0.0.9"))
NAMES = {CLIENT: "the client", DATABASE: "the database", MACHINE: "the machine", COPY: "the copy"}
ROUTER = b"\2\0\1\1\1\1"
DOOR, KNOWN, ITS_OWN = 80, 80, 8001  # the machine's, the public one that everybody knows, and the one of the copy
SERVES = 5432
# Who speaks is to be seen by how far a segment may still go, which no program looks at: the machine before it was copied and
# after that, the copy, and the machine once it has started again.
BEFORE, AFTER, COPIED, AGAIN, OTHER = 64, 65, 66, 67, 60
VOICES = {AFTER: "the original", COPIED: "the copy", AGAIN: "the original, started again"}


class Wrong(Exception):
    pass


# --- segments

Segment = namedtuple("Segment", "to by src sport dst dport flags seq ack size ttl ident", defaults=(0,))


def total(data):
    if len(data) % 2:
        data += b"\0"
    there = sum(struct.unpack(f"!{len(data) // 2}H", data))
    while there >> 16:
        there = (there & 0xFFFF) + (there >> 16)
    return there


@lru_cache(None)
def frame(one):
    tcp = struct.pack("!HHIIHHHH", one.sport, one.dport, one.seq, one.ack, 0x5000 | one.flags, 1000, 0, 0) + b"x" * one.size
    around = one.src + one.dst + struct.pack("!HH", 6, len(tcp))
    tcp = tcp[:16] + struct.pack("!H", 0xFFFF ^ total(around + tcp)) + tcp[18:]
    ip = struct.pack("!BBHHHBBH4s4s", 0x45, 0, 20 + len(tcp), one.ident, 0, one.ttl, 6, 0, one.src, one.dst)
    return one.to + one.by + b"\x08\0" + ip[:10] + struct.pack("!H", 0xFFFF ^ total(ip)) + ip[12:] + tcp


@lru_cache(None)
def read(raw):
    """What a frame says, or nothing if it is no TCP segment. Its sums have to be right."""
    _, _, length, ident, _, ttl, protocol, _, src, dst = struct.unpack("!BBHHHBBH4s4s", raw[14:34])
    if total(raw[14:34]) != 0xFFFF or length != len(raw) - 14:
        raise Wrong(f"the header of a packet is not right: {raw.hex()}")
    if protocol != 6:
        if protocol == 1 and total(raw[34:]) != 0xFFFF:
            raise Wrong(f"the sum of an answer is not right: {raw.hex()}")
        return None
    tcp = raw[34:]
    if total(src + dst + struct.pack("!HH", 6, len(tcp)) + tcp) != 0xFFFF:
        raise Wrong(f"the sum of a segment is not right: {raw.hex()}")
    sport, dport, seq, ack, flags = struct.unpack("!HHIIH", tcp[:14])
    return Segment(raw[:6], raw[6:12], src, sport, dst, dport, flags & 0xFFF, seq, ack, len(tcp) - 20, ttl, ident)


# --- the programs, in the kernel

OBJECTS = {"valve": b"FARS", "edge": b"EDGE_WITH", "far": b"CLIENTS"}
SCENES = {"valve": ["original_in", "original_out", "copy_out", "decide"], "edge": ["edge_in", "edge_out"], "far": ["far_in", "far_out"]}
COUNTS = {"SEEN"}  # nobody decides by it
# Where a time is written down. All that is asked of it is whether that was before something else.
TIMES = {"FLOWS": 32, "EDGE_WITH": 32, "EDGE_FIRST": 8, "WAYS": 8}
OLD, NEW = 1, 2
PAST, FUTURE = 1, 1 << 62


class Options(ctypes.Structure):
    _fields_ = [("sz", ctypes.c_size_t), ("data_in", ctypes.c_void_p), ("data_out", ctypes.c_void_p), ("size_in", ctypes.c_uint32), ("size_out", ctypes.c_uint32)]
    _fields_ += [("ctx_in", ctypes.c_void_p), ("ctx_out", ctypes.c_void_p), ("ctx_size_in", ctypes.c_uint32), ("ctx_size_out", ctypes.c_uint32)]
    _fields_ += [(name, ctypes.c_uint32) for name in ("retval", "repeat", "duration", "flags", "cpu", "batch_size")]


class Kernel:
    """Loads them, and runs one on one frame, with these tables and no others."""

    def __init__(self, objects):
        self.lib = lib = ctypes.CDLL("libbpf.so.1", use_errno=True)
        for name in ("bpf_object__open_mem", "bpf_object__next_map", "bpf_object__find_program_by_name", "bpf_map__name"):
            getattr(lib, name).restype = ctypes.c_void_p
        self.tables, self.programs, self.is_there, self.known, self.opened = {}, {}, {}, {}, []
        for which, object in objects.items():
            opened = ctypes.c_void_p(lib.bpf_object__open_mem(object, ctypes.c_size_t(len(object)), None))
            if not opened or lib.bpf_object__load(opened):
                raise SystemExit(f"the kernel does not take the programs of {which}: {os.strerror(ctypes.get_errno())}")
            one, tables = ctypes.c_void_p(lib.bpf_object__next_map(opened, None)), {}
            while one:
                name = ctypes.string_at(lib.bpf_map__name(one)).decode()
                tables[name] = (lib.bpf_map__fd(one), lib.bpf_map__key_size(one), lib.bpf_map__value_size(one))
                one = ctypes.c_void_p(lib.bpf_object__next_map(opened, one))
            self.opened.append(opened)
            self.tables[which], self.is_there[which] = tables, frozenset()
            for name in SCENES[which]:
                self.programs[name] = lib.bpf_program__fd(ctypes.c_void_p(lib.bpf_object__find_program_by_name(opened, name.encode())))
        self.taps = [self.device(f"tap{number}") for number in range(3)]

    def device(self, name):
        if name not in {there for _, there in socket.if_nameindex()}:
            subprocess.run(["ip", "link", "add", name, "type", "dummy"], check=True)
        return socket.if_nametoindex(name)

    def close(self):
        for opened in self.opened:
            self.lib.bpf_object__close(opened)

    def clock(self):
        return time.monotonic_ns()

    def rows(self, which):
        for table, (fd, keys, values) in self.tables[which].items():
            key, value, before = ctypes.create_string_buffer(keys), ctypes.create_string_buffer(values), None
            while not self.lib.bpf_map_get_next_key(fd, before, key):
                self.lib.bpf_map_lookup_elem(fd, key, value)
                if any(value.raw) or table != "ENDS":
                    yield table, key.raw, value.raw
                before = ctypes.create_string_buffer(key.raw, keys)

    def put(self, which, rows):
        """Only what is not so already."""
        for table, key, _ in self.is_there[which] - rows:
            fd, _, values = self.tables[which][table]
            if table == "ENDS":
                self.lib.bpf_map_update_elem(fd, key, bytes(values), ctypes.c_uint64(0))
            else:
                self.lib.bpf_map_delete_elem(fd, key)
        for table, key, value in rows - self.is_there[which]:
            if self.lib.bpf_map_update_elem(self.tables[which][table][0], key, value, ctypes.c_uint64(0)):
                raise SystemExit(f"{table} does not take {key.hex()}: {os.strerror(ctypes.get_errno())}")

    def test(self, program, raw, tap, mark):
        out, context = ctypes.create_string_buffer(2048), ctypes.create_string_buffer(192)
        struct.pack_into("I", context, 8, mark)
        struct.pack_into("I", context, 40, tap)
        at = lambda one: ctypes.cast(one, ctypes.c_void_p)
        said = Options(ctypes.sizeof(Options), at(ctypes.c_char_p(raw)), at(out), len(raw), 2048, at(context), at(context), 192, 192)
        if self.lib.bpf_prog_test_run_opts(self.programs[program], ctypes.byref(said)):
            raise SystemExit(f"{program} does not run: {os.strerror(ctypes.get_errno())}")
        return said.retval, out.raw[: said.size_out], struct.unpack_from("I", context, 8)[0]

    def run(self, which, program, rows, raw, tap=0, mark=0):
        """Whether the frame may go on, what has become of it, and what of the tables. The same is not run twice."""
        asked = program, rows, raw, tap, mark
        if asked not in self.known:
            self.put(which, frozenset((table, key, old(table, value, self.clock()) if is_new(table, value) else value) for table, key, value in rows))
            is_, said, marked = self.test(program, raw, tap, mark)
            after = frozenset((table, key, old(table, value)) for table, key, value in self.rows(which) if table not in COUNTS)
            self.is_there[which] = frozenset(self.rows(which))
            said, after = by_the_first_port(program, rows, raw, said, after)
            self.known[asked] = is_, said, marked, after
        return self.known[asked]


def old(table, value, than=None):
    """A time that the kernel has written down just now is a new one. Or all of them are old: what comes now is later."""
    at = TIMES.get(table)
    if at is None or not any(value[at : at + 8]):
        return value
    (time,) = struct.unpack_from("Q", value, at)
    return value[:at] + struct.pack("Q", than or min(time, NEW)) + value[at + 8 :]


def is_new(table, value):
    at = TIMES.get(table)
    return at is not None and value[at : at + 8] == struct.pack("Q", NEW)


def by_the_first_port(program, before, raw, said, after):
    """Where a program takes a port by chance, here it is always the first one: or it would come to other states each time."""
    if program == "original_in":
        was = {key for table, key, _ in before if table == "FARS"}
        for table, key, flow in after:
            if table == "FARS" and key not in was:
                free = first_of([row[4:6] for row in was], 1024)
                after = frozenset(one for one in after if one[:2] not in (("FARS", key), ("WAYS", flow)))
                after |= {("FARS", key[:4] + free + key[6:], flow), ("WAYS", flow, free)}
                if said[23] == 4:  # the way is the number of the header around it
                    ip = said[14:18] + free + said[20:24] + b"\0\0" + said[26:34]
                    said = said[:14] + ip[:10] + struct.pack("!H", 0xFFFF ^ total(ip)) + ip[12:] + said[34:]
                break
    if program == "original_out":
        was = {key for table, key, _ in before if table == "OWNS"}
        for table, key, own in after:
            if table == "OWNS" and key not in was:
                free, port = first_of([row[8:10] for row in was], 2048), key[8:10]
                flow = key[:8] + own[:2] + key[10:]
                other = next(value for table, at, value in after if table == "OTHERS" and at == flow)
                after = frozenset(one for one in after if one[:2] not in (("OWNS", key), ("OTHERS", flow)))
                after |= {("OWNS", key[:8] + free + key[10:], own), ("OTHERS", flow, free + other[2:])}
                one = read(said)
                if struct.pack("!H", one.sport) == port:
                    said = frame(one._replace(sport=struct.unpack("!H", free)[0]))
                break
    return said, after


def first_of(taken, port):
    while struct.pack("!H", port) in taken:
        port += 1
    return struct.pack("!H", port)


# --- what the tables say, as src/valve.rs, src/edge.rs and src/far.rs write it

CUT = struct.pack("I", 1)
ORIGINALS, NOBODYS, COPYS = range(3)
IS_ANOTHER = 2
NEAR, BOTH, FAR = range(3)


def get(rows, table, key):
    return next((value for name, at, value in rows if name == table and at == key), None)


def put(rows, table, key, value):
    return drop(rows, table, key) | {(table, key, value)}


def drop(rows, table, key=None):
    return frozenset(one for one in rows if one[0] != table or (key is not None and one[1] != key))


def all_of(rows, table):
    return sorted((key, value) for name, key, value in rows if name == table)


def now(rows):
    """Whatever is written down after this is later than what is there."""
    return frozenset((table, key, old(table, value, OLD)) for table, key, value in rows)


def port(number):
    return struct.pack("!H", number)


def end(address, number):
    return address + port(number) + b"\0\0"


def flow_of(key):
    """A connection as a machine has it, as the valve has it."""
    own, mine, other, its = key
    return own + other + port(mine) + port(its)


def cut_value(**what):
    fields = {"owner": ORIGINALS, "tap": 0, "copy_tap": 0, "mac": hardware(MACHINE), "copy_mac": bytes(6), "copy": bytes(4), "how": 0, "is_": 0, "pad": 0, "until": 0}
    return struct.pack("III6s6s4sIIIQ", *(fields | what).values())


def cut_is(rows):
    names = "owner tap copy_tap mac copy_mac copy how is_ pad until".split()
    value = get(rows, "CUTS", CUT)
    return dict(zip(names, struct.unpack("III6s6s4sIIIQ", value))) if value else None


def has_by(flow):
    """One that is the cut's from now on, and through whom the other end is reached."""
    hop = hardware(flow[4:8]) if flow[4:8] == DATABASE else ROUTER
    return struct.pack("IIIIIIBB6sQ8x", 1, 0, 0, 0, 0, 0, 0, 0, hop, 0)


def is_young(has):
    return has[25] != 0


def is_over(has):
    return struct.unpack_from("I", has, 8)[0] & 3 == 3


def share(alone, copies):
    return struct.pack("III7I", 0, alone, copies, *(1 if copies else 0, 0, 0, 0, 0, 0, 0))


def doors(alone, *all):
    return struct.pack("II", alone, len(all)) + b"".join(all) + bytes(8 * (7 - len(all)))


# --- what one of them has on a connection, as TCP counts

# state: "asks" (has begun it, and heard nothing yet), "answers" (the other has) "open", or "ends" (he has said that he says no more). said and heard: the number after the last byte,
# sure: what the other end has said that it has heard. asks: whoever has begun it says something, and the other one answers.
A_LOT = 1000  # and more is between the numbers of two connections
Has = namedtuple("Has", "state begun said sure heard asks voices", defaults=(frozenset(),))


def hears(has, one, serves, begins_with):
    """What he has after a segment, and what he says to it: the flags, two numbers, and how much."""
    flags = one.flags & 0xFF
    if not has:
        if flags & RST:
            return None, None
        if flags & SYN and not flags & ACK and serves:
            return Has("answers", begins_with, begins_with + 1, begins_with, one.seq + 1, False), (SYN | ACK, begins_with, one.seq + 1, 0)
        return None, (RST, one.ack, 0, 0) if flags & ACK else (RST | ACK, 0, one.seq + 1, 0)
    hears_him = ACK, has.said, has.heard, 0
    if has.state == "asks":
        if flags & ACK and one.ack != has.said:
            return has, None if flags & RST else (RST, one.ack, 0, 0)
        if flags & RST and flags & ACK:
            raise Wrong(f"{NAMES[one.dst]} begins a connection, and is refused")
        if not flags & SYN:
            return has, None
        return hears_now(has, one)._replace(state="open", sure=has.said, heard=one.seq + 1), (ACK, has.said, one.seq + 1, 0)
    if flags & RST:
        if one.seq != has.heard or has.state != "open":
            return (has if one.seq != has.heard else None), None  # if he was connected by then it will be seen
        raise Wrong(f"the connection of {NAMES[one.dst]} is broken off by {VOICES.get(one.ttl) or NAMES.get(one.src, 'the other end')}")
    if flags & SYN:
        again = has.state == "answers" and not flags & ACK and one.seq + 1 == has.heard
        return has, (SYN | ACK, has.begun, has.heard, 0) if again else hears_him
    if abs(one.seq - has.heard) > A_LOT or abs(one.ack - has.said) > A_LOT:
        return has, (RST, one.ack, 0, 0) if has.state == "answers" else hears_him  # that is from the one before
    if has.state == "answers":
        if one.ack != has.said:
            return has, (RST, one.ack, 0, 0)
        has = has._replace(state="open", sure=has.said)
    has = hears_now(has, one)
    if one.ack > has.said:
        raise Wrong(f"{NAMES[one.dst]} is told that it has said what it has not")
    has = has._replace(sure=max(has.sure, one.ack))
    if one.size or flags & FIN:
        if one.seq > has.heard:
            raise Wrong(f"{NAMES[one.dst]} has not heard something, and {NAMES[one.src]} was told that it has")
        if one.seq < has.heard:
            return has, next(says for _, _, says in may_say(has, 0))
        has = has._replace(heard=has.heard + 1)
        if flags & FIN and has.state == "ends":
            return None, (ACK, has.said, has.heard, 0)
        if flags & FIN:
            return has._replace(state="ends", said=has.said + 1), (FIN | ACK, has.said, has.heard, 0)
        if has.asks:
            return has, (ACK, has.said, has.heard, 0)
        return has._replace(said=has.said + 1), (ACK, has.said, has.heard, 1)
    return (None if has.state == "ends" and has.sure == has.said and not has.asks else has), None


def hears_now(has, one):
    """Of whom he has heard something on this connection."""
    if one.ttl in VOICES:
        has = has._replace(voices=has.voices | {one.ttl})
        if len(has.voices) > 1:
            raise Wrong(f"{NAMES[one.dst]} hears both on one connection: {' and '.join(VOICES[who] for who in sorted(has.voices))}")
    return has


def may_say(has, more):
    """What he says by himself: something new, or the same once more. And how far he has heard the other."""
    if has.state == "asks":
        yield "begins", has, (SYN, has.begun, 0, 0)
    elif has.state == "answers":
        yield "answers again that he may begin", has, (SYN | ACK, has.begun, has.heard, 0)
    elif has.sure < has.said and has.state == "ends":
        yield "says again that he hangs up", has, (FIN | ACK, has.said - 1, has.heard, 0)
    elif has.sure < has.said:
        yield "says it again", has, (ACK, has.sure, has.heard, 1)
    elif has.asks and has.state == "open" and has.said <= has.begun + more:
        yield "asks something", has._replace(said=has.said + 1), (ACK, has.said, has.heard, 1)
    else:
        yield "says how far he has heard", has, (ACK, has.said, has.heard, 0)


# --- the world

# Whoever has connections: who it is, whether its kernel runs and its server serves, and what it has, by both ends.
Machine = namedtuple("Machine", "voice runs serves has")
# at: what the command does next. note: what it has read before. valve, edge, inner and far: the tables of the programs at the
# machine's tap, at the ingress node, at the database's tap and in the copy, or nothing if they are not there. tap: the machine's.
# air: what is on its way, and to where. near: the copy is on the original's worker, with a fence at its tap.
World = namedtuple("World", "at note valve edge inner far guarded tap machine copy hushed peer air power leaves near", defaults=(False,))
NOWHERE = frozenset()
# The original's worker: it may lose its power once, and then it starts again, and the original with it if nobody has stopped that.
IS_ON, IS_LOST, WAS_LOST = range(3)
STANDS = Has("open", 1000, 1001, 1001, 5001, True)
IT_STANDS = Has("open", 5000, 5001, 5001, 1001, False)


def with_(machine, key, has):
    left = tuple(one for one in machine.has if one[0] != key)
    return machine._replace(has=tuple(sorted(left + ((key, has),)))) if has else machine._replace(has=left)


def begins_with(number):
    return Has("asks", number, number + 1, number, 0, True)


AGAIN_WITH = 21000


class Plays:
    """One connection, and all that happens around it."""

    def __init__(self, kernel, play, air, without=()):
        self.kernel, self.air, self.without = kernel, air, without
        self.needs_somebody = play == NEEDS_SOMEBODY
        self.is_inside, self.goes_again, self.is_beside = play.startswith("a database"), "hangs up" in play, play.endswith(BESIDE)
        machine, peer = {
            "a client who is connected": (((MACHINE, DOOR, CLIENT, 4000), IT_STANDS), (((CLIENT, 4000, PUBLIC, KNOWN), STANDS),)),
            "a client who hangs up and begins again by the same port": (((MACHINE, DOOR, CLIENT, 4000), IT_STANDS), (((CLIENT, 4000, PUBLIC, KNOWN), STANDS),)),
            "somebody who begins": (None, (((CLIENT, 4000, PUBLIC, KNOWN), begins_with(1000)),)),
            "a database": (((MACHINE, 40000, DATABASE, SERVES), STANDS), (((DATABASE, SERVES, MACHINE, 40000), IT_STANDS),)),
            "a database to which it connects": (((MACHINE, 40000, DATABASE, SERVES), begins_with(1000)), ()),
        }[play.removesuffix(BESIDE)]
        self.start = World("put", None, None, None, None, None, False, 0, Machine(BEFORE, True, True, (machine,) if machine else ()), None, True, Machine(OTHER, True, True, peer), (), IS_ON, ())

    # Where a frame goes.

    def goes(self, w, raw, at):
        return w._replace(air=tuple(sorted(w.air + ((at, raw),))))

    def routed(self, w, raw):
        """What Virtax does with what one of its machines has said."""
        dst = raw[30:34]
        if raw[23] == 1:
            return self.is_told(w, raw)
        if dst in (MACHINE, COPY, DATABASE):
            return self.goes(w, raw, {MACHINE: "machine", COPY: "copy", DATABASE: "database"}[dst])
        one = read(raw)
        return self.goes(w, frame(one._replace(src=PUBLIC, sport=ITS_OWN if one.src == COPY else KNOWN)), "out")

    def is_told(self, w, raw):
        """That just now nobody can be reached there: so he asks again soon. But whoever only begins would give up by it."""
        if any(has.state == "asks" and key[1] == struct.unpack("!H", raw[62:64])[0] for key, has in w.peer.has):
            raise Wrong("somebody begins a connection, and is told that nobody can be reached there")
        return w

    def arrives(self, w, at, raw):
        if at == "out":
            if w.edge is not None:
                is_, raw, _, rows = self.kernel.run("edge", "edge_out", w.edge, raw)
                w = w._replace(edge=rows)
                if is_ == DROP:
                    return w
            return self.peer_hears(w, raw)
        if at == "database":
            if w.inner is not None:
                is_, raw, _, rows = self.kernel.run("edge", "edge_out", w.inner, raw)
                w = w._replace(inner=rows)
                if is_ == DROP:
                    return w
            if raw[:6] != hardware(DATABASE):
                raise Wrong("the database gets a frame with the hardware address of somebody else")
            return self.peer_hears(w, raw)
        if at == "the copy's tap" and not w.near:
            return w
        if at in ("copy", "the copy's tap"):
            if not w.copy:
                return w
            if w.far is not None:
                is_, raw, _, rows = self.kernel.run("far", "far_in", w.far, raw)
                w = w._replace(far=rows)
                if is_ == DROP:
                    return w
            return self.machine_hears(w, "copy", raw)
        if not w.machine:
            return w
        if w.guarded:
            is_, raw, mark, rows = self.kernel.run("valve", "original_in", w.valve, raw, self.kernel.taps[w.tap])
            w = w._replace(valve=rows)
            if is_ == DROP:
                return w
            if is_ == REDIRECT and not mark and w.near:
                return self.goes(w, raw, "the copy's tap")
            if is_ == REDIRECT:
                if mark != OF_A_COPY:
                    raise Wrong("a frame is sent to a tap, and nobody knows whose it is")
                is_, raw, mark, rows = self.kernel.run("valve", "original_out", w.valve, raw, self.kernel.taps[w.tap], mark)
                if is_ != NEXT or mark:
                    raise Wrong("what the valve says for somebody else does not get out")
                read(raw)
                return self.routed(w._replace(valve=rows), raw)
        return self.machine_hears(w, "machine", raw)

    def peer_hears(self, w, raw):
        one = read(raw)
        if not one:
            return w
        key = one.dst, one.dport, one.src, one.sport
        has, says = hears(dict(w.peer.has).get(key), one, one.dport == SERVES, 3000)
        w = w._replace(peer=with_(w.peer, key, has))
        return self.peer_says(w, key, says) if says else w

    def peer_says(self, w, key, says):
        own, mine, other, its = key
        if own == CLIENT:
            raw, rows = frame(Segment(ROUTER, ROUTER, own, mine, other, its, *says, OTHER)), w.edge
        else:
            raw, rows = frame(Segment(hardware(other), hardware(own), own, mine, other, its, *says, OTHER)), w.inner
        if rows is not None:
            is_, raw, _, rows = self.kernel.run("edge", "edge_in", rows, raw)
            w = w._replace(edge=rows) if own == CLIENT else w._replace(inner=rows)
            if is_ == DROP:
                return w
        if own == CLIENT:
            one = read(raw)
            to = {KNOWN: MACHINE, ITS_OWN: COPY}[one.dport]
            raw = frame(one._replace(to=hardware(to), dst=to, dport=DOOR))
        return self.routed(w, raw)

    def machine_hears(self, w, who, raw):
        one, machine = read(raw), getattr(w, who)
        if not one or not machine.runs:
            return w
        if raw[:6] != hardware(COPY if who == "copy" else MACHINE):
            raise Wrong("a machine gets a frame with the hardware address of another one")
        key = one.dst, one.dport, one.src, one.sport
        if self.goes_again and one.flags & RST:
            has = dict(machine.has).get(key)
            return w._replace(**{who: with_(machine, key, None)}) if has and has.heard == one.seq else w
        if who == "machine" and one.dst != MACHINE:
            return w
        cut = cut_is(w.valve) if w.valve is not None else None
        if who == "copy" and w.power == IS_ON and (not cut or cut["owner"] == ORIGINALS):
            return w  # it is about to be removed, and nobody has heard it
        has, says = hears(dict(machine.has).get(key), one, one.dport == DOOR and machine.serves, self.first_number(machine, key, one))
        w = w._replace(**{who: with_(machine, key, has)})
        return self.machine_says(w, who, key, says) if says else w

    def first_number(self, machine, key, one):
        """Of what it says on a new connection. In the copy he may come by either of two addresses, and these are two."""
        return {COPIED: 17000, AGAIN: 27000}.get(machine.voice, 7000) + 2500 * (key[0] == COPY) + 5000 * (one.seq == AGAIN_WITH)

    def machine_says(self, w, who, key, says):
        own, mine, other, its = key
        hop = ROUTER if other == CLIENT else hardware(other)
        raw = frame(Segment(hop, hardware(COPY if who == "copy" else MACHINE), own, mine, other, its, *says, getattr(w, who).voice))
        if who == "copy":
            if w.hushed and own != MACHINE:
                return w
            if w.far is not None:
                is_, raw, _, rows = self.kernel.run("far", "far_out", w.far, raw)
                w = w._replace(far=rows)
                if is_ == DROP:
                    return w
            if w.near:
                is_, raw, mark, rows = self.kernel.run("valve", "copy_out", w.valve, raw, self.kernel.taps[2])
                w = w._replace(valve=rows)
                if is_ == REDIRECT and mark == OF_A_COPY:
                    is_, raw, mark, rows = self.kernel.run("valve", "original_out", w.valve, raw, self.kernel.taps[w.tap], mark)
                    if is_ != NEXT or mark:
                        raise Wrong("what the copy says does not get out by the original's tap")
                    read(raw)
                    return self.routed(w._replace(valve=rows), raw)
                if is_ != NEXT:
                    read(raw)  # it is told that nobody can be reached just now, or nothing
                    return w
            # By no address but its own does Virtax carry what a machine says.
            return self.routed(w, raw) if raw[26:30] == COPY else w
        if w.guarded:
            is_, raw, _, rows = self.kernel.run("valve", "original_out", w.valve, raw, self.kernel.taps[w.tap])
            w = w._replace(valve=rows)
            if is_ != NEXT:
                read(raw)
                return w
        return self.routed(w, raw)

    # What the command does.

    def told(self, w):
        """Of these the copy is told that they come directly: the valve knows them, and they have gone on."""
        return [flow for flow, has in all_of(w.valve, "FLOWS") if not is_young(has) and not is_over(has)]

    def lead(self, w, shared, alone):
        """What is written at the edge, one after the other: whose the doors are, who is with the copy, and where new ones go."""
        who = "inner" if self.is_inside else "edge"
        known, own = (end(MACHINE, DOOR), end(COPY, DOOR)) if who == "inner" else (end(PUBLIC, KNOWN), end(PUBLIC, ITS_OWN))
        at, rest = w.at.split(": ")[0], w.at.split(": ")[1]
        rows = getattr(w, who)
        if rest == "asks":
            # By the clock there, before it is looked who is there.
            w = w._replace(**{who: now(rows or NOWHERE)}, note=tuple(self.told(w)))
            return self.may_come(w)._replace(at=f"{at}: doors")
        if rest == "doors":
            rows = put(rows, "EDGE_BACK", own, known)
            for flow in w.note if who == "inner" else ():
                caller, its = flow[4:8] + flow[10:12] + b"\0\0", end(COPY, 40000)
                rows = put(put(rows, "EDGE_OWN", caller + its, end(MACHINE, 40000)), "EDGE_BACK", its, end(MACHINE, 40000))
            return w._replace(**{who: rows}, at=f"{at}: who")
        if rest == "who":
            for flow in w.note:
                caller = flow[4:8] + flow[10:12] + b"\0\0" + (end(MACHINE, 40000) if who == "inner" else known)
                first = get(rows, "EDGE_FIRST", caller)
                since = first and struct.unpack_from("Q", first, 8)[0] > OLD
                if not since and get(rows, "EDGE_WITH", caller) is None:
                    with_it = end(COPY, 40000) if who == "inner" else own
                    rows = put(rows, "EDGE_WITH", caller, with_it + bytes(32))
            return w._replace(**{who: rows}, at=f"{at}: shares")
        return w._replace(**{who: put(rows, "EDGE_SHARES", known, doors(alone, *([own] if shared else [])))}, note=None, at=at)

    def may_come(self, w):
        """The copy lets them come directly."""
        rows = w.far
        for flow in w.note:
            client = flow[4:8] + flow[10:12] + flow[8:10]
            path = get(rows, "WAYS", client)
            if path and path[2] == 0:
                rows = put(rows, "WAYS", client, path[:2] + b"\1" + path[3:])
        return w._replace(far=rows)

    def why_not(self, w):
        """Whether anybody still needs the original."""
        if w.machine and any(key[1] == DOOR or w.machine.voice == AFTER and key not in dict(w.copy.has) for key, _ in w.machine.has):
            return True
        rows, back = (w.inner, end(MACHINE, 40000)) if self.is_inside else (w.edge, end(PUBLIC, KNOWN))
        for flow, has in all_of(w.valve, "FLOWS"):
            key = flow[:4], *struct.unpack("!H", flow[8:10]), flow[4:8], *struct.unpack("!H", flow[10:12])
            if key not in dict(w.copy.has):
                continue  # he is gone, or never came
            if is_over(has):
                continue
            caller = flow[4:8] + flow[10:12] + b"\0\0" + back
            path = get(w.far, "WAYS", flow[4:8] + flow[10:12] + flow[8:10])
            if get(rows, "EDGE_WITH", caller) is not None and (path is None or path[2] == 2):
                continue
            if get(rows, "EDGE_WITH", caller) is None and is_young(has):
                # He has some time to go on, and then he has nothing of it.
                if w.air or self.has_heard(w, dict(w.copy.has)[key]):
                    return True
                continue
            return True
        return False

    def has_heard(self, w, has):
        """Whether the other end is connected with this, and not with another one by the same port."""
        ends = (one for who in (w.machine, w.copy, w.peer) if who for _, one in who.has)
        return any(one.state == "open" and 0 < one.heard - has.begun < A_LOT for one in ends)

    def decides(self, w, owner):
        """The decision, which is a program as well."""
        asked = struct.pack("=14xIII6s4s", 1, owner, self.kernel.taps[2] if w.near and owner == COPYS else 0, hardware(COPY) if owner == COPYS else bytes(6), COPY if owner == COPYS else bytes(4))
        is_, _, _, rows = self.kernel.run("valve", "decide", w.valve, asked)
        return is_ == 0, w._replace(valve=rows)

    def command(self, w):
        """What it does next, and what it comes to: one thing, or whatever it may choose."""
        at, rows, tap = w.at, w.valve, struct.pack("I", self.kernel.taps[w.tap])
        door = end(MACHINE, DOOR)
        held = tuple(flow_of(key) for key, has in w.machine.has if has.state != "ends") if w.machine else ()
        if self.goes_again and at in ("speak soon", "lead: asks", "again: asks", "home: asks") and any(raw[47] & SYN for _, raw in w.air):
            return  # see after()
        if at == "put":
            yield "puts the valve on the machine's tap", w._replace(valve=NOWHERE, guarded=True, at="expect")
        elif at == "expect":
            stand = tuple(flow_of(key) for key, has in w.machine.has if has.state == "open")
            yield "has new ones wait with the others", w._replace(note=stand, valve=put(rows, "SHARES", door, share(1, 0)), at="leaves")
        elif at == "leaves":
            yield "has the machine say nothing by itself from then on", w._replace(valve=put(rows, "LEAVES", tap, CUT), at="open")
        elif at == "open":
            yield "writes the hand-over down, and it is open", w._replace(valve=put(rows, "CUTS", CUT, cut_value(tap=self.kernel.taps[w.tap])), at="flows")
        elif at == "flows":
            for flow in w.note:
                rows = put(rows, "FLOWS", flow, has_by(flow))
            yield "writes down who is connected", w._replace(valve=rows, leaves=w.note, at="hold")
        elif at == "hold":
            until = 0 if "the time is over by the kernel's clock" in self.without else FUTURE
            shut = cut_value(tap=self.kernel.taps[w.tap], owner=NOBODYS, until=until)
            yield "holds them", w._replace(valve=put(rows, "CUTS", CUT, shut), at="more")
        elif at == "more":
            if cut_is(rows)["owner"] != NOBODYS:
                yield "sees that nothing is held any more", w._replace(at="undo", note=None)
                return
            leaves = w.leaves
            for flow in held:
                if flow not in w.note and "who has come meanwhile is held as well" not in self.without:
                    rows, leaves = put(rows, "FLOWS", flow, has_by(flow)), (*leaves, flow)
            yield "writes down who has come since", w._replace(valve=rows, leaves=leaves, note=None, at="copy")
        elif at == "copy":
            copy = w.machine._replace(voice=COPIED)
            # Beside the original there is a fence at once, and then it may say what the fence lets through.
            yield "has the machine copied", w._replace(copy=copy, machine=w.machine._replace(voice=AFTER), at="late", near=self.is_beside, hushed=not self.is_beside)
        elif at == "late":
            if cut_is(rows)["owner"] != NOBODYS:
                yield "sees that nothing is held any more", w._replace(at="undo")
                return
            for key, has in w.copy.has:
                if has.state == "asks" and get(rows, "FLOWS", flow_of(key)) is None:
                    rows = put(rows, "FLOWS", flow_of(key), has_by(flow_of(key)))
            yield "writes down what the machine has begun since", w._replace(valve=rows, at="decide" if self.is_beside else "looks")
        elif at == "looks":
            value = cut_is(rows)
            if value["owner"] != NOBODYS:
                yield "sees that nothing is held any more", w._replace(at="undo")
            else:
                yield "reads how the hand-over stands", w._replace(note=tuple(value.values()), at="ways")
        elif at == "ways":
            value = dict(zip(cut_is(rows), w.note)) | {"copy_mac": hardware(COPY), "copy": COPY, "how": FAR, "until": cut_is(rows)["until"]}
            rows = put(rows, "CUTS", CUT, cut_value(**value))
            for flow, _ in all_of(rows, "FLOWS"):
                way = first_of([key[4:6] for key, _ in all_of(rows, "FARS")], 1024)
                rows = put(put(rows, "FARS", MACHINE + way + b"\0\0", flow), "WAYS", flow, way)
            yield "gives each a way to the copy", w._replace(valve=rows, note=None, at="teach")
        elif at == "teach":
            far = frozenset([("ENDS", bytes(4), MACHINE + COPY + hardware(MACHINE) + bytes(10))])
            for flow, way in all_of(rows, "WAYS"):
                client = flow[4:8] + flow[10:12] + flow[8:10]
                far |= {("CLIENTS", way, client), ("WAYS", client, way + b"\1" + bytes(13))}
            inner = self.is_inside
            yield "tells the copy the ways", w._replace(far=far, edge=w.edge if inner else NOWHERE, inner=NOWHERE if inner else w.inner, note=tuple(self.told(w)), at="decide")
        elif at == "decide" and any(raw[22] == BEFORE for _, raw in w.air):
            return  # that the machine is copied takes longer than anything is on its way that it had said before
        elif at == "decide":
            is_, w = self.decides(w, COPYS)
            yield ("decides for the copy", w._replace(at="own" if self.is_beside else "speak soon")) if is_ else ("is too late to decide", w._replace(at="undo", note=None))
        elif at == "own":
            value = cut_is(rows)
            if w.near:
                rows = put(rows, "OWN", struct.pack("I", value["copy_tap"]), COPY)
            yield "lets the copy speak by its own address through the fence", w._replace(valve=rows, at="lead: asks" if value["how"] == FAR else "ways beside")
        elif at == "ways beside":
            yield "has a way for each", w._replace(valve=self.ways(rows), at="both")
        elif at == "both":
            if "the valve understands the ways before the copy answers by them" not in self.without:
                rows = put(rows, "CUTS", CUT, cut_value(**cut_is(rows) | {"how": BOTH, "until": FUTURE}))
            yield "has the valve understand what comes by the ways, and lets nobody new in", w._replace(valve=rows, at="once more")
        elif at == "once more":
            rows = self.ways(rows)
            yield "has a way for whoever came just before", w._replace(valve=rows, note=tuple(all_of(rows, "WAYS")), at="teach beside")
        elif at == "teach beside":
            # What it has learned by itself goes with the program that did, and only who is told of now is known to the next one.
            far = frozenset([("ENDS", bytes(4), MACHINE + COPY + hardware(MACHINE) + bytes(10))])
            for flow, way in w.note:
                client = flow[4:8] + flow[10:12] + flow[8:10]
                far |= {("CLIENTS", way, client), ("WAYS", client, way + bytes(14))}
            yield "tells the copy the ways", w._replace(far=far, note=None, at="take")
        elif at == "take":
            value = cut_is(rows)
            if value["how"] == BOTH and value["until"] != FUTURE and "the ways are taken only if nobody new was let in" not in self.without:
                yield "sees that somebody new may have been let in", w._replace(at="ways beside")
            else:
                yield "has the valve take the ways", w._replace(valve=put(rows, "CUTS", CUT, cut_value(**value | {"how": FAR, "until": 0})), at="lead: asks")
        elif at == "speak soon":
            note = tuple(flow for flow in w.note if flow in self.told(w))
            yield "lets the copy speak by its own address", w._replace(hushed=False, note=note, at="lead: doors")
        elif at == "speak":
            yield "lets the copy speak by its own address", w._replace(hushed=False, at="lead: asks")
        elif at.startswith("lead: ") or at.startswith("again: "):
            names = {"asks": "looks who is with the copy", "doors": "says at the edge which door is the copy's", "who": "says there who is with the copy", "shares": "sends whoever is new there to the copy"}
            yield names[at.split(": ")[1]], self.lead(w, True, True)
        elif at == "lead":
            left = tuple(one for one in w.machine.has if one[0][1] != DOOR or flow_of(one[0]) not in w.leaves)
            yield "ends in the original who has left it", w._replace(machine=w.machine._replace(has=left), leaves=(), at="share")
        elif at == "share":
            yield "sends whoever is new at the tap to the copy as well", w._replace(valve=put(rows, "SHARES", door, share(1, 1)), at="again")
        elif at == "again":
            yield "tells the edge once more", w._replace(at="again: asks")
            if not self.why_not(w) or "the original stops only when nobody needs it" in self.without:
                yield "stops the original", self.ended(w)._replace(machine=None, guarded=False, at="stopped", power=WAS_LOST if w.power == IS_LOST else w.power)
            if w.machine and not w.guarded:
                yield "puts the valve at its new tap", w._replace(at="regain: guard")
        elif at == "regain":
            value = cut_value(owner=COPYS, mac=hardware(MACHINE), copy_mac=hardware(COPY), copy=COPY, how=FAR)
            yield "writes down again that it was decided for the copy", w._replace(valve=frozenset([("CUTS", CUT, value)]), at="regain: guard" if w.machine else "regain: know")
        elif at == "regain: guard":
            value = cut_is(rows) | {"tap": self.kernel.taps[w.tap], "is_": IS_ANOTHER}
            yield "puts the valve at the tap of what has started again", w._replace(valve=put(rows, "CUTS", CUT, cut_value(**value)), guarded=True, at="regain: know")
        elif at == "regain: know":
            for key, _ in w.copy.has:
                if key[0] == MACHINE and key[1] != DOOR and get(rows, "FLOWS", flow_of(key)) is None:
                    rows = put(rows, "FLOWS", flow_of(key), has_by(flow_of(key)))
            yield "tells it what the copy has with others", w._replace(valve=rows, at="again")
        elif at == "stopped":
            tap = self.kernel.taps[1]
            value = cut_is(rows) | {"tap": tap, "is_": IS_ANOTHER}
            rows = drop(drop(put(rows, "CUTS", CUT, cut_value(**value)), "LEAVES"), "BESIDE")
            rows = put(rows, "KNOWS", struct.pack("I", tap), struct.pack("I", 1))
            if "the valve is there before the original has started" in self.without:
                yield "starts the original", w._replace(air=(), machine=Machine(AGAIN, False, False, ()), tap=1, at="up")
            else:
                yield "starts the original, with the valve at its tap", w._replace(air=(), machine=Machine(AGAIN, False, False, ()), tap=1, guarded=True, valve=rows, at="up")
        elif at == "up":
            if w.machine.serves or "nobody new gets to the original before it serves" in self.without:
                yield "sends new ones at the tap to the original", w._replace(valve=drop(rows, "SHARES"), at="home: asks")
        elif at.startswith("home: "):
            names = {"asks": "looks who is with the copy", "doors": "says at the edge which door is the copy's", "who": "says there who is with the copy", "shares": "sends whoever is new there to the original"}
            yield names[at.split(": ")[1]], self.lead(w, False, False)
        elif at == "home":
            yield "tells the edge once more", w._replace(at="home: asks")
        elif at == "settle":
            value = cut_is(rows) if rows is not None else None
            started = rows is not None and w.machine and get(rows, "KNOWS", struct.pack("I", self.kernel.taps[w.tap])) is not None
            if rows is None and w.power != IS_ON:
                yield "reads that it was decided for the copy, and that this worker has forgotten it", w._replace(at="regain")
            elif value and value["owner"] == COPYS and w.power != IS_ON and not started:
                yield "reads that it was decided for the copy", w._replace(at="regain: guard" if w.machine else "regain: know")
            elif value and value["owner"] == COPYS and w.copy and self.is_beside and not started and w.machine:
                yield "reads that it was decided for the copy", w._replace(at="own")
            elif value and value["owner"] == COPYS:
                yield "reads that it was decided for the copy", w._replace(at="up" if started else "stopped" if not w.machine else "speak")
            else:
                yield "reads that nothing was decided", w._replace(at="undo")
        elif at == "undo":
            if rows is not None and cut_is(rows) and cut_is(rows)["owner"] == NOBODYS:
                _, w = self.decides(w, ORIGINALS)
            yield "sends them home", w._replace(at="undo: new")
        elif at == "undo: new":
            yield "sends new ones to the original, which may speak", w._replace(valve=rows and drop(drop(rows, "SHARES"), "LEAVES"), at="undo: copy")
        elif at == "undo: copy":
            yield "removes the copy", w._replace(copy=None, far=None, edge=None, inner=None, near=False, at="undo: rest")
        elif at == "undo: rest":
            for table in ("FLOWS", "WAYS", "FARS", "CUTS"):
                rows = rows and drop(rows, table)
            yield "forgets the hand-over", w._replace(valve=rows, at="undone")

    def ways(self, rows):
        """Each of them that has none gets one."""
        for flow, _ in all_of(rows, "FLOWS"):
            if get(rows, "WAYS", flow) is None:
                way = first_of([key[4:6] for key, _ in all_of(rows, "FARS")], 1024)
                rows = put(put(rows, "FARS", MACHINE + way + b"\0\0", flow), "WAYS", flow, way)
        return rows

    def ended(self, w):
        """What has been started again and is stopped ends what it has with others, and nothing of that stays on its way."""
        if not w.machine or w.machine.voice != AGAIN:
            return w
        left = tuple(one for one in w.peer.has if one[0][0] == CLIENT or one[0][2:] + one[0][:2] in dict(w.copy.has))
        return w._replace(peer=w.peer._replace(has=left), air=())

    # Everything that can happen.

    def after(self, w):
        for what, then in self.command(w):
            yield f"the command {what}", then
        if w.at not in ("put", "settle", "home", "undone"):
            yield "the command is killed", w._replace(at="settle", note=None)
        cut = cut_is(w.valve) if w.valve is not None else None
        if cut and cut["owner"] == NOBODYS and cut["until"] == FUTURE:
            yield "the time for it is over", w._replace(valve=put(w.valve, "CUTS", CUT, cut_value(**cut | {"until": PAST})))
        if cut and cut["owner"] == COPYS and cut["how"] == BOTH and cut["until"] == FUTURE:
            yield "the time in which nobody new is let in is over", w._replace(valve=put(w.valve, "CUTS", CUT, cut_value(**cut | {"until": PAST})))
        if w.near and cut and cut["owner"] == COPYS and cut["how"] == FAR:
            yield "the command has Virtax move the copy to another worker", w._replace(near=False)
        if w.power == IS_ON and w.copy and not w.near and (not w.machine or w.machine.voice == AFTER) and w.at in ("again", "stopped") and not self.why_not(w):
            air = tuple(one for one in w.air if one[0] != "machine")
            yield "the original's worker loses its power", w._replace(power=IS_LOST, valve=None, guarded=False, machine=None, tap=1, note=None, leaves=(), at="regain", air=air)
        if w.power == IS_LOST:
            yield "its worker starts again, and the original with it", w._replace(machine=Machine(AGAIN, False, False, ()), air=(), power=WAS_LOST)  # that takes long
        if w.machine and w.machine.voice == AGAIN and not w.machine.serves:
            begins = ()
            if w.machine.runs or not self.is_inside:
                yield "the original serves", w._replace(machine=w.machine._replace(runs=True, serves=True))
            if not w.machine.runs:
                if self.is_inside:  # by the same port as before
                    begins = (((MACHINE, 40000, DATABASE, SERVES), begins_with(8000)),)
                yield "the original's kernel runs", w._replace(machine=w.machine._replace(runs=True, has=begins))
        for number, (at, raw) in enumerate(w.air):
            if number and w.air[number - 1] == (at, raw):
                continue
            left = w._replace(air=w.air[:number] + w.air[number + 1 :])
            yield f"{self.name(raw)} gets to {self.where(at)}", self.arrives(left, at, raw)
            yield f"{self.name(raw)} is lost", left
        # By the same port nobody begins again within the moment in which the command looks who is there, and says so at the edge.
        if self.goes_again and not w.peer.has:
            yield "the client begins again", w._replace(peer=with_(w.peer, (CLIENT, 4000, PUBLIC, KNOWN), begins_with(AGAIN_WITH)))
        if not w.air and w.far is not None and now(w.far) != w.far:
            yield "a second passes", w._replace(far=now(w.far))
        if len(w.air) >= self.air:
            return
        for who, name in ("peer", None), ("machine", "the original"), ("copy", "the copy"):
            machine = getattr(w, who)
            for key, has in machine.has if machine and machine.runs else ():
                # That takes long: whoever has heard it has answered by then. And a server asks at times whether somebody is still there.
                if not w.air and (has.state == "ends" or not has.asks and not self.has_heard(w, has)):
                    yield f"{name or NAMES[key[0]]} waits no longer for an answer", w._replace(**{who: with_(machine, key, None)})
                for what, then, says in self.may_say(has, who):
                    if who != "peer" and what == "says how far he has heard" or self.goes_again and what == "begins" and w.note and (w.at == "speak soon" or ": " in w.at):
                        continue
                    changed = w._replace(**{who: with_(machine, key, then)})
                    said = self.peer_says(changed, key, says) if who == "peer" else self.machine_says(changed, who, key, says)
                    yield f"{name or NAMES[key[0]]} {what}", said

    def may_say(self, has, who):
        yield from may_say(has, MORE)
        if self.goes_again and who == "peer" and has.state == "open" and has.begun < AGAIN_WITH and has.said == has.sure:
            yield "hangs up", has._replace(state="ends", said=has.said + 1), (FIN | ACK, has.said, has.heard, 0)
            yield "breaks it off", None, (RST, has.said, 0, 0)

    def name(self, raw):
        one = read(raw) if raw[23] != 4 else None
        who = {BEFORE: "what the machine said", AFTER: "what the original said", COPIED: "what the copy said", AGAIN: "what the original said", OTHER: f"what {NAMES[DATABASE if self.is_inside else CLIENT]} said"}
        return who[raw[22] if raw[23] != 4 else raw[42]] + (f" ({self.flags(one)})" if one and one.flags & (SYN | RST) else "")

    def flags(self, one):
        return "+".join(name for bit, name in ((SYN, "SYN"), (RST, "RST"), (ACK, "ACK")) if one.flags & bit)

    def where(self, at):
        return {"the copy's tap": "the copy, by its tap", "machine": "the machine's tap", "copy": "the copy", "database": "the database", "out": "the ingress node"}[at]

    def is_served(self, w):
        """Whoever asks has all his answers. Of a database that is the machine, and then the copy, and not what both have."""
        if w.air:
            return False
        cut = cut_is(w.valve) if w.valve is not None else None
        who = w.peer if not self.is_inside else w.copy if w.copy and (not cut or cut["owner"] == COPYS) else w.machine
        asks = [has for _, has in who.has if has.asks] if who else []
        return bool(asks) and all(self.has_all(has) and (has.begun == AGAIN_WITH or not self.goes_again) for has in asks)

    def is_over(self, w):
        """Nothing is left to be done, and whatever the original has begun since it has started again is served as well."""
        begun = [has for _, has in w.machine.has if has.asks] if w.machine and w.machine.voice == AGAIN else []
        return w.at in ("home", "undone") and all(map(self.has_all, begun))

    def has_all(self, has):
        return has.state == "open" and has.said == has.sure == has.begun + 1 + MORE and has.heard % 100 == 1 + MORE


def look(plays):
    """Every state there is, or the shortest way to where it goes wrong. Gives how many there are, and of how many steps."""
    parts = [{} for _ in World._fields]
    pack = struct.Struct(f"{len(parts)}I").pack

    def name(w):  # a state is known by the numbers of its parts: there are millions, and each part comes again and again
        return pack(*[all.setdefault(part, len(all)) for all, part in zip(parts, w)])

    number, states = {name(plays.start): 0}, deque([plays.start])
    came, which, whats = array("I", [0]), array("I", [0]), {}
    leads, first = array("I"), array("I")  # where the steps of each state begin, and to which states they lead
    served, ends, how = [], [], set()

    def way(at, *last):
        all, names = list(last), list(whats)
        while at:
            all.append(names[which[at]])
            at = came[at]
        return all[::-1]

    here = -1
    while states:
        w, here = states.popleft(), here + 1
        first.append(len(leads))
        if plays.is_served(w):
            served.append(here)
            if plays.is_over(w):
                ends.append(here)
                how.add(w.at)
        try:
            for what, then in plays.after(w):
                by = BY_THE_COMMAND * (what.startswith("the command") and what != "the command is killed")
                is_ = name(then)
                there = number.get(is_)
                if there is None:
                    there = number[is_] = len(number)
                    came.append(here)
                    which.append(whats.setdefault(what, len(whats)))
                    states.append(then)
                leads.append(there | by)
        except Wrong as wrong:
            return len(number), len(leads), str(wrong), way(here, "and then")
    first.append(len(leads))
    if how != {"home", "undone"}:
        never = "it is never taken back" if "home" in how else "the original never serves new ones again"
        return len(number), len(leads), never, []
    # Backwards from where he is served, and nothing is left: whoever cannot get there is lost. Then the same without the command.
    for wrong, goal, mask in ("he is never served, whatever comes", ends, ~BY_THE_COMMAND), ("if nobody comes any more he is never served", served, ~0):
        lost = cannot_reach(goal, leads, first, mask)
        if lost >= 0 and not (goal is served and plays.needs_somebody and "the client hangs up" in way(lost)):
            return len(number), len(leads), wrong, way(lost)
    return len(number), len(leads), None, []


BY_THE_COMMAND = 1 << 31


def cannot_reach(goal, leads, first, mask):
    """The first state from which no way leads there, or -1. Steps of the command do not count if the mask leaves its bit."""
    many = len(first) - 1
    begins = array("I", bytes(4 * (many + 2)))
    for there in leads:
        if there & mask < many:
            begins[(there & mask) + 2] += 1
    for at in range(2, many + 2):
        begins[at] += begins[at - 1]
    before = array("I", bytes(4 * begins[many + 1]))
    for here in range(many):
        for there in leads[first[here] : first[here + 1]]:
            there &= mask
            if there < many:
                before[begins[there + 1]] = here
                begins[there + 1] += 1
    reach, todo = bytearray(many), list(goal)
    for at in goal:
        reach[at] = 1
    while todo:
        there = todo.pop()
        for at in before[begins[there] : begins[there + 1]]:
            if not reach[at]:
                reach[at] = 1
                todo.append(at)
    return reach.find(0)


# Each with how many segments are on their way at once.
PLAYS = {"a client who is connected": 2, "somebody who begins": 2, "a database": 2, "a database to which it connects": 2, "a client who hangs up and begins again by the same port": 1}
# The same with a copy that is made on the original's worker, and moves to another one when it has everybody.
BESIDE = ", and the copy is beside it at first"
PLAYS |= {play + BESIDE: 2 if play in ("a client who is connected", "a database") else 1 for play in PLAYS}


# Here he is not served from every state if nobody comes any more: the copy has been told of his way, he has hung up, and the
# command and the one who stays with it are killed before they take the ways. Then he begins again by the same port, which comes
# by the copy's tap, and what the copy answers goes by the way that he had, and that is no more. Until somebody says
# `cleave settle`. It is in docs/design.md, under what has limits.
NEEDS_SOMEBODY = "a client who hangs up and begins again by the same port" + BESIDE


# What the programs are without, one line at a time, and what shows it: what it is, where, the line, what is there instead, in
# which play, and with how many segments on their way.
CONNECTED, BEGINS, WITH_A_DATABASE, TO_A_DATABASE, AGAIN_BY_IT = list(PLAYS)[:5]
MISTAKES = [
    ("what the machine says while it is held gets out", "valve", "saw(skb, id, HELD_SAID);\n\t\treturn not_now_here(skb, headers);", "saw(skb, id, HELD_SAID);\n\t\treturn TCX_NEXT;", CONNECTED, 1),
    ("the original still speaks once it is decided for the copy", "valve", "saw(skb, id, LATE_SAID);\n\t\treturn TCX_DROP;", "saw(skb, id, LATE_SAID);\n\t\treturn TCX_NEXT;", CONNECTED, 1),
    ("whoever is held is taken to the copy before that is decided", "valve", "if (cut && owner == NOBODY) {\n\t\tsaw(skb, id, HELD_HEARD);", "if (0) {\n\t\tsaw(skb, id, HELD_HEARD);", CONNECTED, 1),
    ("nobody is let go when the time for it is over", "valve", "if (cut && cut->owner == NOBODY && cut->until && bpf_ktime_get_ns() > cut->until)", "if (0)", CONNECTED, 1),
    ("the original, started again, begins by a port that its copy still has", "valve", "return has->goes_by ? TCX_NEXT : by_another_port(skb, headers, 1);", "return TCX_NEXT;", WITH_A_DATABASE, 1),
    ("what is answered to such another port does not get there", "valve", "if (!cut && (other = bpf_map_lookup_elem(&OWNS, &flow)) && other->tap == skb->ifindex)", "if (0)", WITH_A_DATABASE, 1),
    ("whoever begins meanwhile is not written down", "valve", "if (alone)\n\t\t\t*id = alone;", "", BEGINS, 1),
    ("whoever only seems to have begun something new is the copy's", "valve", "if (cut && cut->owner == COPY && has->young && !begins(headers)) {", "if (0) {", BEGINS, 1),
    ("the frames of the copy go to the hardware address of somebody else", "valve", "__builtin_memcpy(headers->ethernet.h_dest, has->hop, ETH_ALEN);", "", WITH_A_DATABASE, 1),
    ("whoever begins while all are held is told that nobody is there", "valve", "if (headers->tcp.syn || headers->tcp.rst || next_after", "if (headers->tcp.rst || next_after", BEGINS, 1),
    ("at the edge the frames keep the hardware address of the machine", "edge", "other_hardware(headers->ethernet.h_dest, caller.door.address, copy.address);", "", WITH_A_DATABASE, 1),
    ("it is not written down who comes to the copy directly", "far", "path->directly = DOES;", "", CONNECTED, 1),
    ("the copy does not learn who begins by way of the original", "far", "learn(headers->ip.id, &is);", "", BEGINS, 1),
    ("whoever says once more that he begins is a new one", "far", "if (before && his && his->way == way &&", "if (0 &&", BEGINS, 1),
    ("whoever begins again by the same port while all are held gets to the original", "valve", "if (cut->owner == NOBODY)\n\t\treturn cut;", "", AGAIN_BY_IT, 2),
    ("the original still answers somebody who is the copy's", "edge", "if (with && with->here && (!with->young || is_answer(headers)))\n\t\treturn TCX_DROP;", "", BEGINS, 2),
    ("what comes late by way of the original leads him back there", "far", " && bpf_ktime_get_ns() - path->last > TO_COME", "", CONNECTED, 2),
    ("the original's kernel cuts off somebody who comes directly", "far", "if (path && path->directly == DOES && headers->tcp.rst)\n\t\treturn TCX_DROP;", "", BEGINS, 2),
    ("what the copy begins once more is taken for the original's", "edge", " && headers->ip.id != THE_COPYS", "", TO_A_DATABASE, 2),
    ("whoever has been answered, and asks again, is the original's, though everybody has left it", "edge", "if (before && before->answered && !share->alone)", "if (before && before->answered)", BEGINS, 2),
    ("whoever begins while the copy is told of the ways is let in", "valve", "if (cut->how == BOTH && bpf_ktime_get_ns() <= cut->until)\n\t\treturn cut;", "", BEGINS + BESIDE, 1),
    ("what the copy says by a way is understood only once all go by it", "valve", "cut->owner != COPY || cut->how == NEAR ||", "cut->owner != COPY || cut->how != FAR ||", CONNECTED + BESIDE, 1),
    ("the fence lets nothing through by the copy's own address", "valve", "from == *own)\n\t\t\treturn TCX_NEXT;", "from == *own)\n\t\t\treturn TCX_DROP;", CONNECTED + BESIDE, 1),
    ("the copy still answers by its tap once it is reached by the far way", "valve", " && cut->how != FAR) {", ") {", AGAIN_BY_IT + BESIDE, 1),
]
# And the command without one of its rules.
RULES = [
    ("who has come meanwhile is held as well", BEGINS),
    ("the time is over by the kernel's clock", CONNECTED),
    ("the original stops only when nobody needs it", BEGINS),
    ("the valve is there before the original has started", BEGINS),
    ("nobody new gets to the original before it serves", BEGINS),
    ("the valve understands the ways before the copy answers by them", CONNECTED + BESIDE),
    ("the ways are taken only if nobody new was let in", BEGINS + BESIDE),
]


def compiled(where, old, new):
    """The three programs with one line changed, as build.rs compiles them."""
    with tempfile.TemporaryDirectory(prefix="cleave-orders.") as place:
        shutil.copytree(f"{TREE}/bpf", f"{place}/bpf")
        path = f"{place}/bpf/{where}.bpf.c"
        text = open(path).read()
        if text.count(old) != 1:
            raise SystemExit(f"{where}.bpf.c has this {text.count(old)} times, and not once: {old!r}")
        open(path, "w").write(text.replace(old, new))
        found = {}
        for which in OBJECTS:
            flags = f"-O2 -g -w -target bpf -mcpu=v3 -I/usr/include/{os.uname().machine}-linux-gnu".split()
            subprocess.run([os.environ.get("CLANG", "clang"), *flags, "-c", f"{place}/bpf/{which}.bpf.c", "-o", f"{place}/{which}.o"], check=True)
            found[which] = open(f"{place}/{which}.o", "rb").read()
        return found


def objects(program):
    """The three eBPF objects that are in the program."""
    all, at = open(program, "rb").read(), 0
    found = {}
    while (at := all.find(b"\x7fELF\2\1\1", at + 1)) > 0:
        if struct.unpack_from("<H", all, at + 18)[0] != 247:
            continue
        sections, size, many = *struct.unpack_from("<Q", all, at + 40), *struct.unpack_from("<HH", all, at + 58)
        one = all[at : at + sections + size * many]
        found |= {which: one for which, has in OBJECTS.items() if b"\0" + has + b"\0" in one}
    if len(found) != len(OBJECTS):
        raise SystemExit(f"{program} has not the three programs in it")
    return found


def main():
    program = sys.argv[1] if len(sys.argv) > 1 else f"{TREE}/target/x86_64-unknown-linux-musl/release/cleave"
    if ctypes.CDLL(None, use_errno=True).unshare(0x40000000):
        sys.exit("this needs root")
    kernel = Kernel(objects(program))
    is_bad, all, since = False, 0, time.monotonic()
    only = [play for play in PLAYS if any(word in play for word in sys.argv[2:])]
    for play, air in {play: PLAYS[play] for play in only or PLAYS}.items():
        states, steps, wrong, way = look(Plays(kernel, play, air))
        print(f"{'BAD ' if wrong else 'ok  '} {play}: {states:,} states, {steps:,} steps" + (f": {wrong}" if wrong else ", and nothing goes wrong" + ", if somebody comes after a command that is killed" * (play == NEEDS_SOMEBODY)), flush=True)
        for one in way:
            print(f"       {one}")
        is_bad, all = is_bad or bool(wrong), all + states
    print(f"{all:,} states in {time.monotonic() - since:.0f} s. The programs were run {len(kernel.known):,} times, each time with other tables or another segment")
    for what, where, old, new, play, air in MISTAKES:
        if only and play not in only:
            continue
        other = Kernel(compiled(where, old, new))
        is_bad |= not is_noticed(what, Plays(other, play, air))
        other.close()
    for rule, play in RULES:
        if only and play not in only:
            continue
        is_bad |= not is_noticed(f"not so: {rule}", Plays(kernel, play, 1, (rule,)))
    sys.exit(is_bad)


def is_noticed(what, plays):
    states, _, wrong, way = look(plays)
    print(f"{'ok  ' if wrong else 'BAD '} {what}: {f'noticed after {states:,} states: {wrong}' if wrong else 'nobody notices it'}", flush=True)
    return bool(wrong)


if __name__ == "__main__":
    main()
