# The lab

Trials of `split` and `replace` with a real Virtax: on a cluster of your own, or on a runner of GitHub Actions that is
thrown away afterwards.

## On your own cluster

```
lab/split.sh first answers                    # on the worker
lab/clean.sh
```

It takes some five minutes, the first time. To look on in your browser while a machine divides: `./try.sh`, on the
worker.

**What they need.** `vx`, `cleave`, `jq` and `bc` in the `PATH`, and `VIRTAX_API` and `VIRTAX_API_KEY` exported. Cleave
works on a worker's taps, so the trials run there, and use `sudo`: root does not have your sign-in, and gets these two.
If you use Virtax from another computer, copy `cleave` (it is one file) and this directory to the worker. The worker
needs 2.5 GiB of memory to spare (4.5 with `ollama` or `notebooks`). It needs 30 GiB of disk to spare: with less than 20
GiB free Virtax lets every write wait. The images come from Docker Hub, that of llama.cpp from GitHub's and that of
Jupyter from Quay's, the language model from Hugging Face, and a few packages from Alpine's mirror.

**What they do to the cluster.** `split.sh` and `replace.sh` make a network and machines with their disks, all with the
label `cleave-lab`, and notes in `~/.cleave-lab` which they are. `clean.sh` takes away what has that label, and every
machine that is only on these networks, which are the copies: also when a script was broken off halfway. It touches
nothing else, whatever else there is and whatever it is called. On the worker the maps of the valve stay in
`/sys/fs/bpf/cleave` until it starts again, and empty lock files in `/var/lib/cleave`. There can be one lab in a
cluster; a second one is refused.

**What a trial says.** Its last line begins with its name, and then:

```
first: OK
```

What everybody had to wait for stands above it. `OK` says that all was right that [docs/split.md](../docs/split.md) asks
for under "What a trial is". `BAD` says that something was not, and lines before it say what. `NO TRIAL` says that it
could not have shown anything, because a client had ended too early or the disk was nearly full. The first trial with
new machines takes longest, because Virtax then saves all of their memory for the first time.

## Without a cluster

Fork the repository, turn Actions on in the fork (on its page called Actions), and clone the fork. Then

```
lab/start 2              # Virtax on a runner with two workers, or 1; four to eight minutes
lab/do 600 <<'X'         # runs there, in a checkout of this work tree, for up to 600 seconds
cargo build --release
sudo install target/x86_64-unknown-linux-musl/release/cleave /usr/local/bin/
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

**The long trials of `replace`** are twelve such runners at once: `git push origin HEAD:lab-trials` in your fork. Each
of them has a page of its own under Actions, and says at its end what came of it: `rows-1: OK`.

## The scripts

| Script | What it does |
| --- | --- |
| `split.sh NAME KIND [STEP]` | a machine divides while its server is busy, with the command killed at STEP. KIND is the server: `answers` and `talks` (llama.cpp), `ollama`, `notebooks` (Jupyter), `shells` (sshd), `files` (nginx, or with `OF=httpd` and `OF=tomcat` Apache and Tomcat), `secure` (Caddy) or `sums`, one of ours, for which every answer is checked. `TO=1`: the copy goes to another worker, and with `THEN=home` it comes back from there, leaves and comes back once more. `NARROW=1`: the clients are behind a network that takes 1300 bytes at most. `THEN=stray`: for each connection come segments that its client has not sent. `MANY=2000`: so many clients. `FRONT=1`, with `REPLACE=1`: it is the load balancer that is replaced, a HAProxy with three such servers behind it. `PACE=2`: each client asks for so many things in a second, and not as fast as it can. `WITHOUT=1`: the same without dividing. `INSTEAD=resize`, `move`, `second` or `again`, for `answers`: what one can do without Cleave, and `NEXT=8`: so many come when it is done. `SHARE=45`: each of these machines may use 45% of one processor, so that one can see on a small computer whether a second one helps. More of these in its first lines. `crowd.py` is the clients |
| `replace.sh NAME KIND` | `cleave replace` for a server as its maker ships it, with clients from outside: `answers`, which gets a bigger language model while eight read what the old one writes; `shells`, whose sshd gets other settings while eight work in a terminal; `rooms` (ngircd), where `MANY` talk in one room, and each has to hear every word of the others; `rows` (PostgREST), which writes into a PostgreSQL in another machine, and at the end it is compared what is there with what each client was told, and by which process of the database each row came. One more client has a transaction open, for `OPEN=70` seconds. `TIMES=3`: three new versions, one after the other, and with each more clients come who stay with it, so that in the end four versions write into the database and the transaction of the first is still open. `fronts`: the same with two PostgREST behind a HAProxy, and it is this that gets a newer version. `APART=1`: the database is on the other worker. `FINISH=3`: with `--finish 3`. Another one asks all the while what the server is. `WITHOUT=1`: the machine starts again without Cleave. `WITHOUT=beside`, with `rows`: a load balancer has been in front from the beginning, and a second machine gets the new version. `WITHOUT=move`: it moves to the other worker, live. With a server of ours, that is killed or sick or replaced twice: `REPLACE=1 lab/split.sh`. Both on our runner, or where `servers.sh` has made the ingress node |
| `newer.sh VERSION` | gives the Virtax of `up.sh` a newer release, by its own installer, while the machines run. `NEWER=0.1.30` has `replace.sh` do it while people are connected, on a cluster that began with `VIRTAX_VERSION=0.1.25`: then the machine gets [the kernel that came with it](../docs/replace.md#a-newer-virtax-and-the-kernel-that-comes-with-it) |
| `watch.sh` | the same as a page in your browser, with a button that divides the machine: what each client has got so far, and which machine it comes from. `watch.py --record FILE.html` makes a page of it that plays without a machine |
| `kept.sh NAME` | a server that writes a file for each thing that it is told, and then says that it is kept. While it does that `replace` refuses. Files that only the copy has written are there when that is started again, after the last client has gone: each of which somebody was told |
| `clean.sh` | takes the machines of `split.sh` and `replace.sh` away again |
| `count.py LOG…` | counts what the trials' own words come to; the logs behind our numbers are in [docs/trials](../docs/trials) |
| `cost.sh NAME` | what a packet costs that passes Cleave: nginx and 16 connections, with nothing of Cleave there, with the original behind the valve, and with its copy on the other worker; and how long each eBPF program took, ours and Virtax's. `cost.py` is the clients. On GitHub's runners: `gh workflow run trials -f kind=short -f numbers=15` |
| `long.sh NAME MINUTES` | one server, clients who come and go, and the machine divides and comes together again and again, with the command killed in every fifth round. `OF=files` (nginx), `OF=answers` (llama.cpp), or else one of ours. `WITHOUT=1`: the same clients, and nothing divides. `REPLACE=1`, with two workers and an ingress node: `cleave replace` again and again, to v1, v2 and so on, and nobody may get an older one than somebody before him. With `OF=rows` that is PostgREST with a PostgreSQL in another machine, on the other worker with `APART=1`; the command is killed at random moments, alone or with everything else of Cleave, and at the end the database is compared with what everybody was told. `INSIDE=1`: the clients are a machine of the cluster. `YOUNG=1`: no connection of the server's gets older than a second. `DIES=1`: the server and Cleave are on the other worker, and in each round that loses its power, after nobody needs the original any more. `DIES=early`: before that, and whoever loses his connection is counted. `OVER=2`: the next version comes while up to so many older copies are there still. `BADLY=1`: the three nodes hear each other badly, and now and then not at all. `EVERY=1`: killed at each of its steps in turn. `BIG=2560`: a machine with so many MiB, most of it in use, whose copy is made beside the original and moves. `comers.py` is the clients |
| `short.sh NUMBER` | every short trial there is, shared out over fourteen hosts: the part of one of them; the last one has bigger machines, and 5,000 clients. On GitHub's runners all at once: `gh workflow run trials -f kind=short`, in your fork, with `-f numbers=16,17,18,19,20` the load balancer, and with `-f virtax=0.1.28` with that release of Virtax |
| `without.sh WHAT MINUTES` | the same with PostgREST, and one of Cleave's rules is taken out of the program first: `silence`, `clock`, `look`, `port`, `way`, `end`, `restart`, `hush`, `ports`, or `nothing`. What it is good for shows in what goes wrong. `git push origin HEAD:lab-controls` does all ten at once, on a runner each |
| `draw.py WITH WITHOUT GIVEN` | the picture at the top of the [README](../README.md), from what two trials of `replace.sh` have written down |
| `silent.sh NAME` | what a neighbour hears of a copy in its first seconds, with `vx` and nothing else; the second half wants a Virtax with [our patch](../patches/README.md). `TO=1`: he is on the other worker |
| `queue.sh` | runs what is written into `~/.cleave-lab/queue`, line after line, so that the lab is never idle |
| `outside.sh MACHINE PORT` | a client that is on no network of Virtax and comes in by a public port |
| `patched.sh DIRECTORY` | puts a changed Virtax in the place of the released one, on a cluster that `up.sh` has just made. `git push origin HEAD:lab-patched` builds the one with [our patch](../patches/README.md) on a runner, does its own tests, and has Cleave try it |
| `up.sh`, `start`, `do`, `loop.sh` | the runner: Virtax for one worker, or two; the session, from here and over there |
| `servers.sh` | Virtax on two servers of their own, with a pool for both, for `TO=1`; it writes over a disk. `EDGE` and `CROWD`: a third one is the ingress node, and those from outside live on a fourth. `EDGE=here`: both are containers on the first, and the other one can lose its power. `host.sh`: such a container, here and on the runner |
