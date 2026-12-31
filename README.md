<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-on-dark.svg">
    <img src="docs/logo-on-light.svg" alt="Cleave" height="52">
  </picture>
</h1>

**Cleave gives a server a new version while people are connected to it. They are not cut off, and what the server has
open with other machines of the cluster goes on too, down to a transaction in its database.**

![Two recordings, one above the other. With cleave replace eight people read on while the server gets its new version, and whoever comes is served by the old version until the new one is ready. Started again without Cleave all eight are cut off, and for five seconds whoever comes is refused](docs/replace.svg)

Those who are connected finish with the old version, and whoever comes next gets the new one. They read an answer that
takes a minute, work in a terminal, or talk in a chat room, and whoever starts the server again cuts all of them off.

**A second machine with the new version is for those who come next.** On Virtax a public port leads to one machine, and
[to route it to another one breaks the connections open through it][switch]. A load balancer in front, if there is one
already, lets the old machine run empty. That lasts until the last of them leaves, for hours perhaps, and until then
nobody can start it again. **With Cleave nobody needs that very machine any more after some ten seconds**, and it starts
again with the new version, which serves after 35 s in the run below. It keeps its name, its address, its public port
and its disk:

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

**Does it hold?** While 93,487 clients had 3,616,358 rows written, the server before their database got 1,183 new
versions, and Cleave was killed 1,492 times on the way. On two servers at AWS the one with the original was reset
without a warning 67 times, once nobody needed it any more, 14 of them with this release. [No row is missing, none is
there twice, and nobody was cut off](#again-and-again). **Until nobody needs it, for some ten seconds, that server has
to live.** If it dies by then those who are connected are cut off, as they are without Cleave: we have ended it 992
times in these seconds, and 8,859 times one of 26,627 clients lost his connection or got none. But no row that somebody
had been told of was missing then either, and none was there twice.

An entry for the Virtax Holiday Hackathon 2026. **[See it in your browser](https://vubui6667.github.io/cleave/)**, or
[try it](#try-it).

## A new version, while people are connected

```
$ cleave replace box --port 8080 --to worker-1 --edge "docker exec -i ingress-0" \
    --new "ln -sf /SmolLM2-360M-Instruct-Q8_0.gguf /model" --ready "curl -sf http://127.0.0.1:8080/health"
   0.319 s  8 of 8 connections may leave
   7.587 s  ready to hold
   7.820 s  held: nobody speaks on 8 connections
   8.615 s  given to the copy mch_4a45493289e7a0ab6224: 8 connections, held for 835 ms
  10.813 s  the copy runs on worker-1
  11.612 s  8 connections from outside need the original no more
  11.913 s  nobody needs the original any more, and the copy goes on with what it was doing: it starts
           afresh before it is given what is new
  14.978 s  it has started afresh
  16.356 s  it is stopped
  27.172 s  it is started again
  28.877 s  it runs, and is waited for
  35.186 s  it serves: whoever comes from now on goes to it
```

This is the run in the picture. Eight people read what a language model writes for them, on the usual llama.cpp server,
and it gets a bigger model. All eight move to a copy of the machine as it was, and go on at the next word. For 0.84 s
nobody could speak, and TCP takes a moment to notice that it is over: the longest that one of them waited was 1.1 s.
When nobody needs the original any more it starts again, so that nothing is under way in it. Then `--new` is done in it,
and it starts once more with that. As soon as `--ready` succeeds there whoever comes gets what is new, and until then
the old one. `--to` says on which worker the copy is to live, and `--edge` how to reach Virtax's ingress node, by which
people come in from outside: here it is a container, and otherwise it would be `ssh ingress-0`.

**And its database notices a pause, and nothing else.** [PostgREST][] answers by HTTP, and has everything done by a
PostgreSQL in another machine. It gets a newer version while eight clients have one row after the other written, and a
ninth has a transaction open for 70 seconds:

| | With `cleave replace`, 6 times | The machine started again without it |
| --- | --- | --- |
| the open transaction | goes on in the copy, and is committed 41 to 44 s after the new version serves, by the PostgreSQL process that began it | lost |
| the eight | write on, by the connections with the database that were there. Every row is there, and none twice. Nobody waited longer than 1.1 s | all cut off |
| whoever came meanwhile, four or five in a second | 1,610 came, and nobody was refused | 152 of 822 were refused |

For that the original has to be silent. It believes that it has the same connections and the same work, and what it does
would be done twice. So from the moment in which everybody is held nothing of what it says gets out until it has started
again, but for ARP, and what it answers by a port of its own to somebody who did not leave: [how that is
done](docs/design.md#what-the-server-has-with-other-machines-goes-along). There is one exception. If the copy is lost
before that, or you end it with `cleave drain`, the original is all that is left, and goes on without a new start. Then
a server that connects only when its work is done may do that work once more. The command says so.

### Again and again

**Killed at any moment.** On twelve of GitHub's runners at once, on each of which the two workers share one computer,
PostgREST, and on three of them a small server of ours, got one new version after the other for 100 minutes, 1,183 in
all, while 16 or 32 clients at a time came, wrote and left. In 1,492 of 1,677 rounds the command, the process that comes
after it, or everything that belongs to Cleave was killed. On four of the runners that was [at each of its steps in
turn](docs/replace.md#killed-at-each-step), and on the others at a random moment, two of three times within a second or
so of the decision who goes on. 3,616,358 rows were written by 93,487 clients. **None is missing, none is there twice,
and nobody lost a connection** ([log](docs/trials/59-release-0.2.1-twelve-runners.log)). Nobody waited longer than 2.3
s, except where everything of Cleave was killed in the second around the decision. Then only the kernel is left to go
on. If it was just after the decision whoever came new just then waited for up to 4.2 s. If it was while everybody was
held the kernel gave them back after 11 s, and the longest wait was 19.9 s. The same trial some hours before had shown
two faults more, [12 rows twice, and one client who waited in vain](docs/trials/README.md#what-is-not-well-in-them).
Both are mended, and the tests play them.

**The original's server may lose its power, too.** Once the command has said `nobody needs the original any more` that
is so. One thing may not be proved then: a machine of the cluster that has said nothing for 20 s, though it was asked
to, has been led to the copy, but was not seen to come. If there is one the command names it. On two servers at AWS we
ended the one with the original 67 times without a warning, by a reset that writes nothing to the disk any more, at any
moment from that line until the new version serves. It started again, [systemd said `cleave
settle`](docs/commands.md#cleave-settle-cleave-show) there, and the new version came. 215,883 rows were written
meanwhile by 5,569 clients. None is missing, and nobody lost a connection ([53 of
them](docs/trials/56-almost-0.2.1-two-servers.log) some hours before the release, and
[14](docs/trials/60-release-0.2.1-two-servers.log) with it). Before that line they still need that server, and lose
their connections with it, as they do without Cleave. We have ended it at any moment before that line too, 992 times in
the lab and 30 times at AWS. In the lab 8,859 times one of 26,627 clients was cut off or got no connection, [more than
half of them while the copy had been given everybody and had not left that server
yet](docs/replace.md#the-originals-server-loses-its-power). But every row that somebody was told of was there, and there
once: 845,008 of them in the lab.

**Work that nobody can see from outside.** PostgREST always has connections with its database. Many small servers have
none while they compute: they work for some seconds, connect, write, and hang up. Until 30 December Cleave looked at the
connections, saw none, and let such an original speak again a moment too early. In 6 rounds with a server like that 20
rows were there twice. Now the original is silent until it has started again, whatever it has open: 261 new versions,
914,023 rows, and none twice ([log](docs/trials/59-release-0.2.1-twelve-runners.log)).

### Three more servers

Each of these is the usual build as well, and got something new three times. Three times more the machine was started
again without Cleave. Whoever is connected is a program of ours, which looks whether it gets everything:

| Server | Connected to it | With `cleave replace` | The machine started again without it |
| --- | --- | --- | --- |
| llama.cpp | 8 read an answer | each has the whole answer | all broken off in the middle |
| OpenSSH | 8 work in a terminal | all work on | all cut off |
| ngircd | 30 talk in a chat room | everybody hears every word of everybody | all are out of the room |
| all of them | whoever came meanwhile | 2,449 came, and nobody was refused | 40 of 2,527 were refused |

### What one pays for it, and who does not need it

The new version comes 6 to 31 s later than if one just starts the machine again. There are two machines until the last
of those who were connected has hung up, and the other worker needs room for one. Until the copy has moved there the
first worker needs it too. Each new version leaves some 0.5 GiB in Virtax's pool, for as long as the machine has its
disk. If the new version does not come up, whoever comes goes on getting the old one, and the command says so.

**What goes with them, and what does not.** Everybody goes who is connected by a port that `--port` names. If somebody
is connected by another one the command names him, and changes nothing. All of them leave together, so what they share
in the server's memory is still shared. Only whoever comes later is not among them: he comes into another chat room.
What the copy writes on its own disk is gone when it goes, also a file that somebody saves in such a terminal: what is
to be kept has to be elsewhere. What the server has open to somebody outside the cluster does not go along, and has to
be made again.

**With a load balancer in front** one can start a second machine and let this one run empty. We have measured that too:
whoever comes gets the new version after 4 s, and nobody who is connected notices anything. That is better than Cleave,
where it does not matter which machine serves. But this one gets it only when the last one has left. If somebody has a
transaction open for five minutes that is after 302 s, and with Cleave after 26 to 27 s ([the
comparison](docs/replace.md#beside-a-load-balancer)).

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
Virtax 0.1.19, 0.1.21 to 0.1.25, 0.1.27, and 0.1.28, the newest as we write.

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

**What is hard about it.** Four things of [more](docs/design.md), and where to read how they are done:

| What would go wrong | What is done | Where |
| --- | --- | --- |
| Everything that could decide is killed while nobody owns the connections | the kernel sends them home, with the first packet that comes when the time is over by its own clock. That and the decision are the same instruction, compare and swap: whichever comes first counts. The same clock ends the moment after the decision in which nobody new is let in | `cut_of` and `decide` in [valve.bpf.c](bpf/valve.bpf.c) |
| TCP asks again after ever longer times, so for the client a pause of 1.5 s is one of 3 s | whoever is not let through hears "host unreachable" in the name of the other end, and Linux then goes on asking four or five times a second. This does not get to those who come by a public port: for them it can be twice the hold | `not_now` in [valve.bpf.c](bpf/valve.bpf.c) |
| What the server does for somebody just then is done twice, once in each of the two | the original says nothing any more, whoever it is to, until it has started again, [but for one case](docs/design.md#limits). If it is to have something new it starts once before that, too | `says_nothing` in [valve.bpf.c](bpf/valve.bpf.c), [replace.rs](src/replace.rs) |
| Somebody has to know, after any crash, who has the connections | [one table](docs/design.md#who-has-them-at-which-moment): at each moment who has them, who may speak, and what happens if everything of Cleave is killed then, or the original's worker dies | `settle` in [split.rs](src/split.rs), [cut.rs](src/cut.rs) |

All of this goes through `vx`, with Virtax as it is released. Only the eBPF programs go where it has no way in for
others yet: beside its own, with no change to them. Why there are never two that go on:
[docs/design.md](docs/design.md), and [tests/model.py](tests/model.py), which goes through every state of a small model:
one client, one piece of work, one `replace`, and the original's worker may start again at any moment.

The same hand-over can take half of those who are connected, and leave the others where they are, when one machine has
too much to do. That is `cleave split`: [when it is worth it, and when not](docs/split.md).

## What it does not do

- **What the copy writes is thrown away with it, also if somebody was told that it is saved.** Cleave cannot see a file
  that is opened for one request only, as for an upload, nor what a program behind the server writes: such a server is
  not for Cleave, unless its files are elsewhere. One that has a file open to write anywhere in it is refused, unless
  you say that this is as it should be. If it only adds to a file, as to a log, or has it as its output (the descriptors
  0 to 2), the command names that and goes on. A database that keeps what it was told in such a file, as Redis can,
  would lose what the copy is told.
- **What the server has open to somebody outside the cluster** is over in the copy, and has to be made again. So that
  nothing is done twice there everybody has his answer first, and if that takes longer than three seconds nothing is
  changed.
- **Until the command says `nobody needs the original any more` its server has to live**, for some ten seconds. If it
  dies by then those who are connected are cut off, as without Cleave.
- **There is a copy for each version that somebody still uses.** The machine can be replaced again meanwhile. But each
  copy takes the memory of a machine, and all of these versions use the same database at once. `cleave drain` gives
  those who are with one of them a time.
- **It is young.** We have had two servers, small ones, for some hours at a time. It has not been tried with more, or
  with bigger ones, or for days. The four servers and most of the kills were tried on GitHub's runners, where the two
  workers share one computer. Four things that it relies on are [not in Virtax's documentation](docs/design.md#limits),
  and may change.
- The first time that a machine is copied Virtax saves all of its memory. Everything goes on meanwhile, but the command
  has to wait: from 3 to 31 s in our lab, with 1 or 2 GiB.
- TCP over IPv4 only, one network card, and Virtax's `oci` machines.

The whole list is in [docs/design.md](docs/design.md#limits).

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
Virtax, and neither do the others: [tests/README.md](tests/README.md). `tests/model.py` goes every way that a small
model of one `replace` can go, with a kill between any two steps, and finds where that would go wrong without each of
its thirteen rules. To see whether they would notice a mistake, `tests/broken.py` makes 290 small ones in the program,
one at a time: 285 were noticed, and of the other five [it says why not](tests/broken.patch). `lab/says.py` counts the
numbers above anew from the [logs](docs/trials).

[![test](https://github.com/VuBui6667/cleave/actions/workflows/test.yml/badge.svg)](https://github.com/VuBui6667/cleave/actions/workflows/test.yml)

## What was made during the hackathon

All of it, from the first commit on 24 December 2026. What we learned about Virtax on the way:
[docs/found.md](docs/found.md). Libraries by others: aya (eBPF), clap, anyhow, serde, libc.

Until release 0.1.6 there were three experiments beside it: the same idea with plain QEMU, with which it began, and two
that take single containers or a database session out of a machine by the same hand-over. They are
[there](https://github.com/VuBui6667/cleave/tree/v0.1.6) and not here, so that this is one thing.

Apache-2.0, except the eBPF programs in `bpf/`, which are GPL-2.0-only.
