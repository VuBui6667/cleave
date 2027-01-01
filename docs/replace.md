# `cleave replace`, tried

On Virtax 0.1.28, with release 0.2.2, on GitHub's runners, with two workers and an ingress node
([lab/README.md](../lab/README.md)), and on [two servers](#the-originals-server-loses-its-power), there with the program
of the day before. What the command does, and every option: [commands.md](commands.md#cleave-replace). Why nobody falls
between the two: [design.md](design.md#the-original-starts-again). The logs are in [trials](trials).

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
| they were held for | 0.66 to 0.76 s | 0.94 to 1.57 s | 0.39 to 0.59 s | 0.40 to 0.88 s |
| the longest that one of them waited | 1.0 to 1.3 s | 1.8 to 2.9 s | 0.6 s | 0.7 to 1.1 s |
| the new version serves after | 24 to 35 s | 10 to 12 s | 9 to 10 s | 20 to 23 s |
| those who came one after the other | 861, nobody was refused | 722, nobody was refused | 877, nobody was refused | 1,597, nobody was refused |
| the longest that one of these waited | 1.0 to 1.1 s | 1.4 to 2.5 s | 1.0 to 1.2 s | 1.0 to 1.1 s |
| **The machine started again without Cleave** | all were cut off, three times | all were cut off, three times | all were cut off, three times | all were cut off, three times, and the transaction is lost |
| the new version serves after | 5 to 6 s | 1 to 2 s | 1 s | 13 to 19 s |
| those who came one after the other | 44 of 858 were refused | 0 of 785 were refused | 1 of 880 were refused | 150 of 764 were refused |

While nothing else goes on, a line comes to each terminal every 0.8 s. In the chat room each of the 30 says 450 words,
five in a second, and hears the 13,050 of the others.

The command, and what it says ([log](trials/67-release-0.2.2.log), `model-1`). This one is the picture in the
[README](../README.md):

```
$ cleave replace box --port 8080 --to worker-1 --edge "docker exec -i ingress-0" \
    --new "ln -sf /SmolLM2-360M-Instruct-Q8_0.gguf /model" --ready "curl -sf http://127.0.0.1:8080/health"
   0.356 s  8 of 8 connections may leave
  28.352 s  a copy on worker-1 answers after 0.8 s, as one has shown that is gone again
  28.568 s  ready to hold
  28.773 s  held: nobody speaks on 8 connections
  30.165 s  given to the copy mch_d7f3a6ef3db9d655b1e6: 8 connections, held for 1436 ms
  30.184 s  the copy runs on worker-1
  30.193 s  led there directly: 8 connections
  30.583 s  8 connections from outside need the original no more
  30.884 s  nobody needs the original any more, and the copy goes on with what it was doing: it starts
           afresh before it is given what is new
  34.222 s  it has started afresh
  35.524 s  it is told to stop
  36.226 s  it has stopped, and is started again
  38.431 s  it runs, and is waited for
  43.041 s  it serves: whoever comes from now on goes to it
```

**What one pays for it.** Without Cleave the new version is there 10 to 54 s sooner. Most of that is before anybody is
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
| the transaction | was committed after 70 s, 46 to 49 s after the new version served, by the PostgreSQL process that had begun it | was lost, and rolled back |
| the eight | wrote on to the end, each by the same connections with the database. The longest that one of them waited was 0.7 to 1.1 s | were all cut off |
| rows that were to come, 3,149 | all there, and each once | 819 to 860 of them |
| those who came one after the other | 1,597, nobody was refused | 150 of 764 were refused |
| the new version serves after | 20 to 23 s | 13 to 19 s |

In three of the six the database is on the same worker as the server, and in the other three on the one to which the
copy goes.

```
$ cleave replace box --port 3000 --to worker-1 --edge "docker exec -i ingress-0" \
    --new "ln -sf /server-18.0 /server" --ready "wget -qO /dev/null http://127.0.0.1:3000/"
   0.181 s  9 of 9 connections may leave
server (process 1) is itself connected to 10.64.0.2:5432: that goes along, as it is
   4.033 s  ready to hold
   4.211 s  held: nobody speaks on 10 connections, and 11 beside them with machines of the cluster
   4.713 s  given to the copy mch_7aa6dde821ee24eccd0d: 9 connections, and 11 beside them with machines of the
           cluster, held for 536 ms
   4.734 s  the copy runs on worker-1
   4.745 s  led there directly: 21 connections
   5.060 s  10 connections from outside need the original no more, nor 11 with other machines
   5.261 s  nobody needs the original any more, and the copy goes on with what it was doing: it starts
           afresh before it is given what is new
  17.177 s  it has started afresh
  18.388 s  it is told to stop
  18.688 s  it has stopped, and is started again
  20.091 s  it runs, and is waited for
  22.294 s  it serves: whoever comes from now on goes to it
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
them](#replaced-again-while-older-copies-are-there) ([log](trials/68-release-0.2.2-twelve-runners.log)):

| | |
| --- | --- |
| rounds, in each a new version unless Cleave was killed too early | 1,677 |
| in so many something was killed | 1,492 |
| new versions that came | 1,183 |
| clients | 93,487 |
| rows that somebody was told of, and that are there once | 3,616,358 |
| rows that are missing, or there twice | 0 |
| clients who lost their connection | 0 |
| the longest that one of them waited | 2.3 s |
| the same where everything of Cleave was killed just after the decision, and only the kernel was left to let in whoever comes new | 4.2 s |
| the same where everything of Cleave was killed while they were held, and only the kernel was left to give them back after 11 s | 19.9 s |
| times that a client went on with a copy | 20,641, held for 0.36 to 1.36 s |
| processes of the database that did the work | 927,805 |

The 19.9 s were one time, on the seventh runner, and the next longest are 13.6 s. It fits somebody who knocks just when
everybody is held, and all of Cleave is killed then: Linux knocks again after 11 s, which was a moment too early, and
then only after 19 s.

**What those before this had shown.** Faults of ours, all of them mended ([as they were](trials/diary.md)). If
everything of Cleave was killed just between Virtax's making the copy and Cleave's fence around it, the copy went on
with its work beside the original, and 12 rows were there twice. Now a copy [is born silent](design.md#the-valve). And
if the server began one more connection with its database in the moment in which the copy gets its own address, and got
the port of one that it had, nothing that was said on it arrived, and one client waited for 30 s in vain. Now the ports
of what goes along are kept free before the machine is copied. On two of the runners above both kinds of trial that it
took are done at once. And if everything was killed just after the decision a copy on the other worker did not know that
it may speak by its own address, and what its server began with the database got no answer until somebody came after:
eleven clients were told so. Now it [finds that out by itself](design.md#the-valve).

### Killed at each step

On four of these runners Cleave was not killed at any moment but at each of its steps in turn: once only the process
that was at it, which is the command until the copy has everybody and the one that comes after it from then on, and the
next time everything that belongs to Cleave as well. The rounds, and who had the connections in the end. In none of
these 625 rounds anybody lost his connection or a row, and [one table](design.md#who-has-them-at-which-moment) says for
each step why:

@STEPS_BEGIN@
| Killed when | Only the one who does it | Everything of Cleave |
| --- | --- | --- |
| it is written down that this begins (`journal`) | 18: all with the original | 18: all with the original |
| everything is ready (`ready`) | 18: all with the original | 18: all with the original |
| the original may not speak any more (`silent`) | 18: all with the original | 18: all with the original |
| everybody is held (`held`) | 17: all with the original | 17: all with the original |
| the machine is copied (`captured`) | 17: all with the original | 16: all with the original |
| there is a copy (`created`) | 15: all with the original | 15: all with the original |
| it is kept silent (`fenced`) | 15: all with the original | 15: all with the original |
| it has everybody (`checked`) | 15: all with the original | 15: all with the original |
| **it is decided for the copy** (`given`) | 15: all with the copy | 15: all with the copy |
| the copy is on the other worker (`moved`) | 15: all with the copy | 15: all with the copy |
| the copy knows the ways (`far`) | 15: all with the copy | 15: all with the copy |
| it is told of the ways (`understands`) | 15: all with the copy | 15: all with the copy |
| it has heard of them (`understood`) | 15: all with the copy | 15: all with the copy |
| everybody is led to it directly (`direct`) | 15: all with the copy | 15: all with the copy |
| nobody needs the original any more (`left`) | 15: all with the copy | 15: all with the copy |
| it is stopped (`stopped`) | 15: all with the copy | 15: all with the copy |
| it is started (`started`) | 15: all with the copy | 15: all with the copy |
| it is kept from what is the copy's (`guarded`) | 15: all with the copy | 15: all with the copy |
| it has what is new (`new`) | 15: all with the copy | 15: all with the copy |
| it is started with that (`up`) | 15: all with the copy | 15: all with the copy |

### The original's server loses its power

Two servers at AWS, `m8i.large`, in two racks, with Virtax 0.1.27. On one of them are the original and Cleave. On the
other one are the database, the clients, and the ingress node, which is a container there. The copy goes there too. In
each round the first server is ended while `cleave replace` is under way (`DIES=1 lab/long.sh`): its kernel is told to
reset it at once (`echo b >/proc/sysrq-trigger`), so nothing that was only in its memory gets to the disk any more. That
is at a random moment of the 15 s after the command has said `nobody needs the original any more`, unless the new
version serves by then. The server starts again within some ten seconds, and there [systemd says `cleave
settle`](commands.md#cleave-settle-cleave-show). Nobody else does anything. 53 of these were with the program of some
hours before the release ([log](trials/56-almost-0.2.1-two-servers.log)), and the last 14 with that of the release
([log](trials/60-release-0.2.1-two-servers.log)):

| | |
| --- | --- |
| times that the server was reset | 67 |
| when the original was to be stopped, was to get what is new, was to start again | 40, 6, 21 |
| new versions that came | 67 |
| clients | 5,569 |
| rows that somebody was told of, and that are there once | 215,883 |
| rows that are missing, or there twice | 0 |
| clients who lost their connection | 0 |
| the longest that one of them waited | 1.3 s |

Each start of a Linux kernel has a number of its own, and the logs have 67 different ones.

**Before that line they need that server.** On twelve runners of GitHub's we have ended the original's worker at any
moment of the first 12 s of the command, 992 times in all (`DIES=early`, [log](trials/63-early-power-loss.log)). A
worker is a container there, and all its programs end at once. So this shows who needs that server, and not what its
disk loses. 26,627 clients came, 16 at a time, and 8,859 times somebody lost his connection or got none, or his server
had lost the database. 845,008 rows were written that somebody was told of. All of them are there, and none is there
twice. How far the hand-over was, and how many were cut off until the next time, those included who came while the
worker was away:

| How far it was | Times that the worker was ended | Losses | In the middle | Times that nobody lost anything |
| --- | --- | --- | --- | --- |
| the original's, before the hold | 177 | 1,245 | 6 | 14 |
| held, and nobody has them | 43 | 230 | 4 | 3 |
| decided for the copy, which is still there | 505 | 4,879 | 9 | 3 |
| the copy is on the other worker, and they come by way of the original's | 149 | 1,910 | 15 | 4 |
| led there directly | 118 | 595 | 4 | 37 |
| nobody needs the original any more, but for the last look | 118 | 595 | 4 | 37 |

Between the two servers at AWS, whose reset is a real one, it was 30 times in 19 minutes (`aws-early-15` in the first of
the logs above): 435 times one of the 1,079 clients lost his connection or got none, no row that somebody had been told
of was missing, and none was there twice. 119 of these losses came after the four resets in the last line of the table,
and nearly all of them after the thirtieth and last reset of the trial. That was most likely the trial's own doing. A
server that dies with its worker leaves up to twenty connections behind in PostgreSQL, which believes in them for two
hours and has room for a hundred. When we first tried this in the lab it was just that: 73,592 times the clients heard
`too many clients already`, and some servers could not start any more. For the trial with 992, which is the second,
PostgreSQL has more room, and asks after half a minute whether anybody is there.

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
is open from before the first to after the last. Three times ([log](trials/67-release-0.2.2.log), `rows-four`):

| | |
| --- | --- |
| the three new versions served after | 20 to 22, 44 to 47, 67 to 71 s |
| those who were connected were held for | 0.41 to 0.67 s, each of the three times |
| the longest that one of them waited | 0.7 to 1.0 s |
| the transaction | was committed 200 s after it had been opened, by the process of the database that had begun it |
| rows of the 96 clients | 67,503, all there, and each once |
| those who came one after the other | 2,351, nobody was refused, and nobody got an older version than somebody before him |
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
nine of them up to three older copies are there ([log](trials/69-release-0.2.2-bad-network.log)):

| | |
| --- | --- |
| rounds, in each a new version unless Cleave was killed too early | 982 |
| in so many something was killed | 794 |
| new versions that came | 801 |
| clients | 34,804 |
| rows that somebody was told of, and that are there once | 1,231,834 |
| rows that are missing, or there twice | 0 |
| clients who lost their connection | 0 |
| the longest wait on each of the runners | 4.1 to 19.8 s |

In half of all these minutes nobody waited longer than 3.3 s. TCP waits twice as long each time that nothing comes. The
longest waits are of rounds in which everything of Cleave was killed while everybody was held: the kernel gives them
back after 11 s, and what they say then may be lost once more.

**This has shown five faults of ours**, [which we had not met in some thousand rounds without it](trials/diary.md)
([log](trials/66-before-0.2.2-bad-network.log)). A new public port may take seconds to be known at the ingress node, and
whoever was led there by then was refused. Whoever had no network for two seconds just when Cleave asked him something
lost his connection by that. Whoever began just when the last of the others had left the original, and did not hear the
answer, was sent to the original when he asked again, which says nothing to anybody any more. Whoever got through at the
third try, just after the copy had been asked whom it has, was forgotten as somebody whom it does not know. And if the
copy's server began a new connection with a database on another worker at once, that worker did not know yet where the
copy is, and the connection broke. With the first three mended 10 of 34,816 clients were still cut off, or told of an
error. The table is with all five mended.

### Bigger machines, and more clients

All of the above have a machine with 1 GiB of memory and a dozen clients. What takes longer if there is more of it?
`lab/short.sh 14` tries each of these twice, with a server of ours ([log](trials/67-release-0.2.2.log)):

| The machine's memory | Clients | Ready to hold after | Held for | Longest wait | Nobody needs it after | The new version serves after |
| --- | --- | --- | --- | --- | --- | --- |
| 1 GiB, 0.6 of it in use | 100 | 4.0 to 5.1 s | 0.52 to 0.56 s | 0.9 s | 7.9 to 9.2 s | 37 to 39 s |
| 2 GiB, 1.6 of it in use | 100 | 9.4 to 9.5 s | 0.59 to 0.76 s | 0.9 s | 14.1 to 15.2 s | 45 to 46 s |
| 4 GiB, 3.3 of it in use | 100 | 18.0 to 19.8 s | 0.77 to 0.78 s | 1.7 s | 29.0 s | 61 s |
| the same, and 100 MiB of it are written anew in each second | 100 | 17.3 to 17.6 s | 4.96 to 5.94 s | 5.3 to 7.2 s | 24.8 to 25.4 s, but for its worker | 56 to 57 s |
| 1 GiB | 5,000 | 1.8 to 1.9 s | 1.72 to 1.78 s | 10.4 to 13.3 s | 15.5 to 16.3 s | 47 s |

Everybody is held for as long as it takes to save what the server has written since the last time that its memory was
saved. So that is done up to five times while everybody goes on, until it gets hardly any shorter. Only then is anybody
held. So it is not the size of the memory that counts, but how fast the server writes into it: one that writes 100 MiB
in each second can be replaced, and with one that writes faster than the disk takes it everybody would be held for long.

With more than 1 GiB `replace` first tries how long a copy takes to begin on the other worker. If that is more than two
seconds the real one is made beside the original, and moves. With more than 2 GiB, as here with 4, that is not tried: to
bring as much to that worker takes ever longer, and meanwhile it has to hold it once more. Then those who are connected
need the original's worker for some seconds longer, as the table shows. And with the one that writes all the time the
other worker had no room for the copy, as in this lab the two share the 16 GiB of one computer. Then `replace` says that
the original's worker is needed still, and moves the copy as soon as there is room.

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

Now the original says nothing until it has started again, whatever it has open. With that 261 new versions came, on
three runners and on the two servers, 914,023 rows were written, and none of them is there twice. It costs one more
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
`WITHOUT=move` of [lab/replace.sh](../lab/replace.sh), three times each, [log](trials/67-release-0.2.2.log)). The
balancer is HAProxy, in a machine of its own:

| | HAProxy and a second machine | `cleave replace` | `vx machine move` |
| --- | --- | --- | --- |
| those who are connected | nobody was cut off | nobody was cut off | nobody was cut off |
| the longest that one of them waited | 0.2 s | 0.45 to 0.67 s | 0.2 to 0.3 s |
| the longest that somebody waited who came meanwhile | 0.1 s | 1.1 to 1.2 s | 0.2 s |
| whoever comes gets what is new after | 3 s | 20 s | never |
| nobody who is connected needs that machine's worker, if a transaction is open for 300 s, after | 300 s | 2 s | 1 s |
| it serves with what is new after | 302 s | 20 s | never |
| the same, if that transaction is open for 70 s | 72 s | 20 to 23 s | never |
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

With the program as it is released there were 50 short trials of `replace` ([log](trials/67-release-0.2.2.log)): those
above, one with PostgREST and `--finish 0`, and the one of `try.sh`. Beside these are the long ones, twelve for an hour,
twelve for 40 minutes on a bad network, and four for 40 in which the original's worker loses its power. All of the short
ones were right. Before that there were 849 long and short ones more ([all of them, in one
table](trials/README.md#all-of-them-in-one-table)). What was wrong in those that were not right is [written
down](trials/diary.md), and some of it here:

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
