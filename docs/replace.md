# `cleave replace`, tried

On Virtax 0.1.30, on GitHub's runners, with two workers and an ingress node ([lab/README.md](../lab/README.md)), and on
[two servers](#the-originals-server-loses-its-power) at AWS. What the command does, and every option:
[commands.md](commands.md#cleave-replace). Why nobody falls between the two:
[design.md](design.md#the-original-starts-again). The logs are in [trials](trials).

## What it is for

A server gets a new version while people are connected to it: they read an answer that takes a minute, work in a
terminal, or talk in a chat room. Whoever starts the server again cuts all of them off.

A second machine with the new version does not help them. On Virtax a public port leads to one machine, and [to route it
to another one breaks the connections open through it](https://docs.virtax.dev/build/switch-traffic). With a load
balancer in front, if there has always been one, the old machine can run empty. It can be stopped when the last of its
clients has gone, and until then it gets no new version and no new kernel.

With `cleave replace` the clients leave, with a copy of what the machine was. The machine itself starts again a few
seconds later, with what is new on it. It keeps its name, its address, its public port and its disk. Those who were
connected notice a pause, and go on with the old version for as long as they like. So does what the server has open
itself with other machines of the cluster, such as a database.

If the new version is an image, the machine has nothing that the image does not have, and it does not matter how those
end who are connected, a new machine and the public port are all that is needed: [what one can do
instead](design.md#why-not-another-way).

## Four servers as their makers ship them

`lab/replace.sh` has a server in a machine with one processor, and clients outside the cluster, who come by a public
port. After twelve seconds it gets something new. One after the other comes all the while, four or five in a second, and
asks what the server is. Four more come at the end. Each of these three times, and three times the machine is started
again without Cleave. For OpenSSH alone one would not have to do that: its sessions go on when only the program is
started again. What does need the whole machine is [a newer kernel](#a-newer-virtax-and-the-kernel-that-comes-with-it):

| | llama.cpp gets a bigger model | OpenSSH gets other settings | ngircd gets another name | PostgREST 16.8 becomes 18.0 |
| --- | --- | --- | --- | --- |
| Connected are | 8 who read an answer of 900 words and parts of words | 8 who work in a terminal, in which 80 lines come | 30 who talk in one chat room, and each has to hear every word of all | 9 for whom rows are written into a PostgreSQL in another machine, one of them in a transaction of 70 s |
| **`cleave replace`** | nobody was cut off, three times | nobody was cut off, three times | nobody was cut off, three times | nobody was cut off, six times, three of them with the database on the other worker, and every row is there once |
| they were held for | 0.84 to 1.19 s | 0.99 to 1.55 s | 0.39 to 0.61 s | 0.38 to 0.67 s |
| the longest that one of them waited | 1.1 to 1.6 s | 2.1 to 3.2 s | 0.4 to 1.0 s | 0.6 to 1.1 s |
| the new version serves after | 40 to 47 s | 12 to 20 s | 13 to 22 s | 22 to 32 s |
| those who came one after the other | 1,303, nobody was refused | 1,139, nobody was refused | 1,323, nobody was refused | 2,447, nobody was refused |
| the longest that one of these waited | 1.0 to 2.0 s | 1.2 to 2.5 s | 1.0 to 1.1 s | 0.4 to 1.1 s |
| **The machine started again without Cleave** | all were cut off, three times | all were cut off, three times | all were cut off, three times | all were cut off, three times, and the transaction is lost |
| the new version serves after | 4 to 6 s | 1 s | 1 to 2 s | 12 to 13 s |
| those who came one after the other | 46 of 1,316 were refused | 0 of 1,222 were refused | 1 of 1,325 were refused | 152 of 1,244 were refused |

While nothing else goes on, a line comes to each terminal every 0.8 s. In the chat room each of the 30 says 450 words,
five in a second, and hears the 13,050 of the others.

The command, and what it says ([log](trials/67-release-0.2.6.log), `model-3`). This one is the picture in the
[README](../README.md). In the other two with a model everybody was held for 0.84 and 1.03 s.

```
$ cleave replace box --port 8080 --to worker-1 --edge "docker exec -i ingress-0" \
    --new "ln -sf /SmolLM2-360M-Instruct-Q8_0.gguf /model" --ready "curl -sf http://127.0.0.1:8080/health"
   0.377 s  8 of 8 connections may leave
  20.309 s  a copy on worker-1 answers after 1.0 s, as one has shown that is gone again
  20.409 s  ready to hold
  20.643 s  held: nobody speaks on 8 connections
  21.671 s  given to the copy mch_77be39f4de9bd181d79f: 8 connections, held for 1093 ms
  21.700 s  the copy runs on worker-1
  21.714 s  led there directly: 8 connections
  22.152 s  8 connections from outside need the original no more
  22.553 s  nobody needs the original any more, and the copy goes on with what it was doing: it starts afresh
           before it is given what is new
  25.666 s  it has started afresh
  26.869 s  it is told to stop
  37.283 s  it has stopped, and is started again
  39.090 s  it runs, and is waited for
  45.601 s  it serves: whoever comes from now on goes to it
```

**What one pays for it.** Without Cleave the new version is there 9 to 43 s sooner. Most of that is before anybody is
held, and after they have left: nobody waits for it. For the machines with a model, which have the most memory, it is
the longest. And there has to be room for a second machine, for as long as anybody is connected to it. Here the copy
went by itself half a minute after the last one had, as the original has to have served for a minute first.

**What they share stays shared.** All of them leave together, so a chat room goes on as it was: the copy's server knows
everybody who is in it. But whoever comes later comes to the new version, and that has a room of the same name with
nobody in it. For an hour, say, there are two.

The answers come more slowly at the end than at the beginning, and that is not the copy's doing: this model takes longer
for each word the longer the answer is. After the first twelve seconds we counted 8.8 pieces a second if nothing is
done, and 8.1 with a copy on the other worker, once each ([log](trials/31-replace.log)).

## A newer Virtax, and the kernel that comes with it

Virtax starts a machine with a Linux of its own. When Virtax gets a new release each worker is emptied first, so the
machines move to another one and run on. But [the new guest kernel is taken at a machine's next
start](https://docs.virtax.dev/setup/upgrades), and that start is for whoever runs the machine to choose. Here it is
chosen while people are connected.

`NEWER=0.1.30 lab/replace.sh NAME rows` begins on a cluster with Virtax 0.1.25, the last release with the kernel before
this one. Eight clients have rows written by PostgREST, in a machine with one processor. Then
[`lab/newer.sh`](../lab/newer.sh) gives the cluster release 0.1.30, by Virtax's own installer: first the control node,
then both workers, one after the other, and then the ingress node. Twelve seconds later a ninth opens a transaction, and
then comes `cleave replace`, with PostgREST 18.0 in place of 16.8. With `fronts` it is HAProxy, which gets version 3.2,
with 40 clients, two PostgREST behind it, and behind these one PostgreSQL. Each three times
([log](trials/82-release-0.2.6-a-newer-virtax.log)):

| | PostgREST | HAProxy in front of two |
| --- | --- | --- |
| Virtax is 0.1.30 after | 109 to 127 s | 118 to 143 s |
| the longest that a client waited until then | 0.4 to 0.6 s | 0.8 to 1.0 s |
| the kernel after that | the older one still, `f4a855878bf1` | the same |
| connections that one write gives to the copy | 20 | 122 |
| held for | 0.59 to 0.73 s | 0.53 to 0.84 s |
| the longest that one of them waited | 0.8 to 1.1 s | 0.9 to 1.1 s |
| nobody needs the original any more after | 10 to 11 s | 9 to 10 s |
| it serves, with what is new and with the newer kernel, `6142af52194f`, after | 27 to 28 s | 36 to 38 s |
| the copy's kernel, as long as those who were there are with it | the older one | the older one |
| cut off | nobody | nobody |
| rows | 64,803, each once | 295,203, each once |
| those who came one after the other, from before Virtax's new release on | 5,787, nobody was refused | 5,400, nobody was refused |

The transaction was open from before `cleave replace` until half a minute after it, and was committed each time by the
process of PostgreSQL that had begun it. Once the machine was started again without Cleave instead: it had the newer
kernel as well, all eight were cut off, the transaction was lost, and 52 of those who came were refused.

Both kernels say that they are 6.18.66, of the same minute, so `uname` does not tell them apart. What is given here is
the beginning of the SHA-256 of `/sys/kernel/notes`, where the linker has written down what it has built.

Until 0.1.26 Virtax's own init writes an empty file into the machine, `/var/lib/virtax/written`. Cleave takes that for
something of the server's. So a copy of a machine that was started by such a release is not removed at the end but
switched off and kept, with its disk, until somebody says `vx machine remove`.

## A server that has its data elsewhere

PostgREST answers by HTTP, and has what it is asked for done by a PostgreSQL in another machine, by ten connections or
so that it keeps open. In `lab/replace.sh NAME rows` version 16.8 becomes 18.0 while eight clients have one row after
the other written, each of which takes 0.2 s, and a ninth has asked for one that takes 70 s. That is one transaction,
and it is open all the while. The database writes down with each row by which of its processes it came.

| | `cleave replace`, 6 times | The machine started again without it, three times |
| --- | --- | --- |
| the transaction | was committed after 70 s, 37 to 47 s after the new version served, by the PostgreSQL process that had begun it | was lost, and rolled back |
| the eight | wrote on to the end, each by the same connections with the database. The longest that one of them waited was 0.6 to 1.1 s | were all cut off |
| rows that were to come, 3,149 | all there, and each once | 846 to 860 of them |
| those who came one after the other | 2,447, nobody was refused | 152 of 1,244 were refused |
| the new version serves after | 22 to 32 s | 12 to 13 s |

In three of the six the database is on the same worker as the server, and in the other three on the one to which the
copy goes.

```
$ cleave replace box --port 3000 --to worker-1 --edge "docker exec -i ingress-0" \
    --new "ln -sf /server-18.0 /server" --ready "wget -qO /dev/null http://127.0.0.1:3000/"
   0.201 s  9 of 9 connections may leave
server (process 1) is itself connected to 10.64.0.2:5432: that goes along, as it is
   8.448 s  ready to hold
   8.635 s  held: nobody speaks on 9 connections, and 11 beside them with machines of the cluster
   9.199 s  given to the copy mch_397988daf42b5ada8ce2: 9 connections, and 11 beside them with machines of the
           cluster, held for 598 ms
   9.213 s  the copy runs on worker-1
   9.222 s  led there directly: 20 connections
   9.570 s  9 connections from outside need the original no more, nor 11 with other machines
   9.871 s  nobody needs the original any more, and the copy goes on with what it was doing: it starts afresh
           before it is given what is new
  21.489 s  it has started afresh
  22.891 s  it is told to stop
  23.092 s  it has stopped, and is started again
  24.494 s  it runs, and is waited for
  28.800 s  it serves: whoever comes from now on goes to it
```

**Nobody is told of an error, and nothing is done twice.** The copy has the server with its ten connections, and goes on
with them where the original was. The original, which believes the same, says nothing to anybody from the moment of the
hold until it has started again ([how](design.md#what-the-server-has-with-other-machines-goes-along)). It starts once
before it gets what is new, and once with it. As this one is asked to stop in the middle of all that, and never hears an
answer, Virtax ends it after ten seconds. So its new version serves later than the others above. Nobody waits for that,
as the copy serves whoever comes.

**If the database is on the other worker** it is the same with `--worker "ssh worker-1"`: there it is led to the copy at
its own tap. Without that `replace` says what is missing, and changes nothing.

Until release 0.1.6 these connections broke in the copy. PostgREST noticed when it used one, told its client that
something went wrong (503), and made another one. And as both halves had the same work under way, 8 of 2,256 rows were
there twice in each of three trials, unless everybody had his answer first.

### Again and again, and killed at any moment

`OF=rows REPLACE=1 lab/long.sh` gives the same server one version after the other, 16.8 and 18.0 in turn. 16 clients at
a time come, have rows written for 3 to 20 s, and leave, and one more comes for each who leaves. Every eightieth row or
so takes 8 s. As soon as the new version serves the copy is told to end when nobody is there any more, and then the next
round begins. In five of six rounds something is killed with `SIGKILL`: the command, the process that comes after it, or
every process of Cleave on that computer. That is at a random moment: a third of the times in the first 30 s, a third in
the first 1.5 s, in which it is decided who goes on, and a third in the 0.8 s after that. If all of it was killed nobody
comes to help for 12 s. At the end the rows that somebody was told of are compared with those that the database has.

On twelve runners at once, each with a Virtax of its own, for an hour each. On three of them the server was not
PostgREST but one of ours, which works first and only then connects to the database (`LATE=1`,
[below](#work-that-nobody-can-see-from-outside)). On every second one the database was on the other worker, and on four
the clients were a machine of the cluster. On four the server's machine had only a hundred ports for what it begins
itself, so that what starts again wants one that the copy has nearly every time. On two none of the server's connections
with the database got older than a second, and on one of these there were 32 clients at a time. On nine the machine was
replaced again while older copies were there, [with those who had come by
them](#replaced-again-while-older-copies-are-there) ([log](trials/68-release-0.2.6-twelve-runners.log)):

| | |
| --- | --- |
| rounds, in each a new version unless Cleave was killed too early | 1,579 |
| in so many something was killed | 1,328 |
| new versions that came | 722 |
| clients | 56,194 |
| rows that somebody was told of, and that are there once | 2,158,705 |
| rows that are missing, or there twice | 0 |
| clients who lost their connection | 0 |
| the longest that one of them waited | 2.4 s |
| the same where everything of Cleave was killed just after the decision, and only the kernel was left to let in whoever comes new | 3.2 s |
| the same where everything of Cleave was killed while they were held, and only the kernel was left to give them back after 11 s | 13.4 s |
| times that a client went on with a copy | 10,535, held for 0.40 to 1.65 s |
| processes of the database that did the work | 545,564 |

**What those before this had shown.** Faults of ours, all of them mended ([as they were](trials/diary.md)). If
everything of Cleave was killed just between Virtax's making the copy and Cleave's fence around it, the copy went on
with its work beside the original, and 12 rows were there twice. Now a copy [is born silent](design.md#the-valve). And
if the server began one more connection with its database in the moment in which the copy gets its own address, and got
the port of one that it had, nothing that was said on it arrived, and one client waited for 30 s in vain. Now the ports
of what goes along are kept free before the machine is copied. On two of the runners above both kinds of trial that it
took are done at once. And if everything was killed just after the decision a copy on the other worker did not know that
it may speak by its own address, and what its server began with the database got no answer until somebody came after:
eleven clients were told so. Now it [finds that out by itself](design.md#the-valve). And with release 0.2.2 one of
56,214 clients waited for 18.4 s. A copy may get an address that an earlier one had, and what the server in that one had
begun itself with the database was not ended with it, so the database still believed in it. If the server in the new
copy began a connection by the same port it asked in vain, until the copy was ten seconds old and could say that it
knows nothing of that. Now a copy ends what it has begun before it goes.

### Killed at each step

On four of these runners Cleave was not killed at any moment but at each of its steps in turn: once only the process
that was at it, which is the command until the copy has everybody and the one that comes after it from then on, and the
next time everything that belongs to Cleave as well. The rounds, and who had the connections in the end. In none of
these 460 rounds anybody lost his connection or a row, and [one table](design.md#who-has-them-at-which-moment) says for
each step why:

| Killed when | Only the one who does it | Everything of Cleave |
| --- | --- | --- |
| it is written down that this begins (`journal`) | 14: all with the original | 14: all with the original |
| everything is ready (`ready`) | 14: all with the original | 14: all with the original |
| the original may not speak any more (`silent`) | 14: all with the original | 14: all with the original |
| everybody is held (`held`) | 14: all with the original | 14: all with the original |
| the machine is copied (`captured`) | 14: all with the original | 14: all with the original |
| there is a copy (`created`) | 14: all with the original | 14: all with the original |
| it knows by which ways everybody comes (`taught`) | 13: all with the original | 14: all with the original |
| all of that is written down (`checked`) | 14: all with the original | 14: all with the original |
| **it is decided for the copy** (`given`) | 14: all with the copy | 14: all with the copy |
| it may speak by its own address, too (`speaks`) | 14: all with the copy | 14: all with the copy |
| those from outside are told to be led to it directly (`led`) | 14: all with the copy | 14: all with the copy |
| each of them has come so (`direct`) | 14: all with the copy | 13: all with the copy |
| nobody needs the original any more (`left`) | 12: all with the copy | 12: all with the copy |
| it is stopped (`stopped`) | 11: all with the copy | 11: all with the copy |
| it is started (`started`) | 10: all with the copy | 10: all with the copy |
| it is kept from what is the copy's (`guarded`) | 10: all with the copy | 10: all with the copy |
| it has what is new (`new`) | 10: all with the copy | 10: all with the copy |
| it is started with that (`up`) | 10: all with the copy | 10: all with the copy |

### The original's server loses its power

Two servers at AWS, `m8i.large`, in two racks, with Virtax 0.1.30 and the program of release 0.2.4, the one before this,
in seven trials of 14 minutes each ([log](trials/77-release-0.2.4-two-servers.log)). On one of them are the original and
Cleave. On the other one are the database, the clients, and the ingress node, which is a container there. The copy goes
there too. In each round the first server is ended while `cleave replace` is under way (`DIES=1 lab/long.sh`): its
kernel is told to reset it at once (`echo b >/proc/sysrq-trigger`), so nothing that was only in its memory gets to the
disk any more. That is at a random moment of the 15 s after the command has said `nobody needs the original any more`,
unless the new version serves by then. The server starts again within some ten seconds, and there [systemd says `cleave
settle`](commands.md#cleave-settle-cleave-show). Nobody else does anything:

| | |
| --- | --- |
| times that the server was reset | 87 |
| when the original was to be stopped, was to get what is new, was to start again | 58, 9, 20 |
| new versions that came | 86 |
| clients | 7,078 |
| rows that somebody was told of, and that are there once | 280,069 |
| rows that are missing, or there twice | 0 |
| clients who lost their connection | 0 |
| the longest that one of them waited | 1.5 s |

Each start of a Linux kernel has a number of its own, and the log has 87 different ones for these.

An eighth trial, the first of them, is not in the table, for it has no end. The server was reset 14 times in it, and
nobody of its 1,374 clients lost his connection. But each new version leaves [something in the
pool](../README.md#what-one-pays-for-it-and-who-does-not-need-it), here 0.9 GiB, and then that worker's 16 GiB had no
room for one more. `replace` waited for it before anybody was held, and the original served everybody, until we ended
the trial after ten minutes. With release 0.2.1 and the program of some hours before it the server was reset 67 times,
and nobody was lost either ([log](trials/56-almost-0.2.1-two-servers.log),
[log](trials/60-release-0.2.1-two-servers.log)).

**Before that line they need that server.** On twelve runners of GitHub's we have ended the original's worker at any
moment of the first 12 s of the command, 1,089 times in all (`DIES=early`,
[log](trials/70-release-0.2.6-early-power-loss.log)). A worker is a container there, and all its programs end at once.
So this shows who needs that server, and not what its disk loses. 25,502 clients came, 16 at a time, and 8,568 times
somebody lost his connection or got none, or his server had lost the database. 791,135 rows were written that somebody
was told of. All of them are there, and none is there twice. How far the hand-over was, and how many were cut off by it:

| How far it was | Times that the worker was ended | Times that nobody lost anything | Losses |
| --- | --- | --- | --- |
| the original's, before the hold | 900 | 63 | 8,018 |
| held, and nobody has them | 51 | 1 | 472 |
| decided for the copy | 1 | 0 | 6 |
| the copy may speak, and nobody has been led there yet | 3 | 0 | 37 |
| led there directly | 28 | 20 | 34 |
| those who were held need it no more, and it is looked whether anybody does | 106 | 105 | 1 |

138 times it was decided already, and 125 times of these nobody lost anything. **That they are led there directly is not
yet enough.** The nodes lead somebody to the copy at once, but it answers him directly only when it has heard him so.
Until then what it says passes the original's worker, and mostly it was the connection to the database that was lost
with that. Then the command says how many of those who were held need the original no more. At one of these 106 times
somebody was lost. In the same trial with release 0.2.5 it was one of 122 times, and with 0.2.4 two of 99, and both of
these times the line itself had said that some still go on by way of it. What counts is the last of these lines, that
**nobody** needs the original any more. With that this trial ends, and the one before it begins: in that nobody was
lost.

How a loss is counted here we changed once, after we had seen the numbers of the same trial with the program of the day
before, release 0.2.4. Who hears nothing any more gives up after 30 s, and by then the worker has often been ended once
more. Until then everybody was counted who was lost until the next time, and so the last lines had the losses of the
ones before. Now each is counted at the first time that it was ended after he had asked. An earlier program, which made
the copy beside the original and moved it with everybody, had its own such trial
([log](trials/63-early-power-loss.log)), but that does not say of each loss what it was. So the two can only be compared
as it was counted before: once it was decided, nobody was lost until the next time in 44 of 772, and now nobody in 53 of
the 138. There are so much fewer of them now because the copy is brought to the other worker before the decision, and
most of the 12 s are over by then. Before the decision they are with the original, and lose what they would lose without
Cleave.

Between the two servers at AWS, whose reset is a real one, it was 21 times in 12 minutes (`aws-early-1` in the log
above): 216 times one of the 640 clients lost his connection or got none, no row that somebody had been told of was
missing, and none was there twice.

**What this has found.** The first of these trials were in our lab, and showed two faults of ours. What `--new` had
written was in the machine's memory when Cleave wrote into its journal that it was done, and the disk did not have it
yet: after the loss of power the new version began with files that were cut off. Now it is on the disk before that is
written down. And if the server died before the copy had left it, `cleave settle` went on asking the original for a list
that was lost, and never came to an end. Now a machine knows whether it has started again since.

### Replaced again while older copies are there

Some stay for hours, and the next version should not have to wait for them. So a machine can be replaced again while
copies of it are there: whoever is with an older one stays with it, whoever is with the machine goes to one more copy,
and whoever comes goes to that and then to what is new. `TIMES=3 lab/replace.sh` does it with PostgREST, 14.0 to 16.0 to
16.8 to 18.0, each as soon as the last one serves. With each version eight more clients come and stay, and a transaction
is open from before the first to after the last. Three times ([log](trials/67-release-0.2.6.log), `rows-four`). With the
releases 0.2.2 and 0.2.4 the third version was refused once, and nothing changed, [for a port was still in
use](design.md#limits):

| | |
| --- | --- |
| the three new versions served after | 26, 55 to 56, 85 to 87 s |
| those who were connected were held for | 0.38 to 0.73 s, each of the three times |
| the longest that one of them waited | 0.8 to 1.3 s |
| the transaction | was committed 200 s after it had been opened, by the process of the database that had begun it |
| rows of the 96 clients | 67,503, all there, and each once |
| those who came one after the other | 3,625, nobody was refused, and nobody got an older version than somebody before him |
| the longest that one of these waited | 1.1 s |

And again and again, killed at any moment or at each step, on nine of the twelve runners
[above](#again-and-again-and-killed-at-any-moment): there the next round began while up to two older copies were still
there, each with those who had come by its version (`OVER=2 lab/long.sh`).

It costs what the copies cost: each is a machine with its memory, for as long as somebody is with it. And all of these
versions write into the same database at once, so its tables have to be right for each of them.

### On a bad network

A lab on one computer has a perfect network, and a data centre has not. With `BADLY=1` whatever goes from one node to
another comes some milliseconds late, each time by another while, so that one packet overtakes the other. One of 200
does not come at all, and one of 500 comes twice. And about every half minute one of the nodes hears nothing of the
others for up to three seconds, nor they of it. Everything else is as above, on twelve runners for 40 minutes, and on
nine of them up to three older copies are there ([log](trials/69-release-0.2.6-bad-network.log)):

| | |
| --- | --- |
| rounds, in each a new version unless Cleave was killed too early | 967 |
| in so many something was killed | 802 |
| new versions that came | 445 |
| clients | 34,733 |
| rows that somebody was told of, and that are there once | 1,219,386 |
| rows that are missing, or there twice | 0 |
| clients who lost their connection | 0 |
| the longest wait on each of the runners | 3.7 to 27.6 s |

In half of all these minutes nobody waited longer than 3.3 s. TCP waits twice as long each time that nothing comes. The
longest waits are of rounds in which everything of Cleave was killed while everybody was held: the kernel gives them
back after 11 s, and what they say then may be lost once more. So it was where somebody waited for 27.6 s.

**This has shown five faults of ours**, [which we had not met in some thousand rounds without it](trials/diary.md)
([log](trials/66-before-0.2.2-bad-network.log)). A new public port may take seconds to be known at the ingress node, and
whoever was led there by then was refused. Whoever had no network for two seconds just when Cleave asked him something
lost his connection by that. Whoever began just when the last of the others had left the original, and did not hear the
answer, was sent to the original when he asked again, which says nothing to anybody any more. Whoever got through at the
third try, just after the copy had been asked whom it has, was forgotten as somebody whom it does not know. And if the
copy's server began a new connection with a database on another worker at once, that worker did not know yet where the
copy is, and the connection broke. With the first three mended 10 of 34,816 clients were still cut off, or told of an
error. The table is with all five mended.

### On a network that is silent for long

TCP comes over three seconds of silence, and so does Cleave. With `SILENT=20` a node hears nothing for three to twenty
seconds at a time, about every half minute, and whoever is connected may lose his connection by that alone. With Cleave
more of them do. Four runners tried it with it, and four without ([log](trials/74-release-0.2.6-silent-network.log)):

| | With `cleave replace`, 30 minutes | The same without it, 40 minutes |
| --- | --- | --- |
| clients | 7,027 | 9,667 |
| of these lost their connection | 23 | 3 |
| rows that somebody was told of, and that are there once | 214,925 | 311,620 |
| rows that are missing, or there twice | 0 | 0 |

With the three programs before this it was 3 of 6,894, 7 of 7,032 and 8 of 6,631 with Cleave, and 1 of 9,887, 2 of 9,572
and 2 of 9,720 without. So with all four it is about one of 670 with Cleave, and one of 4,900 without.

**Of the 23 here 18 were lost at one moment, and why we do not know.** PostgREST had lost all its connections with the
database at once, and told 18 clients so, some with an error and some with an empty one. It was in a round in which
nothing was killed, and all 16 who were connected went on with the copy in it. Nothing like it is in the trials before.

Of the other five two were cut off by the server, after 30 s in which it had heard nothing of them, and three gave up
after 70 s. That we know better. Before these trials some runners had written down every segment until somebody was
lost. On four of them somebody was, and each time we could see why. What gets lost in a silence is sent again after a
while that doubles each time, up to half a minute, and may meet the next silence. One answer was sent ten times within a
minute, and none of these got there. The client gives up after 70 s. And the server, PostgREST, hangs up on whoever says
nothing for 30 s: four clients could not for 28 s of silence and the 3 s in which they were held. That is the part that
Cleave has in it: 0.3 to 7.3 s in which nobody speaks, each time that the machine is replaced, and who comes out of a
silence that was nearly too long may be lost by them. Nobody wrote down the segments of those in the table.

In the same trial with release 0.2.5 Virtax had started the original on the other worker on two of the four runners, and
it did not get back. From then on `replace` said so and changed nothing, 114 and 197 times: it has to be said where the
machine runs.

### Bigger machines, and more clients

All of the above have a small machine, most of them one of 512 MiB, and some dozen clients. What takes longer if there
is more of it? `lab/short.sh 14` tries each of these twice, with a server of ours ([log](trials/67-release-0.2.6.log)):

| The machine's memory | Clients | Ready to hold after | Held for | Longest wait | Nobody needs it after | The new version serves after |
| --- | --- | --- | --- | --- | --- | --- |
| 1 GiB, 0.6 of it in use | 100 | 8.2 to 16.7 s | 0.58 to 0.67 s | 1.0 to 1.1 s | 9.5 to 17.9 s | 39 to 47 s |
| 2 GiB, 1.6 of it in use | 100 | 21.5 to 23.4 s | 0.81 to 0.82 s | 1.2 to 1.3 s | 22.8 to 25.7 s | 53 to 55 s |
| 4 GiB, 3.3 of it in use | 100 | 16.8 to 17.4 s | 0.43 to 0.44 s | 1.0 s | 22.1 to 23.7 s | 53 to 54 s |
| the same, and 100 MiB of it are written anew in each second | 100 | 21.2 to 21.3 s | 0.63 to 0.64 s | 1.0 to 1.1 s | 23.0 s, but for its worker | 55 s |
| 1 GiB | 5,000 | 6.6 to 8.4 s | 1.15 to 1.31 s | 4.0 to 4.8 s | 11.8 to 12.5 s | 43 to 44 s |

Everybody is held for as long as it takes to save what the server has written since the last time that its memory was
saved. So that is done up to five times while everybody goes on, until it gets hardly any shorter. Only then is anybody
held. So it is not the size of the memory that counts for that, but how fast the server writes into it: one that writes
100 MiB in each second can be replaced, and with one that writes faster than the disk takes it everybody would be held
for long. What the size costs is the time before: with 1 or 2 GiB what is saved is also brought to the other worker and
read there before anybody is held, and so it takes longer until that is ready than with a copy beside the original.
Meanwhile everybody is served as ever.

How long all of this takes is the runner's doing as well. These 5,000 ask as fast as they can. If each asks for two
things in a second it is 1.25 to 1.33 s, and the longest wait 3.6 to 3.8 s ([log](trials/79-a-load-balancer.log),
`paced-5000`).

With more than 1 GiB `replace` first tries how long a copy takes to begin on the other worker. If that is more than two
seconds the real one is made beside the original, and moves. With more than 2 GiB, as here with 4, that is not tried: to
bring as much to that worker takes ever longer, and meanwhile it has to hold it once more. Then those who are connected
need the original's worker for some seconds longer, as the table shows. And with the one that writes all the time the
other worker had no room for the copy, as in this lab the two share the 16 GiB of one computer. Then `replace` says that
the original's worker is needed still, and moves the copy as soon as there is room.

**Above 2 GiB the copy takes another way, and so that is tried as well.** It is made beside the original, behind a
fence, everybody is given to it there, and then Virtax moves it to the other worker while it serves them. So there are
steps that the trials above do not have. The same PostgREST as [above](#again-and-again-and-killed-at-any-moment), in a
machine of 2.5 GiB, 1.8 of them full, got new versions on six runners for 45 minutes each
([log](trials/75-release-0.2.6-above-2-gib.log)):

| | |
| --- | --- |
| rounds | 347 |
| in so many something was killed | 321 |
| of these at one of the 21 steps, in turn | 182 |
| and at one of the five between the decision and when nobody goes by way of the original any more | 50 |
| new versions that came | 235 |
| clients | 19,430 |
| rows that somebody was told of, and that are there once | 751,734 |
| rows that are missing, or there twice | 0 |
| clients who lost their connection | 0 |
| the longest wait on each of the runners | 1.7 to 13.2 s |

The long ones are again those where all of Cleave was killed while everybody was held, and the kernel had to give them
back. What this way does cost is time with the original's worker: [the table above](#bigger-machines-and-more-clients)
has it.

### With two ingress nodes

Until release 0.2.5 all our trials had one ingress node, and with two [it did not come to an end](trials/diary.md). Now
a cluster has two, each with a public address of its own, and PostgREST has a public port at both. Half of the clients
come by each. 9 runners did it 590 times, and in 511 of them Cleave was killed. 47,490 clients had 1,832,072 rows
written by 339 new versions: none is missing, none is there twice, and nobody lost a connection
([log](trials/80-release-0.2.6-two-ingress-nodes.log)).

On one of the nine everything became slow after 20 minutes, and we do not know why. There everybody was held for 2.5 to
8.5 s, round after round, and somebody waited for 16.5 s. That ends well up to 10 s, and then nothing is changed.

Each node is told by itself who goes where. So it is not the same moment at both. How often somebody still got the older
version by one node when somebody else had got the newer one by the other: 1, and 0.03 s later at most. If Cleave is
killed between the two it may be as long as the one who comes after needs. Whoever comes by the same node never gets an
older one than somebody before him.

What did lose clients is two public addresses for one port of a machine, and it does so without Cleave. Virtax leaves
each client his address and his port. So if one computer comes by the same port of its own to both addresses, the
machine cannot tell these two apart. With 32 clients at a time, all from one address, 6 of 5,212 lost their connection
where nothing was replaced, and 5 of 3,471 in two trials with Cleave. So in the nine above each address has clients with
other ports, and there nobody was lost.

### What a packet costs

Everything that goes to the machine or comes from it passes a program of Cleave's, the valve, from the first copy on
until the machine stops. And as long as there is a copy, what comes from outside passes one more at the ingress node.
[`lab/cost.sh`](../lab/cost.sh) has 16 clients ask nginx, in a machine with one processor, again as soon as they have an
answer: for 128 bytes, and then for 64 MiB. Two servers at AWS, each of these six times for ten seconds
([log](trials/78-what-a-packet-costs.log)). The clients, the ingress node and the original are on one of them, so there
nothing passes a cable, and the copy is on the other one:

| | Answers of 128 bytes in a second | Half of them within | 64 MiB again and again |
| --- | --- | --- | --- |
| nothing of Cleave is there | 29,189 to 29,986 | 0.50 to 0.51 ms | 29 to 30.8 Gbit/s |
| the original behind the valve, while there is a copy | 26,819 to 28,170 | 0.54 to 0.55 ms | 28.5 to 29.7 Gbit/s |
| the original when the copy has gone, with the valve still at its tap | 28,389 to 28,895 | 0.52 to 0.53 ms | 27.7 to 29.9 Gbit/s |
| the same machine, moved to the other worker by `vx`, with nothing of Cleave | 19,802 to 20,911 | 0.77 to 0.79 ms | 9.2 to 9.3 Gbit/s |
| the copy on the other worker | 19,544 to 19,980 | 0.80 to 0.82 ms | 9.2 to 9.3 Gbit/s |

So behind the valve one processor gives 7% fewer answers in a second than without Cleave, and the copy 3% fewer than the
same machine that Virtax has moved there. One program of ours takes 0.06 to 0.30 µs for each packet, by the kernel's own
count, and each of Virtax's own 0.14 to 0.61 µs.

### Work that nobody can see from outside

PostgREST has its connections with the database open all the time. Many small programs behind a web page do it another
way: they work, and only when they are done they connect, write, and hang up. If such a server is asked what it has open
it says: nothing. [lab/late.py](../lab/late.py) is one, and it does not look either whether the one who has asked is
still there, as many do not.

Until 30 December Cleave believed that nothing was under way in such a machine. When everybody was with the copy it let
the original speak at once, to give it what is new, and what the original's server had still in its hands it brought to
an end as well. We had not seen it in millions of rows, for all of them came by way of PostgREST; two who read the code
did. In 6 rounds 20 rows were there twice ([log](trials/50-almost-0.2.1-two-servers.log), `aws-late-old`). Nobody was
told of an error, and nobody noticed.

Now the original says nothing until it has started again, whatever it has open. With that 214 new versions came, on
three runners and on the two servers, 580,044 rows were written, and none of them is there twice. It costs one more
start of the original before it gets what is new, in which the copy serves everybody.

### With one of its rules taken out

What is each of Cleave's rules good for? `lab/without.sh` takes one of them out of the program and does the same trial
with it, for 40 minutes, on a runner each. The server is made to need this rule as often as it can. The first row is
with all of them, for comparison ([log](trials/57-without-one-rule.log)). This was the program some hours before the
release. That did not have the last two rules yet, and there the program is the one of the release without them
([log](trials/64-without-two-rules-more.log)):

| Without | What the rule is there for | What came of it |
| --- | --- | --- |
| nothing | | nobody lost anything: 2,880 clients, 111,830 rows. Where all of Cleave was killed while they were held the longest wait was 13.4 s, and 1.1 s where it was just after the decision |
| the kernel's clock | if all of Cleave is killed while everybody is held, the kernel gives them back after 11 s. Here nobody comes to help for 45 s, and a client has patience for 30 | 177 times somebody lost his connection or got none, of 2,537 clients |
| the end of the time in which nobody new is let in | the same just after the decision, while the copy is told how it will be reached from elsewhere | 48 clients got no connection within 30 s |
| the original's silence | what the original goes on doing is not heard by the database | 159 rows are there twice, and 12 clients were told of an error, since the database had closed the connection |
| the original's start before it is given what is new | what it has in its hands is not brought to an end there. Here the server works first, and has nothing open with the database then | 372 rows are there twice, and nobody was told of an error |
| the second look | the copy is asked what its server has begun between the first question and the copy | 36 clients waited for an answer for up to 30 s, and gave up |
| another port | what has started again does not take the port of a connection that goes on in the copy | 1,435 times somebody lost his connection or got none, and in two rounds the new version did not come up |
| the last way | a copy that has no address for ten milliseconds does not tell its server that there is no way | 9 clients were told of an error, `Network unreachable` |
| the copy's silence before there is a fence | if all of Cleave is killed just when the copy has been made, nobody hears what it does | 217 rows are there twice, of 2,895 clients. Here Cleave is killed at this very step in every round, and nobody comes to help for 45 s |
| the ports kept free | the copy does not begin a connection by a port that it has already | six clients heard nothing for 30 s, and gave up. One was served by the old version after somebody had the new one. And the first round, which takes less than a minute as a rule, took a quarter of an hour, and the second one had not ended after an hour and a half. Here the server has only 60 ports to choose from |

## Beside a load balancer

If everybody comes by way of a load balancer from the beginning there is another way: a second machine gets the new
version, the balancer sends whoever comes there, and the old one runs empty. And Virtax moves a running machine to
another worker, live, which is enough if it is only to be off this one. We have measured both with the same PostgREST,
whose eight clients write one row after the other, while a ninth has a transaction open (`WITHOUT=beside` and
`WITHOUT=move` of [lab/replace.sh](../lab/replace.sh), three times each, [log](trials/67-release-0.2.6.log)). The
balancer is HAProxy, in a machine of its own:

| | HAProxy and a second machine | `cleave replace` | `vx machine move` |
| --- | --- | --- | --- |
| those who are connected | nobody was cut off | nobody was cut off | nobody was cut off |
| the longest that one of them waited | 0.2 s | 0.67 to 0.88 s | 0.3 s |
| the longest that somebody waited who came meanwhile | 0.1 s | 1.0 to 1.1 s | 0.2 to 0.3 s |
| whoever comes gets what is new after | 3 s | 22 to 28 s | never |
| nobody who is connected needs that machine's worker, if a transaction is open for 300 s, after | 300 s | 5 to 11 s | 1 s |
| it serves with what is new after | 302 s | 22 to 28 s | never |
| the same, if that transaction is open for 70 s | 72 s | 22 to 32 s | never |
| there are two machines | until the last one has left | until the last one has left, and for a minute at least | for the time of the move |
| what has to be there before anybody comes | the balancer. As we had it the server sees its address, and not the client's | nothing | nothing |

So where a balancer is in front anyway, and it does not matter which machine serves, the balancer is better: what is new
is there at once, and nobody notices anything. Cleave is for the machine that is to be free now, and not when the last
one leaves: because it is this one that has the disk, the name and the address, or because nobody has put a balancer in
front of it.

### The balancer itself

It is a machine too, and there is only one of it: a public port of Virtax's leads to one. HAProxy can start a new
process of its own beside the old one, which goes on with its connections until the last of them has ended. That is
simpler than Cleave, as long as it is only the program that is to be a newer one. For [a newer kernel under
it](#a-newer-virtax-and-the-kernel-that-comes-with-it) its machine has to start again, and everybody who is connected to
anything behind it is cut off.

And for Cleave it is the hardest server of all. For everybody who is connected to it it has a second connection, with
one of those behind it, and both have to change hands at once. So we gave a HAProxy 3.0 version 3.2, with everything
else that is in its image (`lab/short.sh 16` to `23`, [log](trials/79-a-load-balancer.log)). In the first two columns it
speaks HTTP, two PostgREST are behind it, one on each worker, and behind these one PostgreSQL. In the others it knows
nothing but TCP, and servers of ours are behind it, for which every answer is checked:

| | 40 clients, by HTTP | 100, by HTTP | 1,000, by TCP | 5,000, by TCP | 10,000, by TCP |
| --- | --- | --- | --- | --- | --- |
| so many times | 9 | 9 | 9 | 6 | 14 |
| connections that one write gives to the copy | 122 | 302 | 2,001 to 2,003 | 10,001 to 10,003 | 20,001 to 20,003 |
| held for | 0.43 to 0.73 s | 0.46 to 1.02 s | 0.91 to 1.88 s | 1.92 to 3.37 s | 3.36 to 6.62 s |
| the longest that one of them waited | 0.7 to 1.1 s | 0.7 to 1.7 s | 2.1 to 8.8 s | 6.8 to 24.5 s | 14.2 to 45.6 s |
| nobody needs the original or its worker any more after | 5 to 14 s | 5 to 16 s | 9 to 21 s | 12 to 29 s | 19 to 58 s |
| that is so long after the decision | 0.6 to 1.2 s | 0.6 to 1.8 s | 1.9 to 4.3 s | 3.6 to 11.3 s | 6.4 to 29.2 s |
| whoever comes gets to HAProxy 3.2 after | 33 to 43 s | 32 to 43 s | 39 to 54 s | 42 to 60 s | 53 to 105 s |
| cut off | nobody | nobody | nobody | nobody | up to 606, and 266 where nothing was replaced |

With 1,000 it was done twelve times more, with Cleave killed at one of six steps, two times at each, and nobody was cut
off either. By HTTP one more client has a transaction open through both of them all the while, and it was committed each
time by the process of PostgreSQL that had begun it. Of 447,282 rows none is missing, and none is there twice. And of
the connections that HAProxy had with the two behind it when it began it still had all when it was done. Nine times the
machine was started again without Cleave: all 40 were cut off, and the transaction was lost.

By TCP with 5,000 and 10,000 each client asks for two things in a second. If nobody replaces the balancer then the
longest wait is 1.3 s with 5,000, and 9 to 24 s with 10,000. If they ask as fast as they can 5,000 are too many for this
runner, with Cleave and without: in two such trials in which nothing was replaced 12 and 30 of them got next to nothing
any more at the end, and two others lost their connection. In five with Cleave it was 360 to 1,065, while 30 more asked
the new one just as fast. All 5,000 stayed connected, but one of those who came new meanwhile was cut off. These seven
are in the log, and not in the table. 10,000 are too many for this runner even if they ask for two things in a second,
with Cleave and without. With it, in seven of fourteen trials everybody got everything. In the others up to 606 were cut
off, and up to 394 got no answers any more at the end. Where nothing was replaced everybody got everything in three of
six, and in the others up to 266 were cut off and up to 337 got no answers any more. So it goes wrong as often without
Cleave as with it, and more were cut off with it. In all twenty TCP waited in vain 32,184 to 120,568 times in some four
minutes. So it is shown that one write gives 20,003 connections to the copy, and not that this goes well with so many.
More than some 15,800 clients a balancer cannot have here, for with two connections each they take all [the ways that
Cleave has for one machine](design.md#limits), and those who are still with an older version have theirs too. So if
10,000 stay with a copy the next `replace` changes nothing. That is counted and not tried.

**And again and again**, as [with PostgREST](#again-and-again-and-killed-at-any-moment): 32 clients at a time have rows
written by way of it. Six runners did that 392 times, and in 344 of them Cleave was killed. 39,032 clients had 1,506,977
rows written by way of 225 new versions: none is missing, and none is there twice
([log](trials/81-release-0.2.6-a-load-balancer-again.log)). On five of the six nobody noticed more than a wait.

On the sixth one round went badly. Everything of Cleave was killed there just while all were held. Then the kernel gives
them back after 11 s, and so it did. But HAProxy asks those behind it every two seconds whether they are there, and it
had heard nothing for so long that it took both for dead. Until it had asked them again, 3 s long, it had no server for
anybody: 82 times somebody was told `503`. No row was lost by that. Such a balancer is better replaced with a
`--patience` that is shorter than its own. We have not tried that.

## One of ours, that is asked for every answer

`REPLACE=1 lab/split.sh` has a small server of ours, which adds up the numbers that each client sends, and says with
each answer which version it is. So every answer can be checked. One after the other comes there as well, asks once and
leaves, 600 to 1,900 of them in a trial. A trial passes if

- everybody who was connected still is at the end, and has got every answer, each with the right sum;
- nobody of those who came one after the other was refused, and they got the old version first, then the new one, and
  never the old one again;
- after `cleave drain` nothing is left: no machine, disk, point, port, network or journal, nothing at the ingress node,
  and no file in the machine.

| | Trials | Right | Connected | Held for | Longest wait | The same for whoever came | New version after |
| --- | --- | --- | --- | --- | --- | --- | --- |
| nothing in its way | 2 | 2 | 200 | 0.49 to 0.50 s | 1.0 to 1.1 s | 0.8 s | 36 to 42 s |
| many clients | 1 | 1 | 1,000 | 0.66 s | 1.4 s | 1.4 s | 41 s |
| the second process is killed, at five steps | 5 | 5 | 100 | 0.58 to 0.90 s | 0.9 to 1.5 s | 1.0 to 1.5 s | 36 to 46 s |
| the command is killed, at four steps; at the first of them nobody has left yet, and nothing has changed | 4 | 4 | 100 | 0.58 to 0.63 s | 1.0 s | 1.0 to 1.1 s |  |
| both are killed while everybody is held, and nobody is left to decide | 1 | 1 | 100 | 11 s | 14.7 s | 11.2 s |  |
| twice, one after the other | 1 | 1 | 100 each time | 0.42 to 0.43 s | 0.9 s | 1.0 to 1.1 s | 35 to 38 s |
| the server is busy, and lets nobody in for 5 s | 1 | 1 | 60, and 5 at the door | 0.42 s | 0.9 s | 5.3 s | 32 s |
| the new version does not come up | 1 | 1 | 100 | 0.69 s | 1.2 s | 1.0 s | not after 20 s, and the command says so |

**If nobody is left who could decide**, because the command and its second process are both killed while everybody is
held, the kernel does it: after 11 s all of them were the original's again, and nobody had lost his connection. The
longest that one of them waited was 14.7 s.

## For an hour

`REPLACE=1 lab/long.sh` gives the same server of ours one new version after the other. 200 clients at a time come, stay
for a while, a minute at most, and leave, and one more comes for each who leaves. The next round begins when the copy
has gone by itself. In every fifth round the command is killed, at another step each time.

| | |
| --- | --- |
| in 60 minutes | 40 rounds, and 36 new versions. In 8 rounds the command was killed, in four of these so early that nothing changed |
| came | 22,373 clients, and nobody was refused or lost a connection |
| got | 119,156,541 answers, each with the right sum, and nobody an older version than somebody before him |
| went on with a copy | 7,239, held for 482 to 606 ms, 541 ms as a rule |
| the longest that one of them waited | 1.56 s |

This was with release 0.2.0 ([log](trials/46-release-0.2.0.log)), and with 0.1.6 it went the same way: 37 new versions,
22,260 clients, and nobody lost a connection ([log](trials/38-release-0.1.6.log)). In place of this hour the release
after that has the twelve hours [above](#again-and-again-and-killed-at-any-moment).

## How many trials

With release 0.2.6 there were 86 short trials of `replace`. 52 are [in one log](trials/67-release-0.2.6.log): those
above, one with PostgREST and `--finish 0`, and the one of `try.sh`. Six begin with [an older
Virtax](#a-newer-virtax-and-the-kernel-that-comes-with-it). And 28 are in [another log](trials/79-a-load-balancer.log):
25 of [the balancer itself](#the-balancer-itself), and three with 5,000 clients who ask at a pace. There were 49 long
ones: twelve for an hour, twelve for 40 minutes on a bad network, six for 45 with a machine of 2.5 GiB, four for 40 in
which the original's worker loses its power, nine [with two ingress nodes](#with-two-ingress-nodes), and six with [the
load balancer](#the-balancer-itself). All of them were right but four: one of these last six, and three with 10,000
clients, who are [too many for the runner](#the-balancer-itself).

It is release 0.2.5 without [two faults](trials/diary.md). With that there were 42 more in the log of the balancer, and
in nine of them [the runner was overloaded](#the-balancer-itself). Nine on two servers at AWS are with release 0.2.4,
and the first of these [has no end](#the-originals-server-loses-its-power). Not among them are four where the network
was silent for long, in each of which [somebody was cut off](#on-a-network-that-is-silent-for-long), and twelve where
the worker was ended too early, in which [many were](#the-originals-server-loses-its-power). Before that there were
1,269 long and short ones more ([all of them, in one table](trials/README.md#all-of-them-in-one-table)). What was wrong
in those that were not right is [written down](trials/diary.md), and some of it here:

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
- **Three clients of 71,875 heard nothing more**, and that took ten computers at once to show. The server had begun a
  connection with its database after Cleave had asked what it has, and before the machine was copied. Only the copy knew
  of it, and waited for an answer that could not come. Now the copy is asked too.
- **And then one of 100,331.** He was another machine of the cluster, and had come in the moment in which the workers
  were being told whom to lead to the copy. So he still went by way of the original, and nobody told them again, as the
  command had been killed just before. Cleave knew that, and stopped the original all the same. With a kill in just that
  moment, again and again, it lost 24 clients in 898 rounds. Now the original is not stopped before everybody is led,
  and in 603 such rounds nobody lost anything ([log](trials/45-almost-0.2.0-twelve-runners.log)).
