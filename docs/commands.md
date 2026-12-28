# The commands

What Cleave needs, how to install it, and what each command takes. To see it once, `./try.sh` or `./try.sh replace` is
enough ([README](../README.md#try-it)).

## What it needs

Virtax on x86-64, a machine made from a container image (`oci`, not `efi`), and on its worker room for a second machine
of the same size, for as long as the copy is there. One server is enough for everything but a move to another worker. We
have used Virtax 0.1.19 and 0.1.21 to 0.1.25, and no other. Three things that Cleave relies on are not in Virtax's
documentation, and may change: how a tap is named, the hardware address that follows from a machine's address, and the
page of memory with the counter. [What happens then](design.md#limits) differs, so try another release with `./try.sh`
first.

## Install

It is one static program: take it from the [releases](https://github.com/VuBui6667/cleave/releases), or build it. On
Ubuntu 24.04, whose packaged `cargo` is too old:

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

For a new version of Cleave replace that one file. What the old one has left in the kernel, in `/sys/fs/bpf/cleave`, is
made anew if nothing is open. If something is, nothing is changed, and the command says so.

## `cleave split`

**`cleave split MACHINE --port PORT`** divides those who are connected to that port, and `cleave drain NUMBER` ends it:
new ones go to the original, and when nobody is connected to the copy any more it is removed.

| | |
| --- | --- |
| `--to WORKER` | the copy moves there, live, and its clients come along |
| `--edge COMMAND` | with `--to`: whoever comes from outside, by a public port, gets to the copy without the original and its worker. COMMAND runs something as root on Virtax's ingress node, such as `"ssh ingress-0"`; once for each of them |
| `--take 1/3` | a third leaves, not half |
| `--peer ADDRESS:PORT` | only this client leaves, and all who come later go to the original |
| `--together` | all connections from one address stay together, now and later: for servers that know their clients from one connection to the next |
| `--finish 3` | nothing is done twice: the server first answers whoever has asked it something, and has its own answers from others, such as a database. Nobody may ask anything new meanwhile. If it is not done in 3 s nothing is divided, and the command says who waits. **It is so by itself if the server is connected to somebody when the command begins**; `--finish 0` is not to wait. It goes by who has spoken last, and so is for clients who ask one thing at a time, as with HTTP/1.1 ([why](design.md#split)) |
| `--first COMMAND`, `--then COMMAND` | what the copy does before it is given anybody, and the original once the others have left: to end what must not run twice |
| `--apart` | the server writes files, and each half may have its own from now on. Without this it is refused |

**With `--edge`** those who have come from outside go on with the copy when the original stops, or its worker does, and
new ones get in. Clients that are machines of the cluster still need both ([the limits](design.md#limits)). The command
says how many need the original no more, and how many could not be led yet; these are asked again.

```
cleave split box --port 8080 --to worker-1 --edge "ssh ingress-0"
```

COMMAND gets more words after it, and has to pass on what it reads: with Docker it is `docker exec -i ingress-0`. Cleave
puts itself there, in `/var/lib/cleave`, and `/var/lib/cleave/edge edge show` says there who is led where.

**When there is less to do again** the copy comes home, live, with those who are connected to it: `vx machine move COPY
--to worker-0`. The other server is free then, and `cleave drain` ends the copy as its clients hang up. Two machines do
not become one by that: what each half has come to know stays its own
([docs/split.md](split.md#when-there-is-less-to-do-again)).

## `cleave replace`

**`cleave replace MACHINE --port PORT --to WORKER --edge COMMAND`** starts a machine again, with something new on it if
you want that, and nobody who is connected loses his connection.

**What the copy writes is lost.** Whoever is connected when you begin goes on with a copy of what the machine was, for
as long as he likes, and the copy is thrown away when the last of them has gone. So this is for servers whose clients
may be served by either of the two: what is to be kept has to be somewhere else.

```
cleave replace box --port 8080 --to worker-1 --edge "ssh ingress-0" \
    --new "cp /srv/new/server /usr/local/bin/server" --ready "curl -fs localhost:8080/health"
```

| | |
| --- | --- |
| `--to WORKER`, `--edge COMMAND` | as with `split`: the copy goes there, and everybody comes to it without the original. Both are needed |
| `--new COMMAND` | what is done in the machine once nobody is connected to it, and before it is stopped. If whoever does it is killed it is done once more, perhaps while the first still goes on: it has to be something that may be done twice. Without this the machine only starts again |
| `--ready COMMAND` | what has to succeed in the machine, twice in a row, before anybody new is sent there. That somebody listens on the ports is asked for in any case |
| `--within SECONDS` | how long the command waits for that, 60 if you do not say it |
| `--finish 3` | as with `split`, and by itself if the server is connected to somebody: nobody is in the middle of a request when the machine is copied, or nothing is changed. `--finish 0` is not to wait |
| `--apart` | the server writes files, and what the copy writes there may be lost. Without this it is refused |

- **Whoever comes meanwhile is the copy's**, from before the original is stopped until it serves again. Then new ones go
  to the original, and only to it. If it stops serving later they go to the copy again, as long as that is there.
- **If the new version does not come up** the command says so and ends with an error, and everybody goes on with the
  copy: those who were there, and whoever comes. Put it right in the machine, or say the same command again with another
  `--new`. Nothing is taken back on the machine's disk.
- **If somebody does not come to the copy without the original**, within a minute, the original is not stopped. The
  command names him. Say it again when he has gone, or give it up with `cleave drain`.
- **Clients that are machines of the cluster** are refused before anything is changed, and named: they do not pass the
  ingress node, and would hear nothing more once the original stops. If one comes later the original is not stopped
  either before it has gone.
- **The copy goes by itself** when nobody is connected to it any more, and the original has served for a minute without
  a break. `cleave drain NUMBER --within 600` does not wait longer than ten minutes for them.

The command may be killed at any time. Whoever stays with a split goes on with it, and `cleave settle` says how far it
is.

## `cleave off`, `cleave part`

**`cleave off MACHINE SERVICE...`** runs on any x86-64 Linux where `vx` works. The services are those of a compose
project, or containers by name, and leave together. `--to WORKER` then moves the copy there, live. The machine needs
Docker with cgroup v2. **`cleave part MACHINE`** ends the tunnel that is left between the two. It refuses to as long as
a connection is open through it, unless you add `--cut`.

## `cleave lift`

**`cleave lift MACHINE --app NAME`** takes all sessions that have this `application_name`, by one decision, or `--pid
98,99` those of these backends. They have to be in a `READ ONLY` transaction, over TCP and IPv4, on PostgreSQL 14 or
later. Anything else is refused before anything is changed. When the transaction ends, the session ends too. For this
`lift` overwrites one function in the memory of that one PostgreSQL process, in the copy ([why](design.md#lift)). Lift a
`pg_dump -j` before you send the `ALTER TABLE`, not after: such a dump ends with an error when it comes to a table that
somebody waits for.

## `cleave settle`, `cleave show`

**`cleave settle`** finishes or undoes what is left if a command was killed together with its second process. **`cleave
show`** says who owns which connection.

## More to look at, in a cluster of your own

For these `cleave` has to be installed, and they need what [`try.sh`](../README.md#try-it) needs:

```
lab/split.sh first shells                  # eight people at work over SSH, and the machine divides; TO=1: across two workers
lab/clean.sh                               # takes these machines away again
lab/world.sh && lab/lift.sh first          # a pg_dump leaves its database
lab/clean.sh
lab/town.sh && LAST=60 lab/off.sh first    # wherever vx works: a database leaves its app
lab/live.sh on-air                         # and a server for live video, on air
lab/clean.sh
```

The scripts give their machines a label, by which `clean.sh` finds them, and touch no others. Each trial ends with a
line such as `first: OK`. The first one with new machines is the slowest, because Virtax then saves all of their memory.
