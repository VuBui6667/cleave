#!/usr/bin/env python3
"""Counts what the trials' own words in the logs come to: lab/count.py FILE...

It prints every trial, then every line that says something went wrong or did not take place, and the sums. The
numbers in README.md, docs/split.md and docs/replace.md are these; docs/trials/README.md says of which files. Lift and
off are commands that Cleave had until release 0.1.6.
"""
import re, sys
from statistics import median

KILLED = r"(?: killed at (?P<step>\w+) \((?P<who>one|both)\))?"
LIFT = re.compile(rf"(?P<name>[\w.-]+){KILLED}: (?P<said>OK|BAD(?: BAD)?|BAD 1) silence (?P<silence>[\d.]*) s, ALTER through (?P<alter>[\d.]+) s")
PARALLEL = re.compile(rf"(?P<name>[\w.-]+){KILLED}: (?P<said>OK|BAD(?: BAD)?|BAD 1) (?P<sessions>\d+) sessions, ALTER through (?P<alter>[\d.]+) s after (?P<since>[^,]+),")
OFF = re.compile(
    rf"(?P<name>[\w.-]+){KILLED}: (?P<said>OK|BAD 1) (?P<end>moved|home)(?:, away for (?P<away>\d+) ms)?; "
    r"silence: app (?P<app>[\d.]+) \([\d.]+\), report (?P<report>[\d.]*), outside (?P<outside>[\d.]+) \([\d.]+\) s; (?P<transfers>\d*) transactions"
)
LIVE = re.compile(
    rf"(?P<name>[\w.-]+){KILLED}: (?P<said>OK|BAD 1) (?P<end>moved|home)(?:, away for (?P<away>\d+) ms)?; "
    r"on air (?P<seconds>\d+) s; player still for (?P<still>[\d.]*) s; (?P<orders>\d*) orders"
)
MANY = re.compile(r"(?P<name>[\w.-]+): (?P<good>\d+) of (?P<all>\d+) lifts right, (?P<left>\d+) things left behind; (?P<rest>.*)")
MORE = re.compile(r"(?P<name>app|two|twice|part|restart|first|second|sleeps|store|later|again|lifted|direct|bound): (?P<said>OK|BAD)$")
# Not Cleave: the same tasks done with Podman and CRIU.
CRIU = re.compile(r"(?P<name>[\w.-]+) \((?P<kind>\w+), with CRIU\): (?P<said>OK|BAD(?: BAD)?|BAD 1)(?:, away for (?P<away>\d+) ms)?; ")
# A divided machine: its order, and what the command and the clients said until the next one.
SPLIT = re.compile(r"## .*\./(?:split|replace)\.sh (?P<name>[\w.-]+) (?P<kind>\w+)(?: (?P<step>\w+))?$")
# One server for a long time, whose machine divides or is replaced again and again.
LONG = re.compile(r"## (?P<set>.*)\./long\.sh (?P<name>[\w.-]+) (?P<minutes>\d+)$")
WRONG = re.compile(r"[\w.-]+(?: killed at \w+ \(\w+\)| \(\w+, with CRIU\))?: (?:BAD|FAILED|NO TRIAL)|BAD|Terminated|Traceback")

# What a viewer of a broadcast saw, when the server moved and when it was started anew.
ONE = re.compile(r"    (?P<anew>started anew: )?(?P<who>copy|hls|play): .*?(?:(?P<missing>\d+) missing.*?)?(?:(?:none|still) for (?P<none>[\d.]+) s|$)")

lifts, parallel, offs, live, many, more, criu, splits, wrong, refused = [], [], [], [], [], [], [], [], [], 0
longs = []
viewers = {}
ready, held, away, room = None, None, [], True
for path in sys.argv[1:]:
    split = long = None
    for number, line in enumerate(open(path, errors="replace"), 1):
        line = line.rstrip()
        if line.startswith("## "):
            long = None
            if found := LONG.match(line):
                long = found.groupdict() | dict.fromkeys(("said", "clients", "got", "twice", "longest", "rounds", "killed", "moved", "held"), "")
                longs.append(long)
        elif long:
            if found := re.match(r"    ([\d,]+) clients in \d+ minutes, .*?: ([\d,]+) ", line):
                long["clients"], long["got"] = (int(number.replace(",", "")) for number in found.groups())
                long["longest"] = (re.search(r"longest wait was ([\d.]+) s", line) or [0, ""])[1]
            if found := re.match(r"    the database has \d+ rows of \d+ clients, (\d+) of them twice", line):
                long["twice"] = found[1]
            if found := re.match(r"    (\d+) rounds, in (\d+) of them the command was killed; (\d+) clients went on with a copy(?:, held for (\d+) to (\d+) ms)?", line):
                long["rounds"], long["killed"], long["moved"] = map(int, found.groups()[:3])
                long["held"] = "-".join(filter(None, found.groups()[3:]))
            if found := re.match(rf"{re.escape(long['name'])}: (OK|FAILED|NO TRIAL)", line):
                long["said"] = long["said"] or found[1]
        if line.startswith("## "):
            split = None
            if (found := SPLIT.match(line)) and "WATCH=" not in line:
                split = found.groupdict() | {"without": "WITHOUT=1" in line or "INSTEAD=" in line, "far": " TO=1 " in line, "stopped": "THEN=stop" in line, "public": "OUTSIDE=1" in line, "said": "", "clients": 0, "moved": 0, "holds": [], "longest": "", "to": "", "faster": ""}
                way = re.search(r"INSTEAD=(\w+)", line)
                split["way"] = (way[1] if way else "nothing" if split["without"] else "split") + (", more threads" if "THREADS=" in line else "")
                split["when"] = int(first[1]) if (first := re.search(r"FIRST=(\d+)", line)) else 12
                split["replace"] = "REPLACE=1" in line or "./replace.sh" in line
                split["times"] = int(found[1]) if (found := re.search(r"\bTIMES=(\d+)", line)) else 1
                split |= {"comers": 0, "waited": "", "serves": []}
                splits.append(split)
        if split:
            if found := re.search(r"given to the copy \w+: (\d+) connections?(?:, and \d+ beside them with machines of the cluster)?, held for (\d+) ms", line):
                split["moved"] += int(found[1])
                split["holds"].append(int(found[2]))
            if found := re.match(r"    (\d+) came one after the other", line):
                split["comers"] += int(found[1])
            if found := re.match(r"    the longest that one of them waited was ([\d.]+) s", line):
                split["waited"] = max(split["waited"], found[1], key=lambda said: float(said or 0))
            if found := re.match(r"\s+([\d.]+) s  it serves: whoever", line):
                split["serves"].append(float(found[1]))
            if found := re.search(r"the copy (?:runs|is) on (\S+)$", line):
                split["to"] = found[1]
            if found := re.match(r"    (\d+) clients: \d+ still connected, .* longest wait was ([\d.]+) s", line):
                split["clients"] += int(found[1])
                split["longest"] = max(split["longest"], found[2], key=lambda said: float(said or 0))
            if line.startswith("    port "): # before there was a line for all of them
                split["clients"] += 1
                if found := re.search(r"longest wait (?:[\d.]+ s before, )?([\d.]+) s(?: while.*|, other.*)?$", line):
                    split["longest"] = max(split["longest"], found[1], key=lambda said: float(said or 0))
            if found := re.match(r"    (\d+) of them: .*, (\S+) times as many; nobody waited longer than ([\d.]+) s", line):
                split["clients"], split["faster"], split["longest"] = int(found[1]), found[2], found[3]
            if found := re.match(r"    \d+ were there when it began, and had everything ([\d.]+) s after that, the last one ([\d.]+) s(?:; (\d+) pieces)?", line):
                split["done"] = [float(number or 0) for number in found.groups()]
            if found := re.match(r"    \d+ came later: the first piece after ([\d.]+) s, then ([\d.]+) a second", line):
                split["later"] = [float(number) for number in found.groups()]
            # Whoever comes hears the old version first, and then what is new. For a while the script did not mind if not.
            if not split["without"] and re.match(r"    \d+ came .*, and heard that it is ", line) and line.count(", then ") > split["times"]:
                split["said"] = "FAILED"
                wrong.append(f"{path}:{number}: {split['name']}: FAILED: {line.strip()[:200]}")
            if found := re.match(rf"{re.escape(split['name'])}: (OK|FAILED|NO TRIAL)", line):
                split["said"] = split["said"] or found[1]
        if line.startswith("## "):
            ready, held, away, room = None, None, [], True
            viewers = {}
        if found := ONE.match(line):
            viewers["anew " * bool(found["anew"]) + found["who"]] = (int(found["missing"] or 0), float(found["none"] or 0))
        if found := re.search(r"([\d.]+) s  ready", line):
            ready = found[1]
        if found := re.search(r"held for (\d+) ms", line):
            held = int(found[1])
        if found := re.search(r"away for (\d+) ms$", line):
            away.append(int(found[1]))
        room = room and "no worker has room" not in line
        if WRONG.match(line):
            wrong.append(f"{path}:{number}: {line}")
        refused += line.startswith("refused, ")
        if found := LIFT.match(line):
            lifts.append(found.groupdict() | {"ready": ready, "held": held})
        elif found := PARALLEL.match(line):
            parallel.append(found.groupdict() | {"ready": ready, "held": held})
        elif found := OFF.match(line):
            offs.append(found.groupdict() | {"ready": ready, "room": room})
        elif found := LIVE.match(line):
            live.append(found.groupdict() | {"ready": ready, "viewers": viewers})
        elif found := CRIU.match(line):
            criu.append(found.groupdict() | {"viewers": viewers})
        elif found := MANY.match(line):
            many.append(found.groupdict())
        elif found := MORE.match(line):
            more.append(found.groupdict() | {"ready": ready, "away": away})
        else:
            continue
        ready, held, away, room = None, None, [], True


def table(title, rows, *columns):
    print(f"\n{title}\n  " + "  ".join(f"{column:>10}" for column in columns))
    for row in rows:
        print("  " + "  ".join(f"{str(row[column] or '-'):>10}" for column in columns))


def spread(numbers, unit):
    numbers = sorted(numbers)
    return f"{numbers[0]:g} to {numbers[-1]:g} {unit}, {median(numbers):g} in the middle" if numbers else "-"


for one in splits:
    one["held"] = "+".join(map(str, one["holds"]))
replaced = [one for one in splits if one["replace"]]
splits = [one for one in splits if not one["replace"]]
table("split.sh", [one for one in splits if not one["without"]], "name", "kind", "step", "said", "clients", "moved", "held", "longest", "to")
for one in replaced:
    one["up"] = "+".join(map(str, one["serves"]))
if replaced:
    table("replace", replaced, "name", "kind", "step", "said", "clients", "moved", "held", "longest", "comers", "waited", "up")
if longs:
    table("long.sh", longs, "name", "minutes", "said", "clients", "got", "twice", "longest", "rounds", "killed", "moved", "held")
table("lift.sh", lifts, "name", "step", "who", "said", "ready", "held", "silence", "alter")
table("parallel.sh", parallel, "name", "step", "who", "said", "sessions", "ready", "held", "alter", "since")
table("lift-many.sh", many, "name", "good", "all", "left")
table("off.sh", offs, "name", "step", "who", "said", "end", "ready", "away", "app", "report", "outside", "transfers", "room")
table("live.sh", live, "name", "step", "who", "said", "end", "ready", "away", "still", "seconds", "orders")
table("more.sh", more, "name", "said", "ready", "away")
table("criu.sh, which does without Cleave", criu, "name", "kind", "said", "away")
print("\nnot well, or no trial:")
print("\n".join(f"  {line}" for line in wrong) or "  none")

with_it = [one for one in splits if not one["without"]]
right = [one for one in with_it if one["said"] == "OK"]
print(f"\nsplit: {len(with_it)} trials, {len(right)} right; {len(splits) - len(with_it)} more without dividing")
print(f"  {sum(bool(one['step']) for one in right)} of those that were right were killed, and in {sum(one['far'] for one in right)} the copy was to go to another worker")
print(f"  {sum(one['public'] for one in right)} with clients who came by a public port; {sum(one['stopped'] for one in right)} in which the copy was stopped, and those whom it had heard of it")
kept = [one for one in right if not one["stopped"]]
print(f"  {sum(one['clients'] for one in kept):,} clients in the others, and {sum(one['moved'] for one in kept):,} went on with a copy")
print(f"  held {spread([ms for one in right for ms in one['holds']], 'ms')}")
ways = {}
for one in splits:
    if one["said"] == "OK" and "done" in one and "later" in one:
        ways.setdefault((one["when"], one["way"]), []).append([*one["done"], float(one["longest"]), *one["later"]])
for (when, way), found in sorted(ways.items()):
    all_done, last, lost, longest, first, speed = (median(some) for some in zip(*found))
    print(f"  after {when} s, {way}, trials: {len(found)}: all was there after {all_done:.1f} s on average, and {last:.1f} s for the last; {lost:.0f} pieces made again; nobody waited longer than {longest:.1f} s; who came later had the first piece after {first:.1f} s, then {speed:.1f} a second")
if with_it := [one for one in replaced if not one["without"]]:
    right = [one for one in with_it if one["said"] == "OK"]
    print(f"\nreplace: {len(with_it)} trials, {len(right)} right; {len(replaced) - len(with_it)} more without Cleave")
    print(f"  {sum(bool(one['step']) for one in right)} of those that were right were killed")
    print(f"  {sum(one['clients'] for one in right):,} clients in them, {sum(one['moved'] for one in right):,} went on with a copy, and {sum(one['comers'] for one in right):,} came one after the other")
    print(f"  held {spread([ms for one in right for ms in one['holds']], 'ms')}; the longest wait of the clients {spread([float(one['longest']) for one in right if one['longest']], 's')}, and of a comer {spread([float(one['waited']) for one in right if one['waited']], 's')}")
    print(f"  it served again after {spread([when for one in right for when in one['serves']], 's')}")
if rows := [one for one in longs if "OF=rows" in one["set"]]:
    print(f"\nagain and again, before a database: {len(rows)} trials of {sum(int(one['minutes']) for one in rows):,} minutes in all, {sum(one['said'] == 'OK' for one in rows)} right")
    print("  " + ", ".join(f"{sum(one[what] or 0 for one in rows):,} {name}" for what, name in (("rounds", "rounds"), ("killed", "times killed"), ("clients", "clients"), ("got", "rows"), ("moved", "went on with a copy"))) + f", {sum(int(one['twice'] or 0) for one in rows)} rows twice")
right = [one for one in lifts if one["said"] == "OK"]
streams = sum(int(one["good"]) for one in many)
print(f"\nlift: {len(lifts) + sum(int(one['all']) for one in many)} trials, {len(right) + streams} right")
print(f"  {len(lifts)} dumps, {len(right)} right; {streams} streams right")
print(f"  {sum(bool(one['step']) for one in lifts)} of the dumps' lifts killed, {sum(one['who'] == 'both' for one in lifts)} of them with nobody left")
print(f"  held {spread([one['held'] for one in lifts if one['held']], 'ms')}; the streams: {'; '.join(one['rest'].split(';')[0] for one in many) or '-'}")
with_it = [one for one in parallel if one["since"] != "it was asked for"]
right = [one for one in with_it if one["said"] == "OK"]
print(f"pg_dump -j: {len(with_it)} trials, {len(right)} right; {len(parallel) - len(with_it)} more without cleave, which the dump did not live through")
print(f"  {sum(bool(one['step']) for one in with_it)} killed, {sum(one['who'] == 'both' for one in with_it)} of them with nobody left")
print(f"  held {spread([one['held'] for one in with_it if one['held']], 'ms')}")
fits = [one for one in offs if one["room"]]
right = [one for one in fits if one["said"] == "OK"]
print(f"off: {len(offs) + len(live) + len(more)} trials")
print(f"  {len(offs)} with off.sh: {len(offs) - len(fits)} without room for the copy, {len(right)} of the other {len(fits)} right")
print(f"  {len(more)} with more.sh: {sum(one['said'] == 'OK' for one in more)} right")
on_air = [one for one in live if one["said"] == "OK"]
print(f"  {len(live)} with live.sh: {len(on_air)} right" + (f", {sum(int(one['orders']) for one in on_air):,} orders in them; the player still for {spread([float(one['still']) for one in on_air], 's')}" if on_air else ""))
for who, what in (("copy", "none came for"), ("anew copy", "none came for"), ("anew hls", ""), ("anew play", "stood still for")):
    of = [one["viewers"][who] for one in on_air if who in one["viewers"]]
    if of:
        print(f"    {who}: missed {spread([missing for missing, _ in of], 'pictures')}" + (f"; {what} {spread([none for _, none in of], 's')}" if what else ""))
killed = [one for one in fits + live if one["step"]]
print(f"  {len(killed)} killed, {sum(one['who'] == 'both' for one in killed)} of them with nobody left")
print(f"  away {spread([int(one['away']) for one in right + on_air if one['away']] + [ms for one in more for ms in one['away']], 'ms')}")
print(f"  {sum(int(one['transfers']) for one in right):,} transfers in those of off.sh that were right")
print(f"refused: {refused} sessions")
for kind in ("live", "killed", "db"):
    of = [one for one in criu if one["kind"] == kind and one["said"] == "OK"]
    if of:
        print(f"with CRIU, {kind}: {len(of)} of {sum(one['kind'] == kind for one in criu)} right, away {spread([int(one['away']) for one in of if one['away']], 'ms')}")
