#!/usr/bin/env python3
"""Plays `vx`, for the tests that take a whole command through its steps without Virtax.

Machines, disks, points and networks are names in a file. What happens to a machine is the test's: it is
called with `play`, what is asked, and of whom.

Files in $PLAY disturb it. With `outage` every call fails; with `fail-KIND-WHAT` the next `vx KIND WHAT` does,
and with `slow-KIND-WHAT` it takes as many seconds longer as the file says. With `late-KIND-WHAT` it is done after
as many seconds, whatever becomes of the one who asked for it, who is not told.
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


SHORT = {"machine": "mch", "disk": "dsk", "point": "pnt", "network": "net"}


with open(here("calls"), "a") as calls:
    print(f"{time.time():.3f}", " ".join(words)[:200].replace("\n", " "), file=calls)
if os.path.exists(here("outage")):
    sys.exit("error: the cluster does not answer")
if os.path.exists(here(f"fail-{kind}-{what}")):
    os.unlink(here(f"fail-{kind}-{what}"))
    sys.exit("error: it fails, as the test wants it to")
if os.path.exists(here(f"slow-{kind}-{what}")):
    seconds = float(open(here(f"slow-{kind}-{what}")).read())
    os.unlink(here(f"slow-{kind}-{what}"))
    time.sleep(seconds)

if os.path.exists(here(f"late-{kind}-{what}")):
    seconds = float(open(here(f"late-{kind}-{what}")).read())
    os.unlink(here(f"late-{kind}-{what}"))
    if os.fork():
        time.sleep(60)
        sys.exit("error: the cluster does not answer")
    os.setsid()
    time.sleep(seconds)

match kind, what:
    case _, "list":
        with State() as state:
            print(json.dumps({f"{kind}s": [{"id": id, **one} for id, one in state[kind].items()]}))
    case "node", "get":
        print(json.dumps({"kind": "worker"}))
    case "machine", "get":
        with State() as state:
            one = state["machine"].get(rest[0]) or sys.exit("error: there is no such machine")
        net = {"kind": "net", "name": "eth0", "network": "net_0", "address": one["address"]}
        print(json.dumps({"id": rest[0], **one, "shape": {"devices": [net]}}))
    case "machine", "exec":
        at = rest.index("--")
        id = next(word for word in rest[:at] if word.startswith("mch_"))
        with State() as state:
            if state["machine"].get(id, {}).get("phase") != "running":
                sys.exit("error: the machine does not run")
        given = here(f"input-{os.getpid()}") if "--input" in rest[:at] else "/dev/null"
        if "--input" in rest[:at]:
            with open(given, "wb") as file:
                file.write(sys.stdin.buffer.read())
        ended = play("exec", id, *rest[at + 1 :], env=os.environ | {"PLAY_INPUT": given})
        if given != "/dev/null":
            os.unlink(given)
        sys.exit(ended)
    case "machine", "capture":
        play("capture", rest[0]) and sys.exit("error: no capture")
        with State() as state:
            print(json.dumps({"id": new(state, "point")}))
    case "point", "get":
        print(json.dumps({"id": rest[0], "disks": [{"name": "boot", "disk": "dsk_frozen"}]}))
    case ("disk", "copy") | ("network", "create"):
        with State() as state:
            print(json.dumps({"id": new(state)}))
    case "machine", "create":
        with State() as state:
            last = max(ipaddress.ip_address(one["address"]) for one in state["machine"].values())
            id = new(state, address=str(last + 1), on=option("--on"), phase="running")
        play("create", id, str(last + 1)) and sys.exit("error: no copy")
        print(json.dumps({"id": id}))
    case "machine", "stop":
        with State() as state:
            state[kind][rest[0]]["phase"] = "stopped"
    case ("machine" | "disk"), "update":
        with State() as state:
            state[kind][rest[0]]["name"] = option("--name")
    case "machine", "move":
        with State() as state:
            state[kind][rest[0]]["on"] = option("--to")
    case _, "remove":
        play("remove", rest[0]) and sys.exit("error: it is not removed")
        with State() as state:
            state[kind].pop(rest[0]) or sys.exit("error: there is none")
    case _, "wait":
        pass
    case _:
        sys.exit(f"error: what is {' '.join(words)}?")
