# `cleave replace`, tried

On Virtax 0.1.30, with release 0.2.4, on GitHub's runners, with two workers and an ingress node
([lab/README.md](../lab/README.md)), and on [two servers](#the-originals-server-loses-its-power) at AWS. What the
command does, and every option: [commands.md](commands.md#cleave-replace). Why nobody falls between the two:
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
started again. Here it stands for a new kernel, or whatever else needs the whole machine:

| | llama.cpp gets a bigger model | OpenSSH gets other settings | ngircd gets another name | PostgREST 16.8 becomes 18.0 |
| --- | --- | --- | --- | --- |
| Connected are | 8 who read an answer of 900 words and parts of words | 8 who work in a terminal, in which 80 lines come | 30 who talk in one chat room, and each has to hear every word of all | 9 for whom rows are written into a PostgreSQL in another machine, one of them in a transaction of 70 s |
| **`cleave replace`** | nobody was cut off, three times | nobody was cut off, three times | nobody was cut off, three times | nobody was cut off, six times, three of them with the database on the other worker, and every row is there once |
| they were held for | 0.90 to 1.20 s | 0.95 to 1.84 s | 0.39 to 0.50 s | 0.37 to 0.48 s |
| the longest that one of them waited | 1.3 to 1.9 s | 1.9 to 2.9 s | 0.6 to 1.0 s | 0.6 to 0.9 s |
| the new version serves after | 47 to 52 s | 12 to 23 s | 10 to 13 s | 23 to 28 s |
| those who came one after the other | 1,312, nobody was refused | 1,136, nobody was refused | 1,324, nobody was refused | 2,492, nobody was refused |
| the longest that one of these waited | 1.1 to 2.1 s | 1.5 to 2.6 s | 1.0 to 1.1 s | 0.5 to 1.1 s |
| **The machine started again without Cleave** | all were cut off, three times | all were cut off, three times | all were cut off, three times | all were cut off, three times, and the transaction is lost |
| the new version serves after | 5 to 6 s | 1 s | 1 s | 12 s |
| those who came one after the other | 59 of 1,324 were refused | 1 of 1,220 were refused | 0 of 1,328 were refused | 151 of 1,258 were refused |

While nothing else goes on, a line comes to each terminal every 0.8 s. In the chat room each of the 30 says 450 words,
five in a second, and hears the 13,050 of the others.

The command, and what it says ([log](trials/67-release-0.2.4.log), `model-3`). This one is the picture in the
[README](../README.md). In the other two with a model everybody was held for 0.90 and 1.20 s.

```
$ cleave replace box --port 8080 --to worker-1 --edge "docker exec -i ingress-0" \
    --new "ln -sf /SmolLM2-360M-Instruct-Q8_0.gguf /model" --ready "curl -sf http://127.0.0.1:8080/health"
   0.336 s  8 of 8 connections may leave
  25.830 s  a copy on worker-1 answers after 0.7 s, as one has shown that is gone again
  25.898 s  ready to hold
  26.047 s  held: nobody speaks on 8 connections
  26.931 s  given to the copy mch_815bb3fb6d38a856b5f8: 8 connections, held for 904 ms
  26.949 s  the copy runs on worker-1
  26.958 s  led there directly: 8 connections
  27.272 s  8 connections from outside need the original no more
  27.472 s  nobody needs the original any more, and the copy goes on with what it was doing: it starts afresh
           before it is given what is new
  29.879 s  it has started afresh
  30.981 s  it is told to stop
  41.196 s  it has stopped, and is started again
  42.798 s  it runs, and is waited for
  49.412 s  it serves: whoever comes from now on goes to it
```

**What one pays for it.** Without Cleave the new version is there 9 to 47 s sooner. Most of that is before anybody is
held, and after they have left: nobody waits for it. For the machines with a model, which have the most memory, it is
the longest. And there has to be room for a second machine, for as long as anybody is connected to it. Here the copy
went by itself half a minute after the last one had, as the original has to have served for a minute first.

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

| | `cleave replace`, 6 times | The machine started again without it, three times |
| --- | --- | --- |
| the transaction | was committed after 70 s, 41 to 46 s after the new version served, by the PostgreSQL process that had begun it | was lost, and rolled back |
| the eight | wrote on to the end, each by the same connections with the database. The longest that one of them waited was 0.6 to 0.9 s | were all cut off |
| rows that were to come, 3,149 | all there, and each once | 854 to 860 of them |
| those who came one after the other | 2,492, nobody was refused | 151 of 1,258 were refused |
| the new version serves after | 23 to 28 s | 12 s |

In three of the six the database is on the same worker as the server, and in the other three on the one to which the
copy goes.

```
$ cleave replace box --port 3000 --to worker-1 --edge "docker exec -i ingress-0" \
    --new "ln -sf /server-18.0 /server" --ready "wget -qO /dev/null http://127.0.0.1:3000/"
   0.174 s  9 of 9 connections may leave
server (process 1) is itself connected to 10.64.0.2:5432: that goes along, as it is
   7.915 s  ready to hold
   8.018 s  held: nobody speaks on 10 connections, and 11 beside them with machines of the cluster
   8.369 s  given to the copy mch_2bf44cb6cbd807774ef3: 10 connections, and 11 beside them with machines of the
           cluster, held for 369 ms
   8.388 s  the copy runs on worker-1
   8.396 s  led there directly: 21 connections
   8.667 s  10 connections from outside need the original no more, nor 11 with other machines
   8.867 s  nobody needs the original any more, and the copy goes on with what it was doing: it starts afresh
           before it is given what is new
  20.282 s  it has started afresh
  21.483 s  it is told to stop
  21.684 s  it has stopped, and is started again
  22.986 s  it runs, and is waited for
  25.189 s  it serves: whoever comes from now on goes to it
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
them](#replaced-again-while-older-copies-are-there) ([log](trials/68-release-0.2.4-twelve-runners.log)):

| | |
| --- | --- |
| rounds, in each a new version unless Cleave was killed too early | 1,534 |
| in so many something was killed | 1,296 |
| new versions that came | 748 |
| clients | 56,075 |
| rows that somebody was told of, and that are there once | 2,156,439 |
| rows that are missing, or there twice | 0 |
| clients who lost their connection | 0 |
| the longest that one of them waited | 2.0 s |
| the same where everything of Cleave was killed just after the decision, and only the kernel was left to let in whoever comes new | 2.0 s |
| the same where everything of Cleave was killed while they were held, and only the kernel was left to give them back after 11 s | 13.4 s |
| times that a client went on with a copy | 10,687, held for 0.40 to 3.23 s |
| processes of the database that did the work | 553,039 |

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
these 471 rounds anybody lost his connection or a row, and [one table](design.md#who-has-them-at-which-moment) says for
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
| nobody needs the original any more (`left`) | 13: all with the copy | 13: all with the copy |
| it is stopped (`stopped`) | 13: all with the copy | 11: all with the copy |
| it is started (`started`) | 11: all with the copy | 11: all with the copy |
| it is kept from what is the copy's (`guarded`) | 10: all with the copy | 10: all with the copy |
| it has what is new (`new`) | 10: all with the copy | 11: all with the copy |
| it is started with that (`up`) | 11: all with the copy | 11: all with the copy |

### The original's server loses its power

Two servers at AWS, `m8i.large`, in two racks, with Virtax 0.1.30 and the program of release 0.2.4, in seven trials of
14 minutes each ([log](trials/77-release-0.2.4-two-servers.log)). On one of them are the original and Cleave. On the
other one are the database, the clients, and the ingress node, which is a container there. The copy goes there too. In
each round the first server is ended while `cleave replace` is under way (`DIES=1 lab/long.sh`): its kernel is told to
reset it at once (`echo b >/proc/sysrq-trigger`), so nothing that was only in its memory gets to the disk any more. That
is at a random moment of the 15 s after the command has said `nobody needs the original any more`, unless the new
version serves by then. The server starts again within some ten seconds, and there [systemd says `cleave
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
moment of the first 12 s of the command, 1,214 times in all (`DIES=early`,
[log](trials/70-release-0.2.4-early-power-loss.log)). A worker is a container there, and all its programs end at once.
So this shows who needs that server, and not what its disk loses. 24,265 clients came, 16 at a time, and 9,535 times
somebody lost his connection or got none, or his server had lost the database. 707,668 rows were written that somebody
was told of. All of them are there, and none is there twice. How far the hand-over was, and how many were cut off by it:

| How far it was | Times that the worker was ended | Times that nobody lost anything | Losses |
| --- | --- | --- | --- |
| the original's, before the hold | 1,025 | 85 | 8,891 |
| held, and nobody has them | 53 | 1 | 546 |
| decided for the copy | 0 | 0 | 0 |
| the copy may speak, and nobody has been led there yet | 2 | 0 | 29 |
| led there directly | 35 | 19 | 62 |
| those who were held need it no more, and it is looked whether anybody does | 99 | 97 | 7 |

136 times it was decided already, and 116 times of these nobody lost anything. **That they are led there directly is not
yet enough.** The nodes lead somebody to the copy at once, but it answers him directly only when it has heard him so.
Until then what it says passes the original's worker, and mostly it was the connection to the database that was lost
with that. Then the command says how many of those who were held need the original no more. At two of these 99 times
somebody was lost after that, seven in all, and both times the line itself had said that some still go on by way of it:
two of them, and four. What counts is the last of these lines, that **nobody** needs the original any more. With that
this trial ends, and the one before it begins: in that nobody was lost.

How a loss is counted here we changed the day before, after we had seen the numbers of the same trial with the program
of then. Who hears nothing any more gives up after 30 s, and by then the worker has often been ended once more. Until
then everybody was counted who was lost until the next time, and so the last lines had the losses of the ones before.
Now each is counted at the first time that it was ended after he had asked. An earlier program, which made the copy
beside the original and moved it with everybody, had its own such trial ([log](trials/63-early-power-loss.log)), but
that does not say of each loss what it was. So the two can only be compared as it was counted before: once it was
decided, nobody was lost until the next time in 44 of 772, and now nobody in 34 of the 136. There are so much fewer of
them now because the copy is brought to the other worker before the decision, and most of the 12 s are over by then.
Before the decision they are with the original, and lose what they would lose without Cleave.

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
is open from before the first to after the last. Three times, and a fourth time the third version was refused and
nothing changed, [for a port was still in use](design.md#limits) ([log](trials/67-release-0.2.4.log), `rows-four`):

| | |
| --- | --- |
| the three new versions served after | 26 to 27, 56 to 57, 86 to 87 s |
| those who were connected were held for | 0.36 to 0.60 s, each of the three times |
| the longest that one of them waited | 0.7 to 1.0 s |
| the transaction | was committed 200 s after it had been opened, by the process of the database that had begun it |
| rows of the 96 clients | 67,503, all there, and each once |
| those who came one after the other | 3,706, nobody was refused, and nobody got an older version than somebody before him |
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
nine of them up to three older copies are there ([log](trials/69-release-0.2.4-bad-network.log)):

| | |
| --- | --- |
| rounds, in each a new version unless Cleave was killed too early | 968 |
| in so many something was killed | 803 |
| new versions that came | 481 |
| clients | 34,713 |
| rows that somebody was told of, and that are there once | 1,217,796 |
| rows that are missing, or there twice | 0 |
| clients who lost their connection | 0 |
| the longest wait on each of the runners | 4.8 to 20.6 s |

In half of all these minutes nobody waited longer than 3.5 s. TCP waits twice as long each time that nothing comes. The
longest waits are of rounds in which everything of Cleave was killed while everybody was held: the kernel gives them
back after 11 s, and what they say then may be lost once more. So it was where somebody waited for 20.6 s.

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
more of them do. Four runners tried it with it, and four without ([log](trials/74-release-0.2.4-silent-network.log)):

| | With `cleave replace`, 30 minutes | The same without it, 40 minutes |
| --- | --- | --- |
| clients | 6,894 | 9,887 |
| of these lost their connection | 3 | 1 |
| rows that somebody was told of, and that are there once | 208,377 | 311,866 |
| rows that are missing, or there twice | 0 | 0 |

With the program of a day before it was 7 of 7,032 and 2 of 9,572. Before that, runners had written down every segment
until somebody was lost. On four of them somebody was, and each time we could see why. What gets lost in a silence is
sent again after a while that doubles each time, up to half a minute, and may meet the next silence. One answer was sent
ten times within a minute, and none of these got there. The client gives up after 70 s. And the server, PostgREST, hangs
up on whoever says nothing for 30 s: four clients could not for 28 s of silence and the 3 s in which they were held.
That is the part that Cleave has in it: 0.6 to 7.3 s in which nobody speaks, each time that the machine is replaced, and
who comes out of a silence that was nearly too long may be lost by them. Nobody wrote down the segments of those in the
table.

On one of the four Virtax had started the original on the other worker meanwhile, and it did not get back. From then on
`replace` said so and changed nothing, 37 times: it has to be said where the machine runs.

### Bigger machines, and more clients

All of the above have a small machine, most of them one of 512 MiB, and some dozen clients. What takes longer if there
is more of it? `lab/short.sh 14` tries each of these twice, with a server of ours ([log](trials/67-release-0.2.4.log)):

| The machine's memory | Clients | Ready to hold after | Held for | Longest wait | Nobody needs it after | The new version serves after |
| --- | --- | --- | --- | --- | --- | --- |
| 1 GiB, 0.6 of it in use | 100 | 16.9 to 20.5 s | 0.78 to 0.97 s | 1.2 to 1.8 s | 18.8 to 22.1 s | 50 to 53 s |
| 2 GiB, 1.6 of it in use | 100 | 25.9 to 31.3 s | 0.94 to 0.98 s | 1.9 s | 27.8 to 33.2 s | 60 to 66 s |
| 4 GiB, 3.3 of it in use | 100 | 18.6 to 19.0 s | 0.76 to 0.90 s | 1.7 s | 28.1 to 29.4 s | 61 to 62 s |
| the same, and 100 MiB of it are written anew in each second | 100 | 25.9 to 27.0 s | 1.21 to 1.39 s | 1.9 to 2.0 s | 30.1 to 30.5 s, but for its worker | 63 to 64 s |
| 1 GiB | 5,000 | 10.1 to 16.0 s | 2.02 to 2.08 s | 8.2 to 14.4 s | 20.5 to 26.0 s | 53 to 57 s |

Everybody is held for as long as it takes to save what the server has written since the last time that its memory was
saved. So that is done up to five times while everybody goes on, until it gets hardly any shorter. Only then is anybody
held. So it is not the size of the memory that counts for that, but how fast the server writes into it: one that writes
100 MiB in each second can be replaced, and with one that writes faster than the disk takes it everybody would be held
for long. What the size costs is the time before: with 1 or 2 GiB what is saved is also brought to the other worker and
read there before anybody is held, and so it takes longer until that is ready than with a copy beside the original.
Meanwhile everybody is served as ever.

How long all of this takes is the runner's doing as well. With the program of a day before, 5,000 clients were held for
1.25 to 1.26 s and waited for 4.2 s at most, on a runner that gave them twice as many answers.

With more than 1 GiB `replace` first tries how long a copy takes to begin on the other worker. If that is more than two
seconds the real one is made beside the original, and moves. With more than 2 GiB, as here with 4, that is not tried: to
bring as much to that worker takes ever longer, and meanwhile it has to hold it once more. Then those who are connected
need the original's worker for some seconds longer, as the table shows. And with the one that writes all the time the
other worker had no room for the copy, as in this lab the two share the 16 GiB of one computer. Then `replace` says that
the original's worker is needed still, and moves the copy as soon as there is room.

**Above 2 GiB the copy takes another way, and so that is tried as well.** It is made beside the original, behind a
fence, everybody is given to it there, and then Virtax moves it to the other worker while it serves them. So there are
steps that the trials above do not have. The same PostgREST as [above](#again-and-again-and-killed-at-any-moment), in a
machine of 2.5 GiB, 1.8 of them full, got new versions on twelve runners for 50 minutes each
([log](trials/75-release-0.2.4-above-2-gib.log)):

| | |
| --- | --- |
| rounds | 781 |
| in so many something was killed | 710 |
| of these at one of the 21 steps, in turn | 403 |
| and at one of the five between the decision and when nobody goes by way of the original any more | 104 |
| new versions that came | 519 |
| clients | 43,319 |
| rows that somebody was told of, and that are there once | 1,657,502 |
| rows that are missing, or there twice | 0 |
| clients who lost their connection | 0 |
| the longest wait on each of the runners | 1.6 to 13.4 s |

The long ones are again those where all of Cleave was killed while everybody was held, and the kernel had to give them
back. What this way does cost is time with the original's worker: [the table above](#bigger-machines-and-more-clients)
has it.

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

Now the original says nothing until it has started again, whatever it has open. With that 223 new versions came, on
three runners and on the two servers, 587,202 rows were written, and none of them is there twice. It costs one more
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
`WITHOUT=move` of [lab/replace.sh](../lab/replace.sh), three times each, [log](trials/67-release-0.2.4.log)). The
balancer is HAProxy, in a machine of its own:

| | HAProxy and a second machine | `cleave replace` | `vx machine move` |
| --- | --- | --- | --- |
| those who are connected | nobody was cut off | nobody was cut off | nobody was cut off |
| the longest that one of them waited | 0.2 s | 0.88 to 1.00 s | 0.3 s |
| the longest that somebody waited who came meanwhile | 0.1 s | 1.1 s | 0.2 to 0.3 s |
| whoever comes gets what is new after | 4 s | 23 to 30 s | never |
| nobody who is connected needs that machine's worker, if a transaction is open for 300 s, after | 300 s | 4 to 13 s | 1 s |
| it serves with what is new after | 302 s | 23 to 30 s | never |
| the same, if that transaction is open for 70 s | 72 s | 23 to 28 s | never |
| there are two machines | until the last one has left | until the last one has left, and for a minute at least | for the time of the move |
| what has to be there before anybody comes | the balancer. As we had it the server sees its address, and not the client's | nothing | nothing |

So where a balancer is in front anyway, and it does not matter which machine serves, the balancer is better: what is new
is there at once, and nobody notices anything. Cleave is for the machine that is to be free now, and not when the last
one leaves: because it is this one that has the disk, the name and the address, or because nobody has put a balancer in
front of it. And the new version of the balancer itself has the same question again.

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

With the program as it is released there were 56 short trials of `replace` ([log](trials/67-release-0.2.4.log)): those
above, one with PostgREST and `--finish 0`, and the one of `try.sh`. Beside these are the long ones, twelve for an hour,
twelve for 50 minutes with a machine of 2.5 GiB, twelve for 40 on a bad network, four for 40 in which the original's
worker loses its power, and nine on two servers at AWS. Where the network was silent for long [somebody was cut
off](#on-a-network-that-is-silent-for-long) in two of four, and where the worker was ended too early [many
were](#the-originals-server-loses-its-power). All others were right but the first of those at AWS, [which has no
end](#the-originals-server-loses-its-power), and one of the short ones. There the third new version in a row was
refused, and nothing changed, for what had started again had a connection with the database by the same port as a copy
from before. So it was once with release 0.2.2, too. The command says so then, and that it can be done once that one is
over. All that this runner does was done once more, and was right. Before that there were 1,069 long and short ones more
([all of them, in one table](trials/README.md#all-of-them-in-one-table)). What was wrong in those that were not right is
[written down](trials/diary.md), and some of it here:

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
