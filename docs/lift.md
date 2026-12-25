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

| `lab/lift.sh` | Held | Longest silence of the dump | The `ALTER` was through |
| --- | --- | --- | --- |
| whole | 897 ms | 1.0 s | after 2.6 s |
| whole | 687 ms | 0.9 s | after 2.9 s |
| whole | 952 ms | 1.9 s | after 2.1 s |
| the client is outside of Virtax, and came in by a public port | 749 ms | 1.0 s | after 2.8 s |
| the same again | 803 ms | 1.0 s | after 2.7 s |
| `--detach`: the command comes back at once | 956 ms | 1.8 s | after 2.3 s |
| `--patience 0`: gives up, and the dump ends at home | | 0.4 s | with the dump's end |

The last column counts from the command. The shop takes orders again at that moment, and works off those that had
waited.

The first time that a machine is copied Virtax saves all of its memory. On six new machines it took from 5 to 12 s until
the command was ready to hold, instead of one second, and the shop waited for as long. The dump did not: it was held for
no longer than otherwise. A machine that has been captured before, for whatever reason, does not have this wait.

**Other versions of PostgreSQL.** `lab/versions.sh 14 18 19-alpine`: a machine of its own for each, one whole lift, and
one with the command killed after the decision. All six were right, held for 0.7 to 1.3 s. 14 and 18 are the images made
of Debian, 17 and 19 those of Alpine.

## Killed at every step

`SIGKILL` for the command. The second process, which it had started for this, puts things right. Before the decision the
backup ends at home and the `ALTER` has to wait for it; after the decision it ends in the copy.

| Killed when | The dump ended | Its longest silence |
| --- | --- | --- |
| the journal was written | at home | 0.2 s |
| the first capture was made | at home | 0.2 s |
| the connection was held | at home | 0.2 s |
| the second capture was made | at home | 0.4 s |
| the copy was started | at home | 0.5 s |
| the fence was up | at home | 0.5 s |
| the copy had answered | at home | 1.7 s |
| the connection was given | in the copy | 1.0 s |
| the original had ended its run | in the copy | 1.0 s |
| the connection was held; a client by a public port | at home | 0.3 s |
| the connection was given; a client by a public port | in the copy | 1.1 s |
| the connection was held, and the second process as well | at home | 6.7 s |
| the connection was given, and the second process as well | in the copy | 1.8 s |

In the last two nothing happened for five seconds, until somebody said `cleave settle`.

## Again and again

`lab/lift-many.sh` lifts one stream after the other, each at a random moment: a `psql` that reads 700,000 numbered
lines, whose checksum is known. A second client asks the same database something every 20 ms.

30 of 30 were right, and nothing was left behind.

| | Median | At most |
| --- | --- | --- |
| The connection was held | 845 ms | 1264 ms |
| The stream was silent for its client | 730 ms | 1550 ms |
| The second client waited for an answer | 140 ms | 200 ms |

A client may notice less than the connection is held, as long as it has something left to read.

About every fourth time the first capture takes some seconds longer. That fits what Virtax says of itself: each capture
adds a layer to the machine's memory, and when there are eight of them the worker merges some. At that point nothing is
held yet.

## The copy dies

Two seconds after the hand-over the copy is stopped. The dump must not wait for ever, and it does not: it was told
within 2.4 s, `pg_dump: error: Dumping the contents of table "orders" failed: PQgetResult() failed.`

## Refused

Six sessions that must not leave, and nothing was left behind:

| The session | The answer |
| --- | --- |
| is in a transaction that may write | the session's transaction is not READ ONLY |
| has written | the session has written: it has a transaction id |
| holds an advisory lock | the session holds locks above ACCESS SHARE, 1 of them |
| runs a statement outside of a transaction block | the session's transaction is not READ ONLY |
| comes from inside the machine | the session comes from inside the machine |
| is not there | no such session |

## What went wrong

- **One of the first eight whole lifts gave up and undid itself.** The kernel makes the directory of a new tap before
  the files in it, and the command read one of them in between. It now waits for the file, and looks before the decision
  whether the fence is still on the same device. The dump had ended at home, with the right file.
- **Five of the first twenty lifts in a row came too late**: the test's stream had ended by itself while the first
  capture took longer. They were undone, as they should be, but the message was wrong. The command now says that the
  session has ended by itself, and the test's streams are longer.

## Not shown

- Real servers, a database that needs all its memory, and what that does to the times.
- Other clients than `pg_dump` and `psql`.
- The death of the worker. The valve's map goes with it, and so do both machines.
