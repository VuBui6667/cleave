<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/logo-on-dark.svg">
    <img src="docs/logo-on-light.svg" alt="Cleave" height="52">
  </picture>
</h1>

**Cleave gives a server a new version while people are connected to it, and nobody is cut off.**

![Two recordings, one above the other. With cleave replace eight people read on while the server gets its new version, and whoever comes is served by the old version until the new one is ready. Started again without Cleave all eight are cut off, and for seven seconds whoever comes is refused](docs/replace.svg)

Those who are connected finish with the old version, and whoever comes next gets the new one. They read an answer that
takes a minute, work in a terminal, or talk in a chat room, and whoever starts the server again cuts all of them off.

**A second machine with the new version does not help them.** On Virtax a public port leads to one machine, and [to
route it to another one breaks the connections open through it][switch]. A load balancer in front, if there is one
already, lets the old machine run empty. That lasts until the last of them leaves, for hours perhaps, and until then it
gets no new version and no new kernel. **With Cleave it is free after some seconds**, and keeps its name, its address,
its public port and its disk:

```
before    box, the old version     eight people
after     box, the new version     whoever comes from now on
          a copy of the old one    the eight, for as long as they like, and then it goes
```

[Virtax](https://virtax.dev) copies a running machine in a fraction of a second, with its memory and all its processes,
once it has saved the memory for the first time. The copy remembers the open connections too, but cannot use them: it
has an address of its own, and whoever was talking to the original [keeps talking to the
original](https://docs.virtax.dev/build/fork#watch-out-for). **Cleave hands these TCP connections, and the work behind
them, to the copy.** It does so with small eBPF programs beside Virtax's own, on the worker and at the ingress node.
Clients, servers and Virtax are the usual builds, and nothing has to be prepared in them. The same hand-over also turns
[one overloaded server into two](#one-busy-server-becomes-two).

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

Each of these is the server as its maker ships it, and got something new three times with Cleave. Three times more the
machine was started again without it, as one has to for a new kernel, say. Whoever is connected is a program of ours,
which looks whether it gets everything. One after the other came all the while, four or five in a second:

| Server | Connected to it | With `cleave replace` | The machine started again without it |
| --- | --- | --- | --- |
| llama.cpp | 8 read an answer | each has the whole answer | all broken off in the middle |
| OpenSSH | 8 work in a terminal | all work on | all cut off |
| ngircd | 30 talk in a chat room | everybody hears every word of everybody | all are out of the room |
| PostgREST, before a PostgreSQL in another machine | 8 write one row after the other | every row is there, and none twice | all cut off |
| all of them | whoever came meanwhile | 3,264 came, and nobody was refused | 75 of 3,306 were refused |

Nobody who was connected waited longer than 2.4 s. **And for an hour, again and again**: a small server of ours got 37
new versions while 200 people at a time came, stayed for a while and left. 22,260 came, all of their 267 million answers
were right, and nobody lost a connection.

**What one pays for it.** The new version comes 5 to 17 s later than if one just starts the machine again. There are two
machines until the last of those who were connected has hung up, and the other worker needs room for one. If the new
version does not come up, whoever comes goes on getting the old one, and the command says so.

**What goes with them, and what does not.** All of them leave together, so what they share in the server's memory is
still shared. Only whoever comes later is not among them: he comes into another chat room. What the copy writes on its
own disk is gone when it goes, also a file that somebody saves in such a terminal: what is to be kept has to be
elsewhere. If the server has its data in a database, as PostgREST has, some requests get an error until the copy has a
connection of its own, and our clients ask again then. And what is under way would be done twice, by both halves. So
with such a server Cleave first waits, for up to three seconds, until everybody has his answer, and if somebody has not,
nothing is changed ([more](docs/replace.md#a-server-that-has-its-data-elsewhere)).

**Who does not need it.** Some servers start a new process beside the old one, and let that run empty, as nginx, HAProxy
and Envoy do. Where every answer is short that is enough. Where it is not, the time ends: 20 minutes [at Facebook][zdr].
Of OpenSSH, too, one can start a new version alone, and its sessions go on, but not the machine under them. And clients
that are machines of the same cluster do not come by a public port: for those `replace` does nothing, and says so. More,
and what was found on the way: [docs/replace.md](docs/replace.md).

## One busy server becomes two

[![32 people read what one AI server writes for them. The machine divides, the copy goes to a second server with 16 of them, and their answers go on at the next word, in orange](docs/split.gif)](https://vubui6667.github.io/cleave/)

32 people ask a language model on a machine with one processor, all at once, and it cannot keep up. A second server
would help whoever comes next, and these 32 only in so far as nobody else joins them. Or they ask again there, and what
has been computed for them is lost.

```
$ cleave split box --port 8080 --to worker-1
   0.185 s  16 of 32 connections may leave
   0.978 s  ready to hold
   1.085 s  held: nobody speaks on 16 connections, the other 16 go on
   1.646 s  given to the copy mch_cf94daaeb1b57b56a95d: 16 connections, held for 561 ms
   3.961 s  the copy runs on worker-1
   3.965 s  divided: whoever comes from now on goes to one of the two
```

This is the run in the picture, between two servers at AWS. [Press the button
yourself](https://vubui6667.github.io/cleave/), and read what each of the 32 reads. Nobody waited longer than 2.4 s, and
then the words come faster to all of them, because two servers compute. Beside what one can do without it, each number
the middle one of three trials:

| Done after 12 s, or after 30 s | At 12 s: the last answer is whole | At 30 s, with longer answers: the same | Computed twice |
| --- | --- | --- | --- |
| nothing | 37.5 s after that | 41.5 s after that | |
| another server, for those who come next | 31.3 s | | |
| the same, and half of the 32 ask it again | 32.2 s | 48.1 s | 1,165 words or parts of words, or 2,897 |
| `cleave split --to` | **28.2 s** | **32.4 s** | nothing |

It is not better in everything, and where a worker has room `resize` is the first thing to try:
[docs/split.md](docs/split.md#beside-what-one-can-do-without-it).

**It is safe where what a client has is his own, or nobody changes it**: a language model, downloads, terminals in which
nothing is saved. **It is not where clients change something together**, as in a chat room, a queue or a database,
because nothing merges the two halves again. Cleave refuses a server that has a file open to write, but some things it
cannot see: [the limits](#what-it-does-not-do).

## Try it

One command, on a worker of your own cluster. It installs nothing, makes machines for itself, and takes them away again:

```
./try.sh replace     # the first picture: a server gets a new version while eight people read
./try.sh             # the second one, in your browser: 32 clients ask a language model, and you press the button
./try.sh terminal    # the same without a page: it divides by itself, and says what came of it
```

It needs Virtax on x86-64, `vx`, `jq`, `bc` and `python3`, and of the worker 30 GiB of disk to spare and 4.5 GiB of
memory. `replace` takes a cluster with two workers and an ingress node, and Docker, in which the eight people live. If
you have not built Cleave it takes the program from our [release](../../releases), and checks its sum. We have used
Virtax 0.1.19 and 0.1.21 to 0.1.25.

**No Virtax at hand?** Fork this repository, turn Actions on in the fork, and clone it. `lab/start` then installs Virtax
on a runner of GitHub Actions, with one worker or two, in four to eight minutes: [lab/README.md](lab/README.md).

**With a machine of your own**, one that is made from a container image, as root on its worker:

```
cleave replace box --port 8080 --to worker-1 --edge "ssh ingress-0" --new "..."    # it starts again with what is new
cleave split box --port 8080                   # half of those who are connected go on with a copy
cleave split box --port 8080 --to worker-1     # and the copy moves to another worker, with them
cleave split box --port 8080 --to worker-1 --edge "ssh ingress-0"    # and those from outside need the first no more
cleave drain 1                                 # nobody new goes to the copy, and it ends when the last one hangs up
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

**And three of them for an hour each**, with clients who come, stay for a while and leave, while the machine divides
again and again, and in every fifth round the command is killed. nginx divided 60 times, llama.cpp 147 times and ours 50
times. 47,125 files, 4,700 answers and 215 million sums came, all of them whole and right, and nobody lost a connection
([more](docs/trials/README.md#all-of-them-in-one-table)).

**With the program as it is released there were 64 trials on a real Virtax, and all of them were right.** With what it
was before, from the first day on, there were 1,050 more. Connections were lost in five of all these, by two faults that
are mended. In 286 the command or its second process was killed, at every step there is, and each connection ended up in
one place. [docs/trials](docs/trials/README.md) has the log of every trial, and says what was not well in them.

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

**What is hard about it, and where to read how it is done:**

| What would go wrong | What is done | Where |
| --- | --- | --- |
| Everything that could decide is killed while nobody owns the connections | the kernel sends them home when the time is over, by its own clock. That and the decision are the same instruction, compare and swap: whichever comes first counts | `cut_of` and `decide` in [valve.bpf.c](bpf/valve.bpf.c) |
| TCP asks again after ever longer times, so for the client a pause of 1.5 s is one of 3 s | whoever is not let through hears "host unreachable" in the name of the other end, and Linux then goes on asking four or five times a second | `not_now` in [valve.bpf.c](bpf/valve.bpf.c) |
| A stray segment with a client's address and port costs him his connection | the valve does not judge by it, and leaves that to the one kernel that has the connection | `begun` and `heard_on` in [valve.bpf.c](bpf/valve.bpf.c), [segment.h](bpf/segment.h) |
| The server would have to be prepared to give a client away | from beside it a process takes a second handle to the open socket, and shuts that down: the server reads that the client has hung up | `end` in [sockets.rs](src/sockets.rs) |
| What a server does for somebody just then is done twice, once in each half | the valve notes who has spoken last on each connection. If the server is itself connected to somebody, or with `--finish`, nothing is held until nobody waits for an answer | `listen` in [valve.bpf.c](bpf/valve.bpf.c), `may_divide` in [split.rs](src/split.rs) |
| An ingress node is told late who is whose, and somebody new comes by an old port meanwhile | each node keeps who has begun there, with which number and when, and older news does not count | [edge.bpf.c](bpf/edge.bpf.c), [edge.rs](src/edge.rs) |

All of this goes through `vx`, with Virtax as it is released. Only the eBPF programs go where it has no way in for
others yet: beside its own, with no change to them. What we would like it to do for this, a copy that is silent until it
may speak, we have built and tried too: [patches/](patches/README.md). Why there are never two that go on:
[docs/design.md](docs/design.md).

## What it does not do

- **It is young.** We have had two servers, small ones, for some hours at a time. It has not been tried with more, or
  with bigger ones, or for days. Two things that it relies on are [not in Virtax's
  documentation](docs/design.md#limits), and may change.
- **Without `--edge` the work leaves, not the traffic.** The packets of those who have moved go by way of the original,
  and if that stops they hear nothing more. With it that holds only for clients inside the cluster. Whoever has stayed
  with the original ends with it, in any case.
- **After a `split` the two do not become one again.** The copy can come home with its clients, but what it writes is
  thrown away with it. What clients share in the server's memory is there twice from then on, and Cleave cannot see that
  they do. Nor can it see files that are opened for one request only, or what a program behind the server writes.
- **A request in the middle of its work is worked on in both halves.** The client gets one answer, but what it changes
  on another machine may happen twice. So if the server is connected to somebody else everybody is answered first, and
  if that takes longer than three seconds nothing is divided. `--finish` gives them longer, or does the same for a
  server that makes a new connection each time.
- **A connection that the server itself has open** to somebody else, a database say, breaks in the copy, and has to be
  made again. A client whose request was waiting for an answer there gets an error.
- The first time that a machine is copied Virtax saves all of its memory. Everything goes on meanwhile, but the command
  has to wait: from 3 to 31 s in our lab, with 1 or 2 GiB.
- TCP over IPv4 only, one network card, and Virtax's `oci` machines.

The whole list is in [docs/design.md](docs/design.md#limits).

## What is new here

**A new version under those who are connected.** As a rule the new process takes over the door, and the old one gets
some time to come to its end. [Chang and others][chang] keep the connections, with a changed Xen and a changed Linux
that write down what comes by each of them. [Mvedsua][] gives the running program its new code, and the program has to
be prepared for that. Here nothing is taken over and nothing is prepared: the old version goes on as it is, in a copy of
its machine.

**A second machine under those who are connected.** Machines have been copied to get more of them before.
[Kaleidoscope][], of 2011, comes closest to `split`: it copies the machine of a busy server within seconds, for the
clients that come next. Those who are connected stay with the original. Its authors say that it "does not attempt to
hand these off to the clone", where every connection drops. That hand-over is what Cleave is.

What we have found nowhere is a server that divides together with those who are connected to it, and is the usual build
that knows nothing of it. Who did what, and how far it went: [docs/design.md](docs/design.md#earlier-work).

[chang]: https://doi.org/10.1002/spe.808
[Mvedsua]: https://doi.org/10.1145/3297858.3304063
[switch]: https://docs.virtax.dev/build/switch-traffic
[zdr]: https://doi.org/10.1145/3387514.3405885
[Kaleidoscope]: https://doi.org/10.1145/1966445.1966471

## Tests

`sudo tests/split.py` is all of `split`, also to another worker, with the command killed at every step. It needs no
Virtax, and neither do the others: [tests/README.md](tests/README.md). To see whether they would notice a mistake,
`tests/broken.py` makes 424 small ones in the program, one at a time: 413 were noticed, and of the other eleven [it says
why not](tests/broken.patch).

[![test](https://github.com/VuBui6667/cleave/actions/workflows/test.yml/badge.svg)](https://github.com/VuBui6667/cleave/actions/workflows/test.yml)

## What was made during the hackathon

All of it, from the first commit on 24 December 2026. `exp1/` is where it began: the same idea with plain QEMU, before
there was a lab with Virtax. What we learned about Virtax on the way: [docs/found.md](docs/found.md). Libraries by
others: aya (eBPF), clap, anyhow, serde, libc.

Until release 0.1.6 there were two experiments beside it, which take single containers or a database session out of a
machine by the same hand-over. They are [there](https://github.com/VuBui6667/cleave/tree/v0.1.6) and not here, so that
this is one thing.

Apache-2.0, except the eBPF programs in `bpf/` and `exp1/`, which are GPL-2.0-only.
