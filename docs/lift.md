# `cleave lift`, tried

On Virtax 0.1.19, and [eight times on 0.1.21](trials/15-virtax-0.1.21.log) with the same result, in the lab of
[lab/README.md](../lab/README.md): GitHub runners with 2 processors and nested KVM, where everything shares one disk.
`lab/world.sh` makes two machines out of the usual image of PostgreSQL 17, a database with 1 processor and 1 GiB, and
its clients, which are on the other worker if there is one.

## A backup leaves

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

The backup went on in the copy, on the connection that it had, and is the same byte for byte as one that nobody had
disturbed. A `pg_dump -j` leaves with all of its connections, by one decision ([below](#a-whole-pg_dump--j)).

## What a trial is

The night that `lift` is made for. A shop places 40 orders a second. A `pg_dump` of 415 MB, read slowly, holds its lock.
An `ALTER TABLE` waits for that, and the shop waits for the `ALTER`. Then `cleave lift db --app pg_dump`.

A trial passes if

- the dump ends with 0, and its file is, byte for byte, that of another, undisturbed dump of the same snapshot. One line
  is left out of both, the one that sets the sequence (`setval`): a sequence belongs to no snapshot, and says how far
  the shop has come in the meantime;
- the `ALTER` goes through, and the shop takes orders again;
- no machine, disk, point, network, journal, file or entry in the valve is left of it.

`lab/lift-all.sh` runs most of the following, one trial after the other.

The numbers are those of 25 December 2026, when what three reviews had found was mended: 63 lifts of a dump and 50 of a
stream, and 25 of [a whole `pg_dump -j`](#a-whole-pg_dump--j). All 113 of the first two kinds were right, which for one
of them means that the dump ended with an error, because there we had [stopped its copy](#the-copy-dies). On the day
after, when three more reviews had found something, mostly in `off`, it was tried eight times more, and once more with a
whole `pg_dump -j`. All of these were right, and the connections were held for 0.5 to 1.2 s; the tables below do without
them. The logs are in [trials](trials). Earlier builds had gone through some sixty before that, of which there is no log
here.

## What came out

| `lab/lift.sh`, with two workers | Held | Longest silence of the dump | The `ALTER` was through |
| --- | --- | --- | --- |
| whole, four times | 783 to 889 ms | 1.0 s | after 1.9 to 2.1 s |
| whole, the first copy of its machine, five times | 804 to 1064 ms | 0.9 to 1.2 s | after 6.7 to 11.8 s |
| the client is outside of Virtax, and came in by a public port, twice | 755 and 846 ms | 1.4 s | after 2.0 and 1.9 s |
| `--detach`: the command comes back at once, twice | 799 and 966 ms | 0.9 and 1.2 s | after 2.1 and 2.3 s |
| `--patience 0`: gives up, and the dump ends at home | | 0.2 s | with the dump's end |

The last column counts from the command. The shop takes orders again at that moment, and works off those that had
waited.

**The first copy of a machine.** Virtax then saves all of its memory. On twelve new machines it took from 5 to 11 s
until the command was ready to hold, instead of 0.3 to 1.7 s, and the shop waited for as long. The dump did not: it was
held for no longer than otherwise. A machine that has been captured before, for whatever reason, does not have this
wait.

**Other versions of PostgreSQL.** `lab/versions.sh 14 18 19-alpine 16`: a machine of its own for each, one whole lift,
and one with the command killed after the decision. All eight were right, held for 0.8 to 1.0 s. 14, 16 and 18 are the
images made of Debian, 17 and 19 those of Alpine. 15 was only tried without Virtax, in `tests/backend.sh` and
`tests/lift.sh`. When `lift` had learned to take several sessions, 14, 16 and 18 were tried once more, with a `pg_dump
-j` as well, and were right.

## What `VACUUM` may take away

A read that goes on for hours costs the others more than its locks. PostgreSQL leaves a row that nobody needs any more
in its table until `VACUUM` takes it away, and `VACUUM` may not touch one that has died since the read began, for it
could still ask for it. That holds for every table of the database. They grow, and each query has more to go through. In
the copy the read keeps the moment that it has, and the original knows of it no more.

In `lab/vacuum.sh` a `pg_dump` reads one table, slowly. Meanwhile each of the 100,000 rows of another table changes five
times, with a `VACUUM` after each time. This is what the last one said, and how large the table was then, in each of
three trials on Virtax 0.1.22 ([log](trials/23-virtax-0.1.22.log)):

| | Taken away | Dead, but not to be taken away yet | The table |
| --- | --- | --- | --- |
| while nobody reads | 100,000 rows | 0 | 7 MB |
| while the dump reads here | 0 | 500,000 rows | 21 MB |
| once it reads in the copy | 500,000 rows | 0 | |
| and five more changes later | 100,000 rows | 0 | 21 MB: it grows no more |

The dump was the same, byte for byte, as one that had been made before. Whoever else reads for as long, a replication
slot that nobody uses, or a prepared transaction holds `VACUUM` back too, and stays.

## Killed at every step

`SIGKILL` for the command. The second process, which it had started for this, puts things right. Before the decision the
backup ends at home and the `ALTER` has to wait for it; after the decision it ends in the copy.

| Killed when | The dump ended | Its longest silence |
| --- | --- | --- |
| the journal was written | at home | 0.1 s |
| the first capture was made | at home | 0.1 s |
| the connection was held | at home | 0.1 s, 0.1 s, 0.2 s |
| the second capture was made | at home | 0.4 s |
| the copy was started | at home | 0.4 s |
| the fence was up | at home | 0.4 s |
| the copy had answered | at home | 1.6 s |
| the connection was given | in the copy | 1.0 s, 1.0 s, 1.1 s, 1.2 s, 1.2 s |
| the original had ended its run | in the copy | 0.9 s |
| the connection was given; a client by a public port | in the copy | 1.1 s |
| the connection was held, and the second process as well | at home | 6.4 s |
| the connection was given, and the second process as well | in the copy | 1.0 s, 1.2 s |

In the last two rows nobody was there for five seconds, until somebody said `cleave settle`.

## Again and again

`lab/lift-many.sh` lifts one stream after the other, each at a random moment: a `psql` that reads 700,000 numbered
lines, whose checksum is known. A second client asks the same database something every 20 ms.

20 of 20 were right, later 10 of 10 and 5 of 5, and of what Cleave makes nothing was left.

| Median, and at most | 20 in a row | 10 in a row | 5 in a row |
| --- | --- | --- | --- |
| The connection was held | 786 ms, 964 ms | 824 ms, 1024 ms | 816 ms, 915 ms |
| The stream was silent for its client | 590 ms, 960 ms | 760 ms, 1120 ms | 650 ms, 900 ms |
| The second client waited for an answer | 100 ms, 130 ms | 110 ms, 160 ms | 110 ms, 250 ms |

A client may notice less than the connection is held, as long as it has something left to read.

About every fourth time the first capture takes some seconds longer. That fits what Virtax says of itself: each capture
adds a layer to the machine's memory, and when there are eight of them the worker merges some. At that point nothing is
held yet.

## On one server

What a cluster is when it begins: one server that is the only worker and has the control plane and the pool on it as
well, as on [Virtax's page for that](https://docs.virtax.dev/setup/install/one-server). `lift` works there as it does
elsewhere.

| `lab/lift.sh` | The dump ended | Held | Its longest silence | The `ALTER` was through |
| --- | --- | --- | --- | --- |
| whole, the first copy of its machine, three times | in the copy | 904, 627 and 584 ms | 1.1, 0.9 and 1.1 s | after 12.1, 9.7 and 9.1 s |
| whole, twice | in the copy | 963 and 427 ms | 1.0 s | after 2.4 and 0.8 s |
| killed when the connection was held | at home | | 0.2 s | with the dump's end |
| killed when the connection was given | in the copy | 1010 ms | 1.0 s | after 2.4 s |
| killed when the connection was held, and the second process as well | at home | | 6.9 s | with the dump's end |
| killed when the connection was given, and the second process as well, twice | in the copy | 854 and 484 ms | 1.1 and 0.9 s | after 7.5 and 5.9 s |

`lab/lift-many.sh` was right in 5 of 5, held for 896 ms in the middle and for 978 ms at most, and all twelve sessions of
`lab/refuse.sh` stayed.

When `lift` had learned to take several sessions, single ones were tried here again. Of ten dumps, with four versions of
PostgreSQL, nine left, held for 741 to 903 ms, and one for 1284 ms; in the tenth trial the command was killed while it
held the connection, and the dump ended at home. `lab/lift-many.sh` was right in 10 of 10, held for 816 ms in the middle
and for 901 ms at most. The last dump of all, on a new server, was held for longer than any before it, 1526 ms, and was
right too.

## Between two servers

Two servers at AWS, `m8i.large`, on different hardware, as `lab/servers.sh` makes them, with Virtax 0.1.21
([log](trials/20-two-servers.log)). The database was on one and its clients were on the other. All eight were right:

| | Held | Its longest silence | The `ALTER` was through |
| --- | --- | --- | --- |
| `lab/lift.sh`, whole, the first copy of its machine | 402 ms | 0.4 s | after 2.1 s |
| `lab/lift.sh`, whole | 414 ms | 0.5 s | after 0.9 s |
| `lab/parallel.sh`, a `pg_dump -j` with four sessions | 652 ms | | after 1.8 s |
| `lab/lift-many.sh`, five in a row | 399 ms in the middle, 422 ms at most | 0.8 s at most | |

## A whole `pg_dump -j`

The same night, but the backup has several sessions: `pg_dump -Fd -j 3` is four of them, the first and three that read
one table after the other. Of twelve tables the last is the one that the `ALTER TABLE` and the shop's 40 orders a second
want. `lab/parallel.sh` counts a trial as right if all files of the dump are those of a second `pg_dump -j`, which read
at the same moment and was left alone. It compares what `pg_restore` makes of them, as the order of the files may
differ.

**Without Cleave the backup is lost.** Before each table a `pg_dump -j` asks for a lock again and does not wait for it.
In all three trials with `LIFT=no` the shop stood still until the dump came to the last table, for 17 s in two of them,
and then the dump ended: `pg_dump: error: could not obtain lock on relation "public.part_12"`.

With `cleave lift db --app NAME` in its place, on one server:

| `lab/parallel.sh` | The dump ended | Held | The `ALTER` was through |
| --- | --- | --- | --- |
| whole, the first copy of its machine | in the copy | 1764 ms | after 10.7 s |
| whole, 3 sessions, twice | in the copy | 1524 and 1192 ms | after 4.1 and 3.8 s |
| whole, 4 sessions, twice | in the copy | 1160 and 1392 ms | after 3.4 and 3.8 s |
| whole, 7 sessions, three times | in the copy | 1588, 1571 and 1703 ms | after 4.5, 5.4 and 5.3 s |
| whole, PostgreSQL 14, 16 and 18 | in the copy | 1446, 1380 and 1493 ms | after 6.9, 7.1 and 7.1 s |
| Cleave comes too late, twice | with an error | | with the dump's end |
| killed at each of the seven steps before the decision | at home | | with the dump's end |
| killed when the connections were given, 4 sessions and 7 | in the copy | 1353 and 1696 ms | after 3.9 and 5.0 s |
| killed when the original had ended its run | in the copy | 1271 ms | after 3.7 s |
| killed when the connections were held, and the second process as well | at home | | with the dump's end |
| killed when the connections were given, and the second process as well | in the copy | 1267 ms | after 8.8 s |

**Too late.** The first dumps that we took were too fast. They came to the last table while Virtax was still saving the
machine, or just when the connections were about to be held, and ended with that same error. Cleave noticed that the
sessions were no longer what they had been, and left everything as it was. The script says `BAD` there, because it had
expected a dump. From then on it slowed the dump down more. With a `pg_dump -j` of your own there is a better way: lift
it first, and send the `ALTER TABLE` then.

In the rows that say "at home" the script asks for the `ALTER` only when the dump has ended: that dump would not have
lived through it.

Several are held for longer than one, because in the copy everybody else has to be gone first, and PostgreSQL is asked
for that. With seven sessions it was some 0.3 s more than with four.

## The copy dies

Two seconds after the hand-over the copy is stopped. The dump must not wait for ever, and it does not: it was told
within 3.1 s, `pg_dump: error: Dumping the contents of table "orders" failed: PQgetCopyData() failed.`

## Refused

`lab/refuse.sh`: thirteen sessions that must not leave. Nothing was changed, and of what Cleave makes nothing was left.

| The session | The answer |
| --- | --- |
| is in a transaction that may write | the session's transaction is not READ ONLY |
| has written | the session has written: it has a transaction id |
| holds an advisory lock | the session holds locks above ACCESS SHARE, 1 of them |
| runs a statement outside of a transaction block | the session's transaction is not READ ONLY |
| has not read anything yet | the session's transaction has not read anything yet |
| is within a savepoint | the session is within a savepoint |
| writes a file | the session writes /tmp/written |
| writes to a program | the session has started a program |
| is the first of a `pg_dump -j`, without the others | 98,99 read at the same moment as backend 97, as the sessions of a `pg_dump -j` do, and may rely on its locks: they can only leave together, with --pid 97,98,99 |
| is one of the others, without the first | the same, with the numbers in their places |
| comes from inside the machine, by 127.0.0.1 | the session comes from inside the machine, or by another way than its card |
| comes from inside the machine, by its own address | the same |
| is not there | no such session |

## What was mended

Three reviews went through all of it, as a judge, a newcomer and an engineer would. What they found in `lift`, and what
we found while mending that, has been mended, and each of it has a test:

- **The first session of a `pg_dump -j` could be lifted**, if somebody chose it with `--pid`. The others then read
  without its locks, and the dump ended well with rows missing. It was refused from then on, and now all of them can
  leave together.
- **A session went on after its transaction**, in the copy: it read old data, and with `synchronous_commit` off was even
  told that it had written. Now it ends with its transaction.
- **`--patience` was no limit** when Virtax itself took its time: a client could wait for 26 s with `--patience 3`. Now
  the connection goes home in time, whatever else happens.
- **Whoever comes after a killed command tried only once**, and an outage of three seconds was enough to leave the copy
  there. Now it tries until it is done.
- **It said that the locks are free** when they were not yet. Now it says so when they are, and that they are not.
- **A session from inside the machine was let go** if it had come by the machine's own address, or out of a container in
  it. The way back that the kernel would take decides now.
- **`COPY … TO PROGRAM` was let go** on Virtax's own kernel, which does not list a process's children where others do.
  Only the lab could show that.
- **Several commands at once** could be in each other's way when the valve was put on a tap for the first time.

## What went wrong in the first trials

- **One of the first eight whole lifts gave up and undid itself.** The kernel makes the directory of a new tap before
  the files in it, and the command read one of them in between. It now waits for the file, and looks before the decision
  whether the fence is still on the same device. The dump had ended at home, with the right file.
- **Five of the first twenty lifts in a row came too late**: the test's stream had ended by itself while the first
  capture took longer. They were undone, as they should be, but the message was wrong. The command now says that the
  session has ended by itself, and the test's streams are longer.

## Not shown

- A database that needs all its memory, and what that does to the times.
- Other clients than `pg_dump` and `psql`.
- The death of the worker. The valve's map goes with it, and so do both machines.
