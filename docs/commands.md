# The commands

What Cleave needs, how to install it, and what each command takes. To see it once, `./try.sh` is enough
([README](../README.md#try-it)).

## What it needs

Virtax on x86-64, a machine made from a container image (`oci`, not `efi`), and on its worker room for a second machine
of the same size, for as long as the copy is there. One server is enough for everything but a move to another worker. We
have used Virtax 0.1.19, 0.1.21 to 0.1.25, 0.1.27, 0.1.28 and 0.1.30, and no other. Four things that Cleave relies on
are not in Virtax's documentation, and may change: how a tap is named, the hardware address that follows from a
machine's address, and what two parts of Virtax's program on an ingress node are called. [What happens
then](design.md#limits) differs, so try another release with `./try.sh` first.

`split` and `replace` put small eBPF programs on the network card inside the machine as well, so the kernel there has to
take them. The one that Virtax starts machines with does. If one does not, the command says so, and changes nothing.

## Install

It is one static program: take it from the [releases](https://github.com/VuBui6667/cleave/releases), or build it. On
Ubuntu 24.04, whose packaged `cargo` is too old:

```
sudo apt-get install clang libbpf-dev rustup && rustup default stable
cargo build --release
sudo install target/x86_64-unknown-linux-musl/release/cleave /usr/local/bin/
```

It works through `vx`, Virtax's own command. That has to be of the same release as your cluster, and to know where the
cluster is: signed in, or with `VIRTAX_API` and `VIRTAX_API_KEY`. It runs on the machine's worker as root, because it
works on the taps. Root does not have your sign-in, so pass it on:

```
export VIRTAX_API=ADDRESS VIRTAX_API_KEY=KEY CLEAVE_VX="$(command -v vx)"
sudo --preserve-env=VIRTAX_API,VIRTAX_API_KEY,CLEAVE_VX cleave split box --port 8080 --to worker-1
```

For a new version of Cleave replace that one file. What the old one has left in the kernel, in `/sys/fs/bpf/cleave`, is
made anew if nothing is open. If something is, nothing is changed, and the command says so.

## `cleave replace`

**`cleave replace MACHINE --port PORT --to WORKER --edge COMMAND`** starts a machine again, with something new on it if
you want that, and nobody who is connected loses his connection.

**What the server has with other machines of the cluster goes along**, as it is: a database that it is connected to,
with a transaction that is open just then, and clients that are machines of the cluster. Nothing is done twice there,
because the original says nothing any more until it has started again
([why](design.md#what-the-server-has-with-other-machines-goes-along)).

**What the copy writes stays with the copy.** Whoever is connected when you begin goes on with a copy of what the
machine was, for as long as he likes, and what is written to the disk there the original never gets. So this is for
servers whose data is somewhere else, and one that is seen writing files is refused (`--apart`). If there is something
all the same when the last of them has gone, such as an upload, the copy is not removed: it is switched off and kept
with its disks. `cleave drain` and `cleave settle` say which one that is and name the files, and so does the next
`replace` of this machine. After `vx machine start COPY` you can look at them, and `vx machine remove COPY --disks all`
ends it. What is in `/tmp`, `/run`, `/var/log` and `/var/cache`, and the bytecode that Python keeps in `__pycache__`,
does not count, and that something was deleted is not seen. A copy that does not run any more by then, whoever has
switched it off and why ever it has ended, cannot be asked, and is removed with its disks.

```
cleave replace box --port 8080 --to worker-1 --edge "ssh ingress-0" \
    --new "cp /srv/new/server /usr/local/bin/server" --ready "curl -fs localhost:8080/health"
```

| | |
| --- | --- |
| `--to WORKER`, `--edge COMMAND` | as with `split`: the copy goes there, and everybody comes to it without the original. Both are needed |
| `--worker COMMAND` | what runs something as root on another worker, such as `"ssh worker-1"`; once for each that has machines which are connected to this one. They are led to the copy there. If one is missing the command says which, and changes nothing |
| `--new COMMAND` | what is done in the machine once nobody is connected to it, and before it is stopped. The original starts afresh before that, so that nothing is under way in it any more. If whoever does it is killed it is done once more, perhaps while the first still goes on: it has to be something that may be done twice. Without this the machine only starts again |
| `--ready COMMAND` | what has to succeed in the machine, twice in a row, before anybody new is sent there. That somebody listens on the ports is asked for in any case |
| `--within SECONDS` | how long the command waits for that, 60 if you do not say it |
| `--finish 3` | as with `split`: nobody is in the middle of a request when the machine is copied, or nothing is changed. It is so by itself only if the server is connected to somebody outside the cluster, for that does not go along. `--finish 0` is not to wait |
| `--patience SECONDS` | how long everybody is held at most, 10 if you do not say it. After that they go on with the original, and nothing has changed. If all of Cleave is killed while they are held the kernel does that a second later. A load balancer that gives its servers up sooner than that [wants less](replace.md#the-balancer-itself). More than 25 is of no use: whoever waits at the edge waits for 30 s |
| `--apart` | the server writes files, and what the copy writes may be lost: it is removed in any case. Without this such a server is refused |
| `--without PORT` | whoever is connected by this other port of the machine may be cut off; several with commas |

- **Whoever is connected by a port that you have not named** would be cut off when the original stops. So nothing is
  changed, and the command names him and his port: say `--port 8080,22` for him to go along, or `--without 22`. It looks
  again just before everybody is held, and before the original is stopped.
- **Whoever comes meanwhile is the copy's**, from before the original is stopped until it serves again. Then new ones go
  to the original, and only to it. If it stops serving later they go to the copy again, as long as that is there.
- **If the new version does not come up** the command says so and ends with an error, and everybody goes on with the
  copy: those who were there, and whoever comes. Put it right in the machine, or say the same command again with another
  `--new`. Nothing is taken back on the machine's disk.
- **If somebody does not come to the copy without the original**, within a minute, the original is not stopped. The
  command names him. Say it again when he has gone, or give it up with `cleave drain`.
- **The copy goes by itself** when nobody is connected to it any more, and the original has served for a minute without
  a break. `cleave drain NUMBER --within 600` does not wait longer than ten minutes for them. From `drain` on whoever
  comes goes to the original, also if that does not serve yet: so say it once the new version is there.

- **It can be done again while some are still with a copy.** They stay there, with the version by which they have come,
  and the next ones get a copy of their own. Whoever comes gets what is newest: the original if it serves, or the copy
  that was made last, and never an older one. The command names the cuts whose copies are there still.

The command may be killed at any time. Whoever stays with a split goes on with it, and `cleave settle` says how far it
is.

## `cleave split`

**`cleave split MACHINE --port PORT`** divides those who are connected to that port, and `cleave drain NUMBER` ends it:
new ones go to the original, and when nobody is connected to the copy any more it is removed.

| | |
| --- | --- |
| `--to WORKER` | the copy moves to that worker, live, as soon as it has its clients |
| `--there` | with `--to`: the copy is made on that worker, as `replace` does it, for when there is no room beside the original. It takes some ten seconds to make that ready, and clients who stay for less are gone by then. It is made beside the original if there is no room there either, if the machine has more than 2 GiB of memory, if it has more than 1 and a copy that is tried beforehand begins too late there, or if Virtax is older than 0.1.28 |
| `--edge COMMAND` | with `--to`: whoever comes from outside, by a public port, gets to the copy without the original and its worker. COMMAND runs something as root on Virtax's ingress node, such as `"ssh ingress-0"`; once for each of them |
| `--take 1/3` | a third leaves, not half |
| `--peer ADDRESS:PORT` | only this client leaves, and all who come later go to the original |
| `--together` | all connections from one address stay together, now and later: for servers that know their clients from one connection to the next |
| `--finish 3` | nothing is done twice: the server first answers whoever has asked it something, and has its own answers from others, such as a database. Nobody may ask anything new meanwhile. If it is not done in 3 s nothing is divided, and the command says who waits. **It is so by itself if the server is connected to somebody when the command begins**; `--finish 0` is not to wait. It goes by who has spoken last, and so is for clients who ask one thing at a time, as with HTTP/1.1 ([why](design.md#split)) |
| `--first COMMAND`, `--then COMMAND` | what the copy does before it is given anybody, and the original once the others have left: to end what must not run twice |
| `--apart` | the server writes files, and each half may have its own from now on. What the copy writes may be lost then. Without this such a server is refused |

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

## `cleave settle`, `cleave show`

**`cleave settle`** finishes or undoes what is left if a command was killed together with its second process. **`cleave
show`** says who owns which connection.

If the worker itself loses its power nothing of Cleave runs there when it is back, and the journal waits for `cleave
settle`. This has systemd say it, as `/etc/systemd/system/cleave.service`, with the three variables from above in
`/root/cleave-env`:

```ini
[Unit]
Description=Cleave goes on with what it was doing when this worker stopped
After=network-online.target virtax-worker.service
Wants=network-online.target
StartLimitIntervalSec=0

[Service]
Type=oneshot
EnvironmentFile=/root/cleave-env
ExecStart=/usr/local/bin/cleave settle
Restart=on-failure
RestartSec=2
# Whoever stays with it goes on when the command has ended.
KillMode=process
RemainAfterExit=yes

[Install]
WantedBy=multi-user.target
```

## More to look at, in a cluster of your own

For these `cleave` has to be installed, and they need what [`try.sh`](../README.md#try-it) needs:

```
lab/split.sh first shells                  # eight people at work over SSH, and the machine divides; TO=1: across two workers
lab/clean.sh                               # takes these machines away again
```

The scripts give their machines a label, by which `clean.sh` finds them, and touch no others. Each trial ends with a
line such as `first: OK`. The first one with new machines is the slowest, because Virtax then saves all of their memory.
