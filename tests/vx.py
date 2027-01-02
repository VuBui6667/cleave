#!/usr/bin/env python3
"""Plays `vx`, for the tests that take a whole command through its steps without Virtax.

Machines, disks, points and networks are names in a file. What happens to a machine is the test's: it is
called with `play`, what is asked, and of whom.

With `starts-elsewhere` a machine that starts does so on the other worker, as Virtax does if there is more room, and with
`no-room` none can move to the worker that the file names, or be made there. With `keeps-nothing` it is an older one, which
cannot bring a point to a worker before a machine is made of it there. With `much-memory` each machine has 2 GiB, or as many
as the second number in the file, and it takes as many seconds as the first one says until one is made of a point on the other
worker.

Files in $PLAY disturb it. With `outage` every call fails; with `fail-KIND-WHAT` the next `vx KIND WHAT` does,
and with `slow-KIND-WHAT` it takes as many seconds longer as the file says. With `kill-KIND-WHAT` whoever asks for it is
killed. With `late-KIND-WHAT` it is done whatever becomes of the one who asked for it, who is not told, and not before
somebody asks for what the file says, such as `disk list`.

With `half-input` the next `vx machine exec --input` passes on the first half of what it is given, and then whoever asked for
it is killed.
With `cut-short` the next `vx machine exec` that has in it what the file says does nothing, and says that all went well.
With `refuses` what the next one that has in it what the file says runs there says itself that it cannot be done.
With `waits` the next one that has in it what the file says is done only once somebody has removed the file `waited`, which
there is from then on.
With `tells-late` what the next one that has in it what the file says has found is told only once somebody has removed the
file `found`, which there is from then on.
With `mute` the machine that the file names runs, and does not answer whoever asks the word there that follows its name.

With `knows-silent` it is the `vx` of patches/, which can make a machine that says nothing to anybody, and with
`old-node` beside it the cluster has a node that can not.
"""
import fcntl, ipaddress, json, os, subprocess, sys, time

PLAY = os.environ["PLAY"]
words = [word for word in sys.argv[1:] if word != "--json"]
kind, what, *rest = words
here = lambda name: os.path.join(PLAY, name)


def play(*asked, **more):
    return subprocess.run([os.environ["PLAY_TEST"], "play", *asked], **more).returncode


def option(name):
    return rest[rest.index(name) + 1]


class State:
    """The file, for one who changes it alone. It begins with the one machine that there is."""

    def __enter__(self):
        self.lock = open(here("lock"), "w")
        fcntl.flock(self.lock, fcntl.LOCK_EX)
        with open(here("state")) as state:
            self.all = json.load(state)
        return self.all

    def __exit__(self, *_):
        with open(here("state.new"), "w") as state:
            json.dump(self.all, state)
        os.rename(here("state.new"), here("state"))


def new(state, kind=kind, **more):
    state["made"] += 1
    id = f"{SHORT[kind]}_{state['made']}"
    state[kind][id] = {"name": option("--name"), **more}
    return id


SHORT = {"machine": "mch", "disk": "dsk", "point": "pnt", "network": "net", "port": "prt"}


def rule(word):
    action, to, *of = word.split()
    ports = [int(one) if one.isdigit() else dict(zip(("from", "to"), map(int, one.split("-")))) for one in of[1].split(",")] if of[1:] else []
    return {"action": action, "to": to} | ({"protocol": of[0]} if of else {}) | {"ports": ports}


with open(here("calls"), "a") as calls:
    print(f"{time.time():.3f}", " ".join(words)[:600].replace("\n", " "), file=calls)
if os.path.exists(here("outage")):
    sys.exit("error: the cluster does not answer")
if os.path.exists(here(f"fail-{kind}-{what}")):
    os.unlink(here(f"fail-{kind}-{what}"))
    sys.exit("error: it fails, as the test wants it to")
if os.path.exists(here(f"kill-{kind}-{what}")):
    os.unlink(here(f"kill-{kind}-{what}"))
    os.kill(os.getppid(), 9)
if os.path.exists(here(f"slow-{kind}-{what}")):
    seconds = float(open(here(f"slow-{kind}-{what}")).read())
    os.unlink(here(f"slow-{kind}-{what}"))
    time.sleep(seconds)

if os.path.exists(here(f"late-{kind}-{what}")):
    call = f" {open(here(f'late-{kind}-{what}')).read().strip()}"
    os.unlink(here(f"late-{kind}-{what}"))
    asked = lambda: open(here("calls")).read().count(call)
    before = asked()
    if os.fork():
        time.sleep(60)
        sys.exit("error: the cluster does not answer")
    os.setsid()
    while asked() == before:
        time.sleep(0.002)


def full(id, one):
    """A machine as it is shown."""
    net = {"kind": "net", "name": "eth0", "network": one.get("network", "net_0"), "address": one["address"], "egress": one.get("egress", True)}
    memory = 1 << 29
    if os.path.exists(here("much-memory")):
        _, *more = open(here("much-memory")).read().split()
        memory = int(more[0] if more else 2) << 30
    blocks = [{"kind": "block", "name": name, "disk": disk} for name, disk in one.get("disks", {}).items()]
    return {"id": id, **one, "shape": {"devices": [net, *blocks], "memory": memory}}


match kind, what:
    case "node", "list":
        edge = [{"id": "nod_9", "name": "ingress-0", "kind": "ingress", "at": "10.7.0.1"}] * os.path.exists(here("edge"))
        edge += [{"id": "nod_8", "name": "ingress-1", "kind": "ingress", "at": "10.7.1.1"}] * os.path.exists(here("other-edge"))
        workers = [{"id": f"nod_{1 + at}", "name": f"worker-{at}", "kind": "worker", "at": one} for at, one in enumerate(("10.9.0.1", "10.5.0.1"))]
        print(json.dumps({"members": [*workers, *edge]}))
    case "machine", "list":
        with State() as state:
            print(json.dumps({"machines": [full(*one) for one in state[kind].items()]}))
    case _, "list":
        with State() as state:
            print(json.dumps({f"{kind}s": [{"id": id, **one} for id, one in state.get(kind, {}).items()]}))
    case "port", "allocate":
        to = option("--to").split(":")
        blocks = [rest[at + 1] for at, word in enumerate(rest) if word == "--from"]
        labels = dict(rest[at + 1].split("=", 1) for at, word in enumerate(rest) if word == "--label")
        with State() as state:
            address = option("--address")
            port = 20000 + state["made"]
            if os.path.exists(here("same-again")):
                port = next(one for one in range(20000, 30000) if one not in [is_led["port"] for is_led in state["port"].values()])
            state["machine"].get(to[0]) or sys.exit("error: there is no such machine")
            one = {"address": address, "port": port, "range": rest[0], "protocol": rest[1], "from": blocks, "labels": labels}
            one |= {"to": {"machine": to[0], "net": to[1], "port": int(to[2])}}
            id = new(state, **one)
            play("leads", id, str(port), f"{state['machine'][to[0]]['address']}:{to[2]}") and sys.exit("error: no port")
            print(json.dumps({"id": id, **state[kind][id]}))
    case "port", "release":
        play("leads", rest[0]) and sys.exit("error: it is not released")
        with State() as state:
            state[kind].pop(rest[0]) or sys.exit("error: there is none")
    case "node", "get":
        print(json.dumps({"kind": "worker"}))
    case "machine", "get":
        with State() as state:
            one = state["machine"].get(rest[0]) or sys.exit("error: there is no such machine")
        print(json.dumps(full(rest[0], one)))
    case "machine", "exec":
        at = rest.index("--")
        id = next(word for word in rest[:at] if word.startswith("mch_"))
        with State() as state:
            if state["machine"].get(id, {}).get("phase") != "running":
                sys.exit("error: the machine does not run")
        if os.path.exists(here("mute")) and open(here("mute")).read().split() in [[id, word] for word in rest[at:]]:
            time.sleep(0.5)
            print("error: the machine's worker, or init in the machine, does not answer", file=sys.stderr)
            sys.exit(125)
        if os.path.exists(here("cut-short")) and open(here("cut-short")).read() in " ".join(rest[at:]):
            os.unlink(here("cut-short"))
            sys.exit()
        if os.path.exists(here("refuses")) and open(here("refuses")).read() in " ".join(rest[at:]):
            os.unlink(here("refuses"))
            sys.exit("Error: the test does not want it")
        if os.path.exists(here("waits")) and open(here("waits")).read() in " ".join(rest[at:]):
            os.rename(here("waits"), here("waited"))
            while os.path.exists(here("waited")):
                time.sleep(0.01)
        if rest[at + 1 :] == ["sh", "-c", "sync"]:
            sys.exit()  # these disks are the memory of the computer on which this runs, and it has others
        given = here(f"input-{os.getpid()}") if "--input" in rest[:at] else "/dev/null"
        is_half = given != "/dev/null" and os.path.exists(here("half-input"))
        if given != "/dev/null":
            what = sys.stdin.buffer.read()
            with open(given, "wb") as file:
                file.write(what[: len(what) // 2] if is_half else what)
        if is_half:
            os.unlink(here("half-input"))
        # Each command has a file system of its own to mount something in, as with Virtax.
        own = ("unshare", "--mount", "--propagation", "private")
        ended = play("exec", id, *own, *rest[at + 1 :], env=os.environ | {"PLAY_INPUT": given})
        if given != "/dev/null":
            os.unlink(given)
        if is_half:
            os.kill(os.getppid(), 9)
        if os.path.exists(here("tells-late")) and open(here("tells-late")).read() in " ".join(rest[at:]):
            os.rename(here("tells-late"), here("found"))
            while os.path.exists(here("found")):
                time.sleep(0.01)
        sys.exit(ended)
    case "machine", "capture":
        play("capture", rest[0]) and sys.exit("error: no capture")
        with State() as state:
            print(json.dumps({"id": new(state, "point")}))
    case "point", "get":
        with State() as state:
            on = state["point"].get(rest[0], {}).get("on", [])
        pinned = {"on": on, "to": on, "waiting": None, "workers": len(on)}
        print(json.dumps({"id": rest[0], "disks": [{"name": name, "disk": f"dsk_of_{name}"} for name in ("files", "boot")], "pinned": pinned}))
    case "point", ("pin" | "unpin"):
        if os.path.exists(here("keeps-nothing")):
            sys.exit(f"error: unrecognized subcommand '{what}'")
        with State() as state:
            state["point"][rest[0]]["on"] = [option("--on")] if what == "pin" else []
    case "disk", "copy":
        with State() as state:
            print(json.dumps({"id": new(state, of=rest[0])}))
    case "network", "create":
        with State() as state:
            print(json.dumps({"id": new(state)}))
    case "machine", "create":
        with State() as state:
            # It has all the disks, may not speak to the outside, and is on a network that there is.
            disks = {"boot": rest[0]} | dict(rest[at + 1].split("=") for at, word in enumerate(rest) if word == "--block")
            of = {name: state["disk"][disk]["of"] for name, disk in disks.items()}
            network = option("--net").removeprefix("eth0=")
            if of != {"boot": "dsk_of_boot", "files": "dsk_of_files"} or option("--point") not in state["point"]:
                sys.exit(f"error: the machine is made of {of} and {option('--point')}")
            if os.path.exists(here("no-room")) and open(here("no-room")).read() == option("--on"):
                sys.exit("error: no worker has room for the machine")
            sends = option("--egress")
            if sends == "eth0=silent" and not os.path.exists(here("knows-silent")):
                sys.exit("error: invalid value 'eth0=silent' for '--egress <NET=RULE>'")
            if sends == "eth0=silent" and os.path.exists(here("old-node")):
                sys.exit("error: the cluster's nodes do not all run a build that can do this yet")
            if sends not in ("eth0=none", "eth0=silent"):
                sys.exit("error: the copy may speak to the outside")
            if network not in ("net_0", *state["network"]):
                sys.exit(f"error: there is no network {network}")
            last = max(ipaddress.ip_address(one["address"]) for one in state["machine"].values())
            if os.path.exists(here("same-again")):
                has = [ipaddress.ip_address(one["address"]) for one in state["machine"].values()]
                last = next(one for one in sorted(has) if one + 1 not in has)
            id = new(state, disks=disks, address=str(last + 1), on=option("--on"), phase="running", network=network, egress={"silent": True} if sends == "eth0=silent" else False)
        if os.path.exists(here("much-memory")) and option("--on") == "worker-1":  # the other worker has to read it first
            time.sleep(float(open(here("much-memory")).read().split()[0]))
        play("create", id, str(last + 1), option("--on")) and sys.exit("error: no copy")
        print(json.dumps({"id": id}))
    case "machine", "egress" if rest == ["--help"]:
        print("      --all\n      --none\n" + "      --silent\n" * os.path.exists(here("knows-silent")) + "      --rule <RULE>")
    case "machine", "egress":
        id, _, how, *_ = rest
        with State() as state:
            was = state["machine"][id].get("egress")
            of = {"--all": True, "--none": False, "--rule": [rule(rest[at + 1]) for at, word in enumerate(rest) if word == "--rule"]}
            state["machine"][id]["egress"] = of[how]
        if was == {"silent": True}:
            play("open", id)
    case "machine", ("pause" | "resume"):
        with State() as state:
            state["machine"][rest[0]]["phase"] = "paused" if what == "pause" else "running"
        play(what, rest[0])
    case "machine", "start":
        is_elsewhere = os.path.exists(here("starts-elsewhere"))
        with State() as state:
            state[kind][rest[0]] |= {"phase": "running", "on": f"worker-{int(is_elsewhere)}"}
        play("start", rest[0], state[kind][rest[0]]["address"], *["elsewhere"] * is_elsewhere)
    case "machine", "stop":
        play("stop", rest[0])
        with State() as state:
            state[kind][rest[0]]["phase"] = "stopped"
    case ("machine" | "disk"), "update":
        with State() as state:
            state[kind][rest[0]]["name"] = option("--name")
    case "machine", "move":
        if os.path.exists(here("no-room")) and open(here("no-room")).read() == option("--to"):
            sys.exit(f"error: {option('--to')} has no room for it")
        play("move", rest[0], option("--to")) and sys.exit("error: it does not move")
        with State() as state:
            state[kind][rest[0]]["on"] = option("--to")
    case _, "remove":
        with State() as state:
            if state[kind].get(rest[0], {}).get("on") and kind == "point":
                sys.exit("error: it is kept on a worker")
            if kind == "disk" and any(rest[0] in one.get("disks", {}).values() for one in state["machine"].values()):
                sys.exit("error: a machine has it")
        play("remove", rest[0]) and sys.exit("error: it is not removed")
        with State() as state:
            gone = state[kind].pop(rest[0]) or sys.exit("error: there is none")
            for disk in gone.get("disks", {}).values() if rest[1:] == ["--disks", "all"] else ():
                state["disk"].pop(disk, None)
    case _, "wait":
        pass
    case _:
        sys.exit(f"error: what is {' '.join(words)}?")
