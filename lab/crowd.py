#!/usr/bin/env python3
"""Clients of a server that divides, and what they got: every one on one connection from beginning to end.

    crowd.py answers ADDRESS DIRECTORY MANY PIECES   ask a language model (llama-server) and read its answers
    crowd.py shells ADDRESS DIRECTORY MANY LINES     work in a terminal over SSH, and leave when that many lines are done
    crowd.py files ADDRESS DIRECTORY MANY SHA256     fetch the same big file over HTTP, and see if it is that one
    crowd.py sum DIRECTORY FROM TO [OTHER]           how fast it came before FROM and after TO, and if it was all there;
                                                     and if it is the same as in another directory

Every piece is written down with the time it came, in seconds since the machine where this runs has started.
"""

import hashlib, http.client, json, os, subprocess, sys, threading, time

QUESTIONS = [
    "Explain to a child why the sky is blue.",
    "Write a short story about a lighthouse keeper and a whale.",
    "How do I bake bread without yeast? Give every step.",
    "Describe how a refrigerator works.",
    "Tell me about the history of the bicycle.",
    "What should I pack for a week of hiking in the mountains?",
    "Write a letter to a friend who has moved to another city.",
    "Explain what a database transaction is, with an example.",
    "Give me a plan for learning to play the piano.",
    "Why do cats purr?",
    "Describe a day in the life of a baker.",
    "How does a sailing boat go against the wind?",
]


def now():
    return round(time.clock_gettime(time.CLOCK_BOOTTIME), 3)


def answers(address, number, pieces, tell):
    """What the server has read and written so far for each is in its memory only."""
    question = QUESTIONS[number % len(QUESTIONS)]
    prompt = f"<|im_start|>user\n{question}<|im_end|>\n<|im_start|>assistant\n"
    order = {"prompt": prompt, "stream": True, "n_predict": int(pieces), "temperature": 0, "ignore_eos": True, "cache_prompt": False}
    line = http.client.HTTPConnection(address, 8080, timeout=60)
    line.request("POST", "/completion", json.dumps(order), {"Content-Type": "application/json"})
    tell(by=line.sock.getsockname()[1], asks=question)
    for event in line.getresponse():
        if event.startswith(b"data: "):
            event = json.loads(event[6:])
            tell(event["content"])
            if event["stop"]:
                return "whole"
    return "it stopped in the middle"


def shells(address, number, lines, tell):
    """A shell knows what it has been told, and counts. Its work takes a processor, and is lost with it."""
    work = "n=0; while n=$((n+1)); do head -c 12000000 /dev/zero | sha256sum >/dev/null; echo \"$n\"; done"
    words = ["ssh", "-tt", "-o", "StrictHostKeyChecking=no", "-o", "UserKnownHostsFile=/dev/null", "-o", "LogLevel=ERROR", f"root@{address}"]
    ssh = subprocess.Popen(words, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)

    def says(line):
        ssh.stdin.write(line + "\n")
        ssh.stdin.flush()

    says("stty -echo; PS1=; echo by ${SSH_CLIENT}")
    said = iter(ssh.stdout.readline, "")
    by = next(line for line in said if line.startswith("by "))
    tell(by=int(by.split()[2]), asks="a shell")
    says(f"mine=secret-{number}; {work}")
    done = 0
    for line in said:
        if line.strip().isdigit():
            if int(line) != done + 1:
                return f"after {done} came {line.strip()}"
            done += 1
            tell(line.strip())
            if done == int(lines):
                break
    says("\x03")
    says("echo it is $mine; exit")
    for line in said:
        if line.startswith("it is "):
            ssh.wait(20)
            return "whole" if line.strip() == f"it is secret-{number}" else f"the shell knows something else: {line.strip()}"
    return f"it stopped after {done}"


def files(address, number, sha256, tell):
    line = http.client.HTTPConnection(address, 80, timeout=60)
    line.request("GET", "/file")
    tell(by=line.sock.getsockname()[1], asks="the file")
    got, since, some = hashlib.sha256(), time.monotonic(), 0
    with line.getresponse() as answer:
        while data := answer.read1(1 << 18):
            got.update(data)
            some += len(data)
            if time.monotonic() - since > 0.05:  # not every packet has a line
                tell(some)
                since, some = time.monotonic(), 0
    return "whole" if got.hexdigest() == sha256 else "it is another file"


def one(kind, address, place, number, what):
    with open(f"{place}/{number}.seen", "w", buffering=1) as out:

        def tell(piece=None, **facts):
            print(json.dumps(facts or [now(), piece]), file=out)

        try:
            end = globals()[kind](address, number, what, tell)
        except Exception as error:
            end = f"broken off: {error!r}"
        tell(end=end)


def read(place):
    all = {}
    for name in sorted(os.listdir(place), key=lambda name: (len(name), name)):
        if name.endswith(".seen"):
            lines = [json.loads(line) for line in open(f"{place}/{name}") if line.endswith("\n")]
            pieces = [line for line in lines if isinstance(line, list)]
            facts = {name: what for line in lines if isinstance(line, dict) for name, what in line.items()}
            all[name] = facts | {"pieces": pieces}
    return all


def total(place, begins, ends, other=None):
    all, others = read(place), read(other) if other else {}
    good, before, after = bool(all), [], []
    for name, one in all.items():
        times = [when for when, _ in one["pieces"]]
        is_file = one.get("asks") == "the file"
        unit = "MB" if is_file else "pieces"

        def speed(which):
            some = [(when, piece / 1e6 if is_file else 1) for when, piece in one["pieces"] if which(when)]
            return sum(size for _, size in some[1:]) / (some[-1][0] - some[0][0]) if len(some) > 2 else None

        # The first seconds are not like the others: all have only just come.
        was, is_now = speed(lambda when: times[0] + 2 < when < begins), speed(lambda when: when > ends)
        gap = max((later - when for when, later in zip(times, times[1:])), default=0)
        same = ""
        if others:
            text = lambda one: [piece for _, piece in one["pieces"]]
            same = ", word for word as without" if text(one) == text(others[name]) else ", other words than without"
        end = one.get("end", "still going on")
        good &= end == "whole"
        before += [was] * (was is not None)
        after += [is_now] * (is_now is not None)
        show = lambda speed: "   - " if speed is None else f"{speed:5.2f}"
        print(f"port {one.get('by')}: {end}, {len(times)} pieces, {show(was)} {unit} a second before, {show(is_now)} after, longest wait {gap:.2f} s{same}")
    if before and after:
        was, is_now = sum(before) / len(before), sum(after) / len(after)
        print(f"{len(all)} of them: {was:.2f} {unit} a second for each before, {is_now:.2f} after, {is_now / was:.2f} times as many")
    sys.exit(not good)


match sys.argv[1:]:
    case ["sum", place, begins, ends, *other]:
        total(place, float(begins), float(ends), *other)
    case ["answers" | "shells" | "files" as kind, address, place, many, what]:
        os.makedirs(place, exist_ok=True)
        all = [threading.Thread(target=one, args=(kind, address, place, number, what)) for number in range(int(many))]
        for thread in all:
            thread.start()
        for thread in all:
            thread.join()
        open(f"{place}/over", "w").close()
    case _:
        sys.exit(__doc__)
