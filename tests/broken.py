#!/usr/bin/env python3
"""Would the tests notice a mistake?

broken.patch has small ones: in each a rule of the program is wrong or left out.
Below its title stands which test noticed it when we last ran them all, or why
none did. This makes one after the other in a copy of the tree, builds it, and
runs the tests that have to do with that file until one fails, and fails again
when only that is run. The worlds of split.py in which it may have been noticed the
last time come first, for that takes a minute and not half an hour. In the end the same tests run without any mistake: if one
fails then too, what it has noticed says nothing.

    sudo tests/broken.py [--part 1/4] [--new] [--worlds WORLD,WORLD...] [WORDS...]

WORDS: only those that have one of them in their title, where an underscore stands
for a blank. With --new only those below whose title it says that they have not been
run yet. All together take a small machine for a day. With --part several
runs share them, and may go on at the same time: each has its own tree, its own
/var/lib/cleave and its own /sys/fs/bpf. In the end each runs only those worlds that came
first, and the whole tests without any mistake are for somebody else. With --worlds only these of split.py are
run, once, and all that they say is shown.
"""

import argparse, os, re, shutil, subprocess, sys, tempfile, time

TREE = os.path.dirname(os.path.dirname(os.path.realpath(__file__)))
PROGRAM = "target/x86_64-unknown-linux-musl/release/cleave"
# Those worlds of the split in which somebody comes from outside.
DIRECT = re.findall(r"^(?:def )?world_(direct\w*)", open(f"{TREE}/tests/split.py").read(), re.M)
# Those in which a machine starts again, less those in which somebody is killed.
REPLACE = re.findall(r"^(?:def )?world_(replace\w*)", open(f"{TREE}/tests/split.py").read(), re.M)
TESTS = {
    "unit": ["timeout", "600", "cargo", "test", "--release"],
    "valve": ["timeout", "200", "tests/valve.py", "60", "--seed", "7", "--program", PROGRAM],
    "split": ["timeout", "5400", "tests/split.py", PROGRAM],
    "direct": ["timeout", "1800", "tests/split.py", PROGRAM, *DIRECT],
    "replace": ["timeout", "3000", "tests/split.py", PROGRAM, *REPLACE],
}
PLACES = [("tmpfs", "/var/lib/cleave"), ("bpf", "/sys/fs/bpf")]
WHICH = {
    "src/sockets.rs": ["unit", "split"],
    "src/clients.rs": ["unit", "split"],
    "src/split.rs": ["split"],
    "src/split/may.rs": ["split"],
    "src/split/cross.rs": ["split"],
    "src/split/after.rs": ["split"],
    "src/split/lead.rs": ["split"],
    "src/split/state.rs": ["split"],
    "src/split/tend.rs": ["split"],
    "src/split/end.rs": ["split"],
    "src/replace.rs": ["replace"],
    "src/held.rs": ["split"],
    "src/netlink.rs": ["split"],
    "src/main.rs": ["split"],
    "src/valve.rs": ["valve", "split"],
    "bpf/valve.bpf.c": ["valve", "split"],
    "src/cut.rs": ["split"],
    "src/vx.rs": ["split"],
    "src/valve/ways.rs": ["split"],
    "src/pins.rs": ["valve", "split"],
    "src/edge.rs": ["direct", "replace"],
    "bpf/edge.bpf.c": ["direct", "replace"],
    "src/far.rs": ["split"],
    "bpf/far.bpf.c": ["direct", "split"],
    "bpf/segment.h": ["valve", "split"],
}



def parts_of(source):
    """What stands in it under each name that is defined at its beginning, and which of these names it uses."""
    texts = {}
    for text in re.split(r"(?m)^(?=(?:def|class|for) |[A-Za-z_][\w, ]* = )", source):
        for name in re.findall(r"^(?:def |class )(\w+)", text) or re.findall(r"\w+", text.split(" = ")[0])[:9]:
            texts[name] = texts.get(name, "") + text
    return texts, {name: {word for word in set(re.findall(r"\w+", text)) if word in texts and word != name} for name, text in texts.items()}


TEXTS, USES = parts_of(open(f"{TREE}/tests/split.py").read())


def likely(patch, most=12):
    """The world in which it was noticed, or those that say these words, if they are not too many."""
    words = re.search(r"\n# noticed by (?:split|direct|replace)(?: in (\w+))?: (?:BAD *)?(.*)", patch)
    if not words:
        return []
    if world := words[1] or (re.findall(r"^(\w+) ended with", words[2]) or [None])[0]:
        return [world]
    words = words[2].split(": ")[0].split("{")[0]
    found = {name for name, text in TEXTS.items() if len(words) > 9 and words in text}
    while more := {name for name, uses in USES.items() if uses & found and not name.startswith("world_")} - found:
        found |= more
    worlds = {name[6:] for name in {name for name, uses in USES.items() if uses & found} | found if name.startswith("world_")}
    return sorted(worlds) if len(worlds) <= most else []


arguments = argparse.ArgumentParser()
arguments.add_argument("words", nargs="*")
arguments.add_argument("--part", default="1/1")
arguments.add_argument("--new", action="store_true")
arguments.add_argument("--worlds", type=lambda all: all.split(","), default=[])
arguments = arguments.parse_args()
part, parts = map(int, arguments.part.split("/"))


def run(*words, **more):
    return subprocess.run(words, capture_output=True, text=True, errors="replace", env=os.environ | {"ONCE": "1", "FIRST": "1"}, **more)


def fails(test, tree):
    # What a mistake has left in the lists of the kernel is not there for the next one.
    for kind, where in PLACES:
        subprocess.run(["umount", "--lazy", where], check=True)
        subprocess.run(["mount", "-t", kind, "none", where], check=True)
    if arguments.worlds:
        done = run("tests/split.py", PROGRAM, *arguments.worlds, cwd=tree)
        print(done.stdout + done.stderr)
        return f": ended with {done.returncode}" if done.returncode else None
    done = run(*TESTS[test], cwd=tree)
    if done.returncode == 0:
        return None
    # What fails only once, with a hundred worlds at a time on a small machine, says nothing of a mistake.
    if worlds := re.findall(r"^BAD  ([a-z_]+) ended with", done.stdout, re.M):
        again = (run("timeout", "600", "tests/split.py", PROGRAM, *worlds[:8], cwd=tree) for _ in range(3))
        done = next((one for one in again if one.returncode), None)
        if not done:
            return None
    world = re.search(r"^BAD  ([a-z_]+) ended with", done.stdout, re.M)
    world = f" in {world[1]}: " if world else ": "
    lines = [line for line in (done.stdout + done.stderr).splitlines() if line.strip()]
    said = [line for line in lines if re.match("BAD|test .*FAILED|.*panicked|(?!ok ).*wrong", line)]
    if said:
        return world + re.sub(r"^BAD *", "", said[0])[:200]
    if done.returncode in (124, 137):
        return world + "does not end by itself"
    return f"{world}ended with {done.returncode}: {(lines or ['without a word'])[-1].strip()[:180]}"


blocks = re.split(r"(?<=\n\n)(?=# )", open(f"{TREE}/tests/broken.patch").read())
mistakes = [(block.splitlines()[0][2:], block) for block in blocks if block.startswith("# ")]
mistakes = [one for one in mistakes if not arguments.words or any(word.replace("_", " ") in one[0] for word in arguments.words)]
mistakes = [one for one in mistakes if not arguments.new or one[1].splitlines()[1] == "# not run yet"]
mistakes.sort(key=lambda one: bool(likely(one[1])))  # those that take long first, so that each part has as many of them

os.makedirs("/var/lib/cleave", exist_ok=True)
os.unshare(os.CLONE_NEWNS)
subprocess.run(["mount", "--make-rprivate", "/"], check=True)
for kind, where in PLACES:
    subprocess.run(["mount", "-t", kind, "none", where], check=True)
with tempfile.TemporaryDirectory(prefix="cleave-broken.") as place:
    tree = shutil.copytree(TREE, f"{place}/tree", ignore=shutil.ignore_patterns(".git"), symlinks=True)
    noticed, wrong, used = 0, 0, {}
    for title, patch in mistakes[part - 1 :: parts]:
        begun = time.monotonic()
        changed = re.findall(r"^\+\+\+ b/(\S+)", patch, re.M)
        whole = {path: open(f"{tree}/{path}").read() for path in changed}
        done = run("patch", "-p1", "--forward", "--fuzz=0", cwd=tree, input=patch)
        built = done if done.returncode else run("cargo", "build", "--release", cwd=tree)
        if built.returncode:
            wrong += 1
            print(f"{title}\n    does not {'build' if built is not done else 'fit'}:\n{built.stdout[-500:]}{built.stderr[-2000:]}", flush=True)
        else:
            tests = dict.fromkeys(test for path in changed for test in WHICH[path])
            said = None
            if worlds := [] if arguments.worlds else likely(patch):
                TESTS["likely"] = ["timeout", "900", "tests/split.py", PROGRAM, *worlds]
                said, test = fails("likely", tree), "split"
                used.setdefault("likely", set()).update(worlds)
            for test in () if said else tests:
                used[test] = True
                if said := fails(test, tree):
                    break
            noticed += said is not None
            wrong += said is None and "\n# noticed by nobody" not in patch
            print(f"{title}\n    " + (f"noticed by {test}{said}" if said else "nobody notices") + f" ({time.monotonic() - begun:.0f} s)", flush=True)
        for path, text in whole.items():
            with open(f"{tree}/{path}", "w") as file:
                file.write(text)
    assert run("cargo", "build", "--release", cwd=tree).returncode == 0
    TESTS["likely"] = ["timeout", "1500", "tests/split.py", PROGRAM, *sorted(used.pop("likely", ()))]
    for test in [*(used if parts == 1 else ()), *(["likely"] if len(TESTS["likely"]) > 4 else [])]:
        said = fails(test, tree)
        wrong += said is not None
        print(f"without a mistake {test} " + (f"fails too{said}" if said else "is well"), flush=True)
    print(f"{noticed} of {len(mistakes[part - 1 :: parts])} noticed")
sys.exit(wrong > 0)
