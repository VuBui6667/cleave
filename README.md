# Cleave

[Virtax](https://virtax.dev) copies a running machine in a fraction of a second, with its memory and all its processes.
What does not come along is its connections: every open one stays with the original.

**Cleave hands an open connection, and the program behind it, to the copy.** The program goes on there at the byte where
it was. Whoever is at the other end notices a pause of a second or two, and nothing else: no reconnect, no change to the
client, to the server or to Virtax.

An entry for the Virtax Holiday Hackathon 2026.

## A backup leaves: `cleave lift`

A backup is hours from its end and holds a lock. Tonight's fix, one `ALTER TABLE`, waits for that lock, and every query
on the table waits behind the fix. The shop is down, and the choice is between the backup and the fix.

```
$ cleave lift db --app pg_dump
   0.202 s  backend 103, 10.64.0.5:5432=10.64.0.6:38586: read only, and may leave
   1.033 s  ready to hold
   1.033 s  held: nobody speaks on the connection
   1.763 s  given to the copy mch_4a0f94015aeb3aec2a70, held for 729 ms
   2.464 s  ended at the original: its locks are free
  45.616 s  the client has hung up
  47.694 s  the copy is removed
```

The backup went on in a copy of the machine, on the connection that it had. Its file is the same, byte for byte, as that
of a twin taken from the same snapshot. When the client hangs up, the copy is removed.

![Some seconds after the command: the shop takes orders again, and the backup's connection leads to the copy](docs/lift.png)

## A database leaves: `cleave off`

An app, its database and a report run on one machine, in one Docker Compose project. The database has outgrown it.

```
$ cleave off host db
   0.106 s  db may leave; 2 containers stay
   5.834 s  ready, after 2 copies beforehand
   6.224 s  everything stands still
   6.683 s  the rest goes on, and the copy mch_b7352f1280f40e8b5956 is made
   7.015 s  what left runs in the copy; it was away for 794 ms
  13.595 s  each half keeps the other's containers as names, paused
  14.900 s  host-db is a machine of its own: mch_b7352f1280f40e8b5956
$ vx machine move mch_b7352f1280f40e8b5956 --to worker-0
```

Now the database is a machine of its own, and then on another server. The app still has the four connections that it had
opened, to the same backends, and so has a client that came in from outside by the published port. Not one transfer of
money is lost or booked twice.

![The database runs on another server, and what the app and the client outside have open leads there](docs/off.png)

## What is new here

- **A connection changes its machine while its machine runs on.** A live move takes a whole machine, with all its
  connections; failover takes all of them when a machine dies. This takes one of them, or those of one service, and the
  original keeps the others.
- **Neither side is changed.** There is no proxy in front, nothing linked into the program, and no driver that
  reconnects. The tests use `pg_dump`, `psql`, `pgbench`, PostgreSQL and Redis out of their usual images.
- **Two halves of one machine agree on who is who**, although at the moment of the copy they are the same in every bit,
  and although nobody else may be left to ask. The rules are small enough that a test takes them through everything that
  can happen.

How it works, and why it is safe: [docs/design.md](docs/design.md).

## Run it

It needs Virtax (we have used 0.1.19), and to be built Rust, clang and the headers of libbpf:

```
sudo apt-get install clang libbpf-dev
cargo build --release
sudo install target/x86_64-unknown-linux-musl/release/cleave /usr/local/bin/     # one static program
```

It works through `vx`, which has to be signed in, or to find `VIRTAX_API` and `VIRTAX_API_KEY`. `CLEAVE_VX` says where
`vx` is, should it not be in the `PATH`, as may be the case for root.

**`cleave lift MACHINE --app NAME`** (or `--pid PID`) runs as root on the machine's worker. The session has to be on a
PostgreSQL server, 14 or later and on x86-64, in a `READ ONLY` transaction, over TCP and IPv4, such as that of a
`pg_dump`. It may go on until that transaction ends, and ends with it. Anything else is refused before anything is
touched, and so is the first session of a `pg_dump -j`, on whose locks the others rely. The machine needs `sh` and
`psql`, which every image of PostgreSQL has.

**`cleave off MACHINE SERVICE...`** runs wherever `vx` does. The services are those of a compose project, or containers
by name, and leave together. `--to WORKER` then moves the copy there, live. The machine needs Docker with cgroup v2.

**`cleave settle`** finishes or undoes what is left, should a command and the one who watches over it both have been
killed.

**To see both happen** on a cluster of your own, with everything that was sent compared at the end (this needs `jq` and
`bc`):

```
lab/world.sh && lab/lift.sh first             # on a worker: a database, a client, and a pg_dump that leaves
lab/town.sh && LAST=60 lab/off.sh first       # wherever vx runs: a compose project, and its database leaves
lab/clean.sh                                  # takes the machines of both away again
```

No Virtax at hand? `lab/start 2` borrows a runner of GitHub Actions and installs it there: two workers with nested KVM,
in five to eight minutes. See [lab/README.md](lab/README.md).

## What has been tried

On Virtax 0.1.19, on a GitHub runner (2 processors, nested KVM; its two workers share that one computer), under load,
with every byte and every sum compared. These are the trials of 25 December, after three reviews had found a dozen
faults and these had been mended. Earlier builds had gone through some hundred trials.

- **`lift`, 69 times**: 39 dumps against a twin, and 30 streams at random moments. The connection was held for 0.8 s as
  a rule, and for 1.1 s at most. Every file and every checksum was right, except for one dump whose copy we stopped on
  purpose: its client was told within 3.1 s.
- **`off`, 37 times**, with an app that transfers money and, mostly, a report and a client from outside, all of them
  busy. The service was away for one second as a rule, and for 1.5 s at most. No connection broke, every sum was right,
  and of more than 100,000 transfers none was lost or booked twice. Three times the small lab had no room for the copy,
  and everything went on where it was.
- **39 of these were killed**, at every step there is, eight of them together with whoever would have tidied up. The
  connection or the service always ended up in one place, and nothing was left behind.
- **Without Virtax**: a test takes the rules of the two halves through all 1,533 states that they can get into, and
  finds five mistakes planted in them. Another cuts 500 real TCP connections at random moments, and every byte arrives
  once. Both commands go from beginning to end with a real PostgreSQL and a real Docker, and are killed at every step.

Everything that was tried, what went wrong and what was not tried: [docs/lift.md](docs/lift.md),
[docs/off.md](docs/off.md). What we learned about Virtax on the way: [docs/found.md](docs/found.md).

## What it does not do

- It never lets a session that may write leave by `lift`: its writes would be lost with the copy.
- `lift` moves one session. A `pg_dump -j` has several that belong together, and stays.
- After `lift` the original has to stay on its worker until the client has hung up.
- After `off` the two machines are linked as long as both run. After a restart of either, the app has to be told the
  database's new address.
- Compose does not know that something has left. In the old machine `docker compose up`, `restart`, and `down` and `up`
  fail for it, and start no second one; to take it out of the compose file is left to you. If its volume has no name,
  `down` and `up` make a new, empty one, as they always do.
- After `off` what runs in the machine outside of containers goes on in both, in the copy without a way to the outside.
- IPv4 only, one network card, and for `off` one Docker network and no volume shared with those that stay.
- The first time that a machine is copied Virtax saves all of its memory. Everything goes on meanwhile, but the command
  has to wait: from 5 to 31 s in our lab, with 1 or 2 GiB. A capture made beforehand saves most of this.

The whole list is in [docs/design.md](docs/design.md#limits).

## Tests

```
cargo test --release           # the rules of the two halves, through everything that can happen
sudo tests/halves.sh           # two halves in network namespaces: moving, giving up, dying
sudo tests/valve.py 500        # 500 real TCP connections, cut at random moments
sudo tests/backend.sh          # what lift asks of a PostgreSQL backend, with a real server
sudo tests/lift.sh             # lift from beginning to end: a real PostgreSQL, killed at every step, Virtax away
sudo tests/off.sh              # off from beginning to end: a real Docker, killed at every step, started anew
```

They need no Virtax, only Linux 6.6 or later, and root for all but the first. The last three want PostgreSQL's own
server programs, Docker with compose, `jq` and a static `busybox`:
`sudo apt-get install postgresql jq nftables busybox-static`. In the last two network namespaces play the machines, and
a program that answers as `vx` does plays Virtax; what only a copy of memory can show is tried in `lab/`.

`valve.py` also leaves out one safeguard after the other, and has to notice. To see whether the others do, we have
broken the program in more than a hundred places, one at a time: where no test failed, one was added, unless the line
turned out to make no difference.

[![test](https://github.com/VuBui6667/cleave/actions/workflows/test.yml/badge.svg)](https://github.com/VuBui6667/cleave/actions/workflows/test.yml)

## What was made during the hackathon

All of it, from the first commit on 24 December 2026. `exp1/` is where it began: the same idea with plain QEMU, before
there was a lab with Virtax. Libraries by others: aya (eBPF), clap, anyhow, serde, object, libc.

Apache-2.0, except the eBPF programs in `bpf/` and `exp1/`, which are GPL-2.0-only.
