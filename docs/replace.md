# `cleave replace`, tried

On Virtax 0.1.25, with release 0.1.6, on GitHub's runners, with two workers and an ingress node
([lab/README.md](../lab/README.md)). What the command does, and every option: [commands.md](commands.md#cleave-replace).
Why nobody falls between the two: [design.md](design.md#the-original-starts-again). The logs are in [trials](trials).

## What it is for

A server gets a new version while people are connected to it: they read an answer that takes a minute, work in a
terminal, or talk in a chat room. Whoever starts the server again cuts all of them off.

A second machine with the new version does not help them. On Virtax a public port leads to one machine, and [to route it
to another one breaks the connections open through it](https://docs.virtax.dev/build/switch-traffic). With a load
balancer in front, if there has always been one, the old machine can run empty. It can be stopped when the last of its
clients has gone, and until then it gets no new version and no new kernel.

With `cleave replace` the clients leave, with a copy of what the machine was. The machine itself starts again a few
seconds later, with what is new on it. It keeps its name, its address, its public port and its disk. Those who were
connected notice a pause, and go on with the old version for as long as they like.

If the new version is an image, the machine has nothing that the image does not have, and it does not matter how those
end who are connected, a new machine and the public port are all that is needed: [what one can do
instead](design.md#why-not-another-way).

## Four servers as their makers ship them

`lab/replace.sh` has a server in a machine with one processor, and clients outside the cluster, who come by a public
port. After twelve seconds it gets something new. One after the other comes all the while, four or five in a second, and
asks what the server is. Four more come at the end. Each of these three times, and three times the machine is started
again without Cleave. For OpenSSH alone one would not have to do that: its sessions go on when only the program is
started again. Here it stands for a new kernel, or whatever else needs the whole machine:

| | llama.cpp gets a bigger model | OpenSSH gets other settings | ngircd gets another name | PostgREST 16.8 becomes 18.0 |
| --- | --- | --- | --- | --- |
| Connected are | 8 who read an answer of 900 words and parts of words | 8 who work in a terminal, in which 80 lines come | 30 who talk in one chat room, and each has to hear every word of all | 8 who write one row after the other into a PostgreSQL in another machine |
| **`cleave replace`** | nobody was cut off, three times | nobody was cut off, three times | nobody was cut off, three times | nobody was cut off, three times, and no row is there twice |
| they were held for | 0.63 to 1.28 s | 0.74 to 0.98 s | 0.34 to 0.44 s | 0.35 to 0.49 s |
| the longest that one of them waited | 1.0 to 1.5 s | 1.8 to 2.1 s | 0.6 to 0.7 s | 1.9 to 2.4 s |
| the new version serves after | 20 to 24 s | 9 to 12 s | 7 s | 10 to 11 s |
| those who came one after the other | 862, nobody was refused | 712, nobody was refused | 879, nobody was refused | 811, nobody was refused, and 9 were told by the server that something went wrong ([below](#a-server-that-has-its-data-elsewhere)) |
| the longest that one of these waited | 1.0 to 2.2 s | 1.3 to 1.4 s | 1.0 s | 0.1 to 0.2 s |
| **The machine started again without Cleave** | all were cut off, three times | all were cut off, three times | all were cut off, three times | all were cut off, three times |
| the new version serves after | 7 to 8 s | 1 to 2 s | 2 s | 2 s |
| those who came one after the other | 68 of 864 were refused | one of 776 was refused | 861, nobody was refused | 6 of 805 were refused |

While nothing else goes on, a line comes to each terminal every 0.8 s. In the chat room each of the 30 says 450 words,
five in a second, and hears the 13,050 of the others.

The command, and what it says ([log](trials/36-virtax-0.1.25.log)). This one is the picture in the
[README](../README.md):

```
$ cleave replace box --port 8080 --to worker-1 --edge "docker exec -i ingress-0" \
    --new "ln -sf /SmolLM2-360M-Instruct-Q8_0.gguf /model" --ready "curl -sf http://127.0.0.1:8080/health"
   0.260 s  8 of 8 connections may leave
   5.999 s  ready to hold
   6.161 s  held: nobody speaks on 8 connections, the other 0 go on
   6.768 s  given to the copy mch_1032c687c8f059b50396: 8 connections, held for 647 ms
   9.425 s  the copy runs on worker-1
   9.938 s  8 connections from outside need the original no more
  10.238 s  nobody needs the original any more
  11.240 s  it is stopped
  13.144 s  it is started again
  15.347 s  it runs, and is waited for
  23.762 s  it serves: whoever comes from now on goes to it
```

**What one pays for it.** Without Cleave the new version is there 5 to 17 s sooner. And there has to be room for a
second machine, for as long as anybody is connected to it. Here the copy went by itself half a minute after the last one
had, as the original has to have served for a minute first.

**What they share stays shared.** All of them leave together, so a chat room goes on as it was: the copy's server knows
everybody who is in it. But whoever comes later comes to the new version, and that has a room of the same name with
nobody in it. For an hour, say, there are two.

The answers come more slowly at the end than at the beginning, and that is not the copy's doing: this model takes longer
for each word the longer the answer is. After the first twelve seconds we counted 8.8 pieces a second if nothing is
done, and 8.1 with a copy on the other worker, once each ([log](trials/31-replace.log)).

## A server that has its data elsewhere

PostgREST answers by HTTP, and has what it is asked for done by a PostgreSQL in another machine, by ten connections or
so that it keeps open. In `lab/replace.sh NAME rows` version 16.8 becomes 18.0 while eight clients have one row after
the other written, each of which takes 0.2 s, and a ninth has asked for one that takes 70 s. That is one transaction,
and it is open all the while. The database writes down with each row by which of its processes it came.

| | `cleave replace` | The machine started again without it |
| --- | --- | --- |
@@ROWS@@

```
$ cleave replace box --port 3000 --to worker-1 --edge "docker exec -i ingress-0" \
    --new "ln -sf /server-18.0 /server" --ready "wget -qO /dev/null http://127.0.0.1:3000/"
@@SAID@@
```

**Nobody is told of an error, and nothing is done twice.** The copy has the server with its ten connections, and goes on
with them where the original was. The original, which believes the same, says nothing to anybody from the moment of the
hold until it has started again ([how](design.md#what-the-server-has-with-other-machines-goes-along)). As it is asked to
stop in the middle of all that, and never hears an answer, Virtax ends it after ten seconds. It starts once before it
gets what is new, and once with it: so the new version serves some twelve seconds later than with a server that has no
connections of its own. Nobody waits for that, as the copy serves whoever comes.

**If the database is on the other worker** it is the same with `--worker "ssh worker-1"`: there it is led to the copy at
its own tap. Without that it is reached by way of the first worker, and what it says to the copy waits while the
original starts again.

Until release 0.1.6 these connections broke in the copy. PostgREST noticed when it used one, told its client that
something went wrong (503), and made another one. And as both halves had the same work under way, 8 of 2,256 rows were
there twice in each of three trials, unless everybody had his answer first.

### Again and again, and killed at any moment

`OF=rows REPLACE=1 lab/long.sh` gives the same server one version after the other, 16.8 and 18.0 in turn. 16 clients at
a time come, have rows written for 3 to 20 s, and leave, and one more comes for each who leaves. Every eightieth row or
so takes 8 s. As soon as the new version serves the copy is told to end when nobody is there any more, and then the next
round begins. In five of six rounds something is killed with `SIGKILL`: the command, the process that comes after it, or
every process of Cleave on that computer. Half of the time that is at a random moment of the first 30 s, and half of the
time in the first 1.5 s, in which it is decided who goes on. If all of it was killed nobody comes to help for 12 s. At
the end the rows that somebody was told of are compared with those that the database has.

@@LONG@@

## One of ours, that is asked for every answer

`REPLACE=1 lab/split.sh` has a small server of ours, which adds up the numbers that each client sends, and says with
each answer which version it is. So every answer can be checked. One after the other comes there as well, asks once and
leaves, 700 to 1,700 of them in a trial. A trial passes if

- everybody who was connected still is at the end, and has got every answer, each with the right sum;
- nobody of those who came one after the other was refused, and they got the old version first, then the new one, and
  never the old one again;
- after `cleave drain` nothing is left: no machine, disk, point, port, network or journal, nothing at the ingress node,
  and no file in the machine.

| | Trials | Right | Connected | Held for | Longest wait | The same for whoever came | New version after |
| --- | --- | --- | --- | --- | --- | --- | --- |
| nothing in its way | 2 | 2 | 200 | 0.48 to 0.53 s | 0.9 s | 0.9 to 1.1 s | 21 s |
| many clients | 1 | 1 | 1,000 | 1.02 s | 2.5 s | 2.7 s | 23 s |
| the second process is killed, at five steps | 5 | 5 | 100 | 0.46 to 0.75 s | 0.9 s | 0.7 to 1.1 s | 19 to 30 s |
| the command is killed, at four steps; at the first of them nobody has left yet, and nothing has changed | 4 | 4 | 100 | 0.43 to 0.51 s | 0.7 to 0.9 s | 0.8 to 1.1 s | |
| both are killed while everybody is held, and nobody is left to decide | 1 | 1 | 100 | 11 s | 14.0 s | 11.1 s | |
| twice, one after the other | 1 | 1 | 100 each time | 0.47 to 0.51 s | 0.9 s | 0.7 to 0.8 s | 20 to 21 s |
| the server is busy, and lets nobody in for 5 s | 1 | 1 | 60, and 5 at the door | 0.45 s | 0.9 s | 5.2 s | 20 s |
| the new version does not come up | 1 | 1 | 100 | 0.59 s | 0.9 s | 1.1 s | not after 20 s, and the command says so |

**If nobody is left who could decide**, because the command and its second process are both killed while everybody is
held, the kernel does it: after 11 s all of them were the original's again, and nobody had lost his connection. The
longest that one of them waited was 14 s.

## For an hour

`REPLACE=1 lab/long.sh` gives the same server of ours one new version after the other. 200 clients at a time come, stay
for a while, a minute at most, and leave, and one more comes for each who leaves. The next round begins when the copy
has gone by itself. In every fifth round the command is killed, at another step each time.

| | |
| --- | --- |
| in 60 minutes | 41 rounds, and 37 new versions. In 8 rounds the command was killed, in 4 of these so early that nothing changed |
| came | 22,260 clients, and nobody was refused or lost a connection |
| got | 266,779,925 answers, each with the right sum, and nobody an older version than somebody before him |
| went on with a copy | 7,403, held for 358 to 426 ms, 404 ms as a rule |
| the longest that one of them waited | 1.25 s |

This was with the program of release 0.1.6 ([log](trials/38-release-0.1.6.log)). An hour with the one just before it
went the same way: 37 new versions, 22,216 clients, and nobody lost a connection ([log](trials/36-virtax-0.1.25.log)).

## How many trials

With the program as it is released there were 45, and all of them were right ([log](trials/38-release-0.1.6.log)): those
above, one with PostgREST and `--finish 0`, six more with the language model, in which not four but twenty come in a
second, and ten more with 1,000 clients. The twenty in a second were 8,562, and nobody was refused or got the old
version once more. The 1,000 were held for 0.63 to 0.83 s, and the others for 0.24 to 0.68 s, as these labs were faster.
The numbers in the tables are from the 41 with the program as it was some hours before, all of them right as well
([log](trials/37-virtax-0.1.25.log)). On the same Virtax there were 25 with an earlier one, all right
([log](trials/35-virtax-0.1.25.log)), and 9 while this one was made, of which 3 were: the script was new, and so were
two of the servers ([log](trials/36-virtax-0.1.25.log)). On Virtax 0.1.24 there were 58, of which 55 were right, and 27
while the first version of it was made, of which 13 were. What was wrong in those is [written
down](trials/README.md#what-is-not-well-in-them), and most of it here:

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
