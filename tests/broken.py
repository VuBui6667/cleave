#!/usr/bin/env python3
"""Would the tests notice a mistake?

broken.patch has small ones: in each a rule of the program is wrong or left out.
Below its title stands which test noticed it when we last ran them all, or why
none did. This makes one after the other in a copy of the tree, builds it, and
runs the tests that have to do with that file until one fails, and fails again
when only that is run. In the end the same tests run without any mistake: if one
fails then too, what it has noticed says nothing.

    sudo tests/broken.py [--part 1/4] [--new] [--worlds WORLD,WORLD...] [WORDS...]

WORDS: only those that have one of them in their title, where an underscore stands
for a blank. With --new only those below whose title it says that they have not been
run yet. All together take a small machine for some two days. With --part several
runs share them, and may go on at the same time: each has its own tree, its own
/var/lib/cleave and its own /sys/fs/bpf. With --worlds only these of split.py are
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
    "split": ["timeout", "2400", "tests/split.py", PROGRAM],
    "direct": ["timeout", "900", "tests/split.py", PROGRAM, *DIRECT],
    "replace": ["timeout", "1500", "tests/split.py", PROGRAM, *REPLACE],
}
# Here each of them is tried with those tests first that have to do with it.
LIKELY = {
    "Whoever begins while the copy is told of the ways gets none": [
        "told_too_slowly",
        "told_slowly",
        "replace_rush",
        "nobody_asks",
        "copy_dies",
        "elsewhere",
        "cannot_move"
    ],
    "A copy that has moved is sent there again": [
        "elsewhere",
        "comes_back",
        "cannot_move",
        "there_no_room",
        "direct",
        "copy_dies"
    ],
    "A copy that finds no room undoes the end of the split": [
        "copy_dies",
        "elsewhere",
        "cannot_move"
    ],
    "The ways are told anew when somebody has come by one already": [
        "elsewhere",
        "just_come",
        "half_over",
        "half_over_silent",
        "comes_waiting",
        "served_first"
    ],
    "The copy moves before it has answered those whom it was given": [
        "served_first",
        "elsewhere",
        "cannot_move",
        "nobody_asks"
    ],
    "The copy waits for those who want nothing before it moves": [
        "nobody_asks",
        "replace",
        "replace_nobody",
        "idle_too",
        "replace_nobody_writes",
        "replace_keeps_unseen",
        "replace_keeps_not_free"
    ],
    "The copy never moves if nobody wants anything of it": [
        "elsewhere",
        "cannot_move",
        "served_first",
        "nobody_asks"
    ],
    "The copy may never speak to the outside": [
        "whole",
        "refused",
        "keeper",
        "copy_dies",
        "said_again",
        "gone",
        "told_twice",
        "together_meanwhile",
        "full",
        "rests",
        "starts_again"
    ],
    "What was decided at the edge is decided again": [
        "direct_beside",
        "direct",
        "direct_again",
        "direct_believed"
    ],
    "It is not said that somebody was not seen to come": [
        "replace_comes_unheard",
        "replace_keeps_unseen",
        "replace_ends_unheard",
        "replace_unheard",
        "nobody_asks",
        "replace",
        "replace_nobody",
        "idle_too",
        "replace_nobody_writes",
        "replace_keeps_not_free"
    ],
    "By the original's worker new ones still come to it": [
        "replace_inner",
        "replace_keeps_led",
        "replace_alone",
        "replace",
        "replace_ends",
        "replace_nobody",
        "replace_late",
        "replace_ready",
        "replace_fails",
        "replace_waits",
        "replace_meanwhile",
        "replace_lost",
        "replace_given_up"
    ],
    "The edge is told of somebody who has gone already, and leads the next one by his port to the copy": [
        "replace_same_port",
        "replace_same_port_beside",
        "replace_ready"
    ],
    "The copy does not say what its server has begun while the machine was copied": [
        "replace_begins_first",
        "replace_keeps",
        "replace_keeps_waits",
        "replace_keeps_waits_lost",
        "replace_keeps_begins",
        "replace_keeps_begins_elsewhere",
        "begins"
    ],
    "A copy that has started again before it had left the worker is led to and moved all the same": [
        "replace_dark_both",
        "replace_alone",
        "replace_dark"
    ],
    "A copy stays silent behind its fence": [
        "whole",
        "nobody_decides",
        "finish_killed",
        "replace_keeps",
        "replace_works",
        "replace_keeps_nobody_decides",
        "replace_keeps_undone",
        "replace_works_alone",
        "replace_keeps_begins_double"
    ],
    "It does not matter if the ports of what goes along cannot be kept free": [
        "nobody_asks",
        "replace",
        "replace_nobody",
        "idle_too",
        "replace_nobody_writes",
        "replace_keeps_unseen",
        "replace_keeps_not_free"
    ],
    "A server to which nobody is connected may write files": [
        "nobody_asks",
        "replace",
        "replace_nobody",
        "idle_too",
        "replace_nobody_writes",
        "replace_keeps_unseen",
        "replace_keeps_not_free"
    ],
    "What the copy has begun by the port of another one goes on": [
        "replace_keeps_begins_double",
        "nobody_decides",
        "finish_killed",
        "replace_keeps",
        "replace_works",
        "replace_keeps_nobody_decides",
        "replace_keeps_undone",
        "replace_works_alone"
    ],
    "An older copy does not learn that there is another one since": [
        "replace_over",
        "replace_over_same_port",
        "replace_over_undone",
        "replace_over_at_once",
        "replace_over_leaves",
        "replace_over_gone_started",
        "replace_over_dark",
        "replace_works",
        "replace_works_alone",
        "replace_keeps_unseen",
        "replace_over_ends",
        "replace_over_ends_between",
        "replace_over_fails",
        "replace_over_kept_free"
    ],
    "An older copy says at the edge that the original is there": [
        "replace_over",
        "replace_over_same_port",
        "replace_over_undone",
        "replace_over_at_once",
        "replace_over_leaves",
        "replace_over_gone_started",
        "replace_over_dark",
        "replace_works",
        "replace_works_alone",
        "replace_keeps_unseen",
        "replace_over_ends",
        "replace_over_ends_between",
        "replace_over_fails",
        "replace_over_kept_free"
    ],
    "The same command goes on with the first copy, and not with the last": [
        "replace_over",
        "replace_over_same_port",
        "replace_over_undone",
        "replace_over_at_once",
        "replace_over_leaves",
        "replace_over_gone_started",
        "replace_over_dark",
        "replace_works",
        "replace_works_alone",
        "replace_keeps_unseen",
        "replace_over_ends",
        "replace_over_ends_between",
        "replace_over_fails",
        "replace_over_kept_free"
    ],
    "Whoever replaces it once more as soon as it serves hears that somebody is at it": [
        "replace_hangs_up",
        "replace_rush",
        "replace_busy",
        "replace_works",
        "replace_works_alone",
        "replace_returns_not",
        "replace_keeps_waits",
        "replace_keeps_waits_lost",
        "replace_keeps_unseen",
        "replace_waits",
        "replace_beside",
        "replace_dark",
        "replace_keeps_dark",
        "replace_keeps_dark_started",
        "replace_inner_late",
        "replace_over_dark"
    ],
    "An older copy gets whoever comes if the original is not there when somebody settles it": [
        "replace_over",
        "replace_over_same_port",
        "replace_over_undone",
        "replace_over_at_once",
        "replace_over_leaves",
        "replace_over_gone_started",
        "replace_over_dark",
        "replace_works",
        "replace_works_alone",
        "replace_keeps_unseen",
        "replace_over_ends",
        "replace_over_ends_between",
        "replace_over_fails",
        "replace_over_kept_free"
    ],
    "Whoever removes a copy that is gone already says at the edge that nobody is for it": [
        "replace_over_clears",
        "replace_over_gone"
    ],
    "A machine is not started again before the copy that is being removed has gone from it": [
        "replace_over_clears",
        "replace_over_gone"
    ],
    "Whoever is led to a copy is led to a public port that the ingress node does not know yet": [
        "replace_unheard",
        "replace_known_late",
        "replace_known_otherwise"
    ],
    "Somebody who is asked something loses his connection if he does not answer nine times": [
        "replace_known_late",
        "replace_known_otherwise",
        "replace_out_of_reach"
    ],
    "Whoever has been asked something shares his port with nobody any more, and no server can listen there again": [
        "starts_again",
        "replace_same_port",
        "replace_waits",
        "replace_known_late",
        "replace_known_otherwise",
        "replace_out_of_reach"
    ],
    "A copy breaks off what it has begun where nobody knows yet where it is": [
        "astray",
        "replace_keeps_begins_elsewhere",
        "replace_works",
        "replace_works_alone",
        "there_early",
        "whole_beside"
    ],
    "The clients of a copy do not hear either that it does not know them": [
        "stray",
        "stray_elsewhere",
        "replace_works",
        "replace_works_alone",
        "there_early",
        "replace_keeps_begins_elsewhere",
        "whole_beside",
        "astray"
    ],
    "Whoever clears away what is in the machine looks only once whether it starts again, and that too late": [
        "astray",
        "replace_works",
        "replace_over_clears",
        "replace_over_gone_between",
        "replace_over_gone_started"
    ],
    "An original that has been stopped by a late order is not started once more": [
        "replace_over_gone_between",
        "replace_stopped_late",
        "replace_stopped_later"
    ],
    "An original that is started once more is not given what is new": [
        "replace_over_gone_between",
        "replace_stopped_late",
        "replace_stopped_later"
    ],
    "Whoever comes is the original's if there is no room, though everybody goes to the copy": [
        "nobody_asks",
        "cannot_move",
        "replace_meanwhile_here",
        "moves_later",
        "replace_full",
        "replace_pretends"
    ],
    "Whoever says that he was decided at the edge is believed while everybody goes to the copy": [
        "nobody_asks",
        "cannot_move",
        "replace_meanwhile_here",
        "moves_later",
        "replace_full",
        "replace_pretends"
    ],
    "A copy for which there was no room is never moved": [
        "moves_later",
        "cannot_move",
        "nobody_asks",
        "replace_meanwhile_here",
        "replace_full",
        "replace_pretends"
    ],
    "Nobody is told that the copy is still on the original's worker": [
        "moves_later",
        "cannot_move",
        "nobody_asks",
        "replace_meanwhile_here",
        "replace_full",
        "replace_pretends"
    ],
    "The copy gets a port only once it has everybody, and nobody tries again": [
        "nobody_asks",
        "cannot_move",
        "replace_meanwhile_here",
        "moves_later",
        "replace_full",
        "replace_pretends"
    ],
    "The copy waits though nobody has asked it anything": [
        "nobody_asks",
        "replace_full",
        "replace_pretends"
    ],
    "The copy moves as soon as it could have been asked, though it has been and has not answered": [
        "nobody_asks",
        "replace_full",
        "replace_pretends"
    ],
    "What a copy on another worker says before it is given anybody is heard": [
        "there_early",
        "there_not_reached",
        "there_much",
        "replace",
        "replace_keeps",
        "replace_works",
        "replace_busy"
    ],
    "A copy that was made on another worker is given somebody, and never speaks by its own address": [
        "there_early",
        "there_much",
        "replace",
        "replace_works",
        "replace_works_alone",
        "replace_keeps_begins_elsewhere"
    ],
    "It is not asked whether a copy on another worker is reached": [
        "there_not_reached",
        "there_early"
    ],
    "The answer of a copy that is asked whether it is reached does not get out of it": [
        "there_early",
        "there_not_reached",
        "there_much"
    ],
    "Nobody tells a copy on another worker by which ways it is reached": [
        "there_early",
        "there_much",
        "replace",
        "replace_inner",
        "replace_keeps_elsewhere"
    ],
    "A copy that was made on another worker is told to go there": [
        "there_early",
        "there_much",
        "replace"
    ],
    "Whoever was to lead those from outside is given up, and what he has brought stays there": [
        "there_too_late",
        "there_not_reached",
        "replace_half_brought",
        "direct_too_late"
    ],
    "What the other worker was to keep is not given up before it is removed": [
        "there_early",
        "there_much",
        "there_too_late",
        "replace"
    ],
    "With much memory nobody tries how long a copy takes on the other worker": [
        "there_much",
        "there_much_slowly"
    ],
    "The copy that has shown how long one takes is not removed": [
        "there_much",
        "there_much_slowly"
    ],
    "An original that leaves may still begin something by the port that an older copy has": [
        "replace_over_same_port",
        "replace_over_silent",
        "replace_over_silent_known"
    ],
    "Whoever replaces it once more just when the first copy goes hears that this is not settled": [
        "replace_over_at_once",
        "replace_over_leaves"
    ],
    "What was brought to the other worker for nothing is kept there": [
        "there_no_room",
        "there_much_slowly",
        "there_too_much"
    ],
    "With ever so much memory too the copy is to be made on the other worker": [
        "there_no_room",
        "there_much_slowly",
        "there_too_much"
    ],
    "An original breaks off what a copy still has, where no valve has looked": [
        "replace_keeps_dark",
        "replace_keeps_dark_started"
    ],
    "The valve does not say that what the original begins is nobody else's": [
        "replace_keeps_ends_waiting"
    ]
}
PLACES = [("tmpfs", "/var/lib/cleave"), ("bpf", "/sys/fs/bpf")]
WHICH = {
    "src/sockets.rs": ["unit", "split"],
    "src/clients.rs": ["unit", "split"],
    "src/split.rs": ["split"],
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

arguments = argparse.ArgumentParser()
arguments.add_argument("words", nargs="*")
arguments.add_argument("--part", default="1/1")
arguments.add_argument("--new", action="store_true")
arguments.add_argument("--worlds", type=lambda all: all.split(","), default=[])
arguments = arguments.parse_args()
part, parts = map(int, arguments.part.split("/"))


def run(*words, **more):
    return subprocess.run(words, capture_output=True, text=True, errors="replace", env=os.environ | {"ONCE": "1"}, **more)


def fails(test, tree):
    # What a mistake has left in the lists of the kernel is not there for the next one.
    for kind, where in PLACES:
        subprocess.run(["umount", "--lazy", where], check=True)
        subprocess.run(["mount", "-t", kind, "none", where], check=True)
    if arguments.worlds:
        done = run("tests/split.py", PROGRAM, *arguments.worlds, cwd=tree)
        print(done.stdout + done.stderr)
        return f"ended with {done.returncode}" if done.returncode else None
    done = run(*TESTS[test], cwd=tree)
    if done.returncode == 0:
        return None
    # What fails only once, with a hundred worlds at a time on a small machine, says nothing of a mistake.
    if worlds := re.findall(r"^BAD  ([a-z_]+) ended with", done.stdout, re.M):
        again = (run("timeout", "600", "tests/split.py", PROGRAM, *worlds[:8], cwd=tree) for _ in range(3))
        done = next((one for one in again if one.returncode), None)
        if not done:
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
mistakes = [one for one in mistakes if not arguments.words or any(word.replace("_", " ") in one[0] for word in arguments.words)]
mistakes = [one for one in mistakes if not arguments.new or one[1].splitlines()[1] == "# not run yet"]

os.makedirs("/var/lib/cleave", exist_ok=True)
os.unshare(os.CLONE_NEWNS)
subprocess.run(["mount", "--make-rprivate", "/"], check=True)
for kind, where in PLACES:
    subprocess.run(["mount", "-t", kind, "none", where], check=True)
with tempfile.TemporaryDirectory(prefix="cleave-broken.") as place:
    tree = shutil.copytree(TREE, f"{place}/tree", ignore=shutil.ignore_patterns(".git"), symlinks=True)
    noticed, wrong, used, tried = 0, 0, {}, {}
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
            tests = ["split"]
            TESTS["split"] = ["timeout", "1500", "tests/split.py", PROGRAM, *LIKELY[title]]
            tried.update(dict.fromkeys(LIKELY[title]))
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
    TESTS["split"] = ["timeout", "2400", "tests/split.py", PROGRAM, *tried]
    for test in used:
        said = fails(test, tree)
        wrong += said is not None
        print(f"without a mistake {test} " + (f"fails too: {said}" if said else "is well"), flush=True)
    print(f"{noticed} of {len(mistakes[part - 1 :: parts])} noticed")
sys.exit(wrong > 0)
