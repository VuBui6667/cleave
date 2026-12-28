#!/usr/bin/env python3
"""Would the tests notice a mistake?

broken.patch has small ones: in each a rule of the program is wrong or left out.
Below its title stands which test noticed it when we last ran them all, or why
none did. This makes one after the other in a copy of the tree, builds it, and
runs the tests that have to do with that file until one fails. In the end the
same tests run without any mistake: if one fails then too, what it has noticed
says nothing.

    sudo tests/broken.py [--part 1/4] [--new] [WORDS...]

WORDS: only those that have one of them in their title. With --new only those
below whose title it says that they have not been run yet. All together take a
processor for some three hours. With --part several runs share them, and may go
on at the same time: each has its own tree, its own /var/lib/cleave and its own
/sys/fs/bpf.
"""

import argparse, os, re, shutil, subprocess, sys, tempfile, time

TREE = os.path.dirname(os.path.dirname(os.path.realpath(__file__)))
PROGRAM = "target/x86_64-unknown-linux-musl/release/cleave"
# Those worlds of the split in which somebody comes from outside.
DIRECT = re.findall(r"^def world_(direct\w*)", open(f"{TREE}/tests/split.py").read(), re.M)
# Those in which a machine starts again, less those in which somebody is killed.
REPLACE = re.findall(r"^def world_(replace\w*)", open(f"{TREE}/tests/split.py").read(), re.M)
TESTS = {
    "unit": ["timeout", "600", "cargo", "test", "--release"],
    "halves": ["timeout", "120", "tests/halves.sh", PROGRAM],
    "backend": ["timeout", "120", "tests/backend.sh", PROGRAM],
    "valve": ["timeout", "200", "tests/valve.py", "60", "--seed", "7", "--program", PROGRAM],
    "lift": ["timeout", "240", "tests/lift.sh", PROGRAM],
    "off": ["timeout", "400", "tests/off.sh", PROGRAM],
    "split": ["timeout", "700", "tests/split.py", PROGRAM],
    "direct": ["timeout", "400", "tests/split.py", PROGRAM, *DIRECT],
    "replace": ["timeout", "600", "tests/split.py", PROGRAM, *REPLACE],
}
PLACES = [("tmpfs", "/var/lib/cleave"), ("bpf", "/sys/fs/bpf")]
WHICH = {
    "src/protocol.rs": ["unit", "halves"],
    "src/half.rs": ["unit", "halves", "off"],
    "src/half/joined.rs": ["halves", "off"],
    "src/part.rs": ["off"],
    "src/relay.rs": ["unit", "off"],
    "src/sockets.rs": ["unit", "off", "split"],
    "src/clients.rs": ["unit", "split"],
    "src/split.rs": ["split"],
    "src/replace.rs": ["replace"],
    "src/held.rs": ["lift", "split"],
    "src/netlink.rs": ["halves", "off"],
    "src/main.rs": ["halves"],
    "src/container.rs": ["halves", "off"],
    "src/off.rs": ["unit", "off"],
    "src/backend.rs": ["unit", "backend", "lift"],
    "src/lift.rs": ["lift"],
    "src/valve.rs": ["valve", "lift", "split"],
    "bpf/valve.bpf.c": ["valve", "split"],
    "src/cut.rs": ["lift", "off", "split"],
    "src/vx.rs": ["lift", "off", "split"],
    "src/valve/ways.rs": ["split"],
    "src/pins.rs": ["valve", "lift", "split"],
    "src/edge.rs": ["direct"],
    "bpf/edge.bpf.c": ["direct"],
    "src/far.rs": ["split"],
    "bpf/far.bpf.c": ["direct", "split"],
    "bpf/segment.h": ["valve", "split"],
}

arguments = argparse.ArgumentParser()
arguments.add_argument("words", nargs="*")
arguments.add_argument("--part", default="1/1")
arguments.add_argument("--new", action="store_true")
arguments = arguments.parse_args()
part, parts = map(int, arguments.part.split("/"))


def run(*words, **more):
    return subprocess.run(words, capture_output=True, text=True, errors="replace", **more)


def fails(test, tree):
    # What a mistake has left in the lists of the kernel is not there for the next one.
    for kind, where in PLACES:
        subprocess.run(["umount", "--lazy", where], check=True)
        subprocess.run(["mount", "-t", kind, "none", where], check=True)
    done = run(*TESTS[test], cwd=tree)
    if done.returncode == 0:
        return None
    lines = [line for line in (done.stdout + done.stderr).splitlines() if line.strip()]
    said = [line for line in lines if re.match("BAD|test .*FAILED|.*panicked|(?!ok ).*wrong", line)]
    if said:
        return re.sub(r"^BAD *", "", said[0])[:200]
    if done.returncode in (124, 137):
        return "does not end by itself"
    return f"ended with {done.returncode}: {(lines or ['without a word'])[-1].strip()[:180]}"


blocks = re.split(r"(?<=\n\n)(?=# )", open(f"{TREE}/tests/broken.patch").read())
mistakes = [(block.splitlines()[0][2:], block) for block in blocks if block.startswith("# ")]
mistakes = [one for one in mistakes if not arguments.words or any(word in one[0] for word in arguments.words)]
mistakes = [one for one in mistakes if not arguments.new or one[1].splitlines()[1] == "# not run yet"]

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
            for test in tests:
                used[test] = True
                if said := fails(test, tree):
                    break
            noticed += said is not None
            wrong += said is None and "\n# noticed by nobody" not in patch
            print(f"{title}\n    " + (f"noticed by {test}: {said}" if said else "nobody notices") + f" ({time.monotonic() - begun:.0f} s)", flush=True)
        for path, text in whole.items():
            with open(f"{tree}/{path}", "w") as file:
                file.write(text)
    assert run("cargo", "build", "--release", cwd=tree).returncode == 0
    for test in used:
        said = fails(test, tree)
        wrong += said is not None
        print(f"without a mistake {test} " + (f"fails too: {said}" if said else "is well"), flush=True)
    print(f"{noticed} of {len(mistakes[part - 1 :: parts])} noticed")
sys.exit(wrong > 0)
