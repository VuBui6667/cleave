#!/usr/bin/env python3
"""Whether README.md and docs/replace.md say what the logs say: lab/says.py

It counts what came of the trials with release 0.2.1 in docs/trials/*-release-0.2.1*.log, and of the mistakes
in tests/broken.patch, puts the numbers into the sentences below, and looks for each of these in the documents. It ends
with 1 if one is not there, or if a trial was not right. With --say it only prints the numbers.
"""
import glob, math, os, re, sys

TOP = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
SAYS = {
    "README.md": [
        "While {CLIENTS} clients had {ROWS} rows written, the server before their database got {VERSIONS} new versions, and Cleave was killed {KILLED} times",
        "the one with the original lost its power {D_DEATHS} times",
        "With `cleave replace`, {P_N} times",
        "is committed {AFTER} s after the new version serves",
        "Nobody waited longer than {P_WAIT_MOST} s",
        "{P_CAME} came, and nobody was refused",
        "{P_REFUSED} of {P_CAME_WITHOUT} were refused",
        "for {MINUTES} minutes, {VERSIONS} in all",
        "In {KILLED} of {ROUNDS} rounds",
        "{ROWS} rows were written by {CLIENTS} clients",
        "Nobody waited longer than {WAIT_OTHERS} s, except where",
        "the longest wait was {LONGEST_MOST} s",
        "we ended the one with the original {D_DEATHS} times",
        "{D_ROWS} rows were written meanwhile by {D_CLIENTS} clients",
        "{OTHERS_CAME} came, and nobody was refused",
        "{OTHERS_REFUSED} of {OTHERS_CAME_WITHOUT} were refused",
        "makes {MISTAKES} small ones in the program, one at a time: {NOTICED} were noticed, and of the other {NOT}",
    ],
    "tests/README.md": [
        "makes {MISTAKES} small mistakes in the program",
        "{NOTICED} were noticed. Of the other {NOT} it says why not",
    ],
    "docs/replace.md": [
        "| they were held for | {M_HELD} | {S_HELD} | {R_HELD} | {P_HELD} |",
        "| the longest that one of them waited | {M_WAIT} | {S_WAIT} | {R_WAIT} | {P_WAIT} |",
        "| the new version serves after | {M_UP} | {S_UP} | {R_UP} | {P_UP} |",
        "| the longest that one of these waited | {M_COMER} | {S_COMER} | {R_COMER} | {P_COMER} |",
        "| the new version serves after | {M_UP_WITHOUT} | {S_UP_WITHOUT} | {R_UP_WITHOUT} | {P_UP_WITHOUT} |",
        "| rounds, in each a new version unless Cleave was killed too early | {ROUNDS} |",
        "| in so many something was killed | {KILLED} |",
        "| new versions that came | {VERSIONS} |",
        "| clients | {CLIENTS} |",
        "| rows that somebody was told of, and that are there once | {ROWS} |",
        "| the longest that one of them waited | {WAIT_OTHERS} s |",
        "were held, and only the kernel was left to give them back after 11 s | {LONGEST_MOST} s |",
        "| times that a client went on with a copy | {MOVED}, held for {LONG_HELD} |",
        "| processes of the database that did the work | {PROCESSES} |",
        "| {M_REFUSED} of {M_CAME_WITHOUT} were refused | {S_REFUSED} of {S_CAME_WITHOUT} were refused | {R_REFUSED} of {R_CAME_WITHOUT} were refused | {P_REFUSED} of {P_CAME_WITHOUT} were refused |",
        "| {M_CAME}, nobody was refused | {S_CAME}, nobody was refused | {R_CAME}, nobody was refused | {P_CAME}, nobody was refused |",
        "| all there, and each once | {P_ROWS_WITHOUT} |",
        "{AFTER} s after the new version served",
        "The longest that one of them waited was {P_WAIT} | were all cut off |",
        "| the new version serves after | {P_UP} | {P_UP_WITHOUT} |",
        "| times that the server lost its power | {D_DEATHS} |",
        "| when the original was to be stopped, was to get what is new, was to start again | {D_AT} |",
        "| clients | {D_CLIENTS} |",
        "| rows that somebody was told of, and that are there once | {D_ROWS} |",
        "| the longest that one of them waited | {D_WAIT} s |",
        "| new versions that came | {D_VERSIONS} |",
    ],
}
# The server, how many are connected to it from the start, and its trials.
KINDS = {
    "M": (8, ["model-1", "model-2", "model-3"]),
    "S": (8, ["ssh-1", "ssh-2", "ssh-3"]),
    "R": (30, ["room-1", "room-2", "room-3"]),
    "P": (8, ["rows-1", "rows-2", "rows-3", "rows-apart-1", "rows-apart-2", "rows-apart-3"]),
}

trials, wrong = {}, []
for path in sorted(glob.glob(os.path.join(TOP, "docs/trials/*-release-0.2.1*.log"))):
    for part in re.split(r"(?m)^## ", open(path, errors="replace").read())[1:]:
        order, _, said = part.partition("\n")
        if found := re.search(r"\./(replace|split|long)\.sh (\S+)", order):
            # The long ones have the names of short ones.
            trials["long " * (found[1] == "long") + found[2]] = (order, said)


def all_of(pattern, names, kind=float):
    return [kind(number.replace(",", "")) for name in names if name in trials for number in re.findall(pattern, trials[name][1])]


def from_to(numbers, form="{:.1f}", unit=" s"):
    if not numbers:
        return "nothing"
    low, high = form.format(min(numbers)), form.format(max(numbers))
    return (low if low == high else f"{low} to {high}") + unit


def is_right(name):
    if name not in trials:
        wrong.append(f"there is no trial {name}")
    elif not re.search(rf"(?m)^{re.escape(name.removeprefix('long '))}: OK$", trials[name][1]):
        wrong.append(f"{name} was not right")


CAME, REFUSED = r"(\d[\d,]*) came one after the other", r"; (\d+) were refused"
N = {"OTHERS_CAME": 0, "OTHERS_CAME_WITHOUT": 0, "OTHERS_REFUSED": 0}
for kind, (many, names) in KINDS.items():
    without = [f"{names[0][:-2]}-without-{number}" for number in (1, 2, 3)]
    for name in names + without:
        is_right(name)
    for name in without:
        if (broken := len(re.findall(r"(?m)^    port \d+: (?!whole)", trials.get(name, ("", ""))[1]))) < many:
            wrong.append(f"{name}: only {broken} of {many} were cut off")
    if refused := all_of(REFUSED, names, int):
        wrong.append(f"{kind}: {sum(refused)} were refused")
    came, came_without, refused = sum(all_of(CAME, names, int)), sum(all_of(CAME, without, int)), sum(all_of(REFUSED, without, int))
    N |= {
        f"{kind}_N": sum(name in trials for name in names),
        f"{kind}_HELD": from_to([ms / 1000 for ms in all_of(r"held for (\d+) ms", names)], "{:.2f}"),
        f"{kind}_WAIT": from_to(waits := all_of(r"nobody waited longer than ([\d.]+) s", names)),
        f"{kind}_WAIT_MOST": f"{math.ceil(max(waits, default=0) * 10) / 10:.1f}",
        f"{kind}_UP": from_to(all_of(r"([\d.]+) s  it serves", names), "{:.0f}"),
        f"{kind}_UP_WITHOUT": from_to(all_of(r"serves after ([\d.]+) s", without), "{:.0f}"),
        f"{kind}_COMER": from_to(all_of(r"that one of them waited was ([\d.]+) s", names)),
        f"{kind}_CAME": f"{came:,}",
        f"{kind}_CAME_WITHOUT": f"{came_without:,}",
        f"{kind}_REFUSED": f"{refused:,}",
    }
    if kind != "P":
        for name, number in ("OTHERS_CAME", came), ("OTHERS_CAME_WITHOUT", came_without), ("OTHERS_REFUSED", refused):
            N[name] += number
N |= {name: f"{number:,}" for name, number in N.items() if name.startswith("OTHERS")}
# One transaction was open before: for how long when all was done, and when it ended.
open_for = all_of(r"it was when all was done, by process \d+, for (\d+) s", KINDS["P"][1])
ended = all_of(r"and it ended by process \d+: 200 1 after ([\d.]+) s", KINDS["P"][1])
N["AFTER"] = from_to([end - before for end, before in zip(ended, open_for)], "{:.0f}", "")
for name in KINDS["P"][1]:
    said = trials.get(name, ("", ""))[1]
    if len(set(re.findall(r"by process (\d+)", said))) != 1 or not re.search(r"has (\d+) rows of \1, and 0 of them for the second time", said):
        wrong.append(f"{name}: the transaction or a row is not as it should be")
N["P_ROWS_WITHOUT"] = from_to(all_of(r"the database has (\d+) rows of", [f"rows-without-{number}" for number in (1, 2, 3)], int), "{}", " of them")
rows = [name for name, (order, _) in trials.items() if "OF=rows" in order and "long.sh" in order]
# On twelve runners, and on two servers, of which one loses its power.
long, dies = [name for name in rows if name.startswith("long rows-")], [name for name in rows if "DIES=1" in trials[name][0]]
# Virtax had no room left there after 22 of 23 losses, and we ended it: docs/trials/README.md tells of it, and none of it counts.
STOPPED = {"long aws-dies-2"}
dies = [name for name in dies if name not in STOPPED]
for name in {name for name, (order, _) in trials.items() if "long.sh" in order} - {*long, *dies, *STOPPED}:
    is_right(name)
for name in long + dies:
    is_right(name)
    if "they are just those that somebody was told of" not in trials[name][1]:
        wrong.append(f"{name}: the rows are not those that somebody was told of")
minutes = {trials[name][0].split()[-1] for name in long}
N |= {
    "MINUTES": " or ".join(sorted(minutes)),
    "RUNNERS": len(long),
    # The first one that answers is not new.
    "VERSIONS": f"{sum(count - 1 for count in all_of(r'(\d+) versions of the server have answered', long, int)):,}",
    "ROUNDS": f"{sum(all_of(r'(\d+) rounds, in \d+ of them', long, int)):,}",
    "KILLED": f"{sum(all_of(r'rounds, in (\d+) of them the command was killed', long, int)):,}",
    "CLIENTS": f"{sum(all_of(r'    ([\d,]+) clients in \d+ minutes', long, int)):,}",
    "ROWS": f"{sum(all_of(r'the database has (\d+) rows of', long, int)):,}",
    "MOVED": f"{sum(all_of(r'(\d+) clients went on with a copy', long, int)):,}",
    "LONG_HELD": from_to([ms / 1000 for name in long for ms in map(int, " ".join(m for m in re.findall(r"with a copy, held for (\d+ to \d+) ms", trials[name][1])).replace("to", "").split())], "{:.2f}"),
    "PROCESSES": f"{sum(all_of(r'versions of the server, by (\d+) processes of the database', long, int)):,}",
    "LONGEST": from_to(all_of(r"nobody lost a connection; the longest wait was ([\d.]+) s", long)),
    "ANOTHER_PORT": f"{sum(all_of(r'(\d+) of these processes had a server that went by another port', long, int)):,}",
}
# If all of Cleave is killed while everybody is held, only the kernel is left to give them back, after eleven seconds.
# How long did anybody wait in the minutes that have no such round in them, nor just before or after?
waits, given_back = [], 0
for name in long:
    lines = re.findall(r"(?m)^    ((?:minute|round) \d+: .*)", trials[name][1])
    minutes = [number for number, line in enumerate(lines) if line.startswith("minute")]
    back = [number for number, line in enumerate(lines) if "nobody went on with the copy; killed: all" in line]
    given_back += len(back)
    beside = {one for number in back for one in [m for m in minutes if m < number][-1:] + [m for m in minutes if m > number][:2]}
    waits += [float(re.search(r"([\d.]+) s$", lines[number])[1]) for number in minutes if number not in beside]
N |= {"GIVEN_BACK": given_back, "WAIT_OTHERS": f"{math.ceil(max(waits, default=0) * 10) / 10:.1f}"}
N["LONGEST_MOST"] = N["LONGEST"].split()[-2] if long else "nothing"
# The original's worker has lost its power, each time after nobody needed the original any more, and has started anew.
at = [stage for name in dies for stage in re.findall(r"(?m)^the worker, [\d.]+ s after nobody needed the original, at: (\w+)", trials[name][1])]
starts = [start for name in dies for start in re.findall(r"killed: it is back after \d+ s, start (\w+)", trials[name][1])]
if not len(at) == len(starts) == len(set(starts)):
    wrong.append(f"{len(at)} times it was to lose its power, and it has started {len(set(starts))} times")
N |= {
    "D_DEATHS": len(at),
    "D_AT": f"{sum(one in ('leaves', 'stops') for one in at)}, {at.count('new')}, {at.count('starts') + at.count('started')}",
    "D_CLIENTS": f"{sum(all_of(r'    ([\d,]+) clients in \d+ minutes', dies, int)):,}",
    "D_ROWS": f"{sum(all_of(r'the database has (\d+) rows of', dies, int)):,}",
    "D_WAIT": f"{max(all_of(r'nobody lost a connection; the longest wait was ([\d.]+) s', dies), default=0):.1f}",
    "D_VERSIONS": f"{sum(count - 1 for count in all_of(r'(\d+) versions of the server have answered', dies, int)):,}",
}
noticed = re.findall(r"(?m)^# (.*)\n# (not run yet|noticed by \w+)", open(os.path.join(TOP, "tests/broken.patch")).read())
wrong += [f"nobody knows yet who notices this mistake: {title}" for title, by in noticed if by == "not run yet"]
by_nobody = sum(by == "noticed by nobody" for _, by in noticed)
words = "none one two three four five six seven eight nine ten eleven twelve".split()
N |= {"MISTAKES": len(noticed), "NOTICED": len(noticed) - by_nobody, "NOT": words[by_nobody] if by_nobody < 13 else by_nobody}
if "--say" in sys.argv:
    print("\n".join(f"{name:20} {number}" for name, number in N.items()))
else:
    for document, sentences in SAYS.items():
        text = " ".join(open(os.path.join(TOP, document)).read().split())
        for sentence in sentences:
            says = sentence.format(**N)
            if says in text:
                print(f"ok   {document}: {says}")
            else:
                wrong.append(f"{document} does not say: {says}")
print("\n".join(f"BAD  {what}" for what in wrong), end="\n" if wrong else "")
sys.exit(bool(wrong))
