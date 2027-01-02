<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-on-dark.svg">
    <img src="docs/logo-on-light.svg" alt="Cleave" height="52">
  </picture>
</h1>

**Cleave starts a machine again while people are connected to it: for a new version of its server, or for [the newer
kernel that came with Virtax](#a-newer-virtax-and-the-kernel-that-comes-with-it). They are not cut off, and what the
server has open with other machines of the cluster goes on too, down to a transaction in its database.** It is for the
machine that there is only one of, with its disk, its name and its address, and whose data is somewhere else: a server
that has a database, or [the load balancer itself](#the-load-balancer-itself), through which all others are reached.

![Two recordings, one above the other. With cleave replace eight people read on while the server gets its new version, and whoever comes is served by the old version until the new one is ready. Started again without Cleave all eight are cut off, and for four seconds whoever comes is refused](docs/replace.svg)

Those who are connected finish with the old version, and whoever comes next gets the new one. They read an answer that
takes a minute, work in a terminal, or talk in a chat room, and whoever starts the server again cuts all of them off.

**Why not another way?** Each of these is simpler, and right where it is enough:

| | Whoever is connected | This machine then has |
| --- | --- | --- |
| Start it again | is cut off | what is new |
| Start a second one, and [route the public port to that][switch] | is cut off | |
| The same behind a load balancer, if there is one | notices nothing | what is new, once the last of them has left: [after 302 s](docs/replace.md#beside-a-load-balancer) if somebody has a transaction open for five minutes. And the balancer's own machine has the same question |
| Let the server start a new process beside the old one, as HAProxy can | notices nothing | the new version, on the older kernel |
| `vx machine move` | waits for 0.3 s | the old version, on the older kernel |
| **`cleave replace`** | waits for 0.6 to 1.1 s | **what is new, and the newer kernel, after 22 to 28 s**, whoever is connected still |

**With Cleave nobody needs that very machine any more after 6 to 34 s**, and it starts again with the new version. It
keeps its name, its address, its public port and its disk:

```
before    box, the old version     eight people, and its connections with the database
after     box, the new version     whoever comes from now on
          a copy of the old one    the eight, and those connections, for as long as they like, and then it goes
```

[Virtax](https://virtax.dev) copies a running machine in a fraction of a second, with its memory and all its processes,
once it has saved the memory for the first time. The copy remembers the open connections too, but cannot use them: it
has an address of its own, and whoever was talking to the original [keeps talking to the
original](https://docs.virtax.dev/build/fork#watch-out-for). **Cleave hands these TCP connections, and the work behind
them, to the copy.** Clients, servers, databases and Virtax are the usual builds, and nothing has to be prepared in
them: Cleave brings a small program into the machine, and takes it away again.

**And it can be done again while they are there.** Whoever is with an older version stays with it. In 85 to 87 s
PostgREST went from 14.0 by way of 16.0 and 16.8 to 18.0. In the end four versions wrote into one database, each for
those who had come by it, and [the first still had the transaction
open](#more-versions-at-once-other-servers-and-bigger-ones) that it had begun before all this.

**Does it hold?** While 56,194 clients had 2,158,705 rows written, the server before their database got 722 new
versions, and Cleave was killed 1,328 times on the way. [No row is missing, none is there twice, and nobody was cut
off](#again-and-again). **But that server has to live until the command says that nobody needs it any more.** If it dies
before, those who are connected are cut off, as they are without Cleave: we have ended it 1,089 times at a random moment
of the command's first 12 s, and [tell what came of that](#again-and-again). And where the network is silent for up to
20 s at a time it is worse with Cleave than without: 23 of 7,027 clients lost their connection, and 3 of 9,667 without
it.

An entry for the Virtax Holiday Hackathon 2026. **[See it in your browser](https://vubui6667.github.io/cleave/)**, [try
it](#try-it), or read [how it works](#how-it-works): one write in the kernel decides who goes on, and whatever is killed
before it or after it, no client is with two. That holds as long as Virtax leaves the original on its worker: [the
exceptions](#what-it-does-not-do).

## A new version, while people are connected

```
$ cleave replace box --port 8080 --to worker-1 --edge "docker exec -i ingress-0" \
    --new "ln -sf /SmolLM2-360M-Instruct-Q8_0.gguf /model" --ready "curl -sf http://127.0.0.1:8080/health"
   0.333 s  8 of 8 connections may leave
  15.685 s  a copy on worker-1 answers after 0.9 s, as one has shown that is gone again
  15.769 s  ready to hold
  15.983 s  held: nobody speaks on 8 connections
  17.122 s  given to the copy mch_009de7bf1c5b61d2f9fb: 8 connections, held for 1193 ms
  17.150 s  the copy runs on worker-1
  17.158 s  led there directly: 8 connections
  17.580 s  8 connections from outside need the original no more
  17.881 s  nobody needs the original any more, and the copy goes on with what it was doing: it starts afresh
           before it is given what is new
  20.787 s  it has started afresh
  21.992 s  it is told to stop
  32.407 s  it has stopped, and is started again
  33.912 s  it runs, and is waited for
  40.425 s  it serves: whoever comes from now on goes to it
```

This is the run in the picture. Eight people read what a language model writes for them, on the usual llama.cpp server,
and it gets a bigger model. All eight move to a copy of the machine as it was, and go on at the next word. For 1.19 s
nobody could speak, and the longest that one of them waited was 1.50 s. When nobody needs the original any more it
starts again, so that nothing is under way in it. Then `--new` is done in it, and it starts once more with that. As soon
as `--ready` succeeds there whoever comes gets what is new, and until then the old one. `--to` says on which worker the
copy is to live, and `--edge` how to reach Virtax's ingress node, by which people come in from outside: here it is a
container, and otherwise it would be `ssh ingress-0`.

**Its database notices a pause, and nothing else.** [PostgREST][] answers by HTTP, and has everything done by a
PostgreSQL in another machine. It gets a newer version while eight clients have one row after the other written, and a
ninth has a transaction open for 70 seconds:

| | With `cleave replace`, 6 times | The machine started again without it |
| --- | --- | --- |
| the open transaction | goes on in the copy, and is committed 37 to 47 s after the new version serves, by the PostgreSQL process that began it | lost |
| the eight | write on, by the connections with the database that were there. Every row is there, and none twice. Nobody waited longer than 1.2 s | all cut off |
| whoever came meanwhile, four or five in a second | 2,447 came, and nobody was refused | 152 of 1,244 were refused |

The original believes that it has the same connections and the same work, and what it does would be done twice. So from
the moment in which everybody is held nothing of what it says gets out until it has started again: [how that is done,
and the one exception](docs/design.md#what-the-server-has-with-other-machines-goes-along).

### A newer Virtax, and the kernel that comes with it

When Virtax gets a new release its machines move out of the way while they run, and nobody notices. But [the system in
them goes on with the older guest kernel until the machine starts again][upgrades], and with that everybody who is
connected is cut off. No second process in the machine gets around it, and no live move does. So we gave a cluster
release 0.1.30 in place of 0.1.25, by Virtax's own installer, while people were connected, and then said `cleave
replace`. Six times, three with PostgREST, and three with HAProxy in front of two of them:

| | The kernel it runs on, by the sum of its build notes | Who is with it |
| --- | --- | --- |
| The machine before | `f4a855878bf1` | 8 who have rows written, or 40 by way of the balancer, and one whose transaction is open |
| Virtax is 0.1.30, after 109 to 143 s | `f4a855878bf1` still | the same |
| `cleave replace`, 27 to 28 s later, or 36 to 38 s | **`6142af52194f`**, and the newer server | whoever comes from now on |
| Its copy on the other worker | `f4a855878bf1` | those who were there, to their last row |

Nobody was cut off, nobody was refused, and nobody waited longer than 1.1 s. Every row is there once, and the
transactions were committed by the PostgreSQL process that had begun them. Started again without Cleave the machine has
the newer kernel too, and all eight were cut off ([log](docs/trials/82-release-0.2.6-a-newer-virtax.log)).

### The load balancer itself

Whoever has several servers has a balancer in front, and that is a machine that there is only one of. HAProxy gets
version 3.2 in place of 3.0 while up to 5,000 clients are connected through it. For each of them it has a second
connection, with one of the servers behind it, and both have to change hands at once, or an answer goes astray:

| Connected through it | Connections given to the copy by one write | Held for | Longest wait | Cut off |
| --- | --- | --- | --- | --- |
| 40, by HTTP, and a transaction is open through the balancer, the server behind it and the database | 122 | 0.43 to 0.73 s | 0.7 to 1.1 s | nobody |
| 1,000, by TCP | 2,001 to 2,003 | 0.91 to 1.88 s | 2.1 to 8.8 s | nobody |
| 5,000, by TCP | 10,001 to 10,003 | 1.92 to 3.37 s | 6.8 to 24.5 s | nobody |

Started again without Cleave it cuts off all of them. HAProxy can start a new process beside its old one without our
help, but that leaves [the kernel under it](#a-newer-virtax-and-the-kernel-that-comes-with-it) as it was. With 1,000
clients Cleave was killed at six of its steps, two times at each, and nobody was cut off. The 5,000 ask for two things
in a second each. If they ask as fast as they can they are too many for this runner, and more so with Cleave: 12 and 30
of them got next to nothing any more without it, and 360 to 1,065 with it. 10,000 are too many for it even so: in half
of the trials somebody was cut off, with Cleave and without ([all of it](docs/replace.md#the-balancer-itself)).

### Again and again

PostgREST gets one new version after the other, on twelve of GitHub's runners at once, while 16 or 32 clients at a time
come, have rows written, and leave. At the end the rows that somebody was told of are compared with those that the
database has. In 1,328 of 1,579 rounds something is killed on the way: the command, the process that comes after it, or
everything that belongs to Cleave, [at each of its steps in turn](docs/replace.md#killed-at-each-step) or at a random
moment, most often within a second of the decision who goes on. On nine of the twelve older copies are still there when
the next version comes.

| | Release | New versions | Clients | Rows | Missing, or there twice | Cut off |
| --- | --- | --- | --- | --- | --- | --- |
| Cleave is killed 1,328 times, in 60 minutes on each runner | 0.2.6 | 722 | 56,194 | 2,158,705 | none | nobody |
| the network is bad: one packet of 200 is lost, some overtake others, and every half minute a node hears nothing for up to 3 s | 0.2.6 | 445 | 34,733 | 1,219,386 | none | nobody |
| a machine of 2.5 GiB, whose copy takes [another way](docs/replace.md#bigger-machines-and-more-clients); killed 321 times | 0.2.6 | 235 | 19,430 | 751,734 | none | nobody |
| two ingress nodes, each with its own public address, half of the clients by each; killed 511 times | 0.2.6 | 339 | 47,490 | 1,832,072 | none | nobody |
| not the server but [the load balancer](#the-load-balancer-itself) in front of two gets them; killed 344 times | 0.2.6 | 225 | 39,032 | 1,506,977 | none | nobody, but [once](docs/replace.md#the-balancer-itself) it took its two servers for dead for 3 s, and said so 82 times |
| the original's server loses its power 87 times, once nobody needs it any more (two servers at AWS) | 0.2.4 | 86 | 7,078 | 280,069 | none | nobody |
| the same before that, 1,089 times in the lab, where a server is a container that is ended | 0.2.6 | 357 | 25,502 | 791,135 | none | 8,568 times somebody was, or got no connection, nearly always before the decision: after it nobody was in 125 of 138 |

Release 0.2.6 is the one that you get. The two servers at AWS were rented when 0.2.4 was the newest, and [what was wrong
in that](docs/trials/diary.md) was found later, by a test and not by these trials.

Nobody waited longer than 2.4 s in the first of these, but where everything of Cleave is killed at just the wrong
moment: then only the kernel is left to go on, and somebody waited for 13.4 s. Why more of them lose their connection
with Cleave where the network is silent for long:
[docs/replace.md](docs/replace.md#on-a-network-that-is-silent-for-long).

With one of Cleave's rules taken out the same trial does go wrong. So it was with the program of 30 December: without
the original's silence 159 rows are there twice, and without its fresh start 372 ([every
rule](docs/replace.md#with-one-of-its-rules-taken-out)). What each of these trials has shown, and [what was not
well](docs/trials/diary.md) before it was mended:
[docs/replace.md](docs/replace.md#again-and-again-and-killed-at-any-moment).

### More versions at once, other servers, and bigger ones

**Some stay for hours, and the next version does not wait for them.** Three times PostgREST got three new versions, each
as soon as the last one served, and with each eight more clients came and stayed. The transaction that was open before
the first was committed when the fourth version served, 200 s after it had been opened, by the process that had begun
it. Of the 67,503 rows of these 96 clients none is missing, and none is there twice. 3,625 came one after the other
meanwhile, and nobody got an older version than somebody before him ([all of
it](docs/replace.md#replaced-again-while-older-copies-are-there)). Each copy goes by itself when the last of its clients
has left, or when you say so with `cleave drain`.

**llama.cpp, OpenSSH and ngircd** got something new three times each, as their makers ship them: 8 went on reading, 8
went on working in a terminal, and 30 went on talking in a chat room, where each heard every word of all. Started again
without Cleave all of them were cut off ([the table](docs/replace.md#four-servers-as-their-makers-ship-them)).

**Everybody is held for as long as it takes to save what the server has written into its memory since a moment before.**
So that is saved again and again before anybody is held, and the size matters little. With 100 clients it was 0.58 to
0.67 s in a machine of 1 GiB, 0.43 to 0.44 s in one of 4 GiB, of which it used 3.3, and 0.63 to 0.64 s where the server
wrote 100 MiB of that anew in each second. With 5,000 clients it was 1.15 to 1.31 s, and one of them waited for 4.8 s,
on a runner with four processors for all of this. If each of them asks for two things in a second, and not as fast as it
can, it was 1.25 to 1.33 s, and 3.6 to 3.8 s the longest wait ([all of
it](docs/replace.md#bigger-machines-and-more-clients)).

### What one pays for it, and who does not need it

The new version comes 9 to 43 s later than if one just starts the machine again. There is one more machine until the
last of those who were connected has hung up, and the other worker needs room for it. Each new version leaves 0.5 to 0.9
GiB in Virtax's pool, for as long as the machine has its disk. While there is a copy the original gives 7% fewer answers
in a second, [for its packets pass the valve](docs/replace.md#what-a-packet-costs). If the new version does not come up,
whoever comes goes on getting the old one, and the command says so.

**With a load balancer in front** whoever comes gets the new version from a second machine after 3 s, and the first one
can run empty. Use that where it does not matter which machine serves, and when this one gets what is new.

**Who does not need it.** Some servers start a new process beside the old one, and let that run empty, as nginx, HAProxy
and Envoy do. Where every answer is short that is enough. Where it is not, the time ends: 20 minutes [at Facebook][zdr].
Of OpenSSH, too, one can start a new version alone, and its sessions go on, but not the machine under them.

## Try it

One command, on a worker of your own cluster. It installs nothing, makes machines for itself, and takes them away again:

```
./try.sh            # the picture above: a server gets a new version while eight people read
./try.sh split      # in your browser: 32 clients ask a language model, and you press the button that divides it
```

It needs Virtax on x86-64, `vx`, `jq`, `bc` and `python3`, and of the worker 30 GiB of disk to spare and 4.5 GiB of
memory. The first takes a cluster with two workers and an ingress node, and Docker, in which the eight people live. If
you have not built Cleave it takes the program from our [release](../../releases), and checks its sum. We have used
Virtax 0.1.19, 0.1.21 to 0.1.25, 0.1.27, 0.1.28, and 0.1.30, the newest as we write.

**No Virtax at hand?** Fork this repository, turn Actions on in the fork, and clone it. `lab/start 2` then installs
Virtax on a runner of GitHub Actions, with two workers and an ingress node, in four to eight minutes
([lab/README.md](lab/README.md)). And `git push origin HEAD:lab-trials` does the twelve long trials above once more.

**With a machine of your own**, one that is made from a container image, as root on its worker:

```
cleave replace box --port 8080 --to worker-1 --edge "ssh ingress-0" --new "..."    # it starts again with what is new
cleave drain 1 --within 600                    # the copy ends in ten minutes, if anybody is there still
```

If the server is connected to machines on other workers, such as its database, add `--worker "ssh worker-1"` for each of
these. Without it the command says which one is missing, and changes nothing. How to install it, how `vx` gets your
sign-in, and every option: [docs/commands.md](docs/commands.md).

## How it works

Once the machine is copied, two programs believe that a connection is theirs, and TCP can have only one of them. So
Cleave keeps both silent while Virtax makes the copy, decides once who goes on, and leads the packets there.

```
                              ┌── public port of the original ── worker-0 ── original, silent until it has started again
 client ── ingress ──[edge]───┤                                               [valve]
                              └── public port of the copy ────── worker-1 ── copy ──[at its tap]── database
```

1. **Silence.** [eBPF programs](bpf/valve.bpf.c) on the host's end of the machines' network cards hold the packets of
   those who leave, and let the copy speak on no connection that it was not given. TCP sends again what was not
   acknowledged, so the pause loses nothing.
2. **One decision.** All of them look up in one table who owns a hand-over: the original, nobody, or the copy. Cleave
   writes *nobody*, has Virtax capture the machine and start the copy, and then writes *the copy*. That one write is the
   decision, for a thousand connections at once, and for the server's own with them. It has happened or it has not, and
   it outlives the command.
3. **The copy is on another worker from the beginning**, and it is not given anybody before it has answered from there.
   Only if the machine has more than 2 GiB of memory, or that worker is full or too slow, is it made beside the
   original, and moves as soon as everybody is served. Whoever comes from outside passes a node of Virtax's that takes
   him in: a [small program](bpf/edge.bpf.c) there leads him to a public port of the copy's own, which nobody is told
   of. The same program at the tap of a database leads that. Both wait for the decision, and do it at once. The copy
   answers somebody directly once it has heard him so: after 0.46 to 1.41 s, 0.7 s in the middle, and 2.3 to 3.3 s with
   5,000 clients, neither the original nor its worker has a part in it any more.
4. **The original starts again.** Until it has, nothing of what it says gets out. When it wants a port that one of the
   copy's connections still has, it gets another one on the way.

**The command may die at any point.** It starts a second process, which only waits. If the command is killed, that
process reads what was decided, and finishes or undoes the rest. If both are killed while nobody owns the connections,
the kernel sends them home, with the first packet that comes when the time is over by its own clock. That and the
decision are the same instruction, compare and swap, and whichever comes first counts: `cut_of` and `decide` in
[valve.bpf.c](bpf/valve.bpf.c). [One table](docs/design.md#who-has-them-at-which-moment) says for each moment who has
the connections, who may speak, and what happens if everything of Cleave is killed then, or the original's worker dies.

All of this goes through `vx`, with Virtax as it is released. Only the eBPF programs go where it has no way in for
others yet: beside its own, with no change to them. And on an ingress node Cleave reads Virtax's own lists of who has
which public port. Why there are never two that go on: [docs/design.md](docs/design.md).
[tests/model.py](tests/model.py) goes through every state of two small models: one client and one piece of work, and a
machine that is replaced again while older copies are there. They are written by hand, beside the program.
[tests/orders.py](tests/orders.py) takes the eBPF programs themselves, and runs them in the kernel, in ten small plays,
in every order in which a segment or two can cross or get lost, somebody can begin, and Cleave or the original's worker
can die: 22.9 million states. That found five faults that no trial had shown, [and they are
mended](docs/trials/diary.md). [What these plays leave out](tests/README.md): the command is played and not run, and
there is one connection at a time.

The same hand-over can take half of those who are connected, and leave the others where they are: [`cleave
split`](docs/split.md).

## What it does not do

- **What the copy writes to its disk the original never gets.** So this is for a server whose data is elsewhere, and one
  that is seen writing files while the command gets ready is refused, unless you say that this is as it should be. If
  the copy has written something all the same when the last client has left it, such as an upload, it is not removed: it
  is switched off and kept with its disk, and [the files are named](docs/commands.md#cleave-replace). What becomes of
  them is for you to say. But a copy that does not run any more by then cannot be asked, and is removed.
- **Until it is decided the original's server has to live**, and 0.46 to 1.41 s longer, or 2.3 to 3.3 s with 5,000
  clients: 6 to 34 s after the command was begun. Behind a balancer with 1,000 it is 1.9 to 4.3 s longer, and it was 16
  s once, when there were too many for the runner. If it dies by then those who are connected are cut off, as without
  Cleave. The command says when nobody needs the original any more. It waits for a machine of the cluster that says
  nothing at all for 20 s, and then goes on and names it: that one has been led to the copy, but nobody has seen it come
  there. If the machine has more than 2 GiB of memory the copy is made beside the original, and moves: that takes some
  seconds more.
- **All of the versions that somebody still uses write into the same database at once**, and each copy takes the memory
  of a machine. `cleave drain` gives those who are with one of them a time.
- **Virtax may start the original on another worker**, where it has more room. There is no valve until Cleave has moved
  it back, which it tries for 15 seconds. If that fails it says so, and the next `replace` may be refused until you have
  moved it back. That was so in two of our earlier trials, and in one of them somebody lost his connection by it. If
  something goes wrong before it has started again, [it may do work twice](docs/design.md#limits), and the command says
  so.
- **What the server has open to somebody outside the cluster** is over in the copy, and has to be made again. So that
  nothing is done twice there everybody has his answer first, and if that takes longer than three seconds nothing is
  changed.
- **All leave together, by the ports that `--port` names.** What they share in the server's memory is still shared, but
  whoever comes later is not among them: he comes into another chat room. If somebody is connected by another port the
  command names him, and changes nothing.
- **It is young.** We have had two servers, small ones, for some hours at a time. It has not been tried with more of
  them, or for days. Most of this was tried on GitHub's runners, where the two workers share one computer. Four things
  that it relies on are [not in Virtax's documentation](docs/design.md#limits), and may change.
- TCP over IPv4 only, one network card, and Virtax's `oci` machines.

The whole list is in [docs/design.md](docs/design.md#limits).

## What is new here

Machines have been copied to get more of them before. [Kaleidoscope][], of 2011, comes closest: it copies the machine of
a busy server within seconds, for the clients that come next, and "does not attempt to hand these off to the clone" who
are connected already. A [patent of VMware's](docs/design.md#earlier-work) of 2009 does that on paper, and does not say
what happens if something fails on the way. To give a server a new version under its clients took [a changed Xen and a
changed Linux][chang], or [a program that is prepared for it][Mvedsua]. We know of none that does it for a server as its
maker ships it, with the connections that the server has open itself ([who did what](docs/design.md#earlier-work)).

[chang]: https://doi.org/10.1002/spe.808
[Mvedsua]: https://doi.org/10.1145/3297858.3304063
[switch]: https://docs.virtax.dev/build/switch-traffic
[upgrades]: https://docs.virtax.dev/setup/upgrades
[zdr]: https://doi.org/10.1145/3387514.3405885
[Kaleidoscope]: https://doi.org/10.1145/1966445.1966471
[PostgREST]: https://docs.postgrest.org

## Tests

`sudo tests/split.py` is all of `split` and `replace` with a stand-in for Virtax, and with the command killed at every
step ([tests/README.md](tests/README.md)). To see whether the tests would notice a mistake, `tests/broken.py` makes 361
small ones in the program, one at a time: 352 were noticed, and of the other nine [it says why not](tests/broken.patch).
That was with programs from before; 106 were run again with that of release 0.2.5. `lab/says.py` counts the numbers
above anew from the [logs](docs/trials).

[![test](https://github.com/VuBui6667/cleave/actions/workflows/test.yml/badge.svg)](https://github.com/VuBui6667/cleave/actions/workflows/test.yml)

## What was made during the hackathon

All of it, from the first commit on 24 December 2026. What we learned about Virtax on the way:
[docs/found.md](docs/found.md). Libraries by others: aya (eBPF), clap, anyhow, serde, libc. Three experiments of the
first days are [in release 0.1.6](https://github.com/VuBui6667/cleave/tree/v0.1.6) and not here, so that this is one
thing.

Apache-2.0, except the eBPF programs in `bpf/`, which are GPL-2.0-only.
