# What was not well in the trials

The [trials](README.md) with everything that went wrong in them, the newest first: what it looked like, whose fault it
was, and what was changed. Most of it is from programs that had faults or that did less.

`lab/count.py` lists each line that says `BAD`, `FAILED` or `NO TRIAL`, and where a program of ours ended with a
`Traceback`. The one in the nineteenth is only how `watch.py` was stopped. In the thirty-seventh nothing went wrong.

With release 0.2.6 somebody was cut off in three places, as with the one before it:

- **Eighteen at one moment**, in the seventy-fourth, on a network that is silent for up to twenty seconds at a time. All
  the connections of PostgREST with the database had ended at once, and for a second it told everybody so: `no
  connection to the server`. It was in round 41 of `rows-3`, in which nothing was killed, and all 16 who were connected
  had gone on with the copy. We do not know why. Five more were lost there one by one, as [with the programs
  before](../replace.md#on-a-network-that-is-silent-for-long).
- **Where the original's worker was ended while somebody still needed it**, in the seventieth.
- **With 10,000 clients**, in three of seven trials, and in two of three in which nothing was replaced, in the
  seventy-ninth. Up to 606 were cut off in them, and up to 266 without Cleave.

And [a load balancer took its servers for dead for 3 s](../replace.md#the-balancer-itself), in the eighty-first.

Two faults were in release 0.2.5, and no trial with it had shown them. Release 0.2.6 is without them.

- **With two ingress nodes it did not come to an end.** An address is served by one of them, and only that one is told
  by Virtax where its public ports lead. Cleave waited at the other one as well, until that knew the copy's port, and
  there it never does. So everybody was with the copy and was served, the command said that `the edge has not been
  told`, and the original was not started again. It was so since release 0.2.2. All our trials had one ingress node. The
  first with two ended like that in its seventeenth round, the first in which the command was not killed too early to
  come so far.
- **Somebody who hangs up, and begins again by the same port at once,** could be cut off by a copy that is made on the
  original's worker, and then moves. It had to be within the milliseconds in which the copy is told of the ways of all
  the others, an answer had to be lost, and the original had to say once more that it has hung up as well. Then the copy
  answered him by its tap, and did not know the way by which he came. `tests/orders.py` has found it, when it got plays
  with such a copy.

Four faults were in release 0.2.4 and in those before it, and no trial had shown them. `tests/orders.py` found them,
which runs the eBPF programs in every order in which things can happen. Release 0.2.5 is without them.

- **Somebody begins just before everybody is held**, hears nothing, and says it again a second later. If that passed the
  ingress node between the decision and the moment in which the node is told of him, it came to the copy by way of the
  original's worker, and the copy took him for somebody new there. What he said next came directly, the copy knew nobody
  who comes so, and broke it off. One such segment had to fall into some hundredths of a second.
- **Something comes late by way of the original's worker** from somebody who already comes directly. The copy took that
  for a sign that he is led by that way again, and answered by it. If that worker lost its power just then it was not
  heard, and once the worker ran again its kernel, which knows nothing of him, could cut him off.
- **The same word from that kernel** to somebody who had begun by that way, and came directly by then.
- **The copy begins a connection with a database once more**, by way of the original's worker, as its first try was not
  answered. The worker of the database took that for something that the original had begun itself, and sent the answer
  there. If the original's worker had just lost its power it broke off the copy's connection.

The last three need a power loss within a moment in which nobody would have noticed it otherwise.

With release 0.2.5 somebody was cut off in three places. Two are as before: where the network was silent for long, [a
little more often than with the one before](../replace.md#on-a-network-that-is-silent-for-long), and where the
original's worker was ended while somebody still needed it. The third is the seventy-ninth, and what went wrong there is
the lab's:

- **`no: 360 get no answers any more`**, and up to 1,065, of 5,000 clients of a load balancer who all ask as fast as
  they can. Nobody of them lost his connection, but one who came new did, in `balancer-5000-3`. The same without Cleave,
  in the third part, ended with 30 and with 12 who got next to nothing any more, and with two who lost theirs. In all of
  them the kernel counted more than a hundred thousand time-outs of TCP: the four processors of the runner have to carry
  every packet four times through the same computer. More memory for TCP did not help. We take it for an overload, and
  have not shown that Cleave has no part in it: with it there were more. Since then each asks twice a second, and all
  5,000 got every answer.
- **10,000 are too many even so.** The first such trial went well, and for some hours we wrote that it does. In four of
  the six after it up to 127 were cut off, or up to 394 got no answers any more. In one of three without Cleave it was
  163 and 258. We have not shown that Cleave has no part in it here either.
- **HAProxy 3.2 ended at once** in the first try, which is in no log here. It wants a `/dev/null` where it runs, and our
  script had not given it one. Then `replace` did what it should: whoever came went on getting the old one, and the
  command said so.
- **`nobody was killed at started`**, in the sixty-seventh: the script kills Cleave when it is at that step, and came
  too late for it. Once more it did not.

With release 0.2.4 it was as with the one before that: somebody was cut off only where the network was silent for long,
and where the original's worker was ended while somebody still needed it. Beside that [the third version in a row was
refused once](../replace.md#how-many-trials), in the sixty-seventh, and [the pool was full
once](../replace.md#the-originals-server-loses-its-power), in the seventy-seventh.

What follows is from the trials of what was to be release 0.2.3. They had the numbers sixty-seven to seventy-one and
seventy-four, too, and [are in the history](https://github.com/VuBui6667/cleave/tree/3aa2982/docs/trials). These are not
mended, or not explained:

- **Seven clients were lost on a silent network**, in the seventy-fourth, and two without Cleave, who had more time and
  were more. It is [half explained](../replace.md#on-a-network-that-is-silent-for-long): the time in which everybody is
  held comes on top of such a silence. Nobody wrote down the segments of these seven.
- **The original stays on the other worker**, in `rows-3` of the same. Virtax had started it there, and it did not get
  back. Then `replace` has to be said there, and says so.
- **Two whom the command does not count.** In `rows-5` of the seventieth 16 clients were connected, and the command said
  of 14 that they need the original no more. The other two were cut off when the original's worker was ended in that
  second, before the line that nobody needs it any more. That line comes later because of such clients: whoever begins
  while the others are held, or until they are led, gets in by way of the original's worker, is not among those whom the
  first line counts, and is led some seconds after them. We take the two for such. The log does not say when they had
  begun.
- **Led there, and cut off all the same**, in seven of the 30 times in the seventieth in which the worker was ended
  between the decision and the line that those who were held need it no more. That is how it is made: the copy answers
  somebody directly once it has heard him so. We had been about to write in the README that the original's worker is not
  needed any more as soon as they are led, and that is wrong.
- **27.7 s** for one of 34,574 clients on the bad network, in `rows-5` of the sixty-ninth, and 26.7 s or more for six
  beside him. Everything of Cleave had been killed while they were held. The kernel gave them back after 11 s, and the
  network was silent when they said it again. TCP waits twice as long each time.

How the losses of the seventieth are counted was changed after those numbers had been seen. The ones with release 0.2.4
are counted so from the beginning, and [docs/replace.md](../replace.md#the-originals-server-loses-its-power) has the
other count as well.

In those of release 0.2.2, which are in the tag `v0.2.2`, one was not mended yet:

- **18.4 s** for one of 56,214 clients. It got its answer, and no row is wrong. It was a fault of ours, and
  [docs/replace.md](../replace.md#again-and-again-and-killed-at-any-moment) says which. It may well be that of the 30 s
  without a word below, too: what we mended there fitted, but it was never seen to happen. With release 0.2.3 nobody
  waited longer than 1.7 s in the same trial, but where Cleave was killed while everybody was held.

In the first two parts of the seventy-third three of 21 went wrong, on the last day before release 0.2.2. Two of them
had the same settings: older copies stay while the next version comes, the server begins a new connection with its
database at nearly any moment, and its machine has only a hundred ports for that.

- **`4709|61|60|60`** in `rows-12` of the last twelve: one of 279,695 rows is there twice. This is the worst that can
  happen, and it was a fault of ours. The original has to be silent from the decision on, until it has started again.
  The valve asked for that where a connection was one of its own, or a new one. But this one began by a port by which an
  older copy still had a connection with the same database. For such a one there is another rule: it is another one than
  the copy's, and gets another port. That rule came first, and nobody asked whether the original may speak at all. So it
  wrote a row that the copy wrote as well. Now that is asked first, whoever else has the same two ends.
  `replace_over_silent` in `tests/split.py` plays it, and fails with the program as it was. No release has had this
  fault: 0.2.2 is the first that replaces a machine while older copies are there.
- **30 s without a word** for one of 1,793 clients in `rows-12` of the first nine. No row was wrong. Nobody wrote down
  enough to be sure of the cause, and in eight runs of half an hour with the same settings it did not come back. Looking
  for it we found a fault that fits. A connection of the copy with the database may end unseen by the database's worker,
  or in the moment in which that is told to lead it to the copy. Then it goes on leading what the database says by that
  port to the copy, until somebody asks the copy whom it has, some ten seconds later. If the original has started again
  by then and takes the same port, one of a hundred here, it asks for a connection and never hears the answer. It asks
  again after ever longer times, and whoever needs that connection waits. Now whoever answers the original is led to the
  original. `replace_keeps_ends_unseen` in `tests/split.py` plays it, and fails without that.
- **`cut 2 of this machine is not settled yet`** in `rows-6` of the last twelve. The last clients of an older copy had
  just left, and whoever stays with it was taking it away when the next command came. That command said that it cannot
  begin, changed nothing, and would have worked a second later. Now it waits for that itself.

Hours before release 0.2.2, in trials that are in none of these files, `now-ai` and `now-talks` ended with `nobody of
them is connected any more`. `split` had just learned to make the copy on the other worker from the beginning, as
`replace` does. To make that ready took 12 to 26 s where it had taken 1 to 3, and the clients of these two servers do
not stay for so long. Nobody was cut off, and nothing was divided either. So `split` makes its copy beside the original
again, and on the other worker only if it is told to. For the same reason `model-2` and `model-3` said that nobody had
got the new version: the script let nobody come any more 48 s after the command had begun, and in a machine with 2 GiB
the new version served after 50 and 63 s. Now somebody comes for half a minute longer. And `churn-4-1` ended with
`nothing has changed: everybody stays connected to the original`: no worker had room for a copy of its machine, which
has 4 GiB and writes 100 MiB anew in each second. To make a copy on the other worker that one has to hold the memory
twice for a while, which took 97 s here, and on a runner both workers share 16 GiB. Now a machine with more than 2 GiB
has its copy made beside it, as before.

In the third part of the seventy-third one client in `rows-12` heard nothing for 30 s once more, after 90 rounds, while
the eleven other runners went on for some 1,400 without anything of the kind. By then the last of the twelve wrote down
every segment, and so the cause could be seen this time. It is the rest of the same fault. The other end of a connection
remembers it for a minute after it is over. If somebody begins another one by the same port it may answer neither yes
nor no, but how far it has heard the last one. He who hears that breaks the old one off, asks again a second later, and
may begin. But this too was led to an older copy, whose kernel remembered the same connection, knew all that already,
and said nothing. So the original asked again and again, and whoever needed that connection waited. The 18.5 s for which
three clients waited in round 24 of the first of the twelve, two hours before, are most likely the same. Now whoever
begins hears it. `replace_keeps_ends_waiting` in `tests/split.py` plays it, and fails without that.

That mend was wrong itself for an hour, and no trial has it in it. The other end says just the same, how far it has
heard, of a connection that the copy still has. If the original begins another one by that port it must not hear this,
or it breaks the copy's off. Its valve lets it do no such thing. But if the original's worker has lost its power Virtax
starts the machine before Cleave is there, and then there is no valve. Somebody who read the change saw that, and
`replace_keeps_dark` failed with it each time. Now the valve says so if it has looked, and only then the answer is the
original's.

The last part of the seventy-third, an hour on each of twelve runners, was meant to be the one that is counted. Two of
them went wrong, both by one more fault of ours. PostgREST told six of 4,358 clients in `rows-4`, and five of 4,331 in
`rows-10`, that the database does not answer. No row was missing, and none was there twice. Each time everything of
Cleave had been killed just after the decision. The copy was on the other worker, where it may say nothing by its own
address before it is decided that it has the clients. To tell it so is the next step, and for twelve seconds nobody was
left who could. Its clients went on meanwhile, and so did what its server had open with the database. But the server was
just beginning more of that, and gave up before anybody came. We had written down that it waits then, and had not
thought of a server that does not wait for so long. Now [the copy finds out by itself](../design.md#the-valve).
`there_nobody_given` in `tests/split.py` plays it, and fails without that. We have also killed everything at just that
step three times on each of three runners, with a server that begins another connection with its database at nearly any
moment. Without the mend one of them told seventeen clients so. With it nobody was told.

While we wrote that test its clients said nothing, and it went wrong in another way. The valve saw by whom a client is
reached only when somebody spoke on his connection. If he and the server are both silent from the hold until the copy
has something to say, that first word of it was sent to no address at all. Virtax led it on all the same when we tried,
or had heard the original say something that came too late. Now [the machine tells](../design.md#the-valve) by whom it
reaches each of them before anything is held.

In the sixty-sixth, on a bad network, fifteen of the first twenty went wrong, by three faults of ours and one of the
script's:

- **`Connection refused`.** Cleave gives a copy a public port of its own, and has the ingress node lead the copy's
  clients there. Virtax tells its ingress nodes of a new port, and on a bad network that can take a second or more.
  Whoever came by then was led to a port that nobody knew yet, and the node's own kernel said that nobody is there. Now
  the node looks whether Virtax's program there knows the port, and where it leads, before anybody is led. In the eight
  after that, with this mended, nobody was refused.
- **`Connection reset by peer`.** So that whoever is connected comes to the copy by the new way at once, Cleave has the
  copy's kernel ask all those who are silent whether they are still there, five times a second for up to four seconds.
  It asked as TCP does by itself when somebody has been silent for hours, and Linux counts how often nobody answers:
  after nine times it ends the connection. On a perfect network the first answer comes at once. Here a node hears
  nothing for up to three seconds, and nine questions are over after two. The one row that `rows-5` of the last eight
  has more than anybody was told of comes from that: it was written, and he was cut off before he heard of it. Now the
  kernel says something else that has to be answered, and counts nothing.
- **`still at the original`** in `rows-3` and `rows-10`, and in each a client who had been connected for 30 s and had
  heard nothing. While the last of the others were leaving he had asked for a connection. The original had answered, and
  that answer was lost. When he asked again everybody else had left, and the ingress node knew it. But whom the original
  has answered belongs to it, so he was led there. It says nothing to anybody any more, and it could not be stopped,
  since he was there. Now it does not matter who has answered him once everybody has left.
- **`v4 after 6`** and the like, by the script. It asks everybody whether he gets an older version than somebody before
  him did, and what the newest one is it looked up when his connection was there. On this network that can take some
  seconds from when he asked for it, in which a new version had come. Now it looks before he asks. And 30 s of patience
  are too little here for somebody whose question is lost five times, as Linux waits twice as long each time. On a bad
  network he has 70 now, and whoever waits for more than 12 s is written down.

With all of that mended five of the next twelve still went wrong, further on in the same file: 10 of 34,816 clients were
cut off, or got an error for an answer. No row was lost, and none was there twice. These were two faults more:

- **`Connection reset by peer`, or nothing for 70 s**, one client each in `rows-4` and `rows-12`. Whoever stays with the
  split asks the copy every few seconds whom it has, and whom it does not know twice in a row is forgotten. These two
  had asked for a connection, and lost that on the way, twice. They asked again just when the copy had answered whom it
  has, and were let in. Then that answer was heard, and they were forgotten: judged by what was true a moment before.
  Now whoever has asked again since is not meant by such an answer, nor at the ingress node. And a copy does not go as
  long as somebody whom it does not know yet may believe that he is connected.
- **`connection to server … failed: server closed the connection unexpectedly`**, eight clients in `rows-2`, `rows-6`
  and `rows-10`. That is what PostgREST says of its database, and in each of them that was on the other worker. It took
  a look at every segment, on three more runners: the copy began a new connection with the database, and that worker did
  not know yet [where the copy is](../found.md). Its answers came by another address, and the copy's kernel broke that
  off. Now a copy says nothing of that kind [in its first ten seconds](../design.md#the-valve), and the database says it
  again.

With these mended too nobody was cut off any more: 34,804 clients came to the last twelve runners of this file, and
1,231,834 rows are all there, and each once. But on two of the twelve a new version did not come up, and everybody was
served by the copy:

- **`what is new does not get there`** in `rows-6`, after 81 rounds. The original had just been started again, and was
  stopped when it was to get what is new, though nobody had asked for that any more. Most likely that was an order from
  before, which Virtax did late. The same command again would have gone on from there, as the message says. Now Cleave
  starts it once more by itself.
- **`it is no further than: starts`** in `rows-8`, after 20 rounds. For two minutes the original did not start, and what
  Virtax said of it the script did not keep. Now it does.

The tests play each of the five by which somebody was cut off (`replace_known_late`, `replace_out_of_reach`,
`replace_comes_unheard`, `replace_asks_again` and `astray` in `tests/split.py`), and fail with the program as it was.

In the fifty-fifth two of the twelve went wrong, each by a fault of ours, and that is why there is a fifty-eighth and
what comes after it. The first of them is as old as Cleave, and release 0.1.6 has it:

- **`rows-1: FAILED`**: 12 rows are there twice. In round 52 everything of Cleave was killed 1.42 s after the command
  had begun. That was just when Virtax had made the copy, and before there was a fence around it. Nobody was left to put
  one up, or to take the copy away, for as long as the script waits before somebody comes to help. The copy's server had
  its work in its hands, as the original's had. Both brought it to an end, and each connected to the database then, the
  copy by its own address. So it takes a server that has nothing open while it works (`LATE=1`), and that all is killed
  in these tenths of a second. Now a copy [is born silent](../design.md#the-valve).
- **`rows-6: FAILED`**: one client of 7,139 heard nothing for 30 s, and gave up. No row was wrong. In a round in which
  nothing special had happened PostgREST began one more connection with its database, in the moment between the copy's
  getting its own address and the question what it has, and by chance by the port of another one of its connections. The
  copy knows them apart, as they are by two addresses. But at the database [both are led as the
  machine's](../design.md#what-the-server-has-with-other-machines-goes-along), and there they were one: nothing that was
  said on the second one arrived. Of the 28,000 ports that Linux has for this some twenty are taken, so it takes a
  thousand such moments. This machine had only a hundred ports (`FEW=1`). Now the ports that are taken are kept free
  before the machine is copied.

We have played both with the program as it was, and it does the same there (`replace_works_alone` and
`replace_keeps_begins_double` in `tests/split.py`). With the mend it does not.

In the fifty-fourth **`dies-started`, `dies-up`, `gone-given`, `gone-moved` and `busy-1`: `FAILED`**, by the script. For
50 seconds somebody comes, asks and leaves, one after the other, and each of these five has to hear the old version
first and then the new one. The original starts once more now than it did, and this server takes ten seconds to end each
time, so nobody came any more when what is new served. Nobody was refused, and nobody lost anything. The five at the end
of that file are the same for 80 seconds.

In the fifty-third four of the first six say `FAILED`, and that is what they are there for ([replace.md](../replace.md)
says what went wrong in each). `without-way` found nothing: in these 40 minutes no server had begun a connection in the
ten milliseconds that this rule is about. In the forty-ninth, before there was this rule, two of two did in 100 minutes.

In the fifty-second:

- **Whoever came new waited for up to 19.7 s**, if all of Cleave was killed 0.05 to 0.25 s after the decision and nobody
  came to help for twelve seconds. In that moment the copy is told how it will be reached from another worker, and
  whoever begins a connection has to say it again a second later
  ([design.md](../design.md#the-copy-goes-to-another-worker)). When we killed whoever was to say that this moment is
  over, it was not over until somebody else came. Those who were connected noticed nothing. Now the kernel ends it after
  three seconds.
- **It has always been so, and we had not measured it.** Until the forty-ninth file the script did not count how long
  somebody waited until his connection had come about, only what came after that. So what this list and earlier releases
  say of the long trials with nginx, llama.cpp and PostgREST, 1.8 s at most in the forty-seventh, is right for whoever
  was connected, and not for whoever was just coming.

In the fiftieth:

- **`aws-late-old: FAILED`**, by a fault of ours, and the worst in this list, for nobody would have noticed it: in six
  minutes 20 of 16,365 rows were written twice. The original has to be silent until it has started again. But if its
  server had no connection of its own at the moment of the hold, and there was something new to put on it, Cleave let it
  speak as soon as everybody was with the copy: there was nothing that could be done twice, we thought. A server that is
  at work for somebody and connects to its database only when that is done has nothing open either. Then the copy did
  the work, and the original as well. PostgREST and all the other servers in these trials are connected all the time, so
  millions of rows did not show it. Two who read the program did, and this trial was made to see whether they are right.
  Now the original is silent until it has started again, whatever it has open.
- **`aws-dies-2`** has no `OK`, as we ended it. It was to go on for an hour. 22 times the original's server had lost its
  power, and all was right. After the 23rd the original could not start any more: Virtax had no room to write what is on
  its disk. Each time that a machine is captured its disk gets one more layer, and these stay for as long as the machine
  has that disk. After 23 rounds they came to 12 GiB, and Virtax had set aside 16 GiB of the pool for that worker, and
  64 for the other one ([found.md](../found.md)). The copy served everybody meanwhile, those who were there and whoever
  came. For three minutes nobody noticed anything, and then the script said `cleave drain`, which sends whoever comes to
  the original. Now it does not say that before the original serves. The database had 78,675 rows of 1,962 clients then,
  none of them twice, and none missing between the first and the last of each. In the trials after it each has a new
  machine after 19 minutes.
- **`few-dies: FAILED`**, by a fault of ours. What has started again may want the port of a connection that goes on in
  the copy, and the valve then puts another one in its place. After its worker had lost its power the original started
  without the valve, for there it had nothing to hand over any more. With only a hundred ports in that machine this
  happened in three of four rounds. The database then heard two machines on one connection, somebody waited for 19 s
  each time, and two gave up after 30. Now the valve is there first, and knows from the copy which ports these are. In
  `aws-dies-3` one waited for 19.59 s, with 28,000 ports to choose from. It may have been the same; nobody wrote down
  enough to know.
- **`few-held` and `few-ready`** have no `OK`, as we ended them. All of Cleave is killed there in every second round,
  just before or after the original is silenced, to see the fault of `rows-3` in the forty-ninth. We did not meet it in
  22 such rounds: the moment is a few hundredths of a second long. That somebody waits for 13 s in both is something
  else, and as it has to be. Clients from outside go on asking after ever longer times by themselves, and the kernel
  gives them back after 11.
- **`aws-early-13: FAILED`**, by the script and by the pool. Each time that the original's server lost its power while
  Cleave was at work in the machine a part of that stayed there, which the script took for a fault. It is [one of the
  limits](../design.md#limits). And after 30 rounds in 19 minutes the machine had filled what Virtax had set aside for
  that server, as in `aws-dies-2`: its journal says `the worker's share of the pool is short`, and a write waited there
  for 200 s. In 330 cases somebody lost his connection or got none in this trial, as has to be: they needed that server.
  Of the 31,329 rows that somebody was told of none is missing.
- **`aws-early-11: FAILED`**, by the script. The original's server lost its power 5 s after the command had begun, when
  the copy was still on it. The original served again as it was before, as it has to be then, and the script waited for
  a new version of it.
- **`aws-dies-11: FAILED`**, by us. We had ended the trial before it and taken its machines away, and not its journal on
  the other server. The script read that one. Now it does not begin where something is still open. The trial of this
  name in the fifty-third file is another one.

In the forty-ninth:

- **`rows-11` and `rows-12`: `FAILED`**, by a fault of ours: 38 answers in all said that the database can not be
  reached, `Network unreachable`. For some ten milliseconds a copy has no way to anybody, as Virtax gives it another
  address ([found.md](../found.md)), and these two servers begin a connection with the database at nearly any moment.
  Now they have one that leads nowhere, and what is said there is said again a second later. On the two servers we
  measured it: three copies of three heard this, and with that way none of three.
- **`rows-3`: `FAILED`**: one of 7,187 clients gave up after 26 s without an answer. As far as we can tell from the log
  it is a fault of ours, but we have not seen it happen again on a real Virtax. If all of Cleave is killed when the
  original has just been silenced, and has not been asked yet what it has with other machines, the valve drops what it
  says to the database and does not tell it to ask again soon. TCP then waits twice as long each time: 3.4 s, 6.8, 13.5.
  The kernel gives everybody back after 11 s, and just then it has nothing to say. It comes to the next hold with that,
  and then it would be 27 s. A test that kills Cleave in just this moment waits for 6.6 s with the program as it was,
  and for 3.5 to 5.5 now, which is when the kernel gives everybody back there.

In the forty-eighth, in which the original's worker loses its power for the first time:

- **`dies-1: FAILED`**, by a fault of ours. What `--new` had written was only in the machine's memory when Cleave wrote
  down that it was done. After the loss of power the new version started with an empty configuration, and told everybody
  that he may not write: 401. Now it is on the disk first. The unit of systemd that begins `cleave settle` was missing
  too, and is in [commands.md](../commands.md#cleave-settle-cleave-show) since then.
- **`dies-2`, `dies-3` and `dies-4`: `FAILED`**, by the script. It had not ended the clients of the trial before, and
  both wrote into the same file. In `dies-3` the server had lost its power nine times and come back each time, but what
  the clients were told was compared with another trial's, so it says nothing. `dies-5` is the same with that mended.
- **`early-1: FAILED`**, by a fault of ours. Here the worker dies before the command has said that nobody needs the
  original any more. It did so before the copy had left it, so both were gone. `cleave settle` went on asking the
  original, which had started again, for a list that was lost, and the next `replace` was refused. Now a machine that
  has started again since is not asked.
- **`early-2: FAILED`**, as is to be expected: whoever is connected while the copy is still on that worker, or is led by
  it, loses his connection with it. The script did not count one kind of answer as such a loss, and does now.
- **`aws-dies-1: FAILED`**, by the script: one of 508 clients lost his connection. It ended the server 0.12 s after the
  command had said `16 connections from outside need the original no more`. He had come in the half second before that,
  and was not among the 16. The command looks once more for such as him, has them led as well, and only then says
  `nobody needs the original any more`. That is the line from which on nobody needs it, and from then on the script
  waited for it.

In the forty-fifth:

- **`rows-3`, `rows-11` and `rows-12`: `FAILED`**, by a mistake that we had made on the same day. One client of each was
  told that the database can not be reached: `Host is unreachable`. While everybody is held whoever speaks hears just
  that from Cleave, in the name of the other end, so that he goes on asking often. For a connection that stands this is
  no error. We had begun to say it also to a server whose connections Cleave does not know yet, for a case in which all
  of Cleave is killed. PostgREST was beginning one in that moment, and asked its kernel whether it had worked. That
  hands out what a router has said last, and so it had not. It is dropped without a word again, as it was before, and
  there is a test for it now. (Since release 0.2.1 it is said once more, but only in answer to what carries something.
  Whoever is just beginning a connection has not said anything yet.)
- **`rows-7`: `FAILED`**, by a fault of ours: one of its 7,125 clients, all of which were a machine of the cluster, got
  no answer any more. Whoever comes from another machine is led to the copy at that machine's own tap. He had begun in
  the moment in which the workers were being told whom to lead. So he was not on the list, and came to the copy by way
  of the original. The command does this twice, one time after the other, and then he is. But here it had been killed
  0.94 s after it had begun, just after the decision, and whoever came after it did it only once. Cleave knew of him,
  and stopped the original all the same: only for clients from outside it waited until each was led. Virtax started the
  original on the other worker first, where nothing of Cleave's stood before it. What the copy said to this client got
  there, and a kernel that had just started and knew of no such connection ended it. Now the original is not stopped
  before the other machines are led too, and there is a test for it. At the end of this file the command is killed in
  just that moment, again and again. The program as it was lost 24 clients in 898 rounds, on 14 of 16 runners (`after-1`
  to `after-16`, which is why so many of them say `FAILED`). With the mend nobody lost anything in 603 rounds on eleven
  runners (`mended-4` to `mended-14`). On `mended-8` some waited for up to 10 s, and got their answer. That computer
  stood still now and then: even `vx machine list` took 6 s there, and of the longest time for which everybody was held,
  7.7 s, Virtax needed 7.1 s to write down the machine.

In the forty-third:

- **`rows-1: FAILED`**: a fault of ours, as old as Cleave. In round 106 all of it was killed 0.11 s after the command
  had begun, in the few milliseconds in which it brings its program into the machine. Half a program was there then, and
  marked as one that can run. Whoever tidies up has that program take back first what it has set up in the machine. It
  could not run, so that failed again and again, and `replace` was refused in the four rounds that were left. Nobody had
  left the original yet, and nobody noticed anything. Now a program that does not run is not needed for that. At the end
  of this file sixty such calls are killed within 30 ms: three of them leave half a program that can not run.
- **`rows-10: FAILED`**, and nobody knows what the rest would have come to: after 54 minutes the connection by which the
  script listened to the machine of its clients broke (`h2 protocol error`, says `vx`), and the clients ended with it.
  The database had 148,748 rows by then, and none twice. Now they write down where they are what they have got, and the
  script fetches it from there.
- **`young-1` and `young-2: FAILED`** among the six, with the program of `16720df`, for the reason that the forty-first
  has shown: twenty clients got no answer any more. Of the four with the mend all were right.
- **`young-3` says `OK`, and one of its clients waited for 29.4 s**, which is as good as the 30 s after which it gives
  up. All of Cleave had been killed while everybody was held, so the kernel gave everybody back after eleven seconds, as
  it should. A client from outside does not hear that it is not now, and asks again after ever longer times: after 7 s,
  14.5 s and 29 s, say. The script began the next round 13 s after the kill, and that held everybody for 0.46 s. Most
  likely the client asked in just that time. The log does not name the client, so this is what the times fit, and not
  something that we have seen. Nothing is changed for it: whoever starts anew that soon after such a kill may see it.

In the forty-first:

- **`rows-4` and `rows-6`: `FAILED`**: a fault of ours, and the reason why there is a forty-second. Three of 71,875
  clients got no answer any more and gave up after 30 s: two in the first, one in the second. No row was missing or
  there twice. All three had sent something in the second in which the machine was copied. While everybody is held
  Cleave asks the server's machine what it has open, and then has it copied. Between the two its server had begun a new
  connection with the database. Its first segment was dropped, as it should be, but Cleave knew nothing of it, and the
  copy's server waited for an answer that could not come. Now the copy is asked once more, and what its server has begun
  goes along too ([how](../design.md#what-the-server-has-with-other-machines-goes-along)).
- **`young-1` in the first four, and `young-2` in the second four: `FAILED`**, with the program as it was, and that is
  what they are for. No connection of the server's gets older than a second or two there, so it begins one at nearly any
  moment. Before the mend eight clients got no answer any more, in two of four. With the mend all four were right, and
  twice the command said that such a connection went along.

In the fortieth:

- **`dies-up: FAILED`**, and harmless: nobody was cut off or refused, but the script had not killed anybody. The command
  looks once in a second whether somebody stays with the hand-over. It had looked in the very moment in which it handed
  that over itself, and so a third process did the work, which had no order to die. `dies-up-1` to `dies-up-5` are the
  same trial five times more, and all were right.

In the thirty-ninth:

- **`rows-2`, `rows-3` and `rows-apart-2`, after the line that says `cf296f8`: `FAILED`**, and wrongly: the script
  counted the rows before the long transaction had ended, and so the one row of that was missing. It waits for it now.
- **`few-2: FAILED`**: a fault that we had made hours before. PostgREST told 29 clients that it could not read what they
  had sent, and none of their rows was written. What has started again is known on its way by another port, if the copy
  still has the one that it wants. Cleave remembered that by the machine's address, and kept it when the machine was
  gone. The next trial's machine had been given the same address, and its connections with the database went astray. Now
  it is remembered with the machine's network card, and `few-4` is the same trial with that.
- **`few-5: FAILED`**: a fault of ours. Virtax starts a machine on the worker that has most room, and here that was the
  other one. All went on there, and nobody lost anything. But the next `replace` has to run where the machine is, and so
  it was refused 119 times. Now Cleave has the machine brought back to where it was, before anybody new is let in.
- **`few-7: FAILED`**: a fault of the same kind as in `few-2`, which the mend for `few-5` had made more likely, as it
  gives the machine time to begin before the valve is at its new network card. The server that had started again asked
  the database for a connection by a port that Cleave took for one of the copy's, and heard no answer for minutes. So
  the copy went on serving, as it should, until the script ended it after two minutes, and from then on 1,312 were
  refused. Nobody lost what he had been told was written. `few-8` is the same trial with that mended.

In the thirty-eighth:

- **`many-1` says `OK`, and two of its clients waited for 17.5 and 19.2 s**: our own server. They had begun to wait ten
  seconds before `replace` was asked for. The server let in one new client each time it had looked after all the others,
  and of the 1,000 who came at once the last ones were at its door for as long. In eight more trials nobody waited
  longer than 4.1 s. Since then the server lets in all who wait. It was 0.3 s without Cleave then, and 1.3 s in two
  trials with it.

In the thirty-sixth:

- **`try`, `room-1`, `room-2` and `nobody-held`, before the line that says `3923ce6`: `FAILED`**: nothing was divided.
  An earlier version of Cleave had been in this lab, and what that keeps in the kernel had grown since. Cleave said so,
  and everybody stayed connected to the original, but whoever takes a newer version should not have to clear away
  anything. Now it is made anew, if nothing is open ([commands.md](../commands.md#install)). The tests had only known a
  kernel in which no other version had been, and one of them does now. In the two chat rooms the script then waited for
  those who came last to be in a room of their own, and they were in the same.
- **`rows-2` and `rows-3`: `FAILED`**, and wrongly: two of those who came were told by the server that it has lost its
  database (503), and the script took that for the door being closed. No row was there twice, and everybody got
  everything.
- **`nobody-held`, `nobody-captured` and `nobody-replaces`, after that line: `FAILED`**, and wrongly: the script, which
  looks for a second process of Cleave's by its name, had found itself. All 300 were still connected, with every answer
  right.
- **`room-2`, after that line: no trial**. The server for the chat room lets ten wait at its door, 30 came at once, and
  one of them had been sent away before `replace` was asked for. Now they come one after the other.

In the thirty-fourth:

- **`released-model` and `hunt-2`: `FAILED`**: a fault of ours, in release 0.1.5, and the same as in `model-2` of the
  thirty-second. Somebody new was led to the copy, as he came by the port of another one who had gone
  ([more](../replace.md#what-was-found-before-that)). Of those who came after the new version was there six got the old
  one in the first, and one in the second. All were served, and nobody lost a connection.

In the thirty-second:

- **`model-2: OK`** is wrong, and `lab/count.py` counts it as failed. Whoever came after the new version was there got
  that, then for a moment the old one again, and then the new one. All were served, and nobody lost a connection. The
  script had only asked whether both versions were heard. It minds the order now, and `order-1` to `order-6` and
  `whole-1` to `whole-8` are the same trial with that: all right. What it was the thirty-fourth shows.

In the thirty-first:

- **`at-left`, `at-new`, `at-stopped`, `at-started`, `at-up` and `late`: `FAILED`**: the script. The new version was not
  to come up in the last of them only, and by mistake that was so in all six. The command said that nobody serves there,
  as it has to, and all clients got everything.
- **`left`** and, further on, **`at-stopped`** and **`at-up`**: a fault of ours. `replace` waited for somebody who had
  left already, for a hundred seconds in the first, and in the other two until it gave up. All clients went on with the
  copy.
- **`sick`: `FAILED`**: the script. It ended before anybody could hear the new version. `b-sick` is the same with more
  time.
- **`asleep`, `at-left2` and `again`: `FAILED`**: a fault that we had made with the mend of the one before, an hour
  earlier. The original was asked something in words that it does not know, and nothing went on after that. In `again` a
  client waited for 26 s, as what `at-left2` had left behind led him astray for as long.
- **`new-shells: FAILED`**: OpenSSH itself. It turns away for a while whoever comes too often without a password, and
  that is what the one did who asked for its version. The script tells it not to, since then.
- **`without-answers`, `narrow-without2: FAILED`**: without Cleave. The first is what it was to show. The second is with
  clients behind a network that takes only small packets: they hang on a public port of Virtax's, whether Cleave is
  there or not.

In the thirtieth:

- **`all-many-1`, `all-many-here` and `after-narrow`: `FAILED`**: the lab. The trial before was the one with a narrow
  path, for which the client's machine passes on what comes from a network within it. From then on its kernel counts all
  connections, and so small a machine has room for 2,048 of them: whoever came after that got no answer, whether
  anything was divided or not. `again-…` are the same trials with a new client's machine, and `nothing-1` and
  `nothing-2` without Cleave: all were let in. `after-narrow` is to show that it was that. In `with-room-…` the machine
  has room for 65,536, and everybody is let in after a narrow path as well.

In the twenty-ninth:

- **The twelve `direct-stray-…` say `OK`, and no stray segment was sent in any of them**: the script. It gave the
  address in a form that the program does not take, and asked a machine that had no client in it, and that this had
  failed made no difference to what it said. They are trials of a division after which nothing more happens, and count
  as such. In the seven `direct-strays-…` at the end 3,080 such segments were sent, and by our count all of them came to
  the ingress node.

In the twenty-sixth:

- **`cmp-split-1: FAILED`**, and **`cmp-nothing-1`** and **`cmp-resize-1`** after it: the script. Those who were to come
  later did not come, because a word was missing in their order. The 32 who were there got everything.
- **`cmp-resize-1`** also says that a machine cannot be grown to more than it was made for. Since then the script makes
  it with `--most-cpus 2`, as `cmp-resize-1c`.
- **`quiet-ai: FAILED`**: nothing divides in it, and there is no Cleave. llama-server keeps old answers in memory, up to
  8 GiB of them if nobody tells it not to, and the machine has 1 GiB. After four minutes it nearly stood still. We have
  seen its memory grow in the same way on another computer, by some 5 MB a second, and not with `--cache-ram 0`. All
  after that are with this option.

In the twenty-fifth:

- **`v23-stray-0.1.2-here` and `v23-stray-0.1.2`: `FAILED`** is what they were to show: with the program of release
  0.1.2 clients lose their connections when segments come that they have not sent. The four trials of that kind with the
  mended program are right.
- **`v23-many-1` to `v23-many-4`: `FAILED`**: our own server. It let only 64 wait at its door, and as it has one thread,
  2,000 busy clients kept it from opening. A new client then says again and again that he would like to come in, and
  ours give up after ten seconds. In three of the four that was so before the machine was to divide. We have tried it
  without Cleave: some had to wait for up to 7.7 s, and the kernel counted whom it had turned away (`ListenDrops`). Now
  4,096 may wait there. In the four trials after that the 500 who came later waited for 0.35 s at most. These four came
  after `v23-narrow-far-1` too, and the four after them had a new client's machine, so that what the thirtieth file
  shows was at work here as well.
- **`v23-stopped-1`** has no result, as we stopped the lab before it had one. `v23-stopped-2` is the same, in the next
  lab.

In the twenty-third:

- **`time-sums: FAILED`**: the script. It was to write down how long each call of `vx` takes, and did not find `vx`.
  `split` said so, and nothing was divided.
- **`long-1: FAILED`**: the script again, and we ended it after 42 of its 120 minutes. In the 35th round the command was
  killed just before the decision, and the second process took the copy away. The copy ran a program that does not end
  when it is asked to, for which Virtax waits ten seconds. The script waited for ten seconds too, and looked while it
  was still going on. The 200 clients noticed nothing: until then they had had 145 million answers, each of them right.
  The script now waits until all is put right, and `long-2` went on for its whole hour with that.
- Before `quiet-not-yet` the Virtax was to be changed for the one with our change. That was refused, because machines
  were still running. So this one is with Virtax as it is released, and `quiet-not-yet-2` in the next file is what it
  was to be.
- `take-1` to `take-3`, `nar-…` and `back-1` are by small scripts of the moment that are not in `lab/`. In `take-…` the
  copy gets the original's address, with `vx machine unplug` and `plug`, after everybody has gone over to it. That works
  and is nothing that Cleave does. The `nar-…` are clients behind a narrow network: `nar-1` had no such network because
  of a mistake, `nar-2` and `nar-far-1` show what was wrong ([more](../split.md#on-the-way)), in `nar-probe-1` the copy
  finds out by itself how much goes through, after some seconds, and `nar-led-…` are with the mend. `back-1` is what
  `THEN=home` does now.

In the nineteenth:

- **`stopped-to-1: FAILED`**: the script. The copy is stopped, and those whom it had have to hear that their connection
  is over. They were just the 100 whom it had, but they heard of it while they were sending, and then Linux says `Broken
  pipe` and not `reset by peer`, which was all that the script knew. `stopped-to-2` and `stopped-to-3` are with one that
  knows both.
- **`one-to-2`** says `OK`, but only since we have lent a hand. One of the seven who stayed had all of his 120 lines,
  and then did not come to an end. His connection was well, and the shell went on counting: the script had sent Ctrl-C
  to end its loop, and that did nothing: as far as we can tell it came between two commands. We have sent it once more,
  and he ended as he should. Now the loop ends by itself; `one-to-3` and `ssh-to-3` are with that.
- The `Traceback` after the page of `try.sh` is from the clients in their machine, when Ctrl-C ends them. They now end
  without a word.

In the twentieth, on the two servers, nothing went wrong. In its first trial the clients' machine could not reach the
outside for a minute, because of an address that we had given the server: `lab/servers.sh` now takes care of that. At
the end `try.sh` says that with 2 processors nobody is served faster. That is so on one server, and here it was wrong:
it now says it only without `TO`.

In the eighteenth:

- **`checked-1: FAILED`**, twice in a row: the script. The command was killed just before the decision, and while its
  second process was taking the copy away the script asked what the copy may send to the outside. All 260 clients got
  everything, from the original. `checked-2` is the same with a script that asks only if there has been a decision.
- In `stopped-1` and `stopped-2` the clients say `BAD`, and that is what was to be shown: the copy is stopped, and those
  whom it had hear that their connection is over. The trial is `OK` if of the 200 who were there it is just the 100 that
  had left.

In the seventeenth, in the order in which they come:

- **`far-sums-2`, `far-ai-2`, `far-ssh-1`: `FAILED`**: a fault of ours, and the same one each time. When the copy had
  moved, what its clients said did not come to it any more, and they lost what they were waiting for. The programs on
  the copy's network card relied on something that was there only for as long as our command ran in the machine
  ([more](../split.md#on-the-way)). `far-sums-1` and `far-ai-1` before them went well without meaning much: the copy was
  still on the first worker when they ended.
- **`far-apache-1`: ended by us.** Virtax adds the image's own command to one that begins otherwise, and so `httpd` got
  itself as an argument and did not start. The script says it otherwise since then.
- **`far-sums-2001: FAILED`**: one of the 500 later clients gave up after ten seconds without an answer. At the same
  time we had the program compiled on the same two threads, and thought that it was that. By the twenty-fifth file we
  know better: with 2,000 clients our own server let too few wait at its door. It counts as failed.
- **`far-ai-3` to `far-ai-7`, `far-ai-late` and both `far-talks-1` say `OK`, and their speed is wrong.** Each machine
  was to have 45% of one thread, and the copy had all of it: on the second worker, which is a container, the limit did
  not take hold. What they say about connections and answers is right, and what they say about speed does not count.
  From `far-ai-9` on the script sets it there too, measures it, and fails if it is more.
- `far-ai-late` ran with a build of its own, which let the copy move five seconds later in any case. It showed that this
  shortens the wait, and what came of it is the last build.
- Some names are there twice (`far-far`, `far-moved`, `far-talks-1`, `far-web-1`), because we queued them again by
  mistake. All of them count. What records the page of `docs/watch.html` is no trial, and does not count.

In the sixteenth:

- **`ai-alone: FAILED`**: the machine was not there any more when the script asked for its server. The log does not say
  why. The same went well right after it.
- **`ai-2: FAILED`**: the script could not limit the processor, so it says nothing about speed.
- **`talks-1` and `talks-apart` without a result**: a word was missing in the script.
- **`talks-apart: FAILED`** is what it was to show: without `--together` nine of twelve talks came to the half that did
  not know them.
- **`sums-together: FAILED`, twice**: first the program did not know `--together` yet, and then it was right to refuse.
  All clients came from one address, half of one address is nobody, and nothing was changed. The answer says so.
- **`book-1`, `ollama-1`: `FAILED`**: the work was too short, and nobody was there any more when the machine was to
  divide. Nothing was changed.
- **`book-2: FAILED`**: the copy was not ready within ten seconds, and everybody went on with the original, as it is
  meant to be. It had to end three notebooks first, and asked them politely. `book-3`, to another worker, ends them at
  once.

In the twelfth three trials with CRIU went wrong, each by a fault of our script and none by CRIU's. `criu-db-1: BAD`: it
wrote the archive to `/run`, which had no room for it. `criu-killed-2` could not begin, as that file was still there,
and we ended it. `criu-killed-1: BAD`: the script asked that the player does not stand still, although the move had been
killed. The same was tried again as `criu-db-1b` and `criu-killed-3`. The first two databases took 20 s. For the next
two the script vacuums the big table beforehand, and `rsync` writes in place.

In the tenth and the eleventh file there is none. In the ninth there are five:

- **`first: BAD`**: a fault of ours. What came from outside in large pieces, as a video does, never got through the
  tunnel ([more](https://github.com/VuBui6667/cleave/blob/v0.1.6/docs/off.md#what-was-mended)). Mended before the
  second.
- **`second: BAD`**: the script's fault. It had not ended those who took part in the first one, and both wrote into the
  same files. So this trial says nothing.
- **`third: BAD`**: the script's too. It asked for the very last piece of the video, which `ffmpeg` keeps back until it
  sees what comes after it. Everything before that had come, so this one was right.
- **`long: BAD` and `seventh: BAD`**: the lab's small host did not keep up while the new machine moved to the other
  worker, and a viewer who fell behind missed 24 and 57 pictures
  ([more](https://github.com/VuBui6667/cleave/blob/v0.1.6/docs/off.md#a-live-stream)). `seventh` says `NO TRIAL` as
  well: the broadcast was over before the move was. At that time the host had 1.5 GiB in its swap, so we went on in a
  new lab. The same was tried again with `long-2`, `eighth` and `ninth`, and all of them were right.

In the thirteenth file, once each unless it says so, and each was right when the script was mended and it was tried
again:

- **`direct: BAD`**: the script took all addresses that stand alone for one that Cleave keeps, and the machine has one
  such of its own.
- **`again: BAD`, twice**: the script starts the stand-in again where the database was, and asked for the database in
  the same second. It was refused, as while a database starts. Between the two `BAD` it learned to say why, and before
  the last one, which is right, to try again as a client would. Two earlier trials of this kind, in other files, and one
  in between had been luckier.
- **Four times `NO TRIAL: 23 GiB free`**: the lab's disk was nearly full. We went on in a new lab.

In the fourteenth file **`eleventh: BAD`** is a fault of ours: Cleave gave up without need, because the kernel had just
forgotten by itself what Cleave made it forget. Everything went on where it was, and nobody missed a picture. What the
script says after that comes of its looking for a copy.
[off.md](https://github.com/VuBui6667/cleave/blob/v0.1.6/docs/off.md#what-was-mended) tells more, and `twelfth`,
`thirteenth`, `fourteenth` and `live-decided` are with the mend.

In the seventh file, where the two machines part for the first time, seven trials are among them. Each was tried again
until it was right:

- **`twice: BAD`, twice**: a fault of ours. When a second service left the same machine, its half gave an address of the
  containers' network to its machine that the first had given away already. The two were joined for ever, and `cleave
  part` spoke of thousands of connections. Now the original chooses all such addresses, and leaves out those that
  earlier ones have. The queue then waited for seven minutes, so that we could look at it; `Terminated` is the end of
  that.
- **`part`, `first`, `second` and `again`, once each, before the line `===`**: the script had expected something else.
  It compared the app's last transfers with those of both runs, asked PostgreSQL for a session that sleeps and does not
  notice before it wakes that nobody is there, took a directory that a restart leaves behind for a half, and took one
  stand-in for the app.
- **`second: BAD` after that line**: the script looked for the money when PostgreSQL was still reading its log, as it
  does after a machine has been switched off. Now it waits until it has.
- `first: OK` at the end of the file has a silence of 6.4 s for the app and 6.2 s for the report. It is not the
  hand-over's, which took 1.8 s: the line `tps` shows it in the seconds 3 to 8, and everything stood still in second 15.
  The lab's disk was nearly full, and whoever writes waits then. We went on in a new lab.

Two trials of the sixth file are among them, the first `parallel-1` and the first `parallel-3`: the dump was faster than
Cleave, and ended as it would have done [without
it](https://github.com/VuBui6667/cleave/blob/v0.1.6/docs/lift.md#a-whole-pg_dump--j). For the trials after them, whose
names begin again at 1, the script slowed it down more. All others are in the first file:

- **`whole-1-3` and `decided-1`: `no worker has room for the machine`.** The lab was too small for the copy just then,
  and so it was for `created-1`. The command gave up and everything went on where it was. The first two say `BAD`
  because they had expected a copy. They looked for the money there too, so it was not counted. The same was tried again
  later.
- **15 times `NO TRIAL: 22 GiB free`**, or 23. The lab's disk was nearly full, and Virtax lets every write wait then.
  The same was tried again after a clean-up.
- **`BAD, let go: writes to a program`**, and the `left behind` after it, twice: a fault of ours. A session in a `COPY …
  TO PROGRAM` was let go, because Virtax's kernel does not list the children of a process where others do. Mended in
  `6d5da0d`; from then on all twelve sessions of `refuse.sh` stay.
- **`again: BAD`.** After `docker compose down` and `up` in the old machine there was a second database, an empty one:
  the volume had no name, and for such a one Compose makes a new one each time. The shop's volume has a name since then,
  and [design.md](../design.md#limits) says what happens to those that have none.
- **`Terminated`.** The trial `later` waited for a shop that the trial before it had left in pieces. We ended it, made
  the script put the shop up anew, and tried again.
- **In the first two runs of `refuse.sh`** five sessions stay, but not for the reason that was to be shown: the script
  had not waited for the session before to be gone, or came too late. The later runs have the right ones.

The first file was read in two pieces, and three lines between them were missing. They are lines 825 to 827, and come
from what the lab had printed on the way.
