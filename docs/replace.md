# `cleave replace`, tried

On Virtax 0.1.27, with release 0.2.1, on GitHub's runners, with two workers and an ingress node
([lab/README.md](../lab/README.md)), and on [two servers](#the-originals-server-loses-its-power). What the command does,
and every option: [commands.md](commands.md#cleave-replace). Why nobody falls between the two:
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
| they were held for | 0.56 to 0.63 s | 1.09 to 1.24 s | 0.34 to 0.37 s | 0.33 to 0.35 s |
| the longest that one of them waited | 1.1 to 1.3 s | 2.6 to 2.9 s | 0.4 to 0.7 s | 0.7 to 0.8 s |
| the new version serves after | 21 to 22 s | 11 s | 7 s | 24 to 27 s |
| those who came one after the other | 865, nobody was refused | 674, nobody was refused | 877, nobody was refused | 1,571, nobody was refused |
| the longest that one of these waited | 1.0 to 1.1 s | 2.1 to 2.3 s | 1.1 s | 1.0 to 1.1 s |
| **The machine started again without Cleave** | all were cut off, three times | all were cut off, three times | all were cut off, three times | all were cut off, three times, and the transaction is lost |
| the new version serves after | 7 s | 2 s | 2 s | 13 s |
| those who came one after the other | 70 of 864 were refused | 1 of 744 were refused | 1 of 869 were refused | 150 of 796 were refused |

While nothing else goes on, a line comes to each terminal every 0.8 s. In the chat room each of the 30 says 450 words,
five in a second, and hears the 13,050 of the others.

The command, and what it says ([log](trials/54-release-0.2.1.log), `model-1`). This one is the picture in the
[README](../README.md):

```
$ cleave replace box --port 8080 --to worker-1 --edge "docker exec -i ingress-0" \
    --new "ln -sf /SmolLM2-360M-Instruct-Q8_0.gguf /model" --ready "curl -sf http://127.0.0.1:8080/health"
   0.261 s  8 of 8 connections may leave
   5.991 s  ready to hold
   6.214 s  held: nobody speaks on 8 connections
   6.891 s  given to the copy mch_507ba501fa272b40092f: 8 connections, held for 723 ms
  10.369 s  the copy runs on worker-1
  10.903 s  8 connections from outside need the original no more
  11.204 s  nobody needs the original any more, and the copy goes on with what it was doing: it starts
           afresh before it is given what is new
  13.790 s  it has started afresh
  15.381 s  it is stopped
  16.082 s  it is started again
  17.484 s  it runs, and is waited for
  23.895 s  it serves: whoever comes from now on goes to it
```

**What one pays for it.** Without Cleave the new version is there 8 to 18 s sooner. And there has to be room for a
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

| | `cleave replace`, 6 times | The machine started again without it, three times |
| --- | --- | --- |
| the transaction | was committed after 70 s, 42 to 45 s after the new version served, by the PostgreSQL process that had begun it | was lost, and rolled back |
| the eight | wrote on to the end, each by the same connections with the database. The longest that one of them waited was 0.7 to 0.8 s | were all cut off |
| rows that were to come, 3,149 | all there, and each once | 852 to 853 of them |
| those who came one after the other | 1,571, nobody was refused | 150 of 796 were refused |
| the new version serves after | 24 to 27 s | 13 s |

In three of the six the database is on the same worker as the server, and in the other three on the one to which the
copy goes.

```
$ cleave replace box --port 3000 --to worker-1 --edge "docker exec -i ingress-0" \
    --new "ln -sf /server-18.0 /server" --ready "wget -qO /dev/null http://127.0.0.1:3000/"
   0.175 s  9 of 9 connections may leave
server (process 1) is itself connected to 10.64.0.2:5432: that goes along, as it is
   1.110 s  ready to hold
   1.217 s  held: nobody speaks on 9 connections, and 11 beside them with machines of the cluster
   1.562 s  given to the copy mch_41f45579a353b6b22605: 9 connections, and 11 beside them with machines of the cluster, held for 374 ms
   7.002 s  the copy runs on worker-1
   7.435 s  9 connections from outside need the original no more, nor 11 with other machines
   7.635 s  nobody needs the original any more, and the copy goes on with what it was doing: it starts afresh before it is given what is new
  19.351 s  it has started afresh
  20.552 s  it is stopped
  20.752 s  it is started again
  22.355 s  it runs, and is waited for
  24.458 s  it serves: whoever comes from now on goes to it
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

On twelve runners at once, each with a Virtax of its own, for 100 minutes each. On three of them the server was not
PostgREST but one of ours, which works first and only then connects to the database (`LATE=1`,
[below](#work-that-nobody-can-see-from-outside)). On every second one the database was on the other worker, and on four
the clients were a machine of the cluster. On three the server's machine had only a hundred ports for what it begins
itself, so that what starts again wants one that the copy has nearly every time. On two there were 32 clients at a time,
and none of the server's connections with the database got older than a second
([log](trials/55-release-0.2.1-twelve-runners.log)):

| | |
| --- | --- |
| rounds, in each a new version unless Cleave was killed too early | 1,686 |
| in so many something was killed | 1,378 |
| new versions that came | 1,344 |
| clients | 100,913 |
| rows that somebody was told of, and that are there once | 3,910,436 |
| rows that are missing, or there twice | 0 |
| clients who lost their connection | 0 |
| the longest that one of them waited | 1.8 s |
| the same where everything of Cleave was killed just after the decision, and only the kernel was left to let in whoever comes new | @WAIT_TOLD@ s |
| the same where everything of Cleave was killed while they were held, and only the kernel was left to give them back after 11 s | 21.6 s |
| times that a client went on with a copy | 24,915, held for 0.23 to 1.04 s |
| processes of the database that did the work | 150,215 |

### Killed at each step

On three of these runners Cleave was not killed at any moment but at each of its steps in turn: once only the process
that was at it, which is the command until the copy has everybody and the one that comes after it from then on, and the
next time everything that belongs to Cleave as well. The rounds, and who had the connections in the end. In none of the
@STEPS_ROUNDS@ anybody lost his connection or a row, and [one table](design.md#who-has-them-at-which-moment) says for
each step why:

@STEPS@

### The original's server loses its power

Two servers at AWS, `m8i.large`, in two racks, with Virtax 0.1.27. On one of them are the original and Cleave. On the
other one are the database, the clients, and the ingress node, which is a container there. The copy goes there too. In
each round the first server is ended while `cleave replace` is under way (`DIES=1 lab/long.sh`): its kernel is told to
reset it at once (`echo b >/proc/sysrq-trigger`), so nothing that was only in its memory gets to the disk any more. That
is at a random moment of the 15 s after the command has said `nobody needs the original any more`, unless the new
version serves by then. The server starts again within some ten seconds, and there [systemd says `cleave
settle`](commands.md#cleave-settle-cleave-show). Nobody else does anything
([log](trials/56-release-0.2.1-two-servers.log)):

| | |
| --- | --- |
| times that the server was reset | @D_DEATHS@ |
| when the original was to be stopped, was to get what is new, was to start again | @D_AT@ |
| new versions that came | @D_VERSIONS@ |
| clients | @D_CLIENTS@ |
| rows that somebody was told of, and that are there once | @D_ROWS@ |
| rows that are missing, or there twice | 0 |
| clients who lost their connection | 0 |
| the longest that one of them waited | @D_WAIT@ s |

Each start of a Linux kernel has a number of its own, and the log has @D_DEATHS@ different ones.

**Before that line they need that server.** In one trial more it was reset at any moment of the first 12 s of the
command, 44 times in 31 minutes (`DIES=early`, `aws-early-15` in the same log). 470 times one of the 1,743 clients lost
his connection or got none, or his server had lost the database. No row that somebody had been told of was missing, and
none was there twice. How far the hand-over was, and how many losses there were:

@PHASES@

**What this has found.** The first of these trials were in our lab, and showed two faults of ours. What `--new` had
written was in the machine's memory when Cleave wrote into its journal that it was done, and the disk did not have it
yet: after the loss of power the new version began with files that were cut off. Now it is on the disk before that is
written down. And if the server died before the copy had left it, `cleave settle` went on asking the original for a list
that was lost, and never came to an end. Now a machine knows whether it has started again since.

### Work that nobody can see from outside

PostgREST has its connections with the database open all the time. Many small programs behind a web page do it another
way: they work, and only when they are done they connect, write, and hang up. If such a server is asked what it has open
it says: nothing. [lab/late.py](../lab/late.py) is one, and it does not look either whether the one who has asked is
still there, as many do not.

Until 30 December Cleave believed that nothing was under way in such a machine. When everybody was with the copy it let
the original speak at once, to give it what is new, and what the original's server had still in its hands it brought to
an end as well. We had not seen it in millions of rows, for all of them came by way of PostgREST; two who read the code
did. In @L_OLD_ROUNDS@ rounds @L_OLD_TWICE@ rows were there twice ([log](trials/50-almost-0.2.1-two-servers.log),
`aws-late-old`). Nobody was told of an error, and nobody noticed.

Now the original says nothing until it has started again, whatever it has open. With that @L_VERSIONS@ new versions
came, on three runners and on the two servers, @L_ROWS@ rows were written, and none of them is there twice. It costs one
more start of the original before it gets what is new, in which the copy serves everybody.

### With one of its rules taken out

What is each of Cleave's rules good for? `lab/without.sh` takes one of them out of the program and does the same trial
with it, for 40 minutes, on a runner each. The server is made to need this rule as often as it can. The first row is the
program as it is, for comparison ([log](trials/57-without-one-rule.log)):

| Without | What the rule is there for | What came of it |
| --- | --- | --- |
| nothing | | nobody lost anything: 2,872 clients, 111,236 rows. Where all of Cleave was killed while they were held the longest wait was 13.8 s, and 3.1 s where it was just after the decision |
| the kernel's clock | if all of Cleave is killed while everybody is held, the kernel gives them back after 11 s. Here nobody comes to help for 45 s, and a client has patience for 30 | 347 times somebody lost his connection or got none, of 2,214 clients |
| the end of the time in which nobody new is let in | the same just after the decision, while the copy is told how it will be reached from elsewhere | 48 clients got no connection within 30 s |
| the original's silence | what the original goes on doing is not heard by the database | 7 clients were told of an error, since the database had closed the connection, and it has 7 rows that nobody was told of |
| the second look | the copy is asked what its server has begun between the first question and the copy | 42 clients waited for more than 30 s for an answer, and gave up |
| another port | what has started again does not take the port of a connection that goes on in the copy | 537 times somebody lost his connection or got none, and in three rounds the new version did not come up |
| the last way | a copy that has no address for ten milliseconds does not tell its server that there is no way | 8 clients were told of an error, `Network unreachable` |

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
| nothing in its way | 2 | 2 | 200 | 0.61 to 0.63 s | 1.2 to 1.4 s | 1.3 to 1.6 s | 22 s |
| many clients | 1 | 1 | 1,000 | 0.78 s | 2.5 s | 3.0 s | 25 s |
| the second process is killed, at five steps | 5 | 5 | 100 | 0.55 to 0.60 s | 1.0 to 1.1 s | 1.1 to 1.4 s | 21 to 25 s |
| the command is killed, at four steps; at the first of them nobody has left yet, and nothing has changed | 4 | 4 | 100 | 0.51 to 0.57 s | 1.0 s | 0.8 to 1.2 s |  |
| both are killed while everybody is held, and nobody is left to decide | 1 | 1 | 100 | 11 s | 15.5 s | 11.4 s |  |
| twice, one after the other | 1 | 1 | 100 each time | 0.47 to 0.52 s | 1.0 s | 1.1 s | 21 s |
| the server is busy, and lets nobody in for 5 s | 1 | 1 | 60, and 5 at the door | 0.55 s | 1.0 s | 5.0 s | 21 s |
| the new version does not come up | 1 | 1 | 100 | 0.53 s | 1.0 s | 1.1 s | not after 20 s, and the command says so |

**If nobody is left who could decide**, because the command and its second process are both killed while everybody is
held, the kernel does it: after 11 s all of them were the original's again, and nobody had lost his connection. The
longest that one of them waited was 15.5 s.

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
after that has the twelve times 100 minutes [above](#again-and-again-and-killed-at-any-moment).

## How many trials

With the program as it is released there were 37 short trials of `replace` ([log](trials/54-release-0.2.1.log)): those
above, one with PostgREST and `--finish 0`, and the one of `try.sh`. Five were not right because the script had stopped
to look too early, and were done once more. Beside these are the long ones, twelve on GitHub's runners and @N_AWS@
between two servers. All of them were right. While this release was made there were 65 short ones, all right, and 55
long ones, 37 of them right, and seven of the others showed faults of ours. With release 0.2.0 and before it there were
516 long and short ones of `replace` more ([all of them, in one table](trials/README.md#all-of-them-in-one-table)). What
was wrong in the others is [written down](trials/README.md#what-is-not-well-in-them), and some of it here:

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
