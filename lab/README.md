# The lab

Trials of `split`, `lift` and `off` with a real Virtax: on a cluster of your own, or on a runner of GitHub Actions that
is thrown away afterwards.

## On your own cluster

```
lab/split.sh first answers                    # on the worker
lab/clean.sh crowd
lab/world.sh && lab/lift.sh first             # on the worker as well
lab/clean.sh
lab/town.sh && LAST=60 lab/off.sh first       # any x86-64 Linux where vx works
lab/clean.sh
```

All of it takes some fifteen minutes. To look on in your browser while a machine divides: `./try.sh`, on the worker.

**What they need.** `vx`, `cleave`, `jq` and `bc` in the `PATH`, and `VIRTAX_API` and `VIRTAX_API_KEY` exported; for
`off` it is enough that `vx` is signed in. `cleave split` and `cleave lift` work on a worker's taps, so the trials of
these two run there, and use `sudo`: root does not have your sign-in, and gets these two. If you use Virtax from another
computer, copy `cleave` (it is one file) and this directory to the worker. The worker needs 2.5 GiB of memory to spare
for `split` and `lift` (4.5 for `split` with `ollama` or `notebooks`) and 4.5 GiB for `off`, or 2.5 GiB with `MEMORY=1G
lab/town.sh`. It needs 30 GiB of disk to spare: with less than 20 GiB free Virtax lets every write wait. The images come
from Docker Hub, that of llama.cpp from GitHub's and that of Jupyter from Quay's, the language model from Hugging Face,
and a few packages from Alpine's mirror.

**What they do to the cluster.** `world.sh`, `town.sh` and `split.sh` each make a network and machines with their disks,
all with the label `cleave-lab`, and notes in `~/.cleave-lab` which they are. `clean.sh` takes away what has that label,
and every machine that is only on these networks, which are the copies: also when a script was broken off halfway. It
touches nothing else, whatever else there is and whatever it is called. On the worker the maps of the valve stay in
`/sys/fs/bpf/cleave` until it starts again, and empty lock files in `/var/lib/cleave`. There can be one lab in a
cluster; a second one is refused.

**What a trial says.** Its last line begins with its name, and then:

```
first: OK
first: OK silence 1.1 s, ALTER through 12.10 s after the command, longest shop pause 12 s
first: OK moved, away for 1033 ms; silence: app 1.57 (0.54), report 1.74, outside 1.31 (0.41) s; 6007 transactions
```

The first is that of `split`, and what everybody had to wait for stands above it. `OK` says that all was right that
[docs/split.md](../docs/split.md), [docs/lift.md](../docs/lift.md) and [docs/off.md](../docs/off.md) ask for under "What
a trial is". `BAD` says that something was not, and lines before it say what. `NO TRIAL` says that it could not have
shown anything, because a client had ended too early or the disk was nearly full. The first trial with new machines
takes longest, because Virtax then saves all of their memory for the first time. That is what `LAST=60` is for: it keeps
the clients of `off` busy for a minute instead of 40 seconds.

## Without a cluster

Fork the repository, turn Actions on in the fork (on its page called Actions), and clone the fork. Then

```
lab/start 2              # Virtax on a runner with two workers, or 1; four to eight minutes
lab/do 600 <<'X'         # runs there, in a checkout of this work tree, for up to 600 seconds
cargo build --release
sudo install target/x86_64-unknown-linux-musl/release/cleave /usr/local/bin/
lab/world.sh && lab/lift.sh first; lab/clean.sh
lab/town.sh && LAST=60 lab/off.sh first; lab/clean.sh
X
echo stop | lab/do       # the runner goes; without this after 25 silent minutes, or two hours
```

Both push the work tree to branches of `origin`, `lab-session` or `lab-session-two` and `lab-in`, with everything in it
that git does not ignore, committed or not. The runner answers on `lab-out`. Each time one commit is added to them. It
costs the runner's minutes, which are free for a public repository.

**`lab/up.sh` is for the runner only.** Virtax has no uninstall, and to make room the script deletes what a runner has
and does not need here, such as compilers and SDKs. It refuses to begin unless `THROWAWAY=yes` says that the host is one
to be thrown away.

**What the runner is not.** The machines run in nested KVM, on two processors for everything (four if the repository is
public). The second worker is a container on the same host and kernel, with its own network, disk and processes and its
own copy of Virtax's kernel module; the ingress node is another; the pool is one device that both workers reach over
NVMe/TCP. So a machine that moves from one to the other does leave its host as far as Virtax is concerned, but not the
computer. Timings are those of a small and busy host.

## The scripts

| Script | What it does |
| --- | --- |
| `split.sh NAME KIND [STEP]` | a machine divides while its server is busy, with the command killed at STEP. KIND is the server: `answers` and `talks` (llama.cpp), `ollama`, `notebooks` (Jupyter), `shells` (sshd), `files` (nginx, or with `OF=httpd` and `OF=tomcat` Apache and Tomcat), `secure` (Caddy) or `sums`, one of ours, for which every answer is checked. `TO=1`: the copy goes to another worker, and with `THEN=home` it comes back from there, leaves and comes back once more. `NARROW=1`: the clients are behind a network that takes 1300 bytes at most. `THEN=stray`: for each connection come segments that its client has not sent. `MANY=2000`: so many clients. `WITHOUT=1`: the same without dividing. `INSTEAD=resize`, `move`, `second` or `again`, for `answers`: what one can do without Cleave, and `NEXT=8`: so many come when it is done. `SHARE=45`: each of these machines may use 45% of one processor, so that one can see on a small computer whether a second one helps. More of these in its first lines. `crowd.py` is the clients |
| `replace.sh NAME KIND` | `cleave replace` for a server as its maker ships it, with clients from outside: `answers`, which gets a bigger language model while eight read what the old one writes; `shells`, whose sshd gets other settings while eight work in a terminal; `rooms` (ngircd), where `MANY` talk in one room, and each has to hear every word of the others; `rows` (PostgREST), which writes into a PostgreSQL in another machine, and at the end it is counted what is there twice, `FINISH=3` with `--finish 3`. Another one asks all the while what the server is. `WITHOUT=1`: the machine starts again without Cleave. With a server of ours, that is killed or sick or replaced twice: `REPLACE=1 lab/split.sh`. Both on our runner, or where `servers.sh` has made the ingress node |
| `watch.sh` | the same as a page in your browser, with a button that divides the machine: what each client has got so far, and which machine it comes from. `watch.py --record FILE.html` makes a page of it that plays without a machine |
| `world.sh` | the machines for `lift`: a database, a client |
| `lift.sh NAME [STEP]` | one lift against another, undisturbed dump, with the command killed at STEP; it fails if it did not come that far |
| `parallel.sh NAME [STEP]` | the same with a whole `pg_dump -j`; `JOBS=3` for how many besides the first session, `LIFT=no` to see it end without Cleave |
| `lift-all.sh` | whole, killed at each step, with nobody left, given up, with a copy that dies, in parallel, refused |
| `vacuum.sh NAME` | how many dead rows `VACUUM` may take away while a dump reads, and once it is lifted |
| `lift-many.sh COUNT` | one after the other at random moments, with a client beside it |
| `versions.sh TAG…` | `lift` with other versions of PostgreSQL, a world for each |
| `refuse.sh` | thirteen sessions that must not leave |
| `town.sh` | the machines for `off`: a compose project with app, database and report; a client outside |
| `off.sh NAME [STEP]` | one off, with everything busy, and then `cleave part`; `KILL=both` leaves nobody to come after, here, in `lift.sh` and in `parallel.sh` |
| `off-all.sh` | whole, killed at each step, with nobody left, given up |
| `more.sh WHICH` | `app`, `two`, `twice`: others leave; `part`: `cleave part` while a session is open; `first`, `second`, `restart`: the old machine, the new one or both are started anew; `sleeps`: the new one hibernates and wakes; `store`: a Redis from another project; `later`: both copied once more; `again`: started where it no longer lives; `lifted`: with its address a second time; `refused`: what must not leave |
| `live.sh NAME [STEP]` | the server of a live stream leaves while it is on air and the shop takes orders; then the same broadcast once more, in which it is started anew. `stream.sh` has whoever is on air and those who watch, and `seen.py` compares what they saw with what was sent. Wants `python3` too |
| `criu-world.sh`, `criu.sh KIND NAME` | the same tasks without Cleave, by Podman and CRIU, for [docs/criu.md](../docs/criu.md): two machines with Debian's own kernel; `live`, `killed`, `db`, `one`. The next trial of `off.sh` or `live.sh` takes these two machines away. With `FILES=500` `off.sh` has as large a database as `criu.sh db` |
| `demo.sh lift` or `off` | one of each, with everything that anybody saw written down; `off` wants two workers |
| `clean.sh [crowd, world or town]` | takes the machines of `split.sh`, `world.sh` and `town.sh` away again |
| `count.py LOG…` | counts what the trials' own words come to; the logs behind our numbers are in [docs/trials](../docs/trials) |
| `long.sh NAME MINUTES` | one server, clients who come and go, and the machine divides and comes together again and again, with the command killed in every fifth round. `OF=files` (nginx), `OF=answers` (llama.cpp), or else one of ours. `WITHOUT=1`: the same clients, and nothing divides. `REPLACE=1`, with two workers and an ingress node: `cleave replace` again and again, to v1, v2 and so on, and nobody may get an older one than somebody before him. `comers.py` is the clients |
| `draw.py WITH WITHOUT GIVEN` | the picture at the top of the [README](../README.md), from what two trials of `replace.sh` have written down |
| `silent.sh NAME` | what a neighbour hears of a copy in its first seconds, with `vx` and nothing else; the second half wants a Virtax with [our patch](../patches/README.md). `TO=1`: he is on the other worker |
| `queue.sh` | runs what is written into `~/.cleave-lab/queue`, line after line, so that the lab is never idle |
| `outside.sh MACHINE PORT` | a client that is on no network of Virtax and comes in by a public port; with `OUTSIDE=1` for `lift.sh` and `off.sh`, and only on our runner |
| `up.sh`, `start`, `do`, `loop.sh` | the runner: Virtax for one worker, or two; the session, from here and over there |
| `servers.sh` | Virtax on two servers of their own, with a pool for both, for `TO=1`; it writes over a disk. `EDGE` and `CROWD`: a third one is the ingress node, and those from outside live on a fourth |
