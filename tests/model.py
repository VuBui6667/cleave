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

The second model is of a machine that is replaced three times, while those who came before may stay with their copies. Each
copy has somebody of its own who stays with it, and each of these may be killed between any two steps. How one hand-over
goes is what the first model is about, so here that is short. In each state it is asked:

  newest        whoever is new gets to what was made last, and never to an older copy
  served        and not to a machine that is just about to stop
  ports         what has started again, and what is copied, takes no port of a connection that a copy has
  ends          each of them can be brought to its end, in any order, and nothing is left at the edge or in the machine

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
    "whoever comes after asks who was decided for": "settle() in src/split/tend.rs",
    "the journal has the decision before the copy goes away": "after() in src/split/after.rs",
    "the original is not stopped if the copy is gone": "Goes::on() in src/replace.rs",
    "an original that stays after all gives up what it had with others": "begins_anew() in src/split/tend.rs",
    "nobody new gets to the original before it serves": "Stage::Started in src/replace.rs",
    "the copy stays until the last of them has left": "tend() in src/split/tend.rs",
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


# --- three times, one after the other

MANY = {
    "an older copy gets nobody new": "after() in src/split/after.rs",
    "whether the original is there says only the one who gets them": "share() in src/edge.rs",
    "the original starts when it is known what each copy has": "are_known() in src/split/after.rs",
    "what is in the machine is taken away only while that runs": "starts_again() in src/split/after.rs",
    "ports are left as they are if it has started again since": "has_forgotten() in src/clients.rs",
}

# at: "" (not begun), held, given (decided, and the copy is elsewhere), led (whoever comes gets there), stopped, started, over
# (it serves), cleared (the copy is gone) or gone. stays: somebody is at it. past: its journal says that there is a later one.
# client: somebody is connected to it. known: the valve knows what the copy has with others. left: its program is in the machine.
Cut = namedtuple("Cut", "at stays past client known left")
NONE = Cut("", False, False, False, False, False)
GONE = Cut("gone", False, False, False, False, False)
# machine: serves, stopped (Cleave starts it), off (its owner does) or starts. doors: to whose copies the edge leads whoever
# is new, and alone: to them only. Without any he gets to the original. free: for whose copy ports are kept free in the machine.
Many = namedtuple("Many", "cuts machine doors alone free bad")
BEGIN = Many((NONE, NONE, NONE), "serves", frozenset(), False, None, frozenset(["worker", "machine"]))
HAS_COPY = "given", "led", "stopped", "started", "over"
IS_BETWEEN = "led", "stopped", "started"


def those(s):
    """The numbers of those that are begun, and the last one."""
    all = [n for n, cut in enumerate(s.cuts) if cut.at not in ("", "gone")]
    return all, all[-1] if all else None


def put(s, n, **what):
    return s._replace(cuts=s.cuts[:n] + (s.cuts[n]._replace(**what),) + s.cuts[n + 1 :])


def check(s):
    if s.doors:
        last = max(n for n, cut in enumerate(s.cuts) if cut.at in HAS_COPY)
        if min(s.doors) < last:
            raise Wrong("newest: whoever is new gets to an older copy, and a later one is there")
        if s.cuts[last].at in IS_BETWEEN and not s.alone:
            raise Wrong("served: whoever is new gets to the original, and that is about to stop")


def goes_on(s, n, rules):
    """What the one who stays with this copy does next, and may be doing beside that."""
    cut = s.cuts[n]
    if cut.at == "held":
        if s.free != n:
            raise Wrong("ports: the copy is made, and may take a port of what goes along with it")
        yield "gives everybody to the copy", put(s, n, at="given", client=True, known=True)
    if cut.at == "given":
        if "an older copy gets nobody new" in rules and any(not one.past for one in s.cuts[:n] if one.at != "gone"):
            yield "tells the older ones that they are past", s._replace(cuts=tuple(one._replace(past=True) if one.at != "gone" else one for one in s.cuts[:n]) + s.cuts[n:])
        else:
            yield "leads whoever comes to the copy", put(s, n, at="led")._replace(doors=s.doors | {n}, alone=True)
    if cut.at == "led":
        yield "stops the original", put(s, n, at="stopped")._replace(machine="stopped")
    if cut.at in HAS_COPY and not cut.known:
        yield "says what the copy has", put(s, n, known=True)
    if cut.at == "stopped":
        unknown = any(not one.known for one in s.cuts if one.at in HAS_COPY)
        if unknown and "the original starts when it is known what each copy has" not in rules:
            raise Wrong("ports: what starts again takes a port that one of the copies has")
        if not unknown:
            yield "starts the original", put(s, n, at="started")._replace(machine="starts", free=None)
    if cut.at == "started" and s.machine == "serves":
        yield "leads whoever comes to the original", put(s, n, at="over")._replace(doors=s.doors - {n})
    if cut.at == "over":
        # It says so again and again, as an ingress node may have forgotten it.
        serves = s.machine == "serves" or "an older copy gets nobody new" in rules and cut.past
        doors, alone = s.doors - {n} if serves else s.doors | {n}, s.machine != "serves"
        if serves and doors and "whether the original is there says only the one who gets them" in rules:
            alone = s.alone
        elif serves and doors:
            alone = s.cuts[max(doors)].at not in IS_BETWEEN or s.machine != "serves"
        if (doors, alone) != (s.doors, s.alone) and (doors or s.doors):
            yield "says at the edge how it is", s._replace(doors=doors, alone=alone)
        if not cut.client:
            yield "removes the copy", put(s, n, at="cleared")._replace(doors=s.doors - {n})
    if cut.at == "cleared":
        runs = s.machine != "stopped"  # if its owner has stopped it that is left in it, and the command says so
        if runs or "what is in the machine is taken away only while that runs" not in rules:
            keeps = "ports are left as they are if it has started again since" in rules
            done = s._replace(cuts=s.cuts[:n] + (GONE._replace(left=not runs),) + s.cuts[n + 1 :])
            yield "takes away what is in the machine, and ends the journal", done if keeps else done._replace(free=None)


def many(s, rules):
    check(s)
    all, last = those(s)
    is_begun = last is not None and s.cuts[last].at != "over"
    nexts = len([cut for cut in s.cuts if cut.at])
    if s.machine == "serves" and not is_begun and not s.doors and nexts < len(s.cuts) and (last is None or last == nexts - 1 or not all):
        yield "it is replaced: they are held", put(s, nexts, at="held", stays=True, left=True)._replace(free=nexts)
    for n in all:
        if s.cuts[n].stays:
            for what, then in goes_on(s, n, rules):
                yield f"whoever stays with {n + 1} {what}", then
            yield f"whoever stays with {n + 1} is killed", put(s, n, stays=False)
        elif s.cuts[n].at == "held":
            yield f"somebody comes, and undoes {n + 1}", s._replace(cuts=s.cuts[:n] + (NONE,) + s.cuts[n + 1 :], free=None)
        else:
            yield f"somebody comes to stay with {n + 1}", put(s, n, stays=True)
        if s.cuts[n].client:
            yield f"those of {n + 1} hang up", put(s, n, client=False)
    if s.machine == "starts":
        yield "the original serves", s._replace(machine="serves")
    if s.machine == "off":
        yield "its owner starts the original", s._replace(machine="starts")
    if "machine" in s.bad and s.machine == "serves" and all and not is_begun:
        yield "the original stops by itself", s._replace(machine="off", bad=s.bad - {"machine"})
    # Before that the copy may be there still, and once it has started again its owner starts it: that is not looked at here.
    if "worker" in s.bad and is_begun and s.cuts[last].at in ("led", "stopped"):
        cuts = tuple(cut._replace(stays=False, known=False) for cut in s.cuts)
        yield "the original's worker starts again", put(s._replace(cuts=cuts), last, at="stopped")._replace(machine="stopped", free=None, bad=s.bad - {"worker"})


def are_over(s):
    return all(cut in (NONE, GONE) for cut in s.cuts) and s.machine == "serves" and not s.doors


def is_over(s):
    return not s.at and not s.journal and not s.copy and s.owner == "original" and not s.silent and s.original == "serves" and s.comers == "original"


def way(came, s):
    steps = []
    while came[s]:
        s, what = came[s]
        steps.append(what)
    return steps[::-1]


def look(rules, start, after, goods):
    """Every state there is, or where it goes wrong first."""
    came, todo, leads = {start: None}, deque([start]), {}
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
    for name, good, steps in goods:
        reach, before = {s for s in came if good(s)}, {}
        for s in came:
            for _, then in steps(s, rules):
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


ENDS = "ends: something is left, and nobody can end it"
HOME = "comes home: nobody owns it, and nobody comes"
MODELS = [
    ("once", RULES, START, after, [(HOME, lambda s: s.owner != "nobody", happens), (ENDS, is_over, after)], is_over),
    ("three times", MANY, BEGIN, many, [(ENDS, are_over, many)], are_over),
]


def main():
    sys.exit(any([is_bad(*model) for model in MODELS]))


def is_bad(name, all, start, after, goods, is_end):
    look_with = lambda rules: look(rules, start, after, goods)
    came, wrong, steps = look_with(set(all))
    ends = sum(map(is_end, came))
    print(f"{'BAD ' if wrong else 'ok  '} replaced {name}, with all {len(all)} rules: {len(came):,} states, {ends} of them an end" + (f"; {wrong}: {', '.join(steps)}" if wrong else ", and nothing goes wrong"))
    is_bad = bool(wrong)
    for rule, where in all.items():
        name, file = re.fullmatch(r"(?:\w+::)?(\w+)(?:\(\))? in (\S+)", where).groups()
        if not re.search(rf"\b{name}\(", open(os.path.join(os.path.dirname(__file__), "..", file)).read()):
            print(f"BAD  there is no {name} in {file}")
            is_bad = True
        _, wrong, steps = look_with(set(all) - {rule})
        is_bad |= not wrong
        print(f"{'ok  ' if wrong else 'BAD '} without \"{rule}\" ({where}): {wrong or 'nothing goes wrong'}")
        if wrong:
            print(f"       {', '.join(steps)}")
    return is_bad


main()
