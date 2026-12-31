#!/usr/bin/env python3
"""Every way in which one `cleave replace` can go, looked at one after the other: tests/model.py

This is a model and not the program. There is one client with one connection, and one piece of work that the server has
to do for him at a database. Whoever is at it may be killed between any two steps, and somebody comes later or nobody
does. The time may run out, the original's worker may start again at any moment, and the copy may be gone. In each state
that can be reached it is asked:

  one history   nobody hears both of the two on one connection
  once          the work is not done by both
  not cut off   nothing ends the connection for the client as long as he is there, but for the worker that he still needs
  served        nobody new is led to a machine that does not serve, nor is the only one stopped that does
  comes home    if nobody comes any more the connection still gets an owner, by the kernel alone
  ends          whoever comes, whenever that is, can bring it to an end at which nothing is left

Then the same with one rule less, for each rule by itself. If the model finds nothing wrong with that it is not worth
much, so that counts as a failure. It prints the shortest way to where it goes wrong. Behind each rule stands where the
program has it, and it is looked whether that is still there. Whether the program does it so is for the other tests.
"""
import os, re, sys
from collections import deque, namedtuple

RULES = {
    "the decision is one instruction": "decide() in bpf/valve.bpf.c",
    "the kernel sends them home when the time is over": "cut_of() in bpf/valve.bpf.c",
    "the copy is silent before there is a fence": "hush() in bpf/far.bpf.c",
    "the copy is silent until it is decided": "copy_out() in bpf/valve.bpf.c",
    "the original is silent once it is decided": "says_nothing() in bpf/valve.bpf.c",
    "it stays so until it has started again": "Next::is_first() in src/replace.rs",
    "the journal is written before anything is done": "Cut::begin() in src/cut.rs",
    "whoever comes after asks who was decided for": "settle() in src/split.rs",
    "the journal has the decision before the copy goes away": "after() in src/split.rs",
    "the original is not stopped if the copy is gone": "Goes::on() in src/replace.rs",
    "an original that stays after all gives up what it had with others": "begins_anew() in src/split.rs",
    "nobody new gets to the original before it serves": "Stage::Started in src/replace.rs",
    "the copy stays until the last of them has left": "tend() in src/split.rs",
}

# owner: whose the connection is, for the kernel; "-" if that does not know any more. late: the time is over.
# journal: what is written down. at: what whoever is at it does next, "" if nobody is. copy: "", bare (nothing is around it
# yet), here, there (on another worker) or gone. old: something was said on the connection since the machine was copied, by the original. heard: the
# client has heard the copy. original: runs, stopped, starts, serves; is_old: it has in its memory what it had.
# silent: it may say nothing. todo: who has the work before him still. done: how often it was done. client: is there.
# comers: to whom whoever is new gets. bad: what may still go wrong by itself.
State = namedtuple("State", "owner late journal at copy old heard original is_old silent todo done client comers bad")
START = State("original", False, "", "begin", "", False, False, "serves", True, False, frozenset(["original"]), 0, True, "original", frozenset(["worker", "copy"]))
# What is done with the original, in this order: it starts afresh, gets what is new, and starts again.
STAGES = ["leaves", "stops", "starts", "new", "stops again", "starts again", "started", "over"]


class Wrong(Exception):
    pass


def acts(s, rules):
    """What whoever is at it does next, if he is not killed before."""
    if s.at == "begin":
        begun = "begun" if "the journal is written before anything is done" in rules else ""
        return "writes the journal", s._replace(journal=begun, at="hold")
    if s.at == "hold":
        return "holds them", s._replace(owner="nobody", silent="the original is silent once it is decided" in rules, at="capture", comers="copy")
    if s.at == "capture":
        return "has the machine copied", s._replace(copy="bare", old=False, todo=s.todo | {"copy"} if "original" in s.todo else s.todo, at="fence")
    if s.at == "fence":
        return "puts a fence around the copy", s._replace(copy="here", at="decide")
    if s.at == "decide":
        if s.owner != "nobody" or (s.late and "the decision is one instruction" in rules):
            return "is too late to decide", s._replace(owner="original", at="settle")
        if "the decision is one instruction" in rules:
            return "decides for the copy", s._replace(owner="copy", at="settle", journal=s.journal or "begun")
        return "sees that nobody owns it", s._replace(at="write")
    if s.at == "write":
        return "writes that it is the copy's", s._replace(owner="copy", at="settle", journal=s.journal or "begun")
    return settles(s, rules)


def settles(s, rules):
    """The rest, for whoever comes: all of it follows from the journal, and from what the kernel knows."""
    if s.owner == "-" and s.journal in STAGES:
        return "takes it up again from the journal", s._replace(owner="copy")
    if s.owner != "copy" or ("whoever comes after asks who was decided for" not in rules and s.journal == "begun"):
        if s.owner != "original":
            return "sends them home", s._replace(owner="original", comers="original")
        if s.silent or s.comers != "original":
            return "lets the original speak", s._replace(silent=False, comers="original")
        if s.copy:
            return "removes the copy", removed(s)
        return "ends the journal", s._replace(journal="", at="")
    keeps = "the journal has the decision before the copy goes away" in rules
    if s.journal == "begun" and (keeps or s.copy != "here"):
        return "writes down what was decided", s._replace(journal="leaves")
    if s.copy == "here":
        return "moves the copy to another worker", s._replace(copy="there")
    is_first = "it stays so until it has started again" in rules
    then = STAGES[min(STAGES.index(s.journal) + 1, len(STAGES) - 1)]
    if s.journal == "leaves":
        if s.copy == "gone":
            return waits(s)
        return "sees that nobody needs the original", s._replace(journal="stops" if is_first else "new")
    if s.journal.startswith("stops"):
        if s.copy == "gone" and s.original == "serves":
            if "the original is not stopped if the copy is gone" in rules:
                return waits(s)
            raise Wrong("served: it stops the only one who serves")
        return "stops the original", s._replace(original="stopped", journal=then)
    if s.journal.startswith("starts"):
        return "starts the original", s._replace(original="starts", is_old=False, todo=s.todo - {"original"}, journal=then)
    if s.journal == "new":
        if s.silent:
            return "lets the original speak", s._replace(silent=False)
        return "gives it what is new", s._replace(journal=then)
    if s.journal == "started":
        if s.original != "serves":
            if "nobody new gets to the original before it serves" in rules:
                return None
            raise Wrong("served: whoever comes gets to the original, and nobody serves there")
        return "leads whoever comes to the original", s._replace(journal="over", comers="original")
    if s.original != "serves" and s.copy == "there" and s.comers == "original":
        return "leads whoever comes to the copy again", s._replace(journal="started", comers="copy")
    if s.client and s.copy != "gone" and "the copy stays until the last of them has left" in rules:
        return None
    # It has not started again, as the copy was gone before that, and believes that the work is still its own. It cannot do it
    # without that connection. A server that makes one only when it is done could: docs/design.md says so among the limits.
    if s.is_old and "an original that stays after all gives up what it had with others" in rules:
        return "ends at the original what it had with others", s._replace(is_old=False, todo=s.todo - {"original"})
    if s.copy:
        return "removes the copy", removed(s)
    return "ends the journal", s._replace(owner="original", silent=False, journal="", at="")


def waits(s):
    """The copy is gone, and with it whoever was there. The original stays as it is, and serves."""
    return "leaves the original as it is", s._replace(journal="over", comers="original")


def removed(s):
    if s.client and s.copy != "gone" and (s.owner == "copy" or not s.is_old):
        raise Wrong("not cut off: the copy is removed, and he is connected to it")
    return s._replace(copy="", todo=s.todo - {"copy"})


def happens(s, rules):
    """What goes on beside that: the time, the kernel, the two machines and the client."""
    in_time = "the kernel sends them home when the time is over" in rules
    if s.owner == "nobody" and not s.late:
        yield "the time is over", s._replace(late=True)
    if s.owner == "nobody" and s.late and in_time:
        yield "the kernel sends them home", s._replace(owner="original", silent=False, comers="original")
    if s.original == "starts":
        yield "the original serves", s._replace(original="serves")
    has_original = s.is_old and s.original == "serves"
    if has_original and s.client and s.owner == "original" and s.at != "begin":
        if s.heard:
            raise Wrong("one history: he has heard the copy, and now the original")
        if not s.old and s.copy:
            yield "the original goes on with him", s._replace(old=True)
    fenced = "the copy is silent until it is decided" in rules
    if s.copy in ("here", "there") and s.client and (s.owner == "copy" or not fenced):
        if s.old:
            raise Wrong("one history: he has gone on with the original since the copy was made, and now he hears the copy")
        if not s.heard:
            yield "he hears the copy", s._replace(heard=True)
    # As long as nothing is around it, it is heard by its own address, and only by whom it connects to itself.
    is_heard = s.copy == "bare" and "the copy is silent before there is a fence" not in rules
    copy_may = s.copy in ("here", "there") and (s.owner == "copy" or not fenced) or is_heard
    for who, may in ("original", has_original and (s.owner == "original" or not s.silent)), ("copy", copy_may):
        if may and who in s.todo and s.at != "begin":
            if s.done:
                raise Wrong("once: the work is done by the copy and by the original")
            yield f"the {who} does the work", s._replace(done=1, todo=s.todo - {who})


def fails(s):
    """What may go wrong by itself, once each."""
    if "worker" in s.bad and s.copy != "there" and s.at != "begin":
        # Then the copy is lost with it if there is one, and he is cut off, and nobody can help that. But nothing may be done
        # twice, nor be left, and whoever is new gets in.
        lost = s._replace(copy="gone" if s.copy else "", owner="original" if s.owner == "original" else "-", original="starts", is_old=False, silent=False)
        yield "the original's worker starts again, and all is lost that was on it", lost._replace(todo=frozenset(), at="", client=False, bad=s.bad - {"worker"})
    if "worker" in s.bad and s.copy == "there":
        again = s._replace(owner="-", original="starts", is_old=False, silent=False, todo=s.todo - {"original"}, bad=s.bad - {"worker"})
        yield "the original's worker starts again", again
        # Until it is written down that nobody needs the original any more he may not be led to the copy directly yet.
        if s.client and s.journal in ("begun", "leaves"):
            yield "the original's worker starts again, and cuts him off", again._replace(client=False)
    if "copy" in s.bad and s.copy == "there":
        yield "the copy is gone", s._replace(copy="gone", client=False, todo=s.todo - {"copy"}, comers="original", bad=s.bad - {"copy"})


def somebody(s):
    """Who is at it is killed, or somebody comes after him. The client leaves when he likes."""
    if s.at and s.at != "begin":
        yield "he is killed", s._replace(at="")
    if not s.at and s.journal:
        yield "somebody comes after him", s._replace(at="settle")
    if s.client and s.at != "begin" and s.owner != "nobody":
        yield "the client hangs up", s._replace(client=False)


def after(s, rules):
    if s.at and (act := acts(s, rules)):
        yield act
    yield from happens(s, rules)
    yield from fails(s)
    yield from somebody(s)


def is_over(s):
    return not s.at and not s.journal and not s.copy and s.owner == "original" and not s.silent and s.original == "serves" and s.comers == "original"


def way(came, s):
    steps = []
    while came[s]:
        s, what = came[s]
        steps.append(what)
    return steps[::-1]


def look(rules):
    """Every state there is, or where it goes wrong first."""
    came, todo, leads = {START: None}, deque([START]), {}
    while todo:
        s = todo.popleft()
        try:
            leads[s] = list(after(s, rules))
        except Wrong as wrong:
            return came, str(wrong), way(came, s)
        for what, then in leads[s]:
            if then not in came:
                came[then] = (s, what)
                todo.append(then)
    # Backwards from where it is good: whoever cannot get there is lost.
    for name, good, steps in (
        ("comes home: nobody owns it, and nobody comes", lambda s: s.owner != "nobody", lambda s: happens(s, rules)),
        ("ends: something is left, and nobody can end it", is_over, lambda s: after(s, rules)),
    ):
        reach, before = {s for s in came if good(s)}, {}
        for s in came:
            for _, then in steps(s):
                before.setdefault(then, []).append(s)
        todo = deque(reach)
        while todo:
            for s in before.get(todo.popleft(), []):
                if s not in reach:
                    reach.add(s)
                    todo.append(s)
        for s in came:  # in the order in which they were found: the first one is the nearest
            if s not in reach:
                return came, name, way(came, s)
    return came, None, []


def main():
    came, wrong, steps = look(set(RULES))
    ends = sum(map(is_over, came))
    print(f"{'BAD ' if wrong else 'ok  '} with all {len(RULES)} rules: {len(came):,} states, {ends} of them an end" + (f"; {wrong}: {', '.join(steps)}" if wrong else ", and nothing goes wrong"))
    is_bad = bool(wrong)
    for rule, where in RULES.items():
        name, file = re.fullmatch(r"(?:\w+::)?(\w+)(?:\(\))? in (\S+)", where).groups()
        if not re.search(rf"\b{name}\(", open(os.path.join(os.path.dirname(__file__), "..", file)).read()):
            print(f"BAD  there is no {name} in {file}")
            is_bad = True
        _, wrong, steps = look(set(RULES) - {rule})
        is_bad |= not wrong
        print(f"{'ok  ' if wrong else 'BAD '} without \"{rule}\" ({where}): {wrong or 'nothing goes wrong'}")
        if wrong:
            print(f"       {', '.join(steps)}")
    sys.exit(is_bad)


main()
