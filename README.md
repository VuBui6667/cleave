# Cleave

[Virtax](https://virtax.dev) copies a running machine in a fraction of a second, with its memory and all its processes.
What does not come along is its connections: every open one stays with the original.

**Cleave hands an open connection, and the program behind it, to the copy.** The program goes on there at the byte where
it was. Whoever is at the other end notices a pause of about a second, and nothing else: no reconnect, no change to the
client, to the server or to Virtax.

An entry for the Virtax Holiday Hackathon 2026.

## A backup leaves: `cleave lift`

A backup is hours from its end and holds a lock. Tonight's fix, one `ALTER TABLE`, waits for that lock, and every query
on the table waits behind the fix. The shop is down, and the choice is between the backup and the fix.

```
$ cleave lift db --app pg_dump
@LIFT@
```

The backup went on in a copy of the machine, on the connection that it had. Its file is the same, byte for byte, as that
of a twin taken from the same snapshot. When the client hangs up, the copy is removed.

## A database leaves: `cleave off`

An app, its database and a report run on one machine, in one Docker Compose project. The database has outgrown it.

```
$ cleave off host db
@OFF@
$ vx machine move host-db --to worker-1
```

Now the database is a machine of its own, and then on another server. The app still has the four connections that it
had opened, to the same backends, and so has a client that came in from outside by the published port. Not one transfer
of money is lost or booked twice.

## What is new here

- **A connection changes its machine while its machine runs on.** A live move takes a whole machine, with all its
  connections; failover takes all of them when a machine dies. This takes one of them, or those of one service, and the
  original keeps the others.
- **Neither side is changed.** There is no proxy in front, nothing linked into the program, and no driver that
  reconnects. The tests use `pg_dump`, `psql`, `pgbench` and PostgreSQL out of their usual images.
- **Two halves of one machine agree on who is who**, although at the moment of the copy they are the same in every bit,
  and although nobody else may be left to ask. The rules are small enough that a test takes them through everything that
  can happen.

How it works, and why it is safe: [docs/design.md](docs/design.md).

## Run it

It needs Virtax 0.1.19 or later with `vx` signed in, Rust, clang and the headers of libbpf:

```
sudo apt-get install clang libbpf-dev
cargo build --release     # one static program, target/x86_64-unknown-linux-musl/release/cleave
```

**`cleave lift MACHINE --app NAME`** (or `--pid PID`) runs as root on the machine's worker. The session has to be on a
PostgreSQL server, in a `READ ONLY` transaction, over TCP and IPv4, such as every `pg_dump`. Anything else is refused
before anything is touched. The machine needs `sh` and `psql`, which every image of PostgreSQL has.

**`cleave off MACHINE SERVICE...`** runs wherever `vx` does. The services are those of a compose project, or containers
by name, and leave together. `--to WORKER` then moves the copy there, live. The machine needs Docker with cgroup v2.

**`cleave settle`** finishes or undoes what is left, should a command and the one who watches over it both have been
killed.

No Virtax at hand? `lab/start 2` rents one from GitHub Actions: two workers with nested KVM in about five minutes. See
[lab/README.md](lab/README.md).

## What has been tried

On Virtax 0.1.19, on a GitHub runner (2 processors, nested KVM), under load, with every byte and every sum compared.

@RESULTS@

Everything that was tried, what went wrong and what was not tried: [docs/lift.md](docs/lift.md),
[docs/off.md](docs/off.md). What we learned about Virtax on the way: [docs/found.md](docs/found.md).

## What it does not do

- It never lets a session that may write leave by `lift`: its writes would be lost with the copy.
- After `lift` the original has to stay on its worker until the client has hung up.
- After `off` the two machines are linked as long as both run. After a restart of either, the app has to be told the
  database's new address.
- IPv4 only, one network card, and for `off` one Docker network and no volume shared with those that stay.

The whole list is in [docs/design.md](docs/design.md#limits).

## Tests

```
cargo test --release           # the rules of the two halves, through everything that can happen
sudo tests/halves.sh           # two halves in network namespaces: moving, giving up, dying
sudo tests/valve.py 500        # 500 real TCP connections, cut at random moments
sudo tests/backend.sh          # what lift asks of a PostgreSQL backend, with a real server
```

They need no Virtax, only Linux 6.6 or later, and root for all but the first. `valve.py` also leaves out one safeguard
after the other, and has to notice. The trials with Virtax are in `lab/`.

## What was made during the hackathon

All of it, from 24 December 2026 on; the first commit is the repository's beginning. Libraries by others: aya (eBPF),
clap, anyhow, serde, object, libc.

Apache-2.0, except the eBPF programs in `bpf/`, which are GPL-2.0-only.
