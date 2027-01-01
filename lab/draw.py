#!/usr/bin/env python3
"""lab/draw.py WITH WITHOUT GIVEN >docs/replace.svg

The picture of `cleave replace` in the README. WITH and WITHOUT are what everybody got and when, in two trials of
lab/replace.sh, once with Cleave and once without (`told` in the directory of the trial; ours are in docs/trials). GIVEN
is when the clients went on with the copy, in seconds after the command, as Cleave has said it.
"""
import sys

FROM, TO, LEFT, RIGHT = -10, 64, 132, 976  # seconds after the command, and where they are in the picture
OLD, COPY, NEW, DIM = "#f2f2ee", "#ff7a45", "#3f9bf0", "#9b9b96"
SANS = "-apple-system, BlinkMacSystemFont, 'Segoe UI', Helvetica, Arial, sans-serif"
READERS, ROW = 8, 11

at = lambda when: round(LEFT + (min(max(when, FROM), TO) - FROM) / (TO - FROM) * (RIGHT - LEFT), 1)
line = lambda way, colour, width: f'<path d="{way}" stroke="{colour}" stroke-width="{width}"/>'


def text(x, y, words, size=13, fill=DIM, weight=400, anchor="start"):
    return f'<text x="{x}" y="{y}" font-size="{size}" font-weight="{weight}" fill="{fill}" text-anchor="{anchor}">{words}</text>'


def panel(title, file, given, top):
    pieces, whole, comers = {}, 0, []
    for kind, *rest in (row.rstrip("\n").split("\t") for row in open(file)):
        if kind == "piece" and int(rest[1]) < READERS:
            pieces.setdefault(int(rest[1]), []).append(float(rest[0]))
        elif kind == "end" and int(rest[1]) < READERS:
            whole += rest[2] == "whole"
        elif kind == "comer":
            comers.append((float(rest[0]), float(rest[1]), rest[2]))
    by = lambda when: COPY if given and when > given else OLD
    ways = {}
    for number, times in pieces.items():  # a line, as long as something comes at least every 0.4 s
        y, begins = top + 52 + number * ROW, 0
        for one in range(1, len(times) + 1):
            if one == len(times) or times[one] - times[one - 1] > 0.4 or by(times[one]) != by(times[begins]):
                if times[one - 1] > FROM and times[begins] < TO:
                    ways[by(times[begins]), 3] = ways.get((by(times[begins]), 3), "") + f"M{at(times[begins])} {y}H{at(times[one - 1])}"
                begins = one
    y, refused, first = top + 52 + READERS * ROW + 14, 0, comers[0][2]
    for came, took, heard in comers:
        refused += heard == "refused"
        if FROM <= came + took <= TO:
            colour = DIM if heard == "refused" else by(came + took) if heard == first else NEW
            ways[colour, 2] = ways.get((colour, 2), "") + (f"M{at(came)} {y + 5}v4" if heard == "refused" else f"M{at(came + took)} {y}v14")
    said = ("all eight" if whole == READERS else f"{whole or 'none'} of the eight") + " got the whole answer, " + (f"{refused} of {len(comers)} were refused" if refused else "nobody was refused")
    print(f"{title}: {said}", file=sys.stderr)
    out = f'<rect x="8" y="{top}" width="984" height="180" rx="6" fill="#1c1c1f"/>' + text(24, top + 28, title, 16, OLD, 600) + text(RIGHT, top + 28, said, 14, "#b9b9b4", anchor="end")
    out += text(24, top + 95, f"{READERS} people read") + text(24, y + 11, "others come")
    out += f'<path d="M{at(0)} {top + 44}V{top + 170}" stroke="#636367" stroke-dasharray="2 5"/>'
    return out + "".join(line(way, *how) for how, way in ways.items())


out, x = "", 24
for colour, words in ((OLD, "the old version"), (COPY, "the old version, in the copy"), (NEW, "the new version"), (DIM, "refused")):
    out += line(f"M{x} 27h18", colour, 4) + text(x + 26, 32, words, 14, "#b9b9b4")
    x += 56 + len(words) * 7
out += panel("cleave replace", sys.argv[1], float(sys.argv[3]), 54) + panel("Started again without Cleave", sys.argv[2], None, 246)
out += "".join(text(at(when), 446, f"{when} s" if when else "the command", 12, anchor="middle") for when in range(0, TO, 10))
says = "Eight people read what a server writes while it gets a new version. With cleave replace they read on, and whoever comes is served. Started again without Cleave all eight are cut off."
print(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 460" fill="none" font-family="{SANS}" role="img" aria-label="{says}"><rect width="1000" height="460" rx="8" fill="#141416"/>{out}</svg>')
