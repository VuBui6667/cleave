#!/usr/bin/env python3
"""Whether README.md and docs/replace.md say what the logs say: lab/says.py

It counts what came of the trials with release 0.2.6 in docs/trials/*-release-0.2.6*.log, of some before that, and of the
mistakes in tests/broken.patch, puts the numbers into the sentences below, and looks for each of these in the documents. It
ends with 1 if one is not there, or if a trial was not right. With --say it only prints the numbers.
"""
import glob, math, os, re, sys

TOP = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
SAYS = {
    "README.md": [
        "With Cleave nobody needs that very machine any more after {FREE}",
        "after {LED}, {LED_MOST} s in the middle, and {LED_MANY} with 5,000 clients, neither the original nor its worker has a part in",
        "In {F_SPAN} PostgREST went from 14.0 by way of 16.0 and 16.8 to 18.0",
        "{V_N} times, three with PostgREST, and three with HAProxy in front of two of them",
        "| Virtax is 0.1.30, after {V_TOOK} | `{V_OLD}` still | the same |",
        "| `cleave replace`, {V_ROWS_UP} later, or {V_FRONT_UP} | **`{V_NEW}`**, and the newer server |",
        "| Its copy on the other worker | `{V_OLD}` |",
        "nobody was refused, and nobody waited longer than {V_WAIT_MOST} s",
        "While {CLIENTS} clients had {ROWS} rows written, the server before their database got {VERSIONS} new versions, and Cleave was killed {KILLED} times",
        "With `cleave replace`, {P_N} times",
        "| {LB_FEW_BOTH} | {LB_FEW_HELD} | {LB_FEW_WAIT} | nobody |",
        "| 1,000, by TCP | {LB_MANY_BOTH} | {LB_MANY_HELD} | {LB_MANY_WAIT} | nobody |",
        "| 5,000, by TCP | {LB_MOST_BOTH} | {LB_MOST_HELD} | {LB_MOST_WAIT} | nobody |",
        "If each of them asks for two things in a second, and not as fast as it can, it was {LB_PACED_HELD}, and {LB_PACED_WAIT} the longest wait",
        "is committed {AFTER} s after the new version serves",
        "Nobody waited longer than {P_WAIT_MOST} s",
        "{P_CAME} came, and nobody was refused",
        "{P_REFUSED} of {P_CAME_WITHOUT} were refused",
        "committed when the fourth version served, {F_COMMIT} after it had been opened",
        "Of the {F_ROWS} rows of these {F_CLIENTS} clients none is missing",
        "{F_CAME} came one after the other meanwhile",
        "we have ended it {A_DEATHS} times at a random moment of the command's first 12 s",
        "| Cleave is killed {KILLED} times, in {MINUTES} minutes on each runner | 0.2.6 | {VERSIONS} | {CLIENTS} | {ROWS} | none | nobody |",
        "| {G_VERSIONS} | {G_CLIENTS} | {G_ROWS} | none | nobody |",
        "| a machine of 2.5 GiB, whose copy takes [another way](docs/replace.md#bigger-machines-and-more-clients); killed {H_KILLED} times | 0.2.6 | {H_VERSIONS} | {H_CLIENTS} | {H_ROWS} | none | nobody |",
        "loses its power {D_DEATHS} times, once nobody needs it any more (two servers at AWS) | 0.2.4 | {D_VERSIONS} | {D_CLIENTS} | {D_ROWS} | none | nobody |",
        "| the same before that, {A_DEATHS} times in the lab, where a server is a container that is ended | 0.2.6 | {A_VERSIONS} | {A_CLIENTS} | {A_ROWS} | none | {A_LOST} times somebody was, or got no connection, nearly always before the decision: after it nobody was in {A_AFTER_NOBODY} of {A_AFTER} |",
        "Nobody waited longer than {WAIT_OTHERS} s in the first of these, but where everything of Cleave is killed",
        "and somebody waited for {LONGEST_MOST} s",
        "silent for up to 20 s at a time it is worse with Cleave than without: {T_LOST} of {T_CLIENTS} clients lost their connection, and {U_LOST} of {U_CLIENTS} without it",
        "Behind a balancer with 1,000 it is {LB_MANY_LED} longer, and it was {LB_DEAF_LED} once",
        "{LB_DEAF_WITHOUT} of them got next to nothing any more without it, and {LB_DEAF} with it",
        "The new version comes {LATER} s later than if one just starts the machine again",
        "While there is a copy the original gives {C_LESS} fewer answers in a second",
        "whoever comes gets the new version from a second machine after {B_NEW}",
        "[after {B_LONG_ITSELF}](docs/replace.md#beside-a-load-balancer) if somebody has a transaction open for five minutes",
        "| `vx machine move` | waits for {B_MOVED_WAIT} |",
        "| **`cleave replace`** | waits for {P_WAIT} | **what is new, and the newer kernel, after {B_LONG_NEW}**",
        "server has to live**, and {LED} longer, or {LED_MANY} with 5,000 clients: {FREE}",
        "makes {MISTAKES} small ones in the program, one at a time: {NOTICED} were noticed, and of the other {NOT}",
    ],
    "tests/README.md": [
        "makes {MISTAKES} small mistakes in the program",
        "{NOTICED} were noticed. Of the other {NOT} it says why not",
    ],
    "docs/replace.md": [
        "| Virtax is 0.1.30 after | {V_ROWS_TOOK} | {V_FRONT_TOOK} |",
        "| the longest that a client waited until then | {V_ROWS_MOVES} | {V_FRONT_MOVES} |",
        "| the kernel after that | the older one still, `{V_OLD}` | the same |",
        "| connections that one write gives to the copy | {V_ROWS_GIVEN} | {V_FRONT_GIVEN} |",
        "| held for | {V_ROWS_HELD} | {V_FRONT_HELD} |",
        "| the longest that one of them waited | {V_ROWS_WAIT} | {V_FRONT_WAIT} |",
        "| nobody needs the original any more after | {V_ROWS_FREE} | {V_FRONT_FREE} |",
        "| it serves, with what is new and with the newer kernel, `{V_NEW}`, after | {V_ROWS_UP} | {V_FRONT_UP} |",
        "| rows | {V_ROWS_DONE}, each once | {V_FRONT_DONE}, each once |",
        "| those who came one after the other, from before Virtax's new release on | {V_ROWS_CAME}, nobody was refused | {V_FRONT_CAME}, nobody was refused |",
        "the transaction was lost, and {V_REFUSED} of those who came were refused",
        "| connections that one write gives to the copy | {LB_FEW_BOTH} | {LB_HUNDRED_BOTH} | {LB_MANY_BOTH} | {LB_MOST_BOTH} | {LB_TWICE_BOTH} |",
        "| held for | {LB_FEW_HELD} | {LB_HUNDRED_HELD} | {LB_MANY_HELD} | {LB_MOST_HELD} | {LB_TWICE_HELD} |",
        "| the longest that one of them waited | {LB_FEW_WAIT} | {LB_HUNDRED_WAIT} | {LB_MANY_WAIT} | {LB_MOST_WAIT} | {LB_TWICE_WAIT} |",
        "| that is so long after the decision | {LB_FEW_LED} | {LB_HUNDRED_LED} | {LB_MANY_LED} | {LB_MOST_LED} | {LB_TWICE_LED} |",
        "| nobody needs the original or its worker any more after | {LB_FEW_FREE} | {LB_HUNDRED_FREE} | {LB_MANY_FREE} | {LB_MOST_FREE} | {LB_TWICE_FREE} |",
        "| cut off | nobody | nobody | nobody | nobody | up to {LB_TWICE_CUT}, and {LB_TWICE_ALONE_CUT} where nothing was replaced |",
        "| whoever comes gets to HAProxy 3.2 after | {LB_FEW_UP} | {LB_HUNDRED_UP} | {LB_MANY_UP} | {LB_MOST_UP} | {LB_TWICE_UP} |",
        "Of {LB_ROWS} rows none is missing, and none is there twice",
        "the longest wait is {LB_ALONE_WAIT}",
        "nothing was replaced {LB_DEAF_WITHOUT} of them got next to nothing any more at the end",
        "In five with Cleave it was {LB_DEAF}, while 30 more asked",
        "in {LB_TWICE_OK} of {LB_TWICE_N} trials everybody got everything. In the others up to {LB_TWICE_CUT} were cut off, and up to {LB_TWICE_DEAF} got no answers any more at the end",
        "in {LB_TWICE_ALONE_OK} of {LB_TWICE_ALONE_N}, and in the others up to {LB_TWICE_ALONE_CUT} were cut off and up to {LB_TWICE_ALONE_DEAF} got no answers any more",
        "TCP waited in vain {LB_TWICE_VAIN} times",
        "asks for two things in a second it is {LB_PACED_HELD}, and the longest wait {LB_PACED_WAIT}",
        "{TWO_RUNNERS} runners did it {TWO_ROUNDS} times, and in {TWO_KILLED} of them Cleave was killed. {TWO_CLIENTS} clients had {TWO_ROWS} rows written by {TWO_VERSIONS} new versions",
        "How often somebody still got the older version by one node when somebody else had got the newer one by the other: {TWO_OLDER}, and {TWO_LATER} s later at most",
        "{TWO_LOST} of {TWO_ALONE} lost their connection where nothing was replaced, and {TWO_SHARED_LOST} of {TWO_SHARED} in two trials with Cleave",
        "{AGAIN_RUNNERS} runners did that {AGAIN_ROUNDS} times, and in {AGAIN_KILLED} of them Cleave was killed. {AGAIN_CLIENTS} clients had {AGAIN_ROWS} rows written by way of {AGAIN_VERSIONS} new versions",
        "{AGAIN_WRONG} times somebody was told `503`",
        "| they were held for | {M_HELD} | {S_HELD} | {R_HELD} | {P_HELD} |",
        "| the longest that one of them waited | {M_WAIT} | {S_WAIT} | {R_WAIT} | {P_WAIT} |",
        "Without Cleave the new version is there {LATER} s sooner",
        "| the longest that one of them waited | {B_WAIT} | {B_LONG_WAIT} | {B_MOVED_WAIT} |",
        "| whoever comes gets what is new after | {B_NEW} | {B_LONG_NEW} | never |",
        "| the longest that somebody waited who came meanwhile | {B_COME} | {B_LONG_COME} | {B_MOVED_COME} |",
        "| nobody who is connected needs that machine's worker, if a transaction is open for 300 s, after | 300 s | {B_FREE} | 1 s |",
        "| it serves with what is new after | {B_LONG_ITSELF} | {B_LONG_NEW} | never |",
        "| the same, if that transaction is open for 70 s | {B_ITSELF} | {P_UP} | never |",
        "| the new version serves after | {M_UP} | {S_UP} | {R_UP} | {P_UP} |",
        "| the longest that one of these waited | {M_COMER} | {S_COMER} | {R_COMER} | {P_COMER} |",
        "| the new version serves after | {M_UP_WITHOUT} | {S_UP_WITHOUT} | {R_UP_WITHOUT} | {P_UP_WITHOUT} |",
        "| rounds, in each a new version unless Cleave was killed too early | {ROUNDS} |",
        "| in so many something was killed | {KILLED} |",
        "| new versions that came | {VERSIONS} |",
        "| clients | {CLIENTS} |",
        "| rows that somebody was told of, and that are there once | {ROWS} |",
        "| the longest that one of them waited | {WAIT_OTHERS} s |",
        "just after the decision, and only the kernel was left to let in whoever comes new | {WAIT_TOLD} s |",
        "were held, and only the kernel was left to give them back after 11 s | {LONGEST_MOST} s |",
        "| times that a client went on with a copy | {MOVED}, held for {LONG_HELD} |",
        "| processes of the database that did the work | {PROCESSES} |",
        "| {M_REFUSED} of {M_CAME_WITHOUT} were refused | {S_REFUSED} of {S_CAME_WITHOUT} were refused | {R_REFUSED} of {R_CAME_WITHOUT} were refused | {P_REFUSED} of {P_CAME_WITHOUT} were refused |",
        "| {M_CAME}, nobody was refused | {S_CAME}, nobody was refused | {R_CAME}, nobody was refused | {P_CAME}, nobody was refused |",
        "| all there, and each once | {P_ROWS_WITHOUT} |",
        "| those who came one after the other | {P_CAME}, nobody was refused | {P_REFUSED} of {P_CAME_WITHOUT} were refused |",
        "{AFTER} s after the new version served",
        "The longest that one of them waited was {P_WAIT} | were all cut off |",
        "| the new version serves after | {P_UP} | {P_UP_WITHOUT} |",
        "| times that the server was reset | {D_DEATHS} |",
        "and the log has {D_DEATHS} different ones for these",
        "at any moment of the first 12 s of the command, {A_DEATHS} times in all",
        "{A_CLIENTS} clients came, 16 at a time, and {A_LOST} times somebody lost his connection",
        "{A_ROWS} rows were written that somebody was told of",
        "| the original's, before the hold | {A_BEFORE} |",
        "| held, and nobody has them | {A_HELD} |",
        "| decided for the copy | {A_DECIDED} |",
        "| the copy may speak, and nobody has been led there yet | {A_MOVED} |",
        "In the other two with a model everybody was held for {M_OTHERS}",
        "{SHORT} are [in one log](trials/67-release-0.2.6.log)",
        "{A_AFTER} times it was decided already, and {A_AFTER_NOBODY} times of these nobody lost anything",
        "nobody in {A_AFTER_NOBODY_NEXT} of the {A_AFTER}",
        "| led there directly | {A_LED} |",
        "| those who were held need it no more, and it is looked whether anybody does | {A_DIRECT} |",
        "it was {E_DEATHS} times in {E_MINUTES} minutes",
        "{E_LOST} times one of the {E_CLIENTS} clients lost his connection or got none",
        "In none of these {STEPS_ROUNDS} rounds anybody lost his connection or a row",
        "In {L_OLD_ROUNDS} rounds {L_OLD_TWICE} rows were there twice",
        "With that {L_VERSIONS} new versions came, on three runners and on the two servers, {L_ROWS} rows were written, and none of them is there twice",
        "| the three new versions served after | {F_AFTER} |",
        "| those who were connected were held for | {F_HELD}, each of the three times |",
        "| the longest that one of them waited | {F_WAIT_THERE} |",
        "| was committed {F_COMMIT} after it had been opened, by the process",
        "| rows of the {F_CLIENTS} clients | {F_ROWS}, all there, and each once |",
        "| {F_CAME}, nobody was refused, and nobody got an older version than somebody before him |",
        "| the longest that one of these waited | {F_COMER} |",
        "| rounds, in each a new version unless Cleave was killed too early | {G_ROUNDS} |",
        "| in so many something was killed | {G_KILLED} |",
        "| new versions that came | {G_VERSIONS} |",
        "| clients | {G_CLIENTS} |",
        "| rows that somebody was told of, and that are there once | {G_ROWS} |",
        "| the longest wait on each of the runners | {G_LONGEST} |",
        "In half of all these minutes nobody waited longer than {G_HALF}",
        "So it was where somebody waited for {G_MOST}",
        "on {H_RUNNERS} runners for {H_MINUTES} minutes each",
        "| rounds | {H_ROUNDS} |",
        "| of these at one of the {H_STEPS} steps, in turn | {H_AT} |",
        "| and at one of the five between the decision and when nobody goes by way of the original any more | {H_MOVING} |",
        "| in so many something was killed | {H_KILLED} |",
        "| new versions that came | {H_VERSIONS} |",
        "| clients | {H_CLIENTS} |",
        "| rows that somebody was told of, and that are there once | {H_ROWS} |",
        "| the longest wait on each of the runners | {H_LONGEST} |",
        "| | With `cleave replace`, {T_MINUTES} minutes | The same without it, {U_MINUTES} minutes |",
        "| clients | {T_CLIENTS} | {U_CLIENTS} |",
        "| of these lost their connection | {T_LOST} | {U_LOST} |",
        "| rows that somebody was told of, and that are there once | {T_ROWS} | {U_ROWS} |",
        "That is the part that Cleave has in it: {T_HELD} in which nobody speaks",
        "| 1 GiB, 0.6 of it in use | 100 | {Z1_READY} | {Z1_HELD} | {Z1_WAIT} | {Z1_FREE} | {Z1_UP} |",
        "| 2 GiB, 1.6 of it in use | 100 | {Z2_READY} | {Z2_HELD} | {Z2_WAIT} | {Z2_FREE} | {Z2_UP} |",
        "| 4 GiB, 3.3 of it in use | 100 | {Z4_READY} | {Z4_HELD} | {Z4_WAIT} | {Z4_FREE} | {Z4_UP} |",
        "| the same, and 100 MiB of it are written anew in each second | 100 | {ZC_READY} | {ZC_HELD} | {ZC_WAIT} | {ZC_FREE}, but for its worker | {ZC_UP} |",
        "| 1 GiB | 5,000 | {ZM_READY} | {ZM_HELD} | {ZM_WAIT} | {ZM_FREE} | {ZM_UP} |",
        "| nothing of Cleave is there | {C_NO} |",
        "| the original behind the valve, while there is a copy | {C_VALVE} |",
        "| the original when the copy has gone, with the valve still at its tap | {C_GONE} |",
        "| the same machine, moved to the other worker by `vx`, with nothing of Cleave | {C_MOVED} |",
        "| the copy on the other worker | {C_COPY} |",
        "{C_LESS} fewer answers in a second than without Cleave, and the copy {C_LESS_COPY} fewer than the same machine",
        "takes {C_OURS} for each packet, by the kernel's own count, and each of Virtax's own {C_THEIRS}",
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
def log(number):
    found = glob.glob(os.path.join(TOP, f"docs/trials/{number}-*.log"))
    return found[0] if len(found) == 1 else sys.exit(f"BAD  there is no log {number} in docs/trials, or more than one, and what is said is counted from it")


# The short ones and the long ones of this release, and those on two servers, with the program of the day before.
for number, path in ((number, log(number)) for number in (67, 68, 56, 60, 77)):
    for part in re.split(r"(?m)^## ", open(path, errors="replace").read())[1:]:
        order, _, said = part.partition("\n")
        # Of those with a release before on two servers only what a server does that nobody sees at work is told here, and of the
        # ones with this release the first has no end: the pool was full.
        if number in (56, 60) and "LATE=1" not in order or number == 77 and "aws-dies-1 " in order:
            continue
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
N["M_OTHERS"] = " and ".join(f"{ms / 1000:.2f}" for ms in sorted(all_of(r"held for (\d+) ms", KINDS["M"][1][:2]))) + " s"
orders = re.findall(r"(?m)^## (.*)$", open(log(67), errors="replace").read())
N["SHORT"] = sum(bool(re.search(r"/(?:replace|kept)\.sh|try\.sh replace|REPLACE=1 .*/split\.sh", order)) and "WITHOUT=" not in order for order in orders)
# How much later the new version serves, by the numbers in the table, from the least to the most of any server.
apart = [[float(number) for number in N[f"{kind}_UP{more}"].removesuffix(" s").split(" to ")] for kind in KINDS for more in ("", "_WITHOUT")]
N["LATER"] = f"{min(up[0] - without[-1] for up, without in zip(apart[::2], apart[1::2])):.0f} to {max(up[-1] - without[0] for up, without in zip(apart[::2], apart[1::2])):.0f}"
# What else one can do: a load balancer in front and a second machine, or a live move.
B = {what: [f"rows-{what}-{number}" for number in (1, 2, 3)] for what in ("beside", "beside-long", "long", "moved")}
for name in sum(B.values(), []):
    is_right(name)
    if len(re.findall(r"(?m)^    port \d+: whole", trials.get(name, ("", ""))[1])) != 12 or not re.search(r"has (\d+) rows of \1, and 0 of them for the second time", trials[name][1]):
        wrong.append(f"{name}: somebody was cut off, or a row is not as it should be")
N |= {
    "B_WAIT": from_to(all_of(r"nobody waited longer than ([\d.]+) s", B["beside"] + B["beside-long"])),
    "B_LONG_WAIT": from_to(all_of(r"nobody waited longer than ([\d.]+) s", B["long"]), "{:.2f}"),
    "B_COME": from_to(all_of(r"the longest that one of them waited was ([\d.]+) s", B["beside"] + B["beside-long"])),
    "B_LONG_COME": from_to(all_of(r"the longest that one of them waited was ([\d.]+) s", B["long"])),
    "B_MOVED_COME": from_to(all_of(r"the longest that one of them waited was ([\d.]+) s", B["moved"])),
    "B_MOVED_WAIT": from_to(all_of(r"nobody waited longer than ([\d.]+) s", B["moved"])),
    "B_NEW": from_to(all_of(r"whoever comes gets what is new after ([\d.]+) s", B["beside"] + B["beside-long"]), "{:.0f}"),
    "B_LONG_NEW": from_to(all_of(r"([\d.]+) s  it serves", B["long"]), "{:.0f}"),
    "B_ITSELF": from_to(all_of(r"it serves with what is new after ([\d.]+) s", B["beside"]), "{:.0f}"),
    "B_LONG_ITSELF": from_to(all_of(r"it serves with what is new after ([\d.]+) s", B["beside-long"]), "{:.0f}"),
    "B_FREE": from_to(all_of(r"([\d.]+) s  nobody needs the original any more", B["long"]), "{:.0f}"),
}
# One transaction was open before: for how long when all was done, and when it ended.
open_for = all_of(r"it was when all was done, by process \d+, for (\d+) s", KINDS["P"][1])
ended = all_of(r"and it ended by process \d+: 200 1 after ([\d.]+) s", KINDS["P"][1])
N["AFTER"] = from_to([end - before for end, before in zip(ended, open_for)], "{:.0f}", "")
for name in KINDS["P"][1]:
    said = trials.get(name, ("", ""))[1]
    if len(set(re.findall(r"by process (\d+)", said))) != 1 or not re.search(r"has (\d+) rows of \1, and 0 of them for the second time", said):
        wrong.append(f"{name}: the transaction or a row is not as it should be")
N["P_ROWS_WITHOUT"] = from_to(all_of(r"the database has (\d+) rows of", [f"rows-without-{number}" for number in (1, 2, 3)], int), "{}", " of them")
# Three new versions, one after the other, while those who came before stay.
four = [f"rows-four-{number}" for number in (1, 2, 3)]
for name in four:
    is_right(name)
    said = trials.get(name, ("", ""))[1]
    if len(set(re.findall(r"by process (\d+)", said))) != 1 or not re.search(r"has (\d+) rows of \1, and 0 of them for the second time", said) or "14.0, then 16.0, then 16.8, then 18.0" not in said or REFUSED in said:
        wrong.append(f"{name}: a transaction, a row or a version is not as it should be")
serves = [[float(after) + float(took) for after, took in re.findall(r'(?s)--new "[^"]*", after ([\d.]+) s:.*?([\d.]+) s  it serves', trials[name][1])] for name in four if name in trials]
begins = [float(after) for name in four if name in trials for after in re.findall(r'after ([\d.]+) s:', trials[name][1])[:1]]
N |= {
    "FREE": from_to(all_of(r"([\d.]+) s  nobody needs the original any more", sum((names for _, names in KINDS.values()), []) + four + [f"{one}-{number}" for one in ("memory-1", "memory-2", "memory-4", "many-5000") for number in (1, 2)]), "{:.0f}"),
    "F_SPAN": from_to([all[-1] - begin for all, begin in zip(serves, begins)], "{:.0f}"),
    "F_AFTER": ", ".join(from_to([one - begin for one, begin in zip(each, begins)], "{:.0f}", "") for each in zip(*serves)) + " s",
    "F_COMMIT": from_to(all_of(r"and it ended by process \d+: 200 1 after ([\d.]+) s", four), "{:.0f}"),
    "F_CLIENTS": f"{len(four) * 8 * 4:,}",
    "F_ROWS": f"{sum(all_of(r'the database has (\d+) rows of', four, int)):,}",
    "F_CAME": f"{sum(all_of(CAME, four, int)):,}",
    "F_WAIT": f"{math.ceil(max(all_of(r'that one of them waited was ([\d.]+) s', four) + all_of(r'nobody waited longer than ([\d.]+) s', four), default=0) * 10) / 10:.1f}",
    "F_HELD": from_to([ms / 1000 for ms in all_of(r"held for (\d+) ms", four)], "{:.2f}"),
    "F_WAIT_THERE": from_to(all_of(r"nobody waited longer than ([\d.]+) s", four)),
    "F_COMER": from_to(all_of(r"that one of them waited was ([\d.]+) s", four)),
}
# From the decision until the command says that nobody needs the original any more. Two lines before are not enough: that they
# are led there, for the copy answers somebody directly only once it has heard him so, and that those who were held need it no
# more, for somebody may have come just then.
decided = r"([\d.]+) s  given to the copy(?:(?!\bgiven to the copy).)*?([\d.]+) s  nobody needs the original any more"
names = sum((names for _, names in KINDS.values()), []) + four
led = [float(need) - float(given) for name in names if name in trials for given, need in re.findall("(?s)" + decided, trials[name][1])]
if len(led) != len(all_of(r"([\d.]+) s  given to the copy", names)):
    wrong.append(f"only {len(led)} times nobody needed the original any more in the end")
N["LED_MOST"] = f"{sorted(led)[len(led) // 2]:.1f}" if led else "nothing"
N["LED"] = from_to(led, "{:.2f}")
N["LED_MANY"] = from_to([float(need) - float(given) for name in ("many-5000-1", "many-5000-2") for given, need in re.findall("(?s)" + decided, trials[name][1])])
# More memory, more of it written all the time, and more clients.
for kind, what in {"Z1": "memory-1", "Z2": "memory-2", "Z4": "memory-4", "ZC": "churn-4", "ZM": "many-5000"}.items():
    names = [f"{what}-1", f"{what}-2"]
    for name in names:
        is_right(name)
    N |= {
        f"{kind}_READY": from_to(all_of(r"([\d.]+) s  ready to hold", names)),
        f"{kind}_HELD": from_to([ms / 1000 for ms in all_of(r"held for (\d+) ms", names)], "{:.2f}"),
        f"{kind}_FREE": from_to(all_of(r"([\d.]+) s  nobody needs the original any more", names)),
        f"{kind}_UP": from_to(all_of(r"([\d.]+) s  it serves", names), "{:.0f}"),
        f"{kind}_WAIT": from_to(all_of(r"(?:100|5000) clients: .*the longest wait was ([\d.]+) s", names)),
        f"{kind}_COMER": from_to(all_of(r"that one of them waited was ([\d.]+) s", names)),
    }
rows = [name for name, (order, _) in trials.items() if "OF=rows" in order and "long.sh" in order]
# A server that is at work with nothing open: how it was with the program before that, and how it is.
late = [name for name in rows if "LATE=1" in trials[name][0]]
before = {re.search(r"long\.sh (\S+)", part)[1]: part for part in re.split(r"(?m)^## ", open(log(50), errors="replace").read())[1:] if "long.sh" in part}
early, old = [trials[name][1] for name in rows if "DIES=early" in trials[name][0]], before["aws-late-old"]
count = lambda pattern, texts: sum(int(number.replace(",", "")) for text in texts for number in re.findall(pattern, text))
N |= {
    "L_VERSIONS": f"{sum(count - 1 for count in all_of(r'(\d+) versions of the server have answered', late, int)):,}",
    "L_ROWS": f"{sum(all_of(r'the database has (\d+) rows of', late, int)):,}",
    "L_OLD_ROUNDS": len(re.findall(r"(?m)^    round \d+: ", old)),
    "L_OLD_TWICE": count(r"clients, (\d+) of them twice", [old]),
    "E_DEATHS": sum(len(re.findall(r"(?m)^the worker, ", text)) for text in early),
    "E_LOST": count(r"(\d+) times one of them lost his connection", early),
    "E_CLIENTS": f"{count(r'    ([0-9,]+) clients in', early):,}",
    "E_MINUTES": count(r"clients in (\d+) minutes", early),
    "STEPS_ROUNDS": sum(len(re.findall(r"(?m)^    round \d+: .*; killed: \w+, at: \w+$", trials[name][1])) for name in rows if name.startswith("long rows-")),
}
# The same for each step, in the table of docs/replace.md: who was killed there, and how often.
killed_at = [(step, who == "all") for name in rows if name.startswith("long rows-") for who, step in re.findall(r"(?m)^    round \d+: .*; killed: (\w+), at: (\w+)$", trials[name][1])]
table = re.findall(r"(?m)^\| [^|\n]*\(`(\w+)`\)[^|\n]*\| (\d+): [^|\n]*\| (\d+): [^|\n]*\|$", open(os.path.join(TOP, "docs/replace.md")).read())
wrong += [f"docs/replace.md: killed {one} and {all_of_it} times at {step}, not {killed_at.count((step, False))} and {killed_at.count((step, True))}" for step, one, all_of_it in table if (int(one), int(all_of_it)) != (killed_at.count((step, False)), killed_at.count((step, True)))]
if {step for step, _ in killed_at} != {step for step, _, _ in table}:
    wrong.append("docs/replace.md: the table of the steps has others than the log")
# On twelve runners, and on two servers, of which one loses its power.
long, dies = [name for name in rows if name.startswith("long rows-")], [name for name in rows if "DIES=1" in trials[name][0] and name not in late]
for name in {name for name, (order, _) in trials.items() if "long.sh" in order} - {*long, *dies}:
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
# If all of Cleave is killed while everybody is held, only the kernel is left to give them back, after eleven seconds. And
# if that is just after the decision only the kernel is left to let in whoever comes new, after three. How long did anybody
# wait in the minutes that have no such round in them, nor just before or after?
waits, waits_told, given_back, all_waits = [], [], 0, {}
for name in long:
    lines = re.findall(r"(?m)^    ((?:minute|round) \d+: .*)", trials[name][1])
    minutes = [number for number, line in enumerate(lines) if line.startswith("minute")]
    back = [number for number, line in enumerate(lines) if "nobody went on with the copy; killed: all" in line]
    # The decision is a second or two after the command begins, if the round does not say how long after the decision it was.
    told = [number for number, line in enumerate(lines) if re.search(r"\d+ went on .*killed: all, (after (0\.[0-2]\d s from the decision|[0-2]\.\d+ s$)|at: \w+$)", line)]
    given_back += len(back)
    beside, beside_told = ({one for number in some for one in [m for m in minutes if m < number][-1:] + [m for m in minutes if m > number][:2]} for some in (back, told))
    waited = {number: float(re.search(r"([\d.]+) s$", lines[number])[1]) for number in minutes}
    waits += [wait for number, wait in waited.items() if number not in beside | beside_told]
    all_waits[name] = list(waited.values())
    waits_told += [wait for number, wait in waited.items() if number in beside_told - beside]
N |= {"GIVEN_BACK": given_back} | {name: f"{math.ceil(max(some, default=0) * 10) / 10:.1f}" for name, some in (("WAIT_OTHERS", waits), ("WAIT_TOLD", waits_told))}
# The longest with everything of Cleave killed while they were held, and the longest that nothing explains, beside the next.
most = lambda some: f"{math.ceil(max(some, default=0) * 10) / 10:.1f}"
N["LONGEST_MOST"] = most([wait for name in long for wait in all_waits[name] if wait not in waits])
N["WAIT_NEXT"] = most(sorted(waits)[:-1])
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
# And at any moment of the command, on twelve runners: how far it was, and who was cut off by that. Whoever hears nothing any
# more gives up half a minute later, when that worker has often been ended once more. So each of them is counted at the first
# time that it was ended after he had asked. The log of before does not say this of each, so for what is compared with it all
# are counted who were lost until the next time.
seconds = lambda clock: sum(int(part) * weight for part, weight in zip(clock.split(":"), (3600, 60, 1)))
PARTS = {"need the original no more": "DIRECT", "led there directly": "LED", "runs on": "MOVED", "given to the copy": "DECIDED", "held:": "HELD", "": "BEFORE"}
any_moment = open(log(70), errors="replace").read()
parts, until_next = ({name: [] for name in PARTS.values()} for _ in range(2))
for runner in re.split(r"(?m)^=== runner ", any_moment)[1:]:
    if "they are just those that somebody was told of" not in runner or ", 0 of them twice, " not in runner or not re.search(r"(?m)^rows-\d+: OK$", runner):
        wrong.append(f"the loss of power at any moment, runner {runner.split(',')[0]}: not right")
    deaths = [(seconds(clock), at) for clock, at in re.findall(r"(?m)^the worker, [\d.]+ s after it was begun, ([\d:]{8}), at: ?(.*)$", runner)]
    cut = [0] * len(deaths)
    for clock, why in re.findall(r"(?m)^    LOST at ([\d:]{8}) port \S+ (.*)$", runner):
        end = seconds(clock)
        begin = end - (30 if "timed out" in why else int((re.search(r", (\d+) s after it had got", why) or [0, 0])[1]))
        until = [number for number, (at, _) in enumerate(deaths) if at <= end + 1]
        cut[next((number for number in until if deaths[number][0] >= begin - 1), until[-1])] += 1
    gone = [seconds(clock) for clock in re.search(r"(?m)^    at ((?:[\d:]{8} ?)+)", runner)[1].split()]
    for (begin, at), (end, _) in zip(deaths, deaths[1:] + [(math.inf, "")]):
        until_next[next(name for word, name in PARTS.items() if word in at)].append(sum(begin <= one < end for one in gone))
    for (_, at), many in zip(deaths, cut):
        parts[next(name for word, name in PARTS.items() if word in at)].append(many)
N |= {
    "A_DEATHS": f"{sum(map(len, parts.values())):,}",
    "A_LOST": f"{sum(map(sum, parts.values())):,}",
    "A_CLIENTS": f"{count(r'    ([0-9,]+) clients in', [any_moment]):,}",
    "A_ROWS": f"{count(r': ([0-9,]+) rows, each of them said', [any_moment]):,}",
    "A_VERSIONS": f"{count(r'([0-9,]+) versions of the server have answered', [any_moment]) - any_moment.count(chr(10) + '=== runner '):,}",
} | {f"A_{name}": f"{len(some):,} | {some.count(0)} | {sum(some):,}" for name, some in parts.items()} | {
    "A_AFTER": sum(len(parts[name]) for name in ("DECIDED", "MOVED", "LED", "DIRECT")),
    "A_AFTER_NOBODY": sum(parts[name].count(0) for name in ("DECIDED", "MOVED", "LED", "DIRECT")),
    "A_AFTER_NOBODY_NEXT": sum(until_next[name].count(0) for name in ("DECIDED", "MOVED", "LED", "DIRECT")),
}
# The same as the long ones on a bad network, and in the lab where the original's worker dies once nobody needs it.
def runners(number, what):
    all = re.split(r"(?m)^=== runner ", open(log(number), errors="replace").read())[1:]
    for runner in all:
        if "they are just those that somebody was told of" not in runner or ", 0 of them twice, " not in runner or not re.search(r"(?m)^rows-\d+: OK$", runner):
            wrong.append(f"{what}, runner {runner.split(',')[0]}: not right")
    return all


# One program did all of these: the first twelve digits of its sum, as each runner has said it. In the log of the balancer it is the
# first part, and what comes after that is with the release before.
programs = {number: set(re.findall(r"cleave [\d.]+, ([0-9a-f]{12}), vx", open(log(number), errors="replace").read().partition("\n=== from here on 850ab32")[0]))
            for number in (67, 68, 69, 70, 71, 74, 75, 79, 81, 82)}
if len(set.union(*programs.values())) != 1:
    wrong.append(f"not all of these logs are of one program: {programs}")
bad, lab_dies, big = runners(69, "the bad network"), runners(71, "the loss of power in the lab"), runners(75, "above 2 GiB")
for kind, all in (("G", bad), ("DL", lab_dies), ("H", big)):
    N |= {
        f"{kind}_RUNNERS": len(all),
        f"{kind}_VERSIONS": f"{count(r'([0-9,]+) versions of the server have answered', all) - len(all):,}",
        f"{kind}_CLIENTS": f"{count(r'    ([0-9,]+) clients in', all):,}",
        f"{kind}_ROWS": f"{count(r': ([0-9,]+) rows, each of them said', all):,}",
        f"{kind}_LONGEST": from_to([float(wait) for one in all for wait in re.findall(r"nobody lost a connection; the longest wait was ([\d.]+) s", one)]),
        f"{kind}_MOST": f"{max(minutes):.1f} s" if (minutes := [float(wait) for one in all for wait in re.findall(r"longest wait of this minute ([\d.]+) s", one)]) else "nothing",
        f"{kind}_HALF": f"{sorted(minutes)[len(minutes) // 2]:.1f} s" if (minutes := [float(wait) for one in all for wait in re.findall(r"longest wait of this minute ([\d.]+) s", one)]) else "nothing",
        f"{kind}_KILLED": f"{count(r'rounds, in ([0-9,]+) of them the command was killed', all):,}",
        f"{kind}_ROUNDS": f"{count(r'([0-9,]+) rounds, in ', all):,}",
    }
# How often what was going on was ended at each of the steps, with a copy that is made beside the original and moves.
at = re.findall(r"killed: \w+, at: (\w+)", "".join(big))
N |= {"H_STEPS": len(set(at)), "H_AT": len(at), "H_MOVING": sum(one in ("understands", "understood", "far", "led", "moved") for one in at), "H_MINUTES": count(r"clients in (\d+) minutes", big) // len(big), "H_RUNNERS": ("none", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve")[len(big)]}
N["DL_DEATHS"] = sum(len(re.findall(r"(?m)^the worker, ", one)) for one in lab_dies)
# On a network that is silent for long some are lost, with Cleave and without. But no row is, nor is any there twice.
silent = re.split(r"(?m)^=== runner ", open(log(74), errors="replace").read())[1:]
for kind, all in (("T", [one for one in silent if "WITHOUT=1" not in one]), ("U", [one for one in silent if "WITHOUT=1" in one])):
    for one in all:
        less = [there for told, there in re.findall(r"< \d+\|(\d+)\|\S+ .*?> \d+\|(\d+)\|", one) if int(there) < int(told)]
        if less or ", 0 of them twice, " not in one:
            wrong.append(f"the silent network, runner {one.split(',')[0]}: a row is missing, or there twice")
    held = [int(ms) / 1000 for one in all for both in re.findall(r"with a copy, held for (\d+) to (\d+) ms", one) for ms in both]
    N |= {
        f"{kind}_MINUTES": " or ".join(sorted(set(re.findall(r"clients in (\d+) minutes", "".join(all))))),
        f"{kind}_CLIENTS": f"{count(r'    ([0-9,]+) clients in', all):,}",
        f"{kind}_LOST": len(re.findall(r"(?m)^    LOST at ", "".join(all))),
        f"{kind}_ROWS": f"{count(r'clients in .*?: ([0-9,]+) rows, ', all):,}",
        f"{kind}_HELD": from_to(held),
    }
# Since release 0.2.4 the long ones say of each client how many rows he was told of: here they are added up once more, and "!"
# would be somebody of whom the database has another number.
counted = clients_counted = 0
for number in range(68, 78):
    for path in glob.glob(os.path.join(TOP, f"docs/trials/{number}-*.log")):
        for part in re.split(r"(?m)^## ", open(path, errors="replace").read())[1:]:
            each = " ".join(re.findall(r"(?m)^    = (.*)$", part)).split()
            if not each or "SILENT=" in part.split("\n")[0]: # there some are lost, and that is counted above
                continue
            total = sum(int(re.match(r"\d+:(\d+)", one)[1]) for one in each)
            has = re.search(r"the database has (\d+) rows of (\d+) clients", part)
            # If the server died early there may be rows more, of somebody who was cut off before he was told, perhaps of his first.
            total += (more := count(r"(\d+) rows more were there", [part]))
            if not has or str(total) != has[1] or not 0 <= int(has[2]) - len(each) <= more or any("!" in one for one in each) or len({one.split(":")[0] for one in each}) != len(each):
                wrong.append(f"{os.path.basename(path)}, {part.split(chr(10))[0]}: the clients one by one have {total} rows, and the database has {has and has[1]}")
            counted, clients_counted = counted + total, clients_counted + len(each)
N |= {"EACH_ROWS": f"{counted:,}", "EACH_CLIENTS": f"{clients_counted:,}"}
# The load balancer itself: HAProxy by HTTP, with two PostgREST behind it, and by TCP, with servers of ours. With 1,000 clients it
# has been tried once more with Cleave killed at each of some steps. 5,000 who ask as fast as they can are too many for the runner,
# with Cleave and without, and these are only told.
parts = [part.partition("\n")[::2] for part in re.split(r"(?m)^## ", open(log(79), errors="replace").read())[1:]]
STEPS = "held|checked|given|direct|new|started"
OFTEN = {r"front-\d": 9, r"front-many-\d": 9, r"front-without-\d": 9, r"balancer-\d": 9, r"balancer-5000-\d": 6, rf"balancer-(?:{STEPS})": 12, r"balancer-alone-\d": 2, r"balancer-10000-\d": 14, r"balancer-alone-10000-\d": 6, r"paced-5000-\d": 6}
too_fast = [(order, said) for order, said in parts if "MANY=5000 " in order and "PACE=" not in order]
L = {name: [(order, said) for order, said in parts if (order, said) not in too_fast and re.search(rf"\.sh {name} ", order)] for name in OFTEN}
for name, often in OFTEN.items():
    if len(L[name]) != often:
        wrong.append(f"the load balancer: {len(L[name])} trials of {name}, not {often}")
    for order, said in L[name]:
        one = re.search(r"\.sh (\S+)", order)[1]
        if "-10000-" not in name and not re.search(rf"(?m)^{one}: OK$", said):  # so many are too many, and that is said
            wrong.append(f"{one} was not right")
        if "without" in one and len(re.findall(r"(?m)^    port \d+: (?!whole)", said)) < 40:
            wrong.append(f"{one}: not all were cut off")
for kind, name in {"FEW": r"front-\d", "HUNDRED": r"front-many-\d", "MANY": r"balancer-\d", "MOST": r"balancer-5000-\d", "TWICE": r"balancer-10000-\d", "PACED": r"paced-5000-\d", "ALONE": r"balancer-alone-\d", "STEPS": rf"balancer-(?:{STEPS})"}.items():
    said = [said for _, said in L[name]]
    all = lambda pattern: [float(number.replace(",", "")) for one in said for number in re.findall(pattern, one)]
    both = [int(a) + int(b or 0) for one in said for a, b in re.findall(r"given to the copy .*?: (\d+) connections(?:, and (\d+) beside them)?", one)]
    N |= {
        f"LB_{kind}_BOTH": from_to(both, "{:,.0f}", ""),
        f"LB_{kind}_HELD": from_to([ms / 1000 for ms in all(r"held for (\d+) ms")], "{:.2f}"),
        f"LB_{kind}_WAIT": from_to([max(map(float, re.findall(rf"(?:nobody waited longer than|the longest wait was{'|the longest that one of them waited was' * (kind == 'TWICE')}) ([\d.]+) s", one)), default=0) for one in said], "{:.1f}"),
        f"LB_{kind}_FREE": from_to(all(r"([\d.]+) s  nobody needs the original any more"), "{:.0f}"),
        f"LB_{kind}_UP": from_to(all(r"([\d.]+) s  it serves"), "{:.0f}"),
        f"LB_{kind}_LED": from_to([float(need) - float(given) for one in said for given, need in re.findall("(?s)" + decided, one)], "{:.1f}"),
    }
rows = [re.search(r"has (\d+) rows of (\d+), and 0 of them for the second time", said) for name in (r"front-\d", r"front-many-\d") for _, said in L[name]]
if any(one is None or one[1] != one[2] for one in rows):
    wrong.append("the load balancer: a row is missing, or there twice")
deaf = {without: sorted(max(map(int, re.findall(r"no: (\d+) get no answers", said))) for order, said in too_fast if ("WITHOUT=" in order) == without) for without in (False, True)}
NUMBERS = "none one two three four five six seven eight nine ten eleven twelve thirteen fourteen".split()
for kind, name in {"TWICE": r"balancer-10000-\d", "TWICE_ALONE": r"balancer-alone-10000-\d"}.items():
    said = [said for _, said in L[name]]
    bad = [one for one in said if not re.search(r"(?m)^balancer-\S+: OK$", one)]
    N |= {
        f"LB_{kind}_N": NUMBERS[len(said)],
        f"LB_{kind}_OK": NUMBERS[len(said) - len(bad)],
        f"LB_{kind}_BAD": NUMBERS[len(bad)],
        f"LB_{kind}_CUT": f"{max((int(number) for one in bad for number in re.findall(r"(?m)^    wrong: .* and (\d+) in all$", one)), default=0):,}",
        f"LB_{kind}_DEAF": f"{max((int(number) for one in bad for number in re.findall(r"no: (\d+) get no answers", one)), default=0):,}",
    }
N["LB_TWICE_VAIN"] = from_to([int(number) for name in (r"balancer-10000-\d", r"balancer-alone-10000-\d") for _, said in L[name] for number in re.findall(r"TCPTimeouts (\d{3,})", said)], "{:,}", "")
N |= {
    "LB_ROWS": f"{sum(int(one[1]) for one in rows if one):,}",
    "LB_CAME": f"{sum(int(number) for those in L.values() for order, said in those if 'WITHOUT=' not in order for number in re.findall(CAME, said)):,}",
    "LB_DEAF": from_to(deaf[False], "{:,}", ""),
    "LB_DEAF_LED": f"{max(float(need) - float(given) for _, said in too_fast for given, need in re.findall('(?s)' + decided, said)):.0f} s",
    "LB_DEAF_WITHOUT": " and ".join(map(str, deaf[True])),
}
words_of = lambda number: "None One Two Three Four Five Six Seven Eight Nine Ten Eleven Twelve".split()[number] if number < 13 else str(number)
# Two ingress nodes, each with an address of its own. Where two clients may come by the same port of theirs to both somebody is
# lost with Cleave and without, and that is only told. The others had to be right.
two = [part for part in re.split(r"(?m)^(?==== runner )", open(log(80), errors="replace").read()) if part.startswith("=== runner")]
apart = [part for part in two if "got an older one than somebody else had got by the other address" in part]
alone = [part for part in two if re.search(r"(?m)^## .*WITHOUT=1", part)]
shared = [part for part in two if part not in apart and part not in alone]
if any(not re.search(r"(?m)^rows-\d+: OK$", part) for part in apart):
    wrong.append("two ingress nodes: one was not right")
several = lambda parts, pattern: sum(int(number.replace(",", "")) for part in parts for number in re.findall(pattern, part))
N |= {
    "TWO_ROUNDS": several(apart, r"(?m)^    (\d+) rounds, in"),
    "TWO_KILLED": several(apart, r"(?m)^    \d+ rounds, in (\d+) of them the command was killed"),
    "TWO_VERSIONS": several(apart, r"(?m)^    (\d+) versions of the server have answered") - len(apart),
    "TWO_CLIENTS": f"{several(apart, r'(?m)^    ([0-9,]+) clients in '):,}",
    "TWO_ROWS": f"{several(apart, r'(?m)^    the database has ([0-9]+) rows'):,}",
    "TWO_RUNNERS": len(apart),
    "TWO_OLDER": several(apart, r"(?m)^    (\d+) times somebody got an older one"),
    "TWO_LATER": f"{max([float(one) for part in apart for one in re.findall(r'by the other address before he came, up to ([0-9.]+) s later', part)], default=0):.2f}",
    "TWO_LOST": len(re.findall(r"(?m)^    LOST at", "".join(alone))),
    "TWO_SHARED_LOST": len(re.findall(r"(?m)^    LOST at .*broken off", "".join(shared))),
    "TWO_SHARED": f"{several(shared, r'(?m)^    ([0-9,]+) clients in '):,}",
    "TWO_ALONE": f"{several(alone, r'(?m)^    ([0-9,]+) clients in '):,}",
}
# Virtax gets a newer release while people are connected, and then the machine gets the kernel that came with it.
floats_of = lambda parts, pattern: [float(one) for part in parts for one in re.findall(pattern, part)]
newer = [part for part in re.split(r"(?m)^(?==== runner )", open(log(82), errors="replace").read()) if "NEWER=" in part]
bare = [part for part in newer if "WITHOUT=1" in part]
newer = [part for part in newer if part not in bare]
V = {"ROWS": [part for part in newer if re.search(r"(?m)^## .* rows$", part)], "FRONT": [part for part in newer if re.search(r"(?m)^## .* fronts$", part)]}
if sum(map(len, V.values())) != len(newer) or any(not re.search(r"(?m)^newer-[\w-]+: OK$", part) for part in newer + bare):
    wrong.append("a newer Virtax: one was not right")
kernels = lambda parts, pattern: {one for part in parts for one in re.findall(pattern, part)}
older, later = kernels(newer, r"its kernel was (\w+), and is"), kernels(newer, r"its kernel is (\w+) now")
if older != kernels(newer, r"its kernel was \w+, and is (\w+)") | kernels(newer, r"that of the copy is (\w+)") or len(older) != 1 or len(later) != 1 or older & later:
    wrong.append("a newer Virtax: the kernels are not those that are told")
N |= {"V_OLD": older.pop(), "V_NEW": later.pop(), "V_N": words_of(len(newer)), "V_TOOK": from_to(floats_of(newer + bare, r" after ([\d.]+) s, on the control node"), "{:.0f}")}
N["V_REFUSED"] = several(bare, r"; (\d+) were refused")
N["V_WAIT_MOST"] = f"{max(floats_of(newer, r'nobody waited longer than ([\d.]+) s') + floats_of(newer, r'the longest that one of them waited was ([\d.]+) s; nobody was refused')):.1f}"
for kind, parts in V.items():
    N |= {
        f"V_{kind}_N": words_of(len(parts)),
        f"V_{kind}_TOOK": from_to(floats_of(parts, r" after ([\d.]+) s, on the control node"), "{:.0f}"),
        f"V_{kind}_HELD": from_to([number / 1000 for number in floats_of(parts, r"held for (\d+) ms")], "{:.2f}"),
        f"V_{kind}_WAIT": from_to(floats_of(parts, r"nobody waited longer than ([\d.]+) s"), "{:.1f}"),
        f"V_{kind}_MOVES": from_to([max(floats_of([part], r"longest wait ([\d.]+) s before")) for part in parts], "{:.1f}"),
        f"V_{kind}_GIVEN": from_to([int(one) + int(other) for part in parts for one, other in re.findall(r"given to the copy \w+: (\d+) connections, and (\d+) beside", part)], "{}", ""),
        f"V_{kind}_FREE": from_to(floats_of(parts, r"([\d.]+) s  nobody needs the original any more"), "{:.0f}"),
        f"V_{kind}_UP": from_to(floats_of(parts, r"([\d.]+) s  it serves: whoever"), "{:.0f}"),
        f"V_{kind}_DONE": f"{several(parts, r'the database has (\d+) rows of'):,}",
        f"V_{kind}_CAME": f"{several(parts, r'(?m)^    (\d+) came one after the other'):,}",
        f"V_{kind}_LATE": from_to(floats_of(parts, r"the longest that one of them waited was ([\d.]+) s; nobody was refused"), "{:.1f}"),
    }
# The load balancer, again and again. Once everything of Cleave was killed while all were held, and by then the balancer had given
# its servers up: that is told, and anything else that is wrong is not.
again = [part for part in re.split(r"(?m)^(?==== runner )", open(log(81), errors="replace").read()) if part.startswith("=== runner")]
lost = re.findall(r"(?m)^    LOST at [^\n]*", "".join(again))
if any("they are just those that somebody was told of" not in part for part in again) or any("503 Service Unavailable" not in one for one in lost):
    wrong.append("the load balancer again and again: one was not right, and not for the reason that is told")
N |= {
    "AGAIN_RUNNERS": words_of(len(again)),
    "AGAIN_ROUNDS": several(again, r"(?m)^    (\d+) rounds, in"),
    "AGAIN_KILLED": several(again, r"(?m)^    \d+ rounds, in (\d+) of them the command was killed"),
    "AGAIN_VERSIONS": several(again, r"of them twice, written by (\d+) versions") - len(again),
    "AGAIN_CLIENTS": f"{several(again, r'(?m)^    ([0-9,]+) clients in '):,}",
    "AGAIN_ROWS": f"{several(again, r'(?m)^    the database has ([0-9]+) rows'):,}",
    "AGAIN_WRONG": several(again, r"rows, (\d+) wrong"),
}
# What a packet costs: the same clients with nothing of Cleave there, with the valve and the edge, and at a copy. And how long
# each of the programs took for one packet, by the kernel's own count: ours, and those of Virtax that were there as well.
WHERE = {"NO": "without Cleave", "VALVE": "the original, behind the valve", "COPY": "the copy, on the other worker", "GONE": "the original, once the copy has gone", "MOVED": "without Cleave, moved to the other worker by vx"}
said = open(log(78), errors="replace").read()
if re.findall(r"(?m)^aws-cost-\d: (.*)$", said) != ["OK", "OK"]:
    wrong.append("what a packet costs: not right")
for kind, where in WHERE.items():
    answers, half, bits = (sorted(map(float, re.findall(rf"(?m)^    {where}, {what}", said))) for what in (r"(\d+) answers", r"\d+ answers of 128 bytes a second, half of them within (\d+) us", r"([\d.]+) Gbit/s"))
    N |= {f"C_{kind}": f"{answers[0]:,.0f} to {answers[-1]:,.0f} | {half[0] / 1000:.2f} to {half[-1] / 1000:.2f} ms | {bits[0]:g} to {bits[-1]:g} Gbit/s", f"C_{kind}_MIDDLE": sum(answers[2:4]) / 2}
slower = lambda one, other: f"{100 - 100 * N[f'C_{one}_MIDDLE'] / N[f'C_{other}_MIDDLE']:.0f}%"
N |= {"C_LESS": slower("VALVE", "NO"), "C_LESS_COPY": slower("COPY", "MOVED")}
for kind, names in {"C_OURS": "original_in original_out edge_in edge_out", "C_THEIRS": "at_the_edge from_other_host at_the_machine back_out"}.items():
    N[kind] = from_to([int(ns) / 1000 for name in names.split() for ns in re.findall(rf"(?m)^        {name}: \d+ packets, (\d+) ns each", said)], "{:.2f}", " µs")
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
