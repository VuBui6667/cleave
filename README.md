# Cleave

[Virtax](https://virtax.dev) copies a running machine in a fraction of a second, with its memory and all its processes.
The copy remembers the open connections too, but cannot use them: it has an address of its own, and whoever was talking
to the original [keeps talking to the original](https://docs.virtax.dev/build/fork#watch-out-for).

**Cleave hands an open TCP connection, and the program behind it, to the copy.** The program goes on there at the byte
where it was, and the original machine keeps all its other connections. Whoever is at the other end notices a pause of
one to three seconds, and does not have to connect again. Client, server and Virtax are the usual builds, and nothing
has to be prepared in them.

- **`cleave lift`** takes a client's session out of a PostgreSQL server, or all of its sessions, as long as they only
  read: a backup that is hours from its end, say, also a `pg_dump -j` with its many connections. The locks that they
  held are free then, and whoever waited for them goes on.
- **`cleave off`** takes whole Docker containers out of a machine, with all the connections that they have open: a
  database that needs a machine of its own, say, or a server for live video in the middle of a broadcast.

An entry for the Virtax Holiday Hackathon 2026.

## Example: a server leaves while it is on air

A shop sells on a live stream. The server that the video goes through runs in the shop's machine, beside its database,
and now so many watch that it needs a machine of its own. But all that it knows is in its memory: who is on air, who
watches, the last seconds of the video. There is no replica that could take over. It could be started anew somewhere
else, and that throws everybody out, in the middle of the sale.

```
$ cleave off shop live --to worker-0
   0.127 s  live may leave; 3 containers stay
   4.222 s  ready, after 2 copies beforehand
   4.782 s  everything stands still
   5.590 s  the rest goes on, and the copy mch_1e91516ef43610a4d79b is made
   5.944 s  what left runs in the copy; it was away for 1189 ms
  17.097 s  each half keeps paused placeholders for the other's containers
  18.421 s  shop-live is a machine of its own: mch_1e91516ef43610a4d79b
            A tunnel joins the two for what is open between them, until one of them
            starts again or you say `cleave part shop`. Then new connections are led
            from one to the other, and shop-live speaks to the outside by itself, once
            it may: vx machine egress mch_1e91516ef43610a4d79b eth0 --all
  36.447 s  it runs on worker-0
```

The server runs in another machine now, on the other worker. Whoever was on air is still on air, by the same connection,
and nobody who watched had to connect again. The shop took 2,801 orders in that minute, and all are there. For
comparison the second half of the same video was sent once more, so there are fewer pictures in it, and this time the
server was started anew. Everybody came again without being asked, as usual programs do. How soon they try is up to
them. Here whoever is on air did so after two seconds, which is what OBS does, and the viewers after one:

| | Moved by Cleave | Started anew |
| --- | --- | --- |
| Whoever is on air | sends on, by the same connection | is thrown out, and connects again |
| A viewer by RTMP, picture by picture | gets all 1,400 pictures, at most 2.5 s late | misses 83 of 550 |
| A viewer by HLS, as in a browser | gets all pictures | misses 100 of 600, four seconds |
| A usual player, by HLS | stands still for 0.11 s at most | stands still for 1.25 s |

![How late each half second of the video came to a viewer: when the server moved all of it came, and when it was started anew 83 pictures never did](docs/live.png)

Until the broadcast is over the packets go by way of the shop's machine. Then `cleave part` ends that too, and each of
the two machines can be started anew without the other.

The server is nginx with its RTMP module, and the player is mpv. A test video stands in for the camera, and programs for
those who watch and buy. Both workers of this lab are on one computer. We did this in 22 broadcasts, and in 20 of them
nobody missed anything. In twelve of the 22 the new machine moved on to the other worker, as here, and in two of these
twelve a viewer missed 24 and 57 pictures during that move. Starting the server anew cost a viewer 26 to 85 pictures, in
22 trials, and 36 in the middle one. How all this was tried, and when it is not worth it, is in
[docs/off.md](docs/off.md#a-live-stream).

## How it works

Once the machine is copied, two programs believe that the connection is theirs, and TCP can have only one of them. So
Cleave keeps both silent while Virtax makes the copy, decides once who goes on, and leads the packets there.

```
client ──── tap of the original ──[valve]── original     goes on with all its other connections
                                     │
            tap of the copy ─────[fence]── copy          goes on with this one
```

**`lift`** works on the *worker*, the host that the machine runs on. A machine's *tap* is the host's end of its network
card. Cleave puts three small [eBPF programs](bpf/valve.bpf.c) there, ahead of Virtax's own. Two of them are the valve,
which lets the packets of a connection pass, drops them, or leads them to the copy. The third is the fence, which lets
the copy speak on no other connection than the one that it was given. They all look up in one table who owns a
connection: the original, nobody, or the copy. `lift` writes *nobody*, has Virtax save the machine and start the copy,
and then writes *the copy*. That one write is the decision. It has happened or it has not, and it outlives the command.
The copy is thrown away in the end, so nothing may be written there: in the memory of that one PostgreSQL process, in
the copy only, `lift` overwrites the function that begins a transaction, so that the session ends with the one it is in.

**`off`** cannot decide at the tap, because most connections of a container have both ends inside the machine and never
get there. So it starts a small program in the machine, which freezes all the containers. Then Virtax copies the
machine, and that program is there twice, at first the same in every bit. The one in the copy asks for the containers
that are to leave. The one in the original decides, once, by writing one block to its disk; if nobody asks within ten
seconds, it keeps them. The one in the copy never decides. It knows that it is the copy by a counter, which Virtax
raises in a copy's memory before the first instruction runs there. In the end a tunnel (VXLAN) between the two machines
takes the place of the virtual cable to the containers that have left. It is there for what is open. When one of the
machines starts again, or when you say `cleave part`, it goes, and new connections are led over by two small programs
that Docker keeps running: the app still finds its database by the old name, and no file has to be edited.

TCP sends again what was not acknowledged, so the pause loses nothing. Each command also starts a second process, which
only waits. If the command dies on the way, that process reads what was decided, and finishes or undoes the rest.

**What it uses of Virtax**: points, which are snapshots of a machine with its memory; copies of disks; machines that are
started from a point; networks, egress rules and live moves. All of this goes through `vx`, Virtax's own command. Only
the eBPF programs of `lift` go where Virtax has no way in for others yet: beside its own, on the taps, with no change to
them. Such integration points are on [its roadmap](https://github.com/boxd-sh/virtax#what-we-are-working-on-next).

All of it, and why there are never two that go on: [docs/design.md](docs/design.md).

## Example: a backup leaves with `cleave lift`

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

The backup went on in a copy of the machine, on the connection that it had. What it wrote is the same as what a second
dump of the same snapshot wrote, which nobody had disturbed: both have the checksum `a7f81a5b94fcd1d5dfee4b83fbf72819`,
without the one line that sets a sequence, because a sequence belongs to no snapshot. When the client hangs up, the copy
is removed.

![Some seconds after the command: the shop takes orders again, and the backup's connection leads to the copy](docs/lift.png)

## Example: a database leaves with `cleave off`

An app that transfers money, its database and a report run on one machine, in one Docker Compose project. The database
needs more room, and is to go to another worker.

```
$ cleave off shop db
   0.117 s  db may leave; 2 containers stay
   5.887 s  ready, after 2 copies beforehand
   6.306 s  everything stands still
   7.045 s  the rest goes on, and the copy mch_ebe43e6204a4bf0af36a is made
   7.203 s  what left runs in the copy; it was away for 930 ms
  27.269 s  each half keeps paused placeholders for the other's containers
  28.573 s  shop-db is a machine of its own: mch_ebe43e6204a4bf0af36a
            A tunnel joins the two for what is open between them, until one of them
            starts again or you say `cleave part shop`. Then new connections are led
            from one to the other, and shop-db speaks to the outside by itself, once it
            may: vx machine egress mch_ebe43e6204a4bf0af36a eth0 --all
$ vx machine move mch_ebe43e6204a4bf0af36a --to worker-0 --wait
The machine mch_ebe43e6204a4bf0af36a is on worker-0.
```

The database is a machine of its own now, and on the other worker. The app still has the four connections that it had
opened, to the same backends. Not one of its 5,952 transfers of money was lost or booked twice. In the run that the
picture shows there was a client from outside as well, which had come in by the published port, and it kept its
connection too.

The *copies beforehand* are made while everything runs, so that little is left to save when it stands still. The
*placeholders* are paused containers: Docker finds the others by name only as long as a container of that name is there.

When nothing is open any more that you want to keep, the two can part. A restart of either machine does the same.

```
$ cleave part shop
Error: shop-db still has connections open through the tunnel, with shop-report-1 (1).
       `cleave part shop --cut` ends them
$ cleave part shop --cut
   5.727 s  shop and shop-db have parted
```

![The database runs on the other worker, and what the app and the client outside have open leads there](docs/off.png)

## What is new here

The idea is not. A [patent of VMware's][vmware], filed in 2009, copies a running machine, ends some programs in the one
and the others in the other, and has a router lead each open TCP connection to the machine whose program it belongs to.
[Another one][ericsson], filed in 2010, and a [thesis][] of 2014 split machines too; in the thesis what was open is
lost, or a proxy opens it again. Machines have been forked to get more of them ([SnowFlock][], 2009). A connection has
been handed to another process that was written for it ([Migratory TCP][], [Prism][]), to a replica of a program that
was ported to it ([Split/Merge][]), or along with a whole container ([CRIU][], and [Paguro][] for Kubernetes) or a whole
machine (every live move).

What we have found nowhere, and what most of the work here went into:

- **One that works, and that you can read and run.** We know of no program that does what the first patent describes.
  The programs at both ends are the usual ones, with no proxy in front, nothing linked in and no driver that connects
  again. The trials use `pg_dump`, `psql`, `pgbench`, PostgreSQL and Redis out of their images, and nginx, `ffmpeg` and
  mpv out of their packages.
- **It may die at any point.** At the moment of the copy both halves are the same in every bit, and still they agree on
  who is who, even if the command that made the copy is dead by then. The patents do not say what happens if something
  fails midway. The rules are one small function, and a test takes it through every state that it can reach, with
  messages lost, late and doubled, and with each side dying at any point.
- **Connections that never leave the machine**, such as those between an app and its database, go on when only one of
  the two leaves. No router outside gets to see them.
- **One session out of a server**, while the others stay: `lift`.

Who did what, and how far it went: [docs/design.md](docs/design.md#earlier-work).

[SnowFlock]: https://doi.org/10.1145/1519065.1519067
[vmware]: https://patents.google.com/patent/US9817695B2/en
[ericsson]: https://patents.google.com/patent/US20130212281A1/en
[thesis]: https://wcl.cs.rpi.edu/theses/jonathangoldszmidt-master.pdf
[Migratory TCP]: https://doi.org/10.1109/ICDCS.2002.1022294
[Prism]: https://www.usenix.org/conference/nsdi21/presentation/hayakawa
[Split/Merge]: https://www.usenix.org/conference/nsdi13/technical-sessions/presentation/rajagopalan
[CRIU]: https://criu.org/TCP_connection
[Paguro]: https://www.picillo.de/en/blog/kubernetes-pod-live-migration/

## Why not another way?

| Instead | It is better when | It does not help when |
| --- | --- | --- |
| End the backup, or give up the `ALTER` | little is lost by that | hours are, and the fix cannot wait |
| Set a `lock_timeout`, and try again and again | whoever reads is done soon | they read for hours, and no try gets through |
| Dump a replica or a fork, or back up the files | it is for the next backup | this one is running already |
| `vx machine resize` | the worker has room for good | the two have to get away from each other; `off` needs room for a second machine too, but only until the copy has moved |
| Replicate, and switch over | it is a database, and its clients connect again well | the state is only in memory, or a statement runs for hours |
| A proxy that lets the clients wait, such as PgBouncer | it has always been there, and transactions are short | a client is in the middle of a long one |
| Move the container with CRIU | all of it may go, its kernel has CRIU, and somebody prepares the network and the files | one client of a server has to go, and the others stay; or the machine is made from an image: Virtax's kernel for those has no CRIU on x86-64 |

Cleave is at its best with a long read that would have to begin again from the start, and with a service that has its
state in memory only: a server for live video, say, or a Redis that writes nothing to disk.

CRIU comes closest, so we had it move the same broadcast and the same database on the same Virtax. It is as fast for the
broadcast, sends 16 MB at most where Cleave copies a machine, and the service is on the other computer at once, while
Cleave's copy moves there afterwards, with one more short silence. The database, with 571 MB of files, was away for 3.1
s at least with CRIU and `rsync`, and for 1.5 s at most with Cleave. On a disk that can be handed from one machine to
the other CRIU would not have to copy the files. If whoever moves the service stops halfway, CRIU leaves it running
nowhere until somebody comes, and Cleave's halves come to a decision by themselves. When to take which, and how we tried
it: [docs/criu.md](docs/criu.md).

## Run it

**What it needs**: Virtax on x86-64, a machine made from a container image (`oci`, not `efi`), and on its worker room
for a second machine of the same size, for as long as the copy is there. One server is enough for everything but a move
to another worker. We have used Virtax 0.1.19 and 0.1.21, the newest on 26 December, and no other. Two things that
Cleave relies on are not in Virtax's documentation, and may change: how a tap is named, and the page of memory with the
counter. If they do, [nothing goes wrong, but less works](docs/design.md#limits).

It is one static program. To build it on Ubuntu 24.04, whose packaged `cargo` is too old:

```
sudo apt-get install clang libbpf-dev rustup && rustup default stable
cargo build --release
sudo install target/x86_64-unknown-linux-musl/release/cleave /usr/local/bin/
```

It works through `vx`, Virtax's own command. That has to be of the same release as your cluster, and to know where the
cluster is: signed in, or with `VIRTAX_API` and `VIRTAX_API_KEY`.

**`cleave lift MACHINE --app NAME`** runs on the machine's worker, as root, because it works on the tap. NAME is the
`application_name`, which for a `pg_dump` is `pg_dump`. All sessions that have it leave together, by one decision, or
none does; `--pid 98,99` takes these, by the process ids of their backends. `vx` has to be on the worker too. Root does
not have your sign-in, so pass it on:

```
export VIRTAX_API=ADDRESS VIRTAX_API_KEY=KEY CLEAVE_VX="$(command -v vx)"
sudo --preserve-env=VIRTAX_API,VIRTAX_API_KEY,CLEAVE_VX cleave lift db --app pg_dump
```

The session has to be on a PostgreSQL server, 14 or later, in a `READ ONLY` transaction, over TCP and IPv4, such as that
of a `pg_dump`. Anything else is refused before anything is changed, and so is a part of a `pg_dump -j`, whose sessions
rely on the locks of the first one. Lift a `pg_dump -j` before you send the `ALTER TABLE`, not after, because such a
dump ends with an error when it comes to a table that somebody waits for. When the transaction ends, the session ends
too, and a client that wants more has to connect again. For this `lift` overwrites one function in the memory of that
one PostgreSQL process, in the copy: otherwise it could begin another transaction there, and write what would be lost
([more](docs/design.md#lift)). The machine needs `sh` and `psql`, which every image of PostgreSQL has.

**`cleave off MACHINE SERVICE...`** runs on any x86-64 Linux where `vx` works. The services are those of a compose
project, or containers by name, and leave together. `--to WORKER` then moves the copy there, live. The machine needs
Docker with cgroup v2.

**`cleave part MACHINE`** ends the tunnel that an `off` has left between two machines, and names either of them. It
refuses to as long as a connection is open through it, unless you add `--cut`. Whoever has come to the new machine by
its own address stays connected, and does not notice. A public port of Virtax that led to the old machine can lead
straight to the new one from then on: `vx port route PORT --to MACHINE:eth0:5432`.

If a command is killed together with its second process, **`cleave settle`** does by hand what that process would have
done, for a `lift` as root. The two halves of an `off` come to their decision without it. A client whose connection
`lift` was just holding waits until you run it.

### See both happen

On a cluster of your own, with everything that was sent compared at the end. The scripts make machines for themselves,
with a label by which `clean.sh` finds them, and touch no others. They need `vx`, `cleave`, `jq` and `bc`, `live.sh`
also `python3`, and of the worker 30 GiB of disk to spare and 4.5 GiB of memory (2.5 with `MEMORY=1G lab/town.sh`).

```
lab/world.sh && lab/lift.sh first          # on the worker: a pg_dump leaves its database
lab/clean.sh                               # takes these machines away again
lab/town.sh && LAST=60 lab/off.sh first    # wherever vx works: a database leaves its app
lab/live.sh on-air                         # and a server for live video, on air
lab/clean.sh
```

All of it takes some seven minutes. Each trial ends with a line such as `first: OK`, which also says how long everybody
had to wait. `BAD` says that something was wrong, and the lines before it say what. The first trial with new machines is
the slowest, because Virtax then saves all of their memory.

**No Virtax at hand?** Fork this repository, turn Actions on in the fork, and clone it. `lab/start` then installs Virtax
on a runner of GitHub Actions, with one worker or two, in four to eight minutes: [lab/README.md](lab/README.md).

## What has been tried

On Virtax 0.1.19, in labs on GitHub's runners: two processors, nested KVM, and either one server with everything on it
or two workers, which share one computer there. The clients were busy all the while. At the end of each trial the dump
or the stream was compared byte for byte, and the money was counted. These are the trials of 25 and 26 December 2026,
after three reviews had found a dozen faults, which were mended first. Between the two days three more reviews found
another eight. [docs/trials](docs/trials) has the log of every trial, with five more faults that they showed, and
`lab/count.py` counts.

- **`lift`, 121 times**: 66 dumps, each against an undisturbed one of the same snapshot, and 55 long answers to a
  `psql`, each handed over at a random moment. The connection was held for 0.8 s as a rule, and for 1.5 s at most, and
  every client got every byte. In one trial we stopped the copy after the hand-over, to see that `pg_dump` does not wait
  for ever: it ended with an error after 3.1 s.
- **`lift` with a whole `pg_dump -j`, 26 times**, with three, four or seven sessions that left together. Their
  connections were held for 1.2 to 1.8 s. 24 times all files were those of an undisturbed dump. Twice the dump was
  faster than Cleave and came to the table that the `ALTER TABLE` was waiting for. There it ended with an error, as it
  does without Cleave, and Cleave left everything as it was.
- **`off`, 133 times**, with an app that transfers money and, mostly, a report and a client from outside. The service
  was away for one second as a rule, for 1.6 s at most, and for half a second in the last lab, whose computer was
  faster. No connection broke, and of more than 340,000 transfers none was lost or booked twice. Three times the small
  lab had no memory left for the copy: Cleave gave up, and everything went on where it was. In one trial an empty second
  database came up beside the real one, for the reason that the first limit below gives, and in two the machines could
  not part, which is mended. In eight the script had expected something else.
- **`off` in the middle of a broadcast, 25 times**, as in the example above. In the first one the video did not get
  through to the copy any more, and in another one Cleave gave up without need, and everything went on where it was;
  both are mended. Our script spoilt the second. In the other 22 nobody lost a connection, and in 20 of them every
  picture came. Twice the lab's small host did not keep up while the new machine moved to the other worker: a viewer who
  fell behind missed 24 and 57 pictures, and the player stood still for 1.4 and 6.9 s.
- **In 52 of the 133 the two machines then parted**: 39 times by `cleave part`, and 13 times because a machine or a
  container was started anew. So they did after 19 broadcasts. The app found the database by its old name each time, no
  container ran twice, and nothing was left of the tunnel.
- **In 93 of all these trials the command was killed**, at every step there is, and in 23 of them the second process as
  well; there the script ran `cleave settle` some seconds later. The connection or the service always ended up in one
  place, and of what Cleave makes in a cluster for a hand-over nothing was left. Only when both were killed before the
  decision did anybody wait longer: a dump for 6 or 7 s, until `cleave settle`, and the app for 10 s, after which the
  original keeps what nobody has asked for.
- **On Virtax 0.1.21**, which came out on 25 December, 15 trials more, which are in none of the numbers above. All were
  right: five long answers and two dumps by `lift`, a whole `pg_dump -j`, and seven times `off`, two of them in the
  middle of a broadcast, where no picture was missed. Three times the command was killed. The pauses stayed within what
  is said above.
- **Without Virtax** a test takes the rules of the two halves through all 1,533 states that they can get into, and finds
  five mistakes planted in them. Another hands over 500 real TCP connections at random moments, and every byte arrives
  once. Both commands go from beginning to end with a real PostgreSQL and a real Docker, and are killed at every step.

What each trial compares, what went wrong and what was not tried: [docs/lift.md](docs/lift.md),
[docs/off.md](docs/off.md). What we learned about Virtax on the way: [docs/found.md](docs/found.md).

## What it does not do

Two things to know before you use `off`:

- **Update a service in the machine where it lives now, and by its name**: `docker compose up -d db`. Compose finds
  everything running in both machines, because a small program of Cleave's stands in for each container that lives in
  the other one. But `docker compose down`, or a new image, throws that stand-in away, and the next `up` makes the
  container anew. For one with a named volume that fails, with an error, because Cleave has renamed the data there. One
  without would run a second time.
- **What runs in the machine outside of containers runs on in both.** The copy cannot reach the outside, but it can
  reach the other machines on its Virtax network. A job that writes to one of them then writes twice: stop it before you
  run `off`. In the new machine such programs stay cut off from the outside until you open the way, with `vx machine
  egress ID eth0 --all`. Its containers go out through the old machine, but once the two have parted they need that too.

And then:

- `lift` never lets a session go that may write to the database: what it writes would be lost with the copy. A file that
  the server begins to write only after the hand-over, with `COPY … TO`, is lost with it too.
- After a `lift` the original has to stay on its worker until the client has hung up. If the copy dies before that, the
  client gets an error, and has to begin again.
- When two machines part, what is open between them ends, as after any restart: that is why `cleave part` asks first.
  They still need each other after that: whoever comes by the old name or address is led over by way of the old machine.
  From then on only TCP is led over, and the server sees the address of Cleave's program instead of its client's.
- IPv4 only, one network card, and for `off` one Docker network and no volume shared with those that stay.
- The first time that a machine is copied Virtax saves all of its memory. Everything goes on meanwhile, but the command
  has to wait: from 5 to 31 s in our lab, with 1 or 2 GiB. A capture made beforehand saves most of this.
- It has not been tried on real servers yet, nor with a database that fills its memory.

The whole list is in [docs/design.md](docs/design.md#limits).

## Tests

```
cargo test --release         # the rules of the two halves, through every state they can reach
sudo tests/halves.sh         # two halves in network namespaces: moving, giving up, dying
sudo tests/valve.py 500      # 500 real TCP connections, each handed over at a random moment
sudo tests/backend.sh        # what lift asks of a PostgreSQL backend, with a real server
sudo tests/lift.sh           # all of lift with a real PostgreSQL, killed at every step
sudo tests/off.sh            # all of off with a real Docker, killed at every step
sudo tests/broken.py         # would they notice a mistake? Takes hours
```

They need no Virtax, only Linux 6.6 or later on x86-64, and root for all but the first. On Ubuntu 24.04 they need `sudo
apt-get install iproute2 psmisc python3 postgresql jq nftables busybox-static`, and Docker with compose. In `lift.sh`
and `off.sh`, network namespaces stand in for the machines, and a script that answers like `vx` stands in for Virtax.
What only a copy of memory can show is tried in `lab/`.

`broken.py` makes 237 small mistakes in the program, one at a time, and runs the tests until one of them fails.
[tests/broken.patch](tests/broken.patch) has them all, and says which test noticed. 230 were noticed. Of the other seven
it says why not: six change nothing that anybody could see for long, and one matters only when memory runs out.

[![test](https://github.com/VuBui6667/cleave/actions/workflows/test.yml/badge.svg)](https://github.com/VuBui6667/cleave/actions/workflows/test.yml)

## What was made during the hackathon

All of it, from the first commit on 24 December 2026. `exp1/` is where it began: the same idea with plain QEMU, before
there was a lab with Virtax. Libraries by others: aya (eBPF), clap, anyhow, serde, object, libc.

Apache-2.0, except the eBPF programs in `bpf/` and `exp1/`, which are GPL-2.0-only.
