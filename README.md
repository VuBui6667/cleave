<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-on-dark.svg">
    <img src="docs/logo-on-light.svg" alt="Cleave" height="52">
  </picture>
</h1>

**Cleave gives a server a new version while people are connected to it. Nobody is cut off, and what the server has open
with other machines of the cluster goes on too, down to a transaction in its database.**

![Two recordings, one above the other. With cleave replace eight people read on while the server gets its new version, and whoever comes is served by the old version until the new one is ready. Started again without Cleave all eight are cut off, and for seven seconds whoever comes is refused](docs/replace.svg)

Those who are connected finish with the old version, and whoever comes next gets the new one. They read an answer that
takes a minute, work in a terminal, or talk in a chat room, and whoever starts the server again cuts all of them off.

**A second machine with the new version is for those who come next.** On Virtax a public port leads to one machine, and
[to route it to another one breaks the connections open through it][switch]. A load balancer in front, if there is one
already, lets the old machine run empty. That lasts until the last of them leaves, for hours perhaps, and until then
nobody can start it again. **With Cleave that very machine is free after some seconds**, and keeps its name, its
address, its public port and its disk:

```
before    box, the old version     eight people, and its connections with the database
after     box, the new version     whoever comes from now on
          a copy of the old one    the eight, and those connections, for as long as they like, and then it goes
```

[Virtax](https://virtax.dev) copies a running machine in a fraction of a second, with its memory and all its processes,
once it has saved the memory for the first time. The copy remembers the open connections too, but cannot use them: it
has an address of its own, and whoever was talking to the original [keeps talking to the
original](https://docs.virtax.dev/build/fork#watch-out-for). **Cleave hands these TCP connections, and the work behind
them, to the copy.** It does so with small eBPF programs beside Virtax's own, on the worker and at the ingress node, and
with its own program in the two machines, which it puts there and takes away again. Clients, servers, databases and
Virtax are the usual builds, and nothing has to be prepared in them.

**Does it hold?** While 100,913 clients had 3,910,436 rows written, the server before their database got 1,344 new
versions, and Cleave was killed 1,378 times on the way. On two servers at AWS the one with the original lost its power
@D_DEATHS@ times. [No row is missing, none is there twice, and nobody was cut off](#again-and-again).

An entry for the Virtax Holiday Hackathon 2026. **[See it in your browser](https://vubui6667.github.io/cleave/)**, or
[try it](#try-it).

## A new version, while people are connected

```
$ cleave replace box --port 8080 --to worker-1 --edge "ssh ingress-0" \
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

This is the run in the picture. Eight people read what a language model writes for them, on the usual llama.cpp server,
and it gets a bigger model. All eight move to a copy of the machine as it was, and go on at the next word. For 0.65 s
nobody could speak, and TCP takes a moment to notice that it is over: each of them waited once, for 1.1 s. When nobody
needs the original any more, `--new` is done in it and it starts again. As soon as `--ready` succeeds there whoever
comes gets what is new, and until then the old one. `--to` says on which worker the copy is to live, and `--edge` how to
reach Virtax's ingress node, by which people come in from outside.

**And its database notices a pause, and nothing else.** [PostgREST][] answers by HTTP, and has everything done by a
PostgreSQL in another machine. It gets a newer version while eight clients have one row after the other written, and a
ninth has a transaction open for 70 seconds:

| | With `cleave replace`, 6 times | The machine started again without it |
| --- | --- | --- |
| the open transaction | goes on in the copy, and is committed 42 to 45 s after the new version serves, by the PostgreSQL process that began it | lost |
| the eight | write on, by the connections with the database that were there. Every row is there, and none twice. Nobody waited longer than 0.9 s | all cut off |
| whoever came meanwhile, four or five in a second | 1,571 came, and nobody was refused | 150 of 796 were refused |

For that the original has to be silent. It believes that it has the same connections and the same work, and what it does
would be done twice. So from the moment in which everybody is held nothing of what it says gets out until it has started
again, but for ARP, and a port that you have excepted with `--without`: [how that is
done](docs/design.md#what-the-server-has-with-other-machines-goes-along).

### Again and again

**Killed at any moment.** On twelve of GitHub's runners at once, on each of which the two workers share one computer,
PostgREST got one new version after the other for 100 minutes, 1,344 in all, while 16 or 32 clients at a time came,
wrote and left. In 1,378 of 1,686 rounds the command, the process that comes after it, or everything that belongs to
Cleave was killed at a random moment, two of three times within a second or so of the decision who goes on. 3,910,436
rows were written by 100,913 clients. **None is missing, none is there twice, and nobody lost a connection**
([log](docs/trials)). Nobody waited longer than 1.8 s, except where everything of Cleave was killed while they were
held. Then only the kernel is left to give them back, and the longest wait was 21.6 s.

**The original's server may lose its power, too.** Once the command has said `nobody needs the original any more` that
is so. On two servers at AWS we ended the one with the original @D_DEATHS@ times without a warning, by a reset that
writes nothing to the disk any more, at any moment from that line until the new version serves. It started again, went
on by itself, and the new version came. @D_ROWS@ rows were written meanwhile by @D_CLIENTS@ clients. None is missing,
and nobody lost a connection ([log](docs/trials/53-release-0.2.1-two-servers.log)). Before that line they still need
that server, and lose their connections with it, as they do without Cleave.

### Three more servers

Each of these is the usual build as well, and got something new three times. Three times more the machine was started
again without Cleave. Whoever is connected is a program of ours, which looks whether it gets everything:

| Server | Connected to it | With `cleave replace` | The machine started again without it |
| --- | --- | --- | --- |
| llama.cpp | 8 read an answer | each has the whole answer | all broken off in the middle |
| OpenSSH | 8 work in a terminal | all work on | all cut off |
| ngircd | 30 talk in a chat room | everybody hears every word of everybody | all are out of the room |
| all of them | whoever came meanwhile | 2,416 came, and nobody was refused | 72 of 2,477 were refused |

### What one pays for it, and who does not need it

The new version comes 5 to 15 s later than if one just starts the machine again. There are two machines until the last
of those who were connected has hung up, and the other worker needs room for one. Until the copy has moved there the
first worker needs it too. If the new version does not come up, whoever comes goes on getting the old one, and the
command says so.

**What goes with them, and what does not.** Everybody goes who is connected by a port that `--port` names. If somebody
is connected by another one the command names him, and changes nothing. All of them leave together, so what they share
in the server's memory is still shared. Only whoever comes later is not among them: he comes into another chat room.
What the copy writes on its own disk is gone when it goes, also a file that somebody saves in such a terminal: what is
to be kept has to be elsewhere. What the server has open to somebody outside the cluster does not go along, and has to
be made again.

**Who does not need it.** Some servers start a new process beside the old one, and let that run empty, as nginx, HAProxy
and Envoy do. Where every answer is short that is enough. Where it is not, the time ends: 20 minutes [at Facebook][zdr].
Of OpenSSH, too, one can start a new version alone, and its sessions go on, but not the machine under them. More, and
what was found on the way: [docs/replace.md](docs/replace.md).

## Try it

One command, on a worker of your own cluster. It installs nothing, makes machines for itself, and takes them away again:

```
./try.sh replace     # the picture above: a server gets a new version while eight people read
./try.sh             # in your browser: 32 clients ask a language model, and you press the button that divides it
./try.sh terminal    # the same without a page: it divides by itself, and says what came of it
```

It needs Virtax on x86-64, `vx`, `jq`, `bc` and `python3`, and of the worker 30 GiB of disk to spare and 4.5 GiB of
memory. `replace` takes a cluster with two workers and an ingress node, and Docker, in which the eight people live. If
you have not built Cleave it takes the program from our [release](../../releases), and checks its sum. We have used
Virtax 0.1.19, 0.1.21 to 0.1.25, and 0.1.27.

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
3. **The copy goes away, and takes them along.** It moves to another worker, live. Whoever comes from outside passes a
   node of Virtax's that takes him in: a [small program](bpf/edge.bpf.c) there leads him to a public port of the copy's
   own, which nobody is told of. The same program at the tap of a database leads that. From then on neither the original
   nor its worker has a part in it.
4. **The original starts again.** Until it has, nothing of what it says gets out. When it wants a port that one of the
   copy's connections still has, it gets another one on the way.

**The command may die at any point.** It starts a second process, which only waits. If the command is killed, that
process reads what was decided, and finishes or undoes the rest.

**What is hard about it, and where to read how it is done:**

| What would go wrong | What is done | Where |
| --- | --- | --- |
| Everything that could decide is killed while nobody owns the connections | the kernel sends them home when the time is over, by its own clock. That and the decision are the same instruction, compare and swap: whichever comes first counts | `cut_of` and `decide` in [valve.bpf.c](bpf/valve.bpf.c) |
| TCP asks again after ever longer times, so for the client a pause of 1.5 s is one of 3 s | whoever is not let through hears "host unreachable" in the name of the other end, and Linux then goes on asking four or five times a second | `not_now` in [valve.bpf.c](bpf/valve.bpf.c) |
| A stray segment with a client's address and port costs him his connection | the valve does not judge by it, and leaves that to the one kernel that has the connection | `begun` and `heard_on` in [valve.bpf.c](bpf/valve.bpf.c), [segment.h](bpf/segment.h) |
| The server would have to be prepared to give a client away | from beside it a process takes a second handle to the open socket, and shuts that down: the server reads that the client has hung up | `end` in [sockets.rs](src/sockets.rs) |
| What the server does for somebody just then is done twice, once in each of the two | the original says nothing any more, whoever it is to, until it has started again. If it is to have something new it starts once before that, too | `says_nothing` in [valve.bpf.c](bpf/valve.bpf.c), [replace.rs](src/replace.rs) |
| The server begins a connection with its database after it was asked what it has open, and before it is copied. Nobody but the copy knows of it, which then waits for an answer for minutes | the copy is asked as well, once it has its own address, and what it has begun is handed over with the rest | `take` in [clients.rs](src/clients.rs), `hand_over` in [split.rs](src/split.rs) |
| The server that has started again connects to the database by a port that a connection of the copy's still has | it is on its way under another port, there and back | `by_another_port` in [valve.bpf.c](bpf/valve.bpf.c) |
| An ingress node is told late who is whose, and somebody new comes by an old port meanwhile | each node keeps who has begun there, with which number and when, and older news does not count | [edge.bpf.c](bpf/edge.bpf.c), [edge.rs](src/edge.rs) |

All of this goes through `vx`, with Virtax as it is released. Only the eBPF programs go where it has no way in for
others yet: beside its own, with no change to them. What we would like it to do for this, a copy that is silent until it
may speak, we have built and tried too: [patches/](patches/README.md). Why there are never two that go on:
[docs/design.md](docs/design.md), and [tests/model.py](tests/model.py), which looks at every way it can go.

## What it does not do

- **It is young.** We have had two servers, small ones, for some hours at a time. It has not been tried with more, or
  with bigger ones, or for days. The trials with kills and those of the four servers were on GitHub's runners, where the
  two workers share one computer. Four things that it relies on are [not in Virtax's
  documentation](docs/design.md#limits), and may change.
- **What the copy writes is thrown away with it.** So a server that has a file open to write is refused, unless you say
  that this is as it should be. Cleave cannot see files that are opened for one request only, or what a program behind
  the server writes.
- **What the server has open to somebody outside the cluster** is over in the copy, and has to be made again. So that
  nothing is done twice there everybody has his answer first, and if that takes longer than three seconds nothing is
  changed.
- **Two versions serve at the same time**, for as long as somebody stays with the copy, and both use the same database.
- The first time that a machine is copied Virtax saves all of its memory. Everything goes on meanwhile, but the command
  has to wait: from 3 to 31 s in our lab, with 1 or 2 GiB.
- TCP over IPv4 only, one network card, and Virtax's `oci` machines.

The whole list is in [docs/design.md](docs/design.md#limits).

## One busy server becomes two

The same hand-over can take half of those who are connected, and then the machine has divided: `cleave split box --port
8080 --to worker-1`. 32 people ask a language model on a machine with one processor, all at once, and it cannot keep up.
A second server would help whoever comes next, and not these. With `split` 16 of them go to it from one word to the
next, held for 0.6 s, and the words come faster to all of them. **[Press the button
yourself](https://vubui6667.github.io/cleave/)**, and read what each of the 32 reads.

[![32 people read what one AI server writes for them. The machine divides, the copy goes to a second server with 16 of them, and their answers go on at the next word, in orange](docs/split.gif)](https://vubui6667.github.io/cleave/)

It is for what a client has for himself, or nobody changes: a language model, downloads, terminals. It is not for a chat
room, a queue or a database, because nothing merges the two halves again. What it gains against another server for those
who come next, where `resize` is better, and the eight servers that we have divided: [docs/split.md](docs/split.md).

## What is new here

**The hand-over.** Machines have been copied to get more of them before. [Kaleidoscope][], of 2011, comes closest: it
copies the machine of a busy server within seconds, for the clients that come next. Those who are connected stay with
the original. Its authors say that it "does not attempt to hand these off to the clone", where every connection drops.
That hand-over is what Cleave is.

**What it is good for: a new version under those who are connected.** As a rule the new process takes over the door, and
the old one gets some time to come to its end. [Chang and others][chang] keep the connections, with a changed Xen and a
changed Linux that write down what comes by each of them. [Mvedsua][] gives the running program its new code, and the
program has to be prepared for that. Here nothing is taken over and nothing is prepared: the old version goes on as it
is, in a copy of its machine. We have looked for a system that does this for a server as its maker ships it, with the
connections that the server has open itself, and have found none. Who did what, and how far it went:
[docs/design.md](docs/design.md#earlier-work).

[chang]: https://doi.org/10.1002/spe.808
[Mvedsua]: https://doi.org/10.1145/3297858.3304063
[switch]: https://docs.virtax.dev/build/switch-traffic
[zdr]: https://doi.org/10.1145/3387514.3405885
[Kaleidoscope]: https://doi.org/10.1145/1966445.1966471
[PostgREST]: https://docs.postgrest.org

## Tests

`sudo tests/split.py` is all of `split`, also to another worker, with the command killed at every step. It needs no
Virtax, and neither do the others: [tests/README.md](tests/README.md). `tests/model.py` goes every way that one
`replace` can go, with a kill between any two steps, and finds where it would go wrong without each of its twelve rules.
To see whether they would notice a mistake, `tests/broken.py` makes 261 small ones in the program, one at a time: 256
were noticed, and of the other five [it says why not](tests/broken.patch). `lab/says.py` counts the numbers above anew
from the [logs](docs/trials).

[![test](https://github.com/VuBui6667/cleave/actions/workflows/test.yml/badge.svg)](https://github.com/VuBui6667/cleave/actions/workflows/test.yml)

## What was made during the hackathon

All of it, from the first commit on 24 December 2026. `exp1/` is where it began: the same idea with plain QEMU, before
there was a lab with Virtax. What we learned about Virtax on the way: [docs/found.md](docs/found.md). Libraries by
others: aya (eBPF), clap, anyhow, serde, libc.

Until release 0.1.6 there were two experiments beside it, which take single containers or a database session out of a
machine by the same hand-over. They are [there](https://github.com/VuBui6667/cleave/tree/v0.1.6) and not here, so that
this is one thing.

Apache-2.0, except the eBPF programs in `bpf/` and `exp1/`, which are GPL-2.0-only.
