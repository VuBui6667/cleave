# `cleave off`, tried

On Virtax 0.1.19, and [seven times on 0.1.21](trials/15-virtax-0.1.21.log) with the same result, in the lab of
[lab/README.md](../lab/README.md): GitHub runners with 2 processors and nested KVM, where everything shares one disk.
`lab/town.sh` makes a machine with 2 processors and 1 or 2 GiB, and in it a compose project: PostgreSQL 17, an app, a
report. A second machine, on the other worker if there is one, is the client from outside.

## What a trial is

Three clients are connected and busy when the database leaves. The trial fails if one of them was done before, or does
not live through it.

- **The app**: `pgbench` with 4 connections and 100 money transfers a second, over the containers' network.
- **The report**: one `COPY` of 490 MB, over the same network. Its checksum has to be that of an earlier one.
- **The client from outside**: one `psql` by the published port, ten questions a second. The same backend has to answer
  the first and the last.

At the end the four sums of pgbench have to be equal, and the database has to hold as many transfers as the app counted.
New connections have to work, from the app and by the published port. Every container has to be in the state it should
be in, in both machines, and no disk, point, network, journal or file of Cleave may be left but those of the tunnel.
Then `cleave part` ends that too, and once more new connections have to work and everything has to be in its place.

The numbers are those of 25 December 2026, when what three reviews had found was mended: 68 trials with `lab/off.sh`, 36
with `lab/more.sh`, and those with `lab/live.sh`, which have [a section of their own](#a-live-stream). What came after
three more reviews is in [Once more](#once-more-on-26-december). Of the first 104 all but eleven were right. Three times
there was no room for the copy, and in one trial an empty second database came up; both are told below. In seven of the
first trials in which the two machines were to part something was not as the script expected: twice that was a fault of
Cleave's, and five times one of the script. [trials](trials/README.md) tells each, and has the logs. Cleave can part two
machines since the seventh of these logs. Earlier builds had gone through some forty trials before all that, of which
there is no log here.

## What came out

| The database leaves, 16 times, with two workers | In the middle | At most |
| --- | --- | --- |
| It was away | 1.1 s | 1.5 s |
| The app's longest silence | 1.5 s | 1.9 s |
| The longest silence for the client outside | 1.4 s | 1.8 s |
| The report's longest silence | 2.0 s | 2.8 s |

"Away" is the time from the order to stand still until the original has decided; the copy wakes the database right after
that. The silences are the longest that each client has seen, counted from answer to answer. For some ten seconds
afterwards the app gets fewer transfers through than before, while the copy's memory arrives and Docker is told who
lives where; then it catches up. One of the sixteen is not in the two lines about app and report: they had to wait for
six seconds before the command had even begun, because the lab's disk was nearly full.

When the tunnel had been changed, as the first broadcast [showed to be needed](#what-was-mended), the database left
three times more, and was away for 1.0 s, 1.1 s and, on one server, 0.9 s. The app waited for 1.5, 2.3 and 1.3 s. And
with 571 MB of files, to [compare it with CRIU](criu.md#the-database), it was away for 1.1 to 1.5 s, in six trials.

In the trials with `lab/off.sh` of that day the app made more than 290,000 transfers altogether, and each of them was in
the database once.

The live move is Virtax's own. Four of the sixteen databases moved to the other worker afterwards, while everybody was
busy. That was one more silence, of 0.6 s at most, and so it was in [demo-off.tsv](trials/demo-off.tsv), where the move
took 10 s. On the day before, of which there is no log here, it was 2 s in the worst case, late in a session of two
hours, when the small host had begun to swap: while a machine moves, its memory is there more than once.

**Where the second goes.** In two trials every call of `vx` was timed (`VX_TIMES`, see [lab/off.sh](../lab/off.sh)), and
Virtax's own log says when the copy ran. The database was away for 1.08 and 1.07 s:

| From when everything stands still | |
| --- | --- |
| Virtax has captured the machine | after 0.20 s |
| Cleave has ordered a disk and a machine | 0.12 s later |
| Virtax has started the copy | 0.18 and 0.24 s later |
| The copy's half has woken, has the copy's own address, and the two have decided | 0.57 and 0.49 s later |

So half of it is the copy's first steps. They are slow whoever takes them, since the copy's memory comes only when it is
asked for: Virtax's own first question to the copy was answered after 0.46 and 0.40 s.

**The first copy of a machine.** Virtax then saves all of its memory. Until the command was ready to let everything
stand still it needed from 7 to 31 s, instead of 2 to 14. How often a machine has been copied before makes no
difference: after fifty copies in a row it was away for 1.0 and 1.1 s.

**No room.** The copy needs as much memory as the machine, and on the same worker. Three times our small lab did not
have it, and Virtax said `no worker has room for the machine`. The command gave up, and everything went on where it was;
the app had waited for 0.9 to 1.3 s. In two of the three the script had expected a copy, and looked for the money there:
of these the log says that all clients lived through it, but not what the sums were.

In two of these trials the client from outside was on no network of Virtax and had come in by a public port.

## Killed at every step

`SIGKILL` for the command. In the middle column the second process is there to put things right. In the last one it was
killed as well, and the two halves were alone for twelve seconds; the tidying up came later, by `cleave settle`. Each of
these trials had to pass as the others do.

| Killed when | The second process is there | Nobody is there |
| --- | --- | --- |
| the journal was written | at home, 0.1 s, 0.2 s | |
| the program was in the machine | at home, 0.1 s, 0.1 s | |
| the copies beforehand were made | at home, 0.7 s, 2.3 s | |
| everything stood still | at home, 0.4 s, 0.7 s | at home, 10.0 s, 10.4 s |
| the point was ready | at home, 1.1 s, 1.3 s | at home, 10.3 s, 11.1 s |
| the copy was made | at home, 1.5 s, 1.5 s, 1.6 s, 1.9 s | in the copy, 2.1 s, 2.5 s |
| the halves had decided | in the copy, 1.1 s, 1.6 s, 1.7 s | in the copy, 1.2 s, 3.0 s |
| the same; the client outside by a public port | in the copy, 1.6 s | |
| the database ran in the copy | in the copy, 1.8 s, 1.8 s | in the copy, 1.2 s, 2.2 s |
| the copy had its own name | in the copy, 1.4 s, 1.6 s | |

Where the database was in the end, and the app's longest silence. The 10 s are the patience of an original that hears
nothing from anybody. When the copy was just made, two are at it: the second process, which wants everything home, and
the copy, which will ask for it as soon as it wakes. Four times the first was faster. Either is right, and the original
sees to it that only one of them gets it.

## On one server

One server that is the only worker and has the control plane and the pool on it as well, as on [Virtax's page for
that](https://docs.virtax.dev/setup/install/one-server). A live move needs a second worker, and so does `--to`. The rest
is as it is elsewhere.

| | Where the database was in the end | Away | The app's longest silence |
| --- | --- | --- | --- |
| Whole, the first copy of its machine, three times | in the copy | 1.0 s, 0.6 s, 0.6 s | 1.6 s, 0.7 s, 0.8 s |
| Whole | in the copy | 1.3 s | 1.8 s |
| Killed when the copy was made | at home | | 1.5 s |
| Killed when everything stood still, and the second process as well | at home | | 10.0 s |
| Killed when the halves had decided | in the copy | | 2.3 s |
| The same, and the second process as well, twice | in the copy | | 1.5 s, 0.8 s |
| Whole, and then both machines are stopped and started anew | in the copy | 1.0 s | |
| A Redis leaves instead of the database | at home | 1.3 s | |

## Other services that leave

`lab/more.sh`. Here too the app transfers money all the while, and every sum has to be right at the end.

| What leaves | Away |
| --- | --- |
| The app; the database stays | 0.95 s, 1.18 s |
| The database and the report, together | 0.85 s, 1.02 s |
| The database, and then the report as well: three machines, four times | 0.82 to 1.63 s |
| A Redis of another project on the same machine, which keeps nothing on disk | 1.16 s, 1.30 s, 1.45 s |
| The database, from a machine that has its address a second time, as `lift` leaves it while it works | 0.89 s, 1.35 s |
| The database, and then somebody starts it where it no longer lives | 0.76 to 1.06 s |
| The database, and then somebody makes a copy of each of the two machines, on the same network | 0.85 s, 1.00 s, 1.14 s |

**Copied later.** The copies have no part in what goes on between the two. All the app's transfers arrive in the one
database. The copied app finds none, and the copied database has what was in it when it was copied.

**A program in the machine, but in no container**, runs on in both. We tried it by hand, so no log here has it: the
program told a neighbour on the same network three times a second that it is there, and looked whether it reaches the
internet. Afterwards the neighbour heard it from both machines. From the new one it did not reach the internet, until we
opened the way with `vx machine egress ID eth0 --all`. The database itself did reach it at first, through the old
machine. After the new one had been started anew, it needed the same.

**The Redis** left a client that counted with it, `INCR` after `INCR` on one connection: 4,000 answers, each number once
and in order. It left another client that had only subscribed and said nothing all the while: it heard what was
published at the end. The shop beside them went on.

Refused, before anything was changed:

| What was asked to leave | The answer |
| --- | --- |
| a container on two networks | what leaves has to be on one network, and is on 2: other, shop_default |
| one that uses the app's network; the app without it | … share a network, processes or memory: they can only leave together |
| one on the machine's own network | open shares the machine's network |
| one with the database's volume | shared and shop-db-1 share files, …: they can only leave together |
| one that is paused | asleep is paused |
| one that is not there | no container is called nobody |
| the database, `--to` a worker that is not there | there is no worker nowhere |
| the database, `--to` a control node | ctl-0 is not a worker |

## Once more, on 26 December

When three more reviews had found [eight more faults](#what-was-mended) and these were mended, `off` was tried 29 times
more, and six times in a broadcast, in two labs with two workers. Two of them were timed for [Where the second
goes](#what-came-out), three are in the [comparison with CRIU](criu.md#the-database), and the tables above do without
all of them:

| | Trials | Away |
| --- | --- | --- |
| The database leaves | 6 | 1.1 to 1.5 s in the first lab, 0.7 s in the second |
| The same, and the command is killed: at `decided` and `captured`, and at `awake` and `created` with nobody left | 4 | 0.6 s where the command could still say so |
| `lab/more.sh`, every kind there is, and `direct` and `bound` | 19 | 0.8 to 1.4 s in the first lab, 0.5 s in the second |

Three of the 19 went wrong, and each time it was the script that had expected something else. The app made 51,671
transfers beside `lab/off.sh`, and each was in the database once. The second lab had the faster computer; nothing had
changed in Cleave that would make it faster.

## Between two servers

Two servers at AWS, `m8i.large`, on different hardware, as `lab/servers.sh` makes them, with Virtax 0.1.21. The copy
went to the other server each time ([log](trials/20-two-servers.log)). All six were right:

| | Trials | Away | What the clients heard |
| --- | --- | --- | --- |
| The database leaves | 2 | 505 and 544 ms | the app nothing for 0.7 and 0.8 s, the report for 0.7 and 1.1 s; 11,918 transfers, each booked once |
| The database leaves, and the two part | 1 | 397 ms | a `select` takes 0.2 ms by the tunnel, and 0.4 ms after they have parted |
| The video server leaves, in the middle of a broadcast of 60 s | 3 | 434, 441 and 468 ms | every picture and every piece of sound, in order; the player stood still for 0.2 s at most |

For comparison the video server was then started anew, as one would without Cleave. The one on air was thrown out, 37 or
38 pictures were missing for whoever took the stream directly, 100 for those who watched by HLS, and the player stood
still for 1.2 s and jumped by 24 s.

## A live stream

A shop sells on a live stream. The server that the video goes through runs in the shop's machine, beside its database,
and now so many watch that it needs a machine of its own. But all that it knows is in its memory: who is on air, who
watches, the last seconds of the video.

```
$ cleave off shop live --to worker-0
   0.127 s  live may leave; 3 containers stay
   4.222 s  ready, after 2 copies beforehand
   4.782 s  everything stands still
   5.590 s  the rest goes on, and the copy mch_1e91516ef43610a4d79b is made
   5.944 s  what left runs in the copy; it was away for 1189 ms
  17.097 s  each half keeps paused placeholders for the other's containers
  18.421 s  shop-live is a machine of its own: mch_1e91516ef43610a4d79b
  36.447 s  it runs on worker-0
```

Whoever was on air is still on air, by the same connection, and nobody who watched had to connect again. The shop took
2,801 orders in that minute, and all are there. A viewer got all 1,400 pictures. When we started the server anew
instead, he missed 83 of 550.

![How late each half second of the video came to a viewer: when the server moved all of it came, and when it was started anew 83 pictures never did](live.png)

`lab/live.sh`. Beside the shop, in the same machine, runs a server for live video, nginx with its RTMP module out of
Alpine's packages. It is started by a compose file of its own, and keeps everything in memory. It leaves in the middle
of a broadcast, while the shop takes 50 orders a second.

- **Who is on air** sends a video of one minute, at the speed of life: 25 pictures a second, 1.1 Mbit/s, on one
  connection. It must not end before the video does.
- **A viewer by RTMP** writes down the checksum of every packet of picture and sound that comes, and when it comes.
- **A viewer by HLS** fetches the video piece by piece over HTTP, as a browser does, and writes down the checksum of
  every picture.
- **mpv**, a usual player, watches by HLS too. It must not stand still for half a second, and not jump.
- **One more viewer by RTMP** comes only after the move, by the address that the shop has always had.

From where a viewer began to watch until the end, everything has to have come, once and in order, but for the very last
piece: `ffmpeg` keeps that one back until it sees what comes after it. Every order takes something from the stock and is
written down. At the end there have to be as many as were sent, and what was sold and what is left have to be what was
there at first.

When it is over the two part, and the second half of the same video is sent again. This time nobody uses Cleave, and the
server is started anew, `docker compose restart`. Everybody comes again without being asked: who is on air after two
seconds, as OBS does, and the viewers after one.

| | The server moves (20 broadcasts) | It is started anew (22 times) |
| --- | --- | --- |
| Whoever is on air | sends on, by the same connection | is thrown out, and connects again |
| A viewer by RTMP misses | nothing | 26 to 85 pictures, 1.0 to 3.4 s |
| The longest time without a picture for this one | 0.6 to 3.1 s | 2.6 to 5.0 s |
| A viewer by HLS misses | nothing | 100 pictures, 4 s |
| mpv stands still for | 0.05 to 0.19 s | 1.2 to 1.3 s |

Of the 22 times that the server was started anew, the viewer by RTMP missed 36 pictures in the middle one. The example
above shows 83. How much is lost then depends on how soon everybody tries again. In twelve of the 22 broadcasts the new
machine then moved on to the other worker, and in ten of these nobody missed anything.

The server was away for 1.1 to 2.3 s, and in the four of the last lab, whose computer was faster, for 0.5 to 0.6 s. In
six of the 20 the command was killed, and its second process did the rest: the server moved three times, and three times
it stayed where it was, and nobody missed anything either way. The shop took some 2,750 orders in each minute, and all
of them are there.

**Those are the broadcasts in which nobody missed anything.** There were five more. The first showed a fault of ours,
and so did `eleventh`, in which Cleave gave up and the server stayed where it was; both are told
[below](#what-was-mended). Our script spoilt the second. In the other two, `long` and `seventh`, nobody lost a
connection and the viewer by HLS got every picture, but the viewer by RTMP missed 24 and 57, and mpv stood still for 1.4
and 6.9 s. That was not at the hand-over but later, while the new machine moved to the other worker. Both workers and
all machines share one small host here, and it did not keep up: in `long` the shop took no order either for two seconds,
and in `seventh` the host had 1.5 GiB in its swap, and the move took 53 s instead of 7 to 18. A viewer who then falls
behind misses pictures, because nginx leaves some out for whoever does not keep up. By hand we have seen the same
without Cleave and without Virtax: when the way to a viewer was closed for 2.5 s, the server left out 53 of 750.

**What stands in.** The server, the connections and the player are real. A test picture with a clock stands in for the
camera, `ffmpeg` for the program of whoever is on air, and `pgbench` for those who buy. All of them run in one machine
beside the shop's, on the same Virtax network. By hand, and without Virtax, we also had OBS 30 send to that server and
let the server stand still for 1.2 s, as during a move: OBS dropped no picture, and noticed nothing.

**What a viewer notices.** Who watches by RTMP has nothing in store, and sees the pause. In the broadcast of
[demo-live.tsv](trials/demo-live.tsv), which the picture above shows, the video came 2.0 s late at most when the server
was handed over, and 2.5 s late when the new machine moved to the other worker, twenty seconds later. Each time it had
caught up some seconds afterwards. A player that watches by HLS has several seconds in store, and shows nothing of it.

**When it is not worth it.** Programs that send connect again by themselves, and for a small broadcast some seconds may
not matter. Large platforms have two of everything, or can ask the client to go elsewhere: Facebook [wrote][goaway] that
it can take up to 20 seconds until a client notices that its server has gone and comes again, and that what is live in
the meantime is lost, so they added a message to the protocol. That needs clients that know the message. With Cleave
nobody has to know anything. But the tunnel has to stay until the broadcast is over: when the two part, or one of them
is started anew, it ends. Until then the packets of the stream go by way of the old machine. The work is done in the new
one, and new viewers can come to that one directly.

[goaway]: https://engineering.fb.com/2021/10/19/open-source/rtmp-go-away/

## When the two part

The tunnel is for what is open. After it, new connections go by Cleave's two small programs, the stand-in in the one
machine and the door in the other, as [design.md](design.md#until-the-two-part) says. These trials are `lab/more.sh`
too. In each of them the app finds the database by its old name afterwards, and each container runs in one machine only.
After `cleave part` and after every restart the sums are what they were, and the client from outside finds the database
at the port of either machine.

| What happens | And then |
| --- | --- |
| `cleave part`, while the report has a session open | It refuses, says whose session it is, and has changed nothing |
| `cleave part --cut` | After 4.7 and 6.5 s they have parted. The database has heard that the session ended, and holds none of its locks |
| The old machine starts anew | The database runs on, and has not started a second time |
| The new machine starts anew | The app is without a database for 19 and 27 s: the machine starts, and PostgreSQL reads its log, since it was just switched off |
| Both start anew | Nobody has to say `cleave part` any more |
| The new machine hibernates and wakes | They have not parted. A session that was open before answers |
| Three machines, and one after the other parts | 5.7 and 4.9 s. When the first two have parted, the other two are still joined. The report finds the database at every point, and at the end it does so in a third machine |
| `docker compose up` in both, once they have parted | Nothing is started anew, and nothing is missing |

A question that the app asks over a connection that is open, one row by its key, was answered in 0.38 and 0.45 ms
through the tunnel, and in 0.53 and 0.58 ms by way of the two programs.

**Started where it no longer lives.** As long as there is a tunnel, `docker compose up` fails in either machine, since
Docker does not start what is paused. `restart` in the old one starts the stand-in there, and with that the two part:
what is open ends, and for up to four seconds somebody new may be refused or has to wait, as when the database itself is
started again. After `down` and `up` in the old one there is no stand-in any more, but the database does not start
either, because its data is not there:

```
up, in either:         cannot start a paused container, try unpause instead
down and up, old one:  open /var/lib/docker/volumes/shop_data/_data: not a directory
```

One of the earlier trials failed at the last of these. The shop's volume had no name then, and for such a volume Compose
makes a new, empty one after `down`, as it always does: there was a second database, with nothing in it. The volume has
a name now.

## What was mended

Three reviews went through all of it, as a judge, a newcomer and an engineer would. What they found in `off`, and what
we found while mending that, has been mended, and each of it has a test:

- **A copy made later of one of the two machines** took part in the tunnel between them: the app could have talked with
  the wrong database. Now each end sends only from its own machine's address.
- **`docker compose down` and `up` in the old machine** started the database a second time, on the data that it had left
  there. Now Docker starts nothing of it.
- **Two `off` at the same time** in one machine, or one too soon after another, could leave a service in both. The
  second is refused now.
- **A container that came to its end meanwhile** left the others frozen. Now it is left out, and the others get back
  what happens to them.
- **The new machine did not answer at its own address**, and that was the way that we had written down for after a
  restart.
- **A machine from which a session had been lifted** could never part, nor one whose firewall let the tunnel not
  through: the command waited, and did not say why. The first works now, and the second is told which port it is.
- **A half that died in the copy just then** pulled the tunnel's cable when it began again.
- **A full disk** ended the half that everything waited for, because it could not write into its log.

The first of the broadcasts above showed one more. **Whoever sent much from outside** to a service that had left sent it
into nothing: a packet that fills the network does not fit into the tunnel, and nobody told the sender. The clients from
outside had only asked short questions before, and got long answers. Now the machine tells them, and `tests/off.sh` has
clients that send much, by the port of either machine.

Then the same three roles went through it once more, and knew nothing of the first time. They found eight more faults,
most of them in what happens when the two machines part, or have parted:

- **A container that nothing can stand in for** started a second time in the old machine when the two parted. One whose
  program lies in a volume is such a one, and so is one that may not write its own files. The second kind has a stand-in
  now, and for the first Docker is kept from starting it, and the command says so.
- **A service that names no port** was found by nobody any more. Its stand-in is started too now, unless nobody can need
  it.
- **On an `internal` network, and on Docker's default one,** the two could not find each other after parting. `off`
  refuses now, before anything has changed, and says why.
- **Whoever had come to the new machine by its own address** was cut off when the two parted. They stay now.
- **A Docker with `live-restore` that started again in the new machine** took the old machine's address on the network.
- **With more than some hundred clients at once** the small program that leads them had no more descriptors, and
  stopped.
- **`cleave settle`** did not say that it looks for what is left of a `lift` only as root.
- **A stand-in that was half written** when the machine was switched off stayed so. It is put in place whole now.

The trials `direct` and `bound` of `lab/more.sh` show on a real Virtax what became of the fourth and the first.

And the trials after that showed one more. **In the broadcast `eleventh` Cleave gave up**, with nothing but `No such
file or directory`, and everything went on where it was. The streaming server is alone on its network. When its cable is
pulled nobody is left there, and the kernel then forgets by itself where the others are. If it did so in the very moment
in which Cleave made it forget the same, Cleave took the answer, that there is no such entry, for a failure. We have
seen it in one of 225 tries without Virtax. Now it is none, and `tests/halves.sh` has a kernel that forgets all the
time. While we wrote that test Cleave refused a container that has a pair of cables of its own inside, as Docker in
Docker does. That is mended too.

The last one we found on 27 December, when a test that had always passed failed once. **When Docker alone started again
in the new machine, its containers could stay down.** A Docker that starts gives its bridge the network's address, which
is the old machine's as long as the two are joined, and then looks whether it is there. Cleave took it away as soon as
it saw it. If that was between the two, Docker gave the network up, and no container came up on it. On a busy machine
that happened in 7 of 90 tries, and it is mended in 0.1.2: Cleave waits until Docker answers, and until then nobody in
the network is told that the address is here. In 90 tries after that it never happened. These were with a real Docker,
and without Virtax.

## Learned on the way

- **What stands still must not be sent to.** With only the cables pulled and the processes frozen, what the kernels
  still send is lost, and repeated after 0.2, 0.4, 0.8 s and so on. Now the kernel forgets where the other side is, and
  keeps the packets until it finds out again. A client's silence came down from between 1.9 and 3.9 s to about the time
  that the database is away and half a second.
- **A copy on another worker comes late.** It first has to bring over all of its memory, and everybody would stand still
  meanwhile. In our lab that took more than the 10 s of patience: the halves gave up, everything went on where it was,
  and all three clients lived through a silence of 11 s. So `--to` makes the copy beside the original, and then moves
  it, live.
- **The memory comes later.** A copy runs before all of its memory has arrived, and is slow for some seconds after it.
  So the command waits three seconds before it begins to tidy up, and leaves those that left alone with their pages.
- **`docker pause` needs containers that run**, and these must not run any more. They are stopped with `SIGSTOP`,
  thawed, and then paused by Docker.
- **Docker answers for the name of a paused container, but not of a removed one.** Hence the paused containers on both
  sides.
- **Twice the script was wrong, and not the command.** Once it did not wait until the report had ended, and once it had
  not expected that the first copy of a new machine takes half a minute. All that it compared was right.

## Not shown

- A machine with more memory than 2 GiB, and what that does to the times.
- Databases other than PostgreSQL and Redis, and services that share a volume.
