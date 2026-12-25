#!/usr/bin/env python3
"""What the viewers of a stream have seen, against what was in it: lab/seen.py DIRECTORY VIEWER...

DIRECTORY has what lab/stream.sh wrote down: `packets` and `pictures` of the video itself, and of each viewer
VIEWER.seen. Whoever began to watch has to see everything from there to the end, once and in order. Only the very last
piece may be missing: ffmpeg keeps each one back until it sees what comes after it. It ends with 1 if one has not.
"""
import sys

RATE = 25
directory, viewers = sys.argv[1], sys.argv[2:]
whole = True


def checksums(name, stream):
    lines = [line for line in open(f"{directory}/{name}") if line.startswith(f"{stream},")]
    return [line.split()[-1] for line in lines]


def came(name):
    """When each packet or picture came, of which stream it is, and its checksum."""
    for line in open(f"{directory}/{name}.seen"):
        up, _, rest = line.partition(" ")
        if rest[:2] in ("0,", "1,"):
            yield float(up), rest[0], rest.split()[-1]


def watched(name, of, streams):
    """Everything that this one was sent, compared by checksum."""
    global whole
    seen, words = list(came(name)), []
    for stream, what in streams.items():
        there, its = checksums(of, stream), [(up, sum) for up, one, sum in seen if one == stream]
        number = {sum: at for at, sum in enumerate(there)}
        begins = number.get(its[0][1]) if its else None
        if begins is None:
            whole = False
            words.append(f"no {what} of this video")
            continue
        missing = len(set(there[begins:-1]) - {sum for _, sum in its})
        right = [sum for _, sum in its] in (there[begins:], there[begins:-1])
        whole &= right
        words.append(f"{len(its)} {what} from number {begins} on, " + ("all of them and in order" if right else f"{missing} missing"))
        if of == "packets" and stream == "0":
            words.append(f"none for {max(b - a for (a, _), (b, _) in zip(its, its[1:])):.2f} s at most")
    print(f"{name}: " + "; ".join(words))


def played(name):
    """What a player's own clock says. It has to go on as time does, for as long as there is video."""
    global whole
    last, still, jumped, since = None, 0, 0, 0
    for line in open(f"{directory}/{name}.seen"):
        up, clock, *_ = line.split() + ["", ""]
        if clock.count(":") != 2:
            continue
        hours, minutes, seconds = clock.split(":")
        at, up = int(hours) * 3600 + int(minutes) * 60 + float(seconds), float(up)
        if last is not None and at != last:
            still, jumped = max(still, up - since), max(jumped, abs(at - last))
        if at != last:
            last, since = at, up
    print(f"{name}: the picture stood still for {still:.2f} s at most, and jumped by {jumped:.2f} s at most")
    whole &= last is not None and still < 0.5 and jumped < 0.5


for viewer in viewers:
    if viewer.startswith("play"):
        played(viewer)
    elif viewer.startswith("hls"):
        watched(viewer, "pictures", {"0": "pictures"})
    else:
        watched(viewer, "packets", {"0": "pictures", "1": "pieces of sound"})
sys.exit(not whole)
