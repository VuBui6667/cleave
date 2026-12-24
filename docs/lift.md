# `cleave lift`, tried

On Virtax 0.1.19 with two workers, in the lab of [lab/README.md](../lab/README.md): a GitHub runner with 2 processors
and nested KVM, where everything shares one disk. `lab/world.sh` makes two machines out of the usual image of PostgreSQL
17, a database with 1 processor and 1 GiB on one worker and its clients on the other.

## What a trial is

The night that `lift` is made for. A shop places 40 orders a second. A `pg_dump` of 415 MB, read slowly, holds its lock.
An `ALTER TABLE` waits for that, and the shop waits for the `ALTER`. Then `cleave lift db --app pg_dump`.

A trial passes if

- the dump ends with 0, and its file is, byte for byte, that of a twin from the same snapshot;
- the `ALTER` goes through, and the shop takes orders again;
- no machine, disk, point, network, journal, file or entry in the valve is left of it.

`lab/lift-all.sh` runs all of the following, one trial after the other.

## What came out

@LIFTS@

## Killed at every step

`SIGKILL` for the command. The second process, which it had started for this, puts things right. Before the decision the
backup ends at home and the `ALTER` has to wait for it; after the decision it ends in the copy.

@LIFTKILLS@

## Again and again

`lab/lift-many.sh` lifts one stream after the other, each at a random moment: a `psql` that reads 700,000 numbered lines,
whose checksum is known. A second client asks the same database something every 20 ms.

@MANY@

About every fourth time Virtax saves the whole memory with the first capture, instead of what has changed since the last
one. That takes some seconds longer, but at that point nothing is held yet.

## The copy dies

Two seconds after the hand-over the copy is stopped. The dump must not wait for ever, and it does not: @DIES@

## Refused

Six sessions that must not leave were refused, and nothing was left behind:

@REFUSED@

## What went wrong

- **One of the first eight whole lifts gave up and undid itself.** The kernel makes the directory of a new tap before
  the files in it, and the command read one of them in between. It now waits for the file, and looks before the decision
  whether the fence is still on the same device. The dump had ended at home, with the right file.
- **Five of the first twenty lifts in a row came too late**: the test's stream had ended by itself while the first
  capture took longer. They were undone, as they should be, but the message was wrong. The command now says that the
  session has ended by itself, and the test's streams are longer.

## Not shown

- Real servers, a database that needs all its memory, and what that does to the times.
- A client that comes in by a public port of Virtax. The valve sits where Virtax has already translated the address, so
  it should make no difference.
- Other programs than `pg_dump` and `psql`, and other versions of PostgreSQL than 17 in the machines (and 16 in
  `tests/backend.sh`).
- The death of the worker. The valve's map goes with it, and so do both machines.
