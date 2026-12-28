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

[![32 people read what one AI server writes for them. The machine divides, the copy goes to a second server with 16 of them, and their answers go on at the next word, in orange](docs/split.gif)](https://vubui6667.github.io/cleave/)

**[Press the button yourself](https://vubui6667.github.io/cleave/)**, in your browser, and read what each of the 32
reads. It is a recording of a run on a real Virtax, word by word.

**It is safe where what a client has is his own, or nobody changes it**: a language model, downloads, terminals. **It is
not where clients change something together**, as in a chat room, a queue or a database, because nothing merges the two
halves again. Cleave refuses a server that has a file open to write, but some things it cannot see: [the
limits](#what-it-does-not-do).

An entry for the Virtax Holiday Hackathon 2026.

## An AI server becomes two in the middle of its answers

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

This is the run in the picture above, between two servers at AWS. Each answer goes on with the word that was next, on
the connection that the client had opened to the original. Nobody waited longer than 2.4 s, and then the words come
faster to all of them, because two servers compute. The model is a small one, SmolLM2 with 135 million parameters, on
llama.cpp, unmodified. Every word that each of the 32 got is in [one
picture](docs/split.md#what-came-out-between-two-servers).

**Beside what one can do without it.** The same 32 people, and something is done about it after 12 seconds or after 30.
Each number is the middle one of three trials:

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
has one core, so `resize` had little to give: where a worker has room, that is the first thing to try
([more](docs/split.md#beside-what-one-can-do-without-it)).

## A new version, while people are connected

A server is to get something new, and eight people are reading what it writes for them. Whoever starts it again cuts
them off. A second server helps whoever comes next, but the first one can be stopped only when its last client has gone.

With `cleave replace` they leave, together with a copy of the machine as it was. The machine itself starts again with
what is new, under its own name, address and public port, and whoever comes then gets that:

```
$ cleave replace box --port 8080 --to worker-1 --edge "ssh ingress-0" \
    --new "ln -sf /SmolLM2-360M-Instruct-Q8_0.gguf /model" --ready "curl -sf http://127.0.0.1:8080/health"
   0.240 s  8 of 8 connections may leave
   5.309 s  ready to hold
   5.475 s  held: nobody speaks on 8 connections, the other 0 go on
   6.015 s  given to the copy mch_758397945db882f5e8c8: 8 connections, held for 596 ms
   9.040 s  the copy runs on worker-1
   9.500 s  21 connections from outside need the original no more
   9.700 s  nobody needs the original any more
  10.801 s  it is stopped
  12.303 s  it is started again
  14.206 s  it runs, and is waited for
  22.717 s  it serves: whoever comes from now on goes to it
```

This is the usual llama.cpp server, which gets a bigger model. We did the same with OpenSSH, which got other settings,
and each of them without Cleave as well, all of it three times. One after the other came all the while, four or five in
a second:

| | `cleave replace` | started again without it |
| --- | --- | --- |
| 8 people read an answer | everybody has the whole answer | all of them broken off in the middle |
| 8 people work in a terminal | everybody works on | all of them cut off |
| whoever came meanwhile | 1,609, and nobody was refused | 83 of 1,622 were refused or cut off |
| the new version serves after | 22 to 23 s, and 10 to 15 s with OpenSSH | 8 s, and 1 to 2 s with OpenSSH |

Nobody who was connected waited longer than 2.4 s. It takes longer than a restart, and for a while there are two
machines. If the new version does not come up, whoever comes goes on getting the old one, from the copy, and the command
says so. What the copy writes is gone when it goes, so this is for servers that keep nothing on their disk, or keep it
elsewhere: [docs/replace.md](docs/replace.md).

## Try it

One command, on a worker of your own cluster. It installs nothing, makes machines for itself, and takes them away again:

```
./try.sh             # a page in your browser: 32 clients ask a language model, and you press the button
./try.sh terminal    # no page: it divides by itself, and says what came of it
TO=1 ./try.sh        # the copy goes to another worker
```

It needs Virtax on x86-64, `vx`, `jq`, `bc` and `python3`, and of the worker 30 GiB of disk to spare and 4.5 GiB of
memory. If you have not built Cleave it takes the program from our [release](../../releases), and checks its sum. We
have used Virtax 0.1.19 and 0.1.21 to 0.1.24.

**No Virtax at hand?** Fork this repository, turn Actions on in the fork, and clone it. `lab/start` then installs Virtax
on a runner of GitHub Actions, with one worker or two, in four to eight minutes: [lab/README.md](lab/README.md).

**With a machine of your own**, one that is made from a container image, as root on its worker:

```
cleave split box --port 8080                   # half of those who are connected go on with a copy
cleave split box --port 8080 --to worker-1     # and the copy moves to another worker, with them
cleave split box --port 8080 --to worker-1 --edge "ssh ingress-0"    # and those from outside need the first no more
cleave drain 1                                 # nobody new goes to the copy, and it ends when the last one hangs up
cleave replace box --port 8080 --to worker-1 --edge "ssh ingress-0" --new "..."    # it starts again with what is new
```

How to install it, how `vx` gets your sign-in, and every option: [docs/commands.md](docs/commands.md).

## What has been divided

Each of these but the last is the server as its maker ships it, with clients who were in the middle of something. None
has a setting for this, and none knows of it. The copy went to another server each time, over a real network, and every
client got all that it had asked for, on the connection that it began with:

| Server | Its clients are in the middle of | Connected | Went on with the copy | Longest wait |
| --- | --- | --- | --- | --- |
| llama.cpp server | answers of a language model | 32 | 16 | 2.4 s |
| Ollama | answers, through its own interface | 8 | 4 | 2.0 s |
| OpenSSH | terminals in which something runs | 8 | 4 | 1.5 s |
| Jupyter | computations in a notebook, by WebSocket | 4 | 1 | 6.5 s |
| nginx, Apache httpd, Tomcat | downloads | 12 | 6 | 0.5 to 0.6 s |
| Caddy | downloads over TLS | 8 | 4 | 1.1 s |
| a small one of ours, which adds up numbers | sums, each of which is checked | 2,000 | 1,000 | 2.4 s |

**And three of them for an hour each**, with clients who come, stay for a while and leave. The machine divides, the copy
goes to the other server and ends when its clients have left, and then it divides again. In every fifth round the
command is killed, at another step each time. Nobody lost a connection:

| Server | What its clients got | Rounds | Went on with a copy | Longest wait |
| --- | --- | --- | --- | --- |
| nginx | 47,125 files, each with the right checksum | 60 | 1,590 | 0.9 s |
| llama.cpp server | 4,700 answers, no word missing | 147 | 1,536 | 2.6 s |
| ours, which adds up numbers | 215 million sums, each of them right | 50 | 4,280 | 1.3 s |

In all there were 944 trials on a real Virtax, of `split`, of `replace` and of the two commands below. 452 are of
`split`, and 422 of these were right. In five connections were lost, by two faults that are mended. In the other 25
nothing was divided, our own server, a script or the lab was at fault, or it was to be shown what goes wrong without
`--together`. 81 are of `replace`, a third of them while it was made: 66 were right, and nobody lost a connection in any
of the 81. In 245 of all that were right the command or its second process was killed, at every step there is, and each
connection and each service ended up in one place. [docs/trials](docs/trials/README.md) has the log of every trial, and
says what was not well in them.

## How it works

Once the machine is copied, two programs believe that a connection is theirs, and TCP can have only one of them. So
Cleave keeps both silent while Virtax makes the copy, decides once who goes on, and leads the packets there.

```
             worker-0                                         worker-1
 client ──── tap of the original ──[valve]── original         goes on with the others
                                      │
                                      └────────── as from the original ────────── copy   goes on with these
```

1. **Silence.** [eBPF programs](bpf/valve.bpf.c) on the host's end of the machines' network cards hold the packets of
   those who leave, and let the copy speak on no connection that it was not given. TCP sends again what was not
   acknowledged, so the pause loses nothing.
2. **One decision.** All of them look up in one table who owns a hand-over: the original, nobody, or the copy. Cleave
   writes *nobody*, has Virtax capture the machine and start the copy, and then writes *the copy*. That one write is the
   decision, for a thousand connections at once. It has happened or it has not, and it outlives the command.
3. **Everybody else has hung up.** In each half the kernel tells the server that the clients of the other half are gone,
   as if they had closed the connection. That happens to a server every day, and so none has to be prepared.
4. **The far way.** Between workers Virtax carries only what machines say by their own addresses. So the packets of
   those who have left go on as something that the original says to its copy, and a [small program](bpf/far.bpf.c) in
   the copy puts the client's address back. Then Virtax moves the copy, live.
5. **The direct way.** Whoever comes from outside passes a node of Virtax's that takes him in. With `--edge` a [small
   program](bpf/edge.bpf.c) there leads him to a public port of the copy's own, which nobody is told of. From then on
   neither the original nor its worker has a part in it.

**The command may die at any point.** It starts a second process, which only waits. If the command is killed, that
process reads what was decided, and finishes or undoes the rest.

All of this goes through `vx`, with Virtax as it is released. Only the eBPF programs go where it has no way in for
others yet: beside its own, with no change to them. What we would like it to do for this, a copy that is silent until it
may speak, we have built and tried too: [patches/](patches/README.md). Why there are never two that go on:
[docs/design.md](docs/design.md).

## What it does not do

- **It is young.** We have had two servers, small ones, for some hours at a time. It has not been tried with more, or
  with bigger ones, or for days. Three things that it relies on are [not in Virtax's
  documentation](docs/design.md#limits), and may change.
- **Without `--edge` the work leaves, not the traffic.** The packets of those who have moved go by way of the original,
  and if that stops they hear nothing more. With it that holds only for clients inside the cluster. Whoever has stayed
  with the original ends with it, in any case.
- **The two do not become one again.** The copy can come home with its clients, but what it writes is thrown away with
  it.
- **What clients share in the server's memory is there twice** from then on, and Cleave cannot see that they do. Nor can
  it see files that are opened for one request only, or what a program behind the server writes.
- **A request in the middle of its work is worked on in both halves.** The client gets one answer, but what it changes
  on another machine may happen twice. If the server is quick, `--finish 3` lets everybody be answered first, for three
  seconds at most, and nothing is done twice.
- **A connection that the server itself has open** to somebody else, a database say, breaks in the copy, and has to be
  made again. A client whose request was waiting for an answer there gets an error.
- The first time that a machine is copied Virtax saves all of its memory. Everything goes on meanwhile, but the command
  has to wait: from 3 to 31 s in our lab, with 1 or 2 GiB.
- TCP over IPv4 only, one network card, and Virtax's `oci` machines.

The whole list is in [docs/design.md](docs/design.md#limits).

## The same hand-over for databases and containers

A database cannot be split. But something can leave it, and it can leave its machine:

- **`cleave off shop live`** takes whole Docker containers out of a machine, with all that they have open, also between
  each other. A server for live video left in the middle of a broadcast: who was on air stayed on air, by the same
  connection, and in 20 of 22 broadcasts nobody missed a picture. It has moved PostgreSQL and Redis as well:
  [docs/off.md](docs/off.md).
- **`cleave lift db --app pg_dump`** takes a client's session out of a PostgreSQL server, as long as it only reads: a
  backup that is hours from its end, say. The locks that it held are free then, whoever waited for them goes on, and the
  backup is the same byte for byte: [docs/lift.md](docs/lift.md).

CRIU comes closest to `off`, so we had it move the same broadcast and the same database on the same Virtax:
[docs/criu.md](docs/criu.md).

## What is new here

Machines have been copied to get more of them before. [Kaleidoscope][], of 2011, comes closest to `split`: it copies the
machine of a busy server within seconds, for the clients that come next. Those who are connected stay with the original.
Its authors say that it "does not attempt to hand these off to the clone", where every connection drops. That hand-over
is what Cleave is.

A connection has been handed to a server that was made for it ([Migratory TCP][], [Prism][], [Capybara][]), to a replica
that was ported to it ([Split/Merge][]), or along with a whole container ([CRIU][], [Paguro][]) or a whole machine
(every live move). What we have found nowhere is a server that divides together with those who are connected to it, and
is the usual build that knows nothing of it. Who did what, and how far it went, also a [patent of VMware's][vmware] that
comes closest to `off`: [docs/design.md](docs/design.md#earlier-work).

[Kaleidoscope]: https://doi.org/10.1145/1966445.1966471
[vmware]: https://patents.google.com/patent/US9817695B2/en
[Migratory TCP]: https://doi.org/10.1109/ICDCS.2002.1022294
[Prism]: https://www.usenix.org/conference/nsdi21/presentation/hayakawa
[Capybara]: https://doi.org/10.1145/3609510.3609813
[Split/Merge]: https://www.usenix.org/conference/nsdi13/technical-sessions/presentation/rajagopalan
[CRIU]: https://criu.org/TCP_connection
[Paguro]: https://www.picillo.de/en/blog/kubernetes-pod-live-migration/

## Tests

`sudo tests/split.py` is all of `split`, also to another worker, with the command killed at every step. `cargo test
--release` takes the rules by which the two halves of an `off` agree through all 1,533 states that they can reach. They
need no Virtax, and neither do the others: [tests/README.md](tests/README.md). To see whether they would notice a
mistake, `tests/broken.py` makes 421 small ones in the program, one at a time: 411 were noticed, and of the other ten
[it says why not](tests/broken.patch).

[![test](https://github.com/VuBui6667/cleave/actions/workflows/test.yml/badge.svg)](https://github.com/VuBui6667/cleave/actions/workflows/test.yml)

## What was made during the hackathon

All of it, from the first commit on 24 December 2026. `exp1/` is where it began: the same idea with plain QEMU, before
there was a lab with Virtax. What we learned about Virtax on the way: [docs/found.md](docs/found.md). Libraries by
others: aya (eBPF), clap, anyhow, serde, object, libc.

Apache-2.0, except the eBPF programs in `bpf/` and `exp1/`, which are GPL-2.0-only.
