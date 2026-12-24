# Cleave

Hand an open connection, and the work behind it, from a running [Virtax](https://virtax.dev) machine to its copy.

```
cleave lift db --app pg_dump
```

A backup holds a lock, an `ALTER TABLE` waits for it, and every query on the table waits behind that. The command
hands the backup, on its open connection and at the byte where it was, to a copy of the machine. The lock is free,
and the client that takes the backup notices a pause of about a second. When it hangs up, the copy is removed.

It runs as root on the machine's worker, with `vx` signed in (`VIRTAX_API`, `VIRTAX_API_KEY`; `CLEAVE_VX` names a
`vx` that is not on root's path).

## What may leave

A session of PostgreSQL with one TCP connection over IPv4, in a `READ ONLY` transaction, that has written nothing and
holds no lock above `ACCESS SHARE`. The machine needs one disk, one net, and `ip` inside. Anything else is refused
before anything is touched. The original has to stay on its worker while the connection is away.

## When something goes wrong

The decision is one write into a map on the worker. A lift that fails or is killed before it is undone, and the session
goes on where it was; one that is killed after it is finished. A second process waits beside the command for that.
`cleave settle` does the same by hand, should both have been killed.

In work. The design is in [docs/design.md](docs/design.md), what has been tried in
[docs/first-crossing.md](docs/first-crossing.md) and [docs/lift.md](docs/lift.md).
Moving a whole database out of its machine, `off`, has been tried by hand: [docs/off.md](docs/off.md).
