# `cleave replace`, tried

On Virtax 0.1.24, on GitHub's runners, with two workers and an ingress node ([lab/README.md](../lab/README.md)). What
the command does, and every option: [commands.md](commands.md#cleave-replace). Why nobody falls between the two:
[design.md](design.md#the-original-starts-again). The logs are in [trials](trials).

## What it is for

A server gets a new version while people are connected to it: they read an answer that takes a minute, work in a
terminal, or listen to something. Whoever starts the server again cuts all of them off. A second server beside it takes
those who come next, but it does not free the first one. That can be stopped only when the last of its clients has gone,
and until then its machine gets no new kernel, no more memory and no new version.

With `cleave replace` the clients leave, with a copy of what the machine was. The machine itself starts again a few
seconds later, with what is new on it. It keeps its name, its address, its public port and its disk. Those who were
connected notice a pause, and go on with the old version for as long as they like.

If the new version is an image, and the machine has nothing that the image does not have, start a new machine from it
and send the new ones there: [what one can do instead](design.md#why-not-another-way).

## Two servers as their makers ship them

`lab/replace.sh` has a server in a machine with one processor, and eight clients outside the cluster, who come by a
public port. After twelve seconds it gets something new. One after the other comes all the while, four or five in a
second, and asks what the server is. Four more come at the end.

| | llama.cpp's server gets a bigger model | OpenSSH gets other settings |
| --- | --- | --- |
| Eight clients | read an answer of 900 words and parts of words | work in a terminal, in which 80 lines come |
| **`cleave replace`**, three times | all 24 got everything | all 24 got everything |
| they were held for | 0.58 to 0.63 s | 0.81 to 0.95 s |
| the longest that one of them waited | 1.2 s | 2.4 s |
| the new version serves after | 22 to 23 s | 10 to 15 s |
| those who came one after the other | 870, and nobody was refused | 739, and nobody was refused |
| the longest that one of these waited | 1.1 s | 1.6 s |
| **Started again without Cleave**, three times | all 24 answers were broken off | all 24 terminals were gone |
| the new version serves after | 8 s | 1 to 2 s |
| those who came one after the other | 82 of 865 were refused | one of 757 was cut off |

While nothing else goes on, a line comes to each terminal every 0.8 s. The first of the three times without Cleave was
on Virtax 0.1.23.

The command, and what it says ([log](trials/33-virtax-0.1.24.log)):

```
$ cleave replace box --port 8080 --to worker-1 --edge "docker exec -i ingress-0" \
    --new "ln -sf /SmolLM2-360M-Instruct-Q8_0.gguf /model" --ready "curl -sf http://127.0.0.1:8080/health"
   0.240 s  8 of 8 connections may leave
   5.309 s  ready to hold
   5.475 s  held: nobody speaks on 8 connections, the other 0 go on
   6.015 s  given to the copy mch_758397945db882f5e8c8: 8 connections, held for 596 ms
   9.040 s  the copy runs on worker-1
   9.500 s  21 connections from outside need the original no more
   9.700 s  nobody needs the original any more
  10.801 s  it is stopped
  12.303 s  it is started again
  14.206 s  it runs, and is waited for
  22.717 s  it serves: whoever comes from now on goes to it
```

**What one pays for it.** Without Cleave the new version is there eight to fifteen seconds sooner. And there has to be
room for a second machine, for as long as anybody is connected to it. Here the copy went by itself half a minute after
the last one had, as the original has to have served for a minute first.

The answers come more slowly at the end than at the beginning, and that is not the copy's doing: this model takes longer
for each word the longer the answer is. After the first twelve seconds we counted 8.8 pieces a second if nothing is
done, and 8.1 with a copy on the other worker, once each ([log](trials/31-replace.log)).

## One of ours, that is asked for every answer

`REPLACE=1 lab/split.sh` has a small server of ours, which adds up the numbers that each client sends, and says with
each answer which version it is. So every answer can be checked. One after the other comes there as well, asks once and
leaves, 650 to 1,960 of them in a trial. A trial passes if

- everybody who was connected still is at the end, and has got every answer, each with the right sum;
- nobody of those who came one after the other was refused, and they got the old version first, then the new one, and
  never the old one again;
- after `cleave drain` nothing is left: no machine, disk, point, port, network or journal, nothing at the ingress node,
  and no file in the machine.

| | Trials | Right | Connected | Held for | Longest wait | The same for whoever came | New version after |
| --- | --- | --- | --- | --- | --- | --- | --- |
| nothing in its way | 2 | 2 | 200 | 0.43 and 0.49 s | 0.9 s | 1.0 s | 20 s |
| many clients | 1 | 1 | 1,000 | 0.64 s | 2.2 s | 2.1 s | 21 s |
| the second process is killed, at five steps | 5 | 5 | 100 | 0.39 to 0.45 s | 1.1 s | 1.1 s | 18 to 22 s |
| the command is killed, at four steps; at the first of them nobody has left yet, and nothing has changed | 4 | 4 | 100 | 0.38 to 0.42 s | 0.7 s | 1.2 s | |
| twice, one after the other | 1 | 1 | 100 each time | 0.41 s twice | 0.7 s | 1.0 s | 19 and 20 s |
| the server is busy, and lets nobody in for 5 s | 1 | 1 | 60, and 5 at the door | 0.37 s | 0.4 s | 5.1 s | 20 s |
| the new version does not come up | 1 | 1 | 100 | 0.42 s | 0.7 s | 1.2 s | not after 20 s, and the command says so |

These are with the program as it is released ([log](trials/33-virtax-0.1.24.log)). Before that there were 33 trials on
the same Virtax, of which 32 were right ([log](trials/32-virtax-0.1.24.log)), and 27 while it was made
([log](trials/31-replace.log)). What was wrong in those is [written down](trials/README.md#what-is-not-well-in-them),
and most of it here:

## What was found before that

- **It waited for somebody who had left.** The original's server had ended his connection by itself in the half second
  in which everybody was held, and nobody could hear that. So the original's kernel went on telling him, and counted him
  as connected. `replace` took him for somebody who had not come to the copy: in one of the first fifteen trials it
  waited for him for a hundred seconds, and in two it gave up after one minute. Whoever has left is not counted now.
- **Whoever had come to a busy server stayed behind.** A server that has much to do lets people wait at its door: the
  kernel has the connection, and the program has not taken it yet. Cleave gave it a second for that, and whoever was
  still waiting then stayed with the original. With `--together`, which promises that all who come from one address stay
  together, that was wrong. Now they leave as they are, and the copy's server lets them in. The original's server hears
  that they are gone when it gets to them.
- **And waiting for that took the processor from the server.** To look at each connection fifty times in a second, in a
  machine whose server is behind already, made it worse: 72 of 75 runs of a test failed. Now it takes a tenth of the
  time at most, and the next 150 were right.
- **Somebody got the old version once more.** That was in one of 17 trials with the language model: whoever came got the
  new version, then the old one for a moment, and then the new one. Fourteen times more we did the same, and all was
  well. We mended two things that could have led to it, and released 0.1.5. It was neither of them. With that release it
  came back in two of three such trials ([log](trials/34-release-0.1.5.log)), and in the second we had written down by
  which port each one came. The ingress nodes are told who is with the copy, each by his address and his port. Among
  them was one who had gone a moment before. No ingress node had seen him leave, so it went on knowing him. Half a
  minute later another one came from the same computer by the same port, was taken for him, and was led to the copy,
  which is the old version. Whoever has gone is not told of now. And one who goes just while they are told is forgotten
  there within ten seconds, and as a rule the new version takes longer than that to come up.
