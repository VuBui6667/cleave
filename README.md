<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-on-dark.svg">
    <img src="docs/logo-on-light.svg" alt="Cleave" height="52">
  </picture>
</h1>

[Virtax](https://virtax.dev) copies a running machine in a fraction of a second, with its memory and all its processes.
The copy remembers the open connections too, but cannot use them: it has an address of its own, and whoever was talking
to the original [keeps talking to the original](https://docs.virtax.dev/build/fork#watch-out-for).

**Cleave hands open TCP connections, and the work behind them, to the copy.** One machine becomes two, each goes on with
its part of the clients, and nobody has to connect again. Clients, servers and Virtax are the usual builds, and nothing
has to be prepared in them.

![32 people read what one AI server writes for them. The machine divides, the copy goes to a second server with 16 of them, and their answers go on at the next word, in orange](docs/split.gif)

- **`cleave split`** divides a machine that has too much to do. Half of those who are connected go on with the copy, at
  the byte where they were, and new ones go to both. With `--to` the copy moves to another worker, and they come along.
- **`cleave off`** takes whole Docker containers out of a machine, with all that they have open: a database that needs a
  machine of its own, say, or a server for live video in the middle of a broadcast.
- **`cleave lift`** takes a client's session out of a PostgreSQL server, as long as it only reads: a backup that is
  hours from its end, say. The locks that it held are free then, and whoever waited for them goes on.

**What may be split, and what not.** A server is safe to split if what a client has is his own, or if nobody changes it:
a language model, downloads, terminals. It is not if clients change something together, as in a chat room, a queue or a
database, because nothing merges the two halves again. For a database there are `off` and `lift`. Cleave refuses a
server that has a file open to write, but some things it cannot see: [the limits](#what-it-does-not-do).

An entry for the Virtax Holiday Hackathon 2026.

## Example: an AI server becomes two in the middle of its answers

32 people ask a language model on a machine with one processor, all at once, and it cannot keep up. A second server
would help whoever comes next. These 32 would have to ask again, and what has been computed for them would be lost.

```
$ cleave split box --port 8080 --to worker-1
   0.185 s  16 of 32 connections may leave
   0.978 s  ready to hold
   1.085 s  held: nobody speaks on 16 connections, the other 16 go on
   1.646 s  given to the copy mch_cf94daaeb1b57b56a95d: 16 connections, held for 561 ms
   3.961 s  the copy runs on worker-1
   3.965 s  divided: whoever comes from now on goes to one of the two
```

![Every word that each of the 32 clients got, before and after: 16 stay with the original, and 16 go on with the copy, which moves to the other server. After that the words come faster to all of them](docs/split.png)

Each mark is a word that has come to somebody. The red ones were said by the copy, on the connection that the client had
opened to the original, and each answer goes on with the word that was next. Nobody waited longer than 2.4 s, and then
the words come faster to all of them, because two servers compute. What was still to come took 17 s in each of four
trials, and 30 s in one without `split`. These are two servers at AWS, on different hardware, and the model is a small
one, SmolLM2 with 135 million parameters, on llama.cpp, unmodified.

**[Watch it](docs/watch.html)**: every answer as it came, word by word, recorded on a real Virtax. Download the page and
open it; it needs nothing else. With a cluster of your own `./try.sh` shows it live, and you press the button.

## What has been divided

Each of these but the last is the server as its maker ships it, in a machine with one processor, and its clients were in
the middle of something. None has a setting for this, and none knows of it. The copy went to another server each time,
over a real network. Every client got all that it had asked for, on the connection that it began with. The times are the
longest of two to four trials with each. This is about what works, not about what is faster: the downloads, for one, are
held to 5 MB a second by their clients.

| Server | Its clients are in the middle of | Connected | Went on with the copy | Held for | Longest wait |
| --- | --- | --- | --- | --- | --- |
| llama.cpp server | answers of a language model | 32 | 16 | 0.5 s | 2.4 s |
| Ollama | answers, through its own interface | 8 | 4 | 0.6 s | 2.0 s |
| OpenSSH | terminals in which something runs | 8 | 4 | 1.1 s | 1.5 s |
| Jupyter | computations in a notebook, by WebSocket | 4 | 1 | 1.2 s | 6.5 s |
| nginx | downloads | 12 | 6 | 0.4 s | 0.5 s |
| Apache httpd | downloads | 12 | 6 | 0.4 s | 0.6 s |
| Tomcat | downloads | 12 | 6 | 0.4 s | 0.5 s |
| Caddy | downloads over TLS | 8 | 4 | 0.6 s | 1.1 s |
| a small one of ours, which adds up numbers | sums, each of which is checked | 2,000 | 1,000 | 1.4 s | 2.4 s |

`off` has moved PostgreSQL, Redis, nginx-RTMP and SSHTron, an arcade game over SSH ([docs/off.md](docs/off.md)), and
`lift` works with PostgreSQL 14 to 19 ([docs/lift.md](docs/lift.md)).

## How it works

Once the machine is copied, two programs believe that a connection is theirs, and TCP can have only one of them. So
Cleave keeps both silent while Virtax makes the copy, decides once who goes on, and leads the packets there.

```
             worker-0                                         worker-1
 client ──── tap of the original ──[valve]── original         goes on with the others
                                      │
                                      └────────── as from the original ────────── copy   goes on with these
```

**Silence.** `split` and `lift` work on the *worker*, the host that the machine runs on. A machine's *tap* is the host's
end of its network card. Cleave puts [eBPF programs](bpf/valve.bpf.c) there, ahead of Virtax's own. The *valve* lets the
packets of a connection pass, drops them, or leads them to the copy. The *fence*, on the copy's tap, lets the copy speak
on no connection that it was not given. TCP sends again what was not acknowledged, so the pause loses nothing.

**One decision.** All of them look up in one table who owns a hand-over: the original, nobody, or the copy. Cleave
writes *nobody*, has Virtax capture the machine and start the copy, and then writes *the copy*. That one write is the
decision, for a thousand connections at once. It has happened or it has not, and it outlives the command.

**Everybody else has hung up.** In each half the server is told that the clients of the other half are gone, by the
kernel, as if they had closed the connection. That happens to a server every day, and so Cleave does not have to know
which one it is. But what it does then, it does for clients who are still there: one that writes down elsewhere that a
seat is free would be wrong.

**The far way.** Between workers Virtax carries only what machines say by their own addresses, and that is as it should
be. So the valve sends a client's packets on as something that the original says to its copy, by a port that stands for
the client, and a [small program](bpf/far.bpf.c) on the copy's own network card puts the client's address back. No
packet grows by it. Everybody changes over to that way while they speak, and then Virtax moves the copy, live. It is the
same for those who come from outside by a port that Virtax has published.

**`off`** cannot decide at the tap, because most connections of a container have both ends inside the machine and never
get there. So it starts a small program in the machine, which freezes all the containers and is copied along with them.
The one in the copy asks for those that are to leave, and the one in the original decides, once, by writing one block to
its disk. The one in the copy knows that it is the copy by a counter, which Virtax raises in a copy's memory before the
first instruction runs there. A tunnel (VXLAN) between the two machines takes the place of the virtual cable to the
containers that have left. When you say `cleave part`, or one of the machines starts again, the tunnel goes, and each of
the two stands by itself.

**The command may die at any point.** Each one starts a second process, which only waits. If the command is killed, that
process reads what was decided, and finishes or undoes the rest. After a `split` it stays, and asks the copy every few
seconds who is still connected to it. If the copy is paused, nobody new goes there. If it is stopped or starts again,
whoever was connected to it hears that the connection is over, and nobody else does. If both processes are killed while
connections are held, these stay held until somebody says `cleave settle`.

**What it uses of Virtax**: points, which are snapshots of a machine with its memory; copies of disks; machines that are
started from a point; networks, egress rules and live moves. All of this goes through `vx`, Virtax's own command. Only
the eBPF programs go where Virtax has no way in for others yet: beside its own, on the taps, with no change to them.
Such integration points are on [its roadmap](https://github.com/boxd-sh/virtax#what-we-are-working-on-next). Cleave runs
on Virtax as it is released. What it would like Virtax to do for it, a copy that is silent until it may speak, we have
built and tried too, for 0.1.22: [patches/](patches/README.md).

All of it, and why there are never two that go on: [docs/design.md](docs/design.md).

## Example: a server leaves while it is on air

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

![How late each half second of the video came to a viewer: when the server moved all of it came, and when it was started anew 83 pictures never did](docs/live.png)

In 20 of 22 such broadcasts nobody missed anything, and in two a viewer missed some pictures while the new machine moved
on. How all this was tried, and when it is not worth it: [docs/off.md](docs/off.md#a-live-stream).

## Example: a backup leaves

A shop's backup is hours from its end, and holds a lock. Tonight's fix, one `ALTER TABLE`, waits for that lock, and
every query on the table waits behind the fix. The shop is down, and the choice is between the backup and the fix.

```
$ cleave lift db --app pg_dump
   0.219 s  backend 98, 10.64.0.2:5432=10.64.0.3:44558: read only, and may leave
   1.135 s  ready to hold
   1.137 s  held: nobody speaks on the connection
   1.927 s  given to the copy mch_20600dbe852cd2131806, held for 790 ms
   2.415 s  ended at the original: its locks are free
  44.663 s  the client has hung up
  46.950 s  the copy is removed
```

The backup went on in the copy, on the connection that it had, and is the same byte for byte as one that nobody had
disturbed. A `pg_dump -j` leaves with all of its connections, by one decision ([docs/lift.md](docs/lift.md)).

A long read keeps PostgreSQL from cleaning up as well. In our trials 500,000 dead rows stayed in another table for as
long as the backup read, and the table grew from 7 MB to 21. As soon as it read in the copy, `VACUUM` took all of them
away ([how it was measured](docs/lift.md#what-vacuum-may-take-away)).

## What is new here

Machines have been copied to get more of them before. [Kaleidoscope][], of 2011, comes closest to `split`: it copies the
machine of a busy server within seconds, for the clients that come next. Those who are connected stay with the original.
Its authors say that it "does not attempt to hand these off to the clone", where every connection drops. That hand-over
is what Cleave is. A [patent of VMware's][vmware], filed in 2009, comes closest to `off`: it takes a copied machine
apart by programs, and leads each open connection to where its program is. We know of nobody who has built it.

A connection has been handed to a server that was made for it ([Migratory TCP][], [Prism][], [Capybara][]), to a replica
that was ported to it ([Split/Merge][]), or along with a whole container ([CRIU][], [Paguro][]) or a whole machine
(every live move). What we have found nowhere:

- **A server divides together with those who are connected to it**, and is the usual build that knows nothing of it.
- **The command may die at any point.** At the moment of the copy both halves are the same in every bit, and still there
  is one who goes on, even if the command that made the copy is dead by then. The rules of `off` are one small function,
  and a test takes it through every state that it can reach.
- **Connections that never leave the machine**, such as those between an app and its database, go on when only one of
  the two leaves.
- **One session out of a server**, while the others stay.

Who did what, and how far it went: [docs/design.md](docs/design.md#earlier-work).

[Kaleidoscope]: https://doi.org/10.1145/1966445.1966471
[vmware]: https://patents.google.com/patent/US9817695B2/en
[Migratory TCP]: https://doi.org/10.1109/ICDCS.2002.1022294
[Prism]: https://www.usenix.org/conference/nsdi21/presentation/hayakawa
[Capybara]: https://doi.org/10.1145/3609510.3609813
[Split/Merge]: https://www.usenix.org/conference/nsdi13/technical-sessions/presentation/rajagopalan
[CRIU]: https://criu.org/TCP_connection
[Paguro]: https://www.picillo.de/en/blog/kubernetes-pod-live-migration/

## Why not another way?

| Instead | It is better when | It does not help when |
| --- | --- | --- |
| `vx machine resize` | the worker has room, the machine was made with `--most-cpus`, and the server can use more processors than it was started with | the worker is full, or the server has a fixed number of threads |
| `vx machine move` | another worker has room for all of it | none has, or two workers' processors are what it takes |
| Another server for those who come next | connections are short | they last: an answer, a download, a terminal, a call |
| Let the clients connect again | they do it by themselves, and lose nothing | what they wait for has to be computed again, by a server that has too much to do already |
| End the backup, or give up the `ALTER` | little is lost by that | hours are, and the fix cannot wait |
| Replicate, and switch over | it is a database, and its clients connect again well | the state is only in memory |
| Move the container with CRIU | all of it may go, its kernel has CRIU, and somebody prepares the network and the files | a part of the clients has to go, and the others stay; or the machine is made from an image: Virtax's kernel for those has no CRIU on x86-64 |

We have tried the first four of these next to `split`: 32 people ask a language model at once, on a machine with one
processor, something is done about it after 12 seconds or after 30, and eight more come. Each number is the middle one
of three trials between two servers at AWS.

| What is done | After 12 s: the last of the 32 has the whole answer | After 30 s: the same | Computed twice |
| --- | --- | --- | --- |
| nothing | 37.5 s later | 41.5 s later | |
| `resize`, with a server that was started for two processors | 33.3 s | | |
| `move`, to a worker that is no bigger | 39.4 s | | |
| another server, for those who come next | 31.3 s | | |
| the same, and half of the 32 ask it again | 32.2 s | 48.1 s | 1,165 pieces, or 2,897 |
| `cleave split --to` | **28.2 s** | **32.4 s** | nothing |

It is not better in everything. With `split` somebody waited for two to three seconds, longer than with any other. After
12 seconds, when little is lost by it, those who could ask again were done a little sooner on average. And this worker
has one core, so `resize` had little to give: [docs/split.md](docs/split.md#beside-what-one-can-do-without-it).

CRIU comes closest to `off`, so we had it move the same broadcast and the same database on the same Virtax. It is as
fast for the broadcast, and it was slower for the database, whose files it does not move by itself:
[docs/criu.md](docs/criu.md).

## Run it

**What it needs**: Virtax on x86-64, a machine made from a container image (`oci`, not `efi`), and on its worker room
for a second machine of the same size, for as long as the copy is there. One server is enough for everything but a move
to another worker. We have used Virtax 0.1.19, 0.1.21, 0.1.22 and 0.1.23, which came out on 27 December, and no other.
Three things that Cleave relies on are not in Virtax's documentation, and may change: how a tap is named, the hardware
address that follows from a machine's address, and the page of memory with the counter. [What happens
then](docs/design.md#limits) differs, so try another release with `./try.sh` first.

It is one static program: take it from the [releases](../../releases), or build it. On Ubuntu 24.04, whose packaged
`cargo` is too old:

```
sudo apt-get install clang libbpf-dev rustup && rustup default stable
cargo build --release
sudo install target/x86_64-unknown-linux-musl/release/cleave /usr/local/bin/
```

It works through `vx`, Virtax's own command. That has to be of the same release as your cluster, and to know where the
cluster is: signed in, or with `VIRTAX_API` and `VIRTAX_API_KEY`. `split` and `lift` run on the machine's worker as
root, because they work on the taps. Root does not have your sign-in, so pass it on:

```
export VIRTAX_API=ADDRESS VIRTAX_API_KEY=KEY CLEAVE_VX="$(command -v vx)"
sudo --preserve-env=VIRTAX_API,VIRTAX_API_KEY,CLEAVE_VX cleave split box --port 8080 --to worker-1
```

**`cleave split MACHINE --port PORT`** divides those who are connected to that port, and `cleave drain NUMBER` ends it:
new ones go to the original, and when nobody is connected to the copy any more it is removed.

| | |
| --- | --- |
| `--to WORKER` | the copy moves there, live, and its clients come along |
| `--take 1/3` | a third leaves, not half |
| `--peer ADDRESS:PORT` | only this client leaves, and all who come later go to the original |
| `--together` | all connections from one address stay together, now and later: for servers that know their clients from one connection to the next |
| `--first COMMAND`, `--then COMMAND` | what the copy does before it is given anybody, and the original once the others have left: to end what must not run twice |
| `--apart` | the server writes files, and each half may have its own from now on. Without this it is refused |

**When there is less to do again** the copy comes home, live, with those who are connected to it: `vx machine move COPY
--to worker-0`. The other server is free then, and `cleave drain` ends the copy as its clients hang up. Two machines do
not become one by that: what each half has come to know stays its own
([docs/split.md](docs/split.md#when-there-is-less-to-do-again)).

**`cleave off MACHINE SERVICE...`** runs on any x86-64 Linux where `vx` works. The services are those of a compose
project, or containers by name, and leave together. `--to WORKER` then moves the copy there, live. The machine needs
Docker with cgroup v2. **`cleave part MACHINE`** ends the tunnel that is left between the two. It refuses to as long as
a connection is open through it, unless you add `--cut`.

**`cleave lift MACHINE --app NAME`** takes all sessions that have this `application_name`, by one decision, or `--pid
98,99` those of these backends. They have to be in a `READ ONLY` transaction, over TCP and IPv4, on PostgreSQL 14 or
later. Anything else is refused before anything is changed. When the transaction ends, the session ends too. For this
`lift` overwrites one function in the memory of that one PostgreSQL process, in the copy ([why](docs/design.md#lift)).
Lift a `pg_dump -j` before you send the `ALTER TABLE`, not after: such a dump ends with an error when it comes to a
table that somebody waits for.

**`cleave settle`** finishes or undoes what is left if a command was killed together with its second process. **`cleave
show`** says who owns which connection.

### See it happen

One command, on a worker of your own cluster. It installs nothing, makes machines for itself, and takes them away again:

```
./try.sh             # a page in your browser: 32 clients ask a language model, and you press the button
./try.sh terminal    # no page: it divides by itself, and says what came of it
TO=1 ./try.sh        # the copy goes to another worker
```

It needs `vx`, `jq`, `bc` and `python3`, and of the worker 30 GiB of disk to spare and 4.5 GiB of memory. If you have
not built Cleave it takes the program from our release, and checks its sum. There is more to look at, for which `cleave`
has to be installed:

```
lab/split.sh first shells                  # eight people at work over SSH, and the machine divides; TO=1: as above
lab/clean.sh                               # takes these machines away again
lab/world.sh && lab/lift.sh first          # a pg_dump leaves its database
lab/clean.sh
lab/town.sh && LAST=60 lab/off.sh first    # wherever vx works: a database leaves its app
lab/live.sh on-air                         # and a server for live video, on air
lab/clean.sh
```

The scripts give their machines a label, by which `clean.sh` finds them, and touch no others. Each trial ends with a
line such as `first: OK`. The first one with new machines is the slowest, because Virtax then saves all of their memory.

**No Virtax at hand?** Fork this repository, turn Actions on in the fork, and clone it. `lab/start` then installs Virtax
on a runner of GitHub Actions, with one worker or two, in four to eight minutes: [lab/README.md](lab/README.md).

## What has been tried

743 trials on Virtax 0.1.19 and 0.1.21 to 0.1.23, with clients who were busy all the while. Most were in labs on
GitHub's runners: two processors, nested KVM, and either one server with everything on it or two workers, which share
one computer there. Others were on two servers at AWS, on different hardware. At the end of each trial what the clients
had got was compared byte for byte, and the money was counted. [docs/trials](docs/trials) has the log of every one, and
says which version of Cleave it was: 52 are with the one that is released now. `lab/count.py` counts.

| | Virtax | Trials | Right | Held, or away | The others |
| --- | --- | --- | --- | --- | --- |
| `split` | 0.1.21 to 0.1.23 | 344 | 319 | 0.8 s as a rule, 4.8 s at most | In five connections were lost, by two faults that are mended. In five our own server let too few new clients wait at its door. In 15 nothing was divided, the script was wrong, we ended it, or it was to be shown what goes wrong without `--together` |
| `off`, a database and its app | 0.1.19 | 133 | 119 | 1.1 s as a rule, 1.6 s at most | Two by a fault that is mended, nine by the script, and three had no room for the copy |
| `off`, live video | 0.1.19 | 25 | 19 | 1.2 s as a rule, 2.3 s at most | Two by faults that are mended, two by the script, and in two the lab was too slow, and a viewer missed some pictures |
| `lift` | 0.1.19 | 121 | 121 | 0.8 s as a rule, 1.5 s at most | |
| `lift`, a whole `pg_dump -j` | 0.1.19 | 26 | 24 | 1.4 s as a rule, 1.8 s at most | Twice the dump was faster than Cleave, and ended with an error, as it does without |
| `off` and `lift` | 0.1.21 to 0.1.23 | 94 | 94 | 0.4 to 0.7 s between the two servers | |

In 194 of those that were right the command was killed, at every step there is, and in 25 of these the second process as
well. The connection or the service always ended up in one place, and of what Cleave makes in a cluster for a hand-over
nothing was left. 59 trials were with [our change](patches/README.md) to Virtax, and all others with Virtax as it is.

**And three servers for an hour each**, between two servers at AWS. Clients come, stay for a while and leave. The
machine divides, the copy goes to the other server and ends when its clients have left, and then it divides again. In
every fifth round the command is killed, at another step each time. After each round nothing of it was left.

| Server | At a time | In all | What they got | Rounds | Went on with a copy | Held for | Longest wait |
| --- | --- | --- | --- | --- | --- | --- | --- |
| nginx | 60 | 6,105 | 47,125 files, each with the right checksum | 60 | 1,590 | 0.4 s | 0.9 s |
| llama.cpp server | 24 | 4,700 | 4,700 answers, no word missing | 147 | 1,536 | 0.4 to 0.7 s | 2.6 s |
| ours, which adds up numbers | 200 | 22,399 | 215 million sums, each of them right | 50 | 4,280 | 0.5 to 0.8 s | 1.3 s |

Nobody lost a connection in any of them. The language model gave 78 answers a minute, against 61 when nothing divides,
and then nobody waits longer than 0.6 s. The first two are with release 0.1.3 on Virtax 0.1.23
([log](docs/trials/26-virtax-0.1.23.log)), the third is with an earlier one on 0.1.22
([log](docs/trials/23-virtax-0.1.22.log)).

**Segments that nobody has sent.** A review of the program found that a stray TCP segment with a client's address and
port could cost him his connection. On Virtax 0.1.23 we sent seven of these for each of 200 clients, once their machine
had divided. With release 0.1.2 155 and 181 of them lost their connection, and since 0.1.3 nobody does, in four trials.
Four smaller faults that the review showed are mended too, and only the tests below show these
([docs/split.md](docs/split.md#after-the-trials)).

What each trial compares, what went wrong and what was not tried: [docs/split.md](docs/split.md),
[docs/off.md](docs/off.md), [docs/lift.md](docs/lift.md). What we learned about Virtax on the way:
[docs/found.md](docs/found.md).

## What it does not do

- We have had two servers, small ones, for some hours at a time. It has not been tried with more, or with bigger ones,
  or for days.
- TCP over IPv4 only, one network card, and Virtax's `oci` machines.
- `split`: the original has to stay on its worker for as long as the copy is there, and the packets of those who have
  moved go by way of it, also with `--to`. What leaves is the work, not the traffic. If the original stops, its clients
  at the copy hear nothing more.
- A connection that the server itself has open to somebody else, a database say, breaks in the copy, and has to be made
  again. A client whose request was waiting for an answer there gets an error.
- A request that is being worked on at the moment of the copy is worked on in both halves. The client gets one answer,
  but what it changes on another machine may happen twice.
- What clients share only in the server's memory is there twice from then on, and Cleave cannot see that they do. Nor
  can it see files that are opened for one request only, or what a program behind the server writes.
- What the copy writes is thrown away with it.
- `lift` never lets a session go that may write to the database, because that would be lost with the copy.
- `off`: what runs in the machine outside of containers runs on in both. The copy cannot reach the outside until you
  open the way, but it can reach the machines on its network. A job that writes to one of them has to be stopped before.
  Update a service in the machine where it lives now, by its name: `docker compose up -d db`. `docker compose down`
  removes the stand-ins by which the two halves find each other, and the next `up` makes the containers anew.
- The first time that a machine is copied Virtax saves all of its memory. Everything goes on meanwhile, but the command
  has to wait: from 3 to 31 s in our lab, with 1 or 2 GiB.

The whole list is in [docs/design.md](docs/design.md#limits).

## Tests

```
cargo test --release         # the rules of the two halves, through all 1,533 states that they can reach
sudo tests/split.py          # all of split, also to another worker, killed at every step
sudo tests/valve.py 500      # 500 real TCP connections, each handed over at a random moment
sudo tests/halves.sh         # two halves in network namespaces: moving, giving up, dying
sudo tests/off.sh            # all of off with a real Docker, killed at every step
sudo tests/lift.sh           # all of lift with a real PostgreSQL, killed at every step
sudo tests/backend.sh        # what lift asks of a PostgreSQL backend
sudo tests/broken.py         # would they notice a mistake? Takes hours
```

They need no Virtax, only Linux 6.6 or later on x86-64, and root for all but the first. On Ubuntu 24.04 they need `sudo
apt-get install iproute2 psmisc python3 postgresql jq nftables busybox-static`, and Docker with compose. Network
namespaces stand in for the machines, and a script that answers like `vx` stands in for Virtax. What only a copy of
memory can show is tried in `lab/`.

`broken.py` makes 338 small mistakes in the program, one at a time, and runs the tests until one of them fails.
[tests/broken.patch](tests/broken.patch) has them all, and says which test noticed. 327 were noticed. Of the other
eleven it says why not.

[![test](https://github.com/VuBui6667/cleave/actions/workflows/test.yml/badge.svg)](https://github.com/VuBui6667/cleave/actions/workflows/test.yml)

## What was made during the hackathon

All of it, from the first commit on 24 December 2026. `exp1/` is where it began: the same idea with plain QEMU, before
there was a lab with Virtax. Libraries by others: aya (eBPF), clap, anyhow, serde, object, libc.

Apache-2.0, except the eBPF programs in `bpf/` and `exp1/`, which are GPL-2.0-only.
