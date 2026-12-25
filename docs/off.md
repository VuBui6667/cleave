# `cleave off`, tried

On Virtax 0.1.19 with two workers, in the lab of [lab/README.md](../lab/README.md): a GitHub runner with 2 processors
and nested KVM, where everything shares one disk. `lab/town.sh` makes a machine with 2 processors and 1 or 2 GiB, and in
it a compose project: PostgreSQL 17, an app, a report. A second machine, on the other worker, is the client from
outside.

## What a trial is

Three clients are connected and busy when the database leaves. The trial fails if one of them was done before, or does
not live through it.

- **The app**: `pgbench` with 4 connections and 100 money transfers a second, over the containers' network.
- **The report**: one `COPY` of 490 MB, over the same network. Its checksum has to be that of an earlier one.
- **The client from outside**: one `psql` by the published port, ten questions a second. The same backend has to answer
  the first and the last.

At the end the four sums of pgbench have to be equal, and the database has to hold as many transfers as the app counted.
New connections have to work, from the app and by the published port. Every container has to be in the state it should
be in, in both machines, and no disk, point, network, journal or file of Cleave may be left.

## What came out

| Median, and at most | The database leaves, 9 times | It then moves to the other worker, live, 7 times |
| --- | --- | --- |
| It was away | 1.1 s, 1.4 s | 1.2 s, 1.7 s |
| The app's longest silence | 1.2 s, 1.9 s | 2.0 s, 3.5 s |
| The longest silence for the client outside | 1.3 s, 1.8 s | 1.7 s, 2.4 s |
| The report's longest silence | 1.8 s, 2.3 s | 3.0 s, 5.3 s |

107,481 transfers, and each of them was in the database once.

"Away" is the time from the order to stand still until the database runs again in the copy. The silences are the longest
that each client has seen, counted from answer to answer. For some ten seconds afterwards the app gets fewer transfers
through than before, while the copy's memory arrives and Docker is told who lives where; then it catches up.

The live move is Virtax's own. It took from 3 to 27 s, and was one more silence: of 0.4 s in the best trials and of 2 s
in the worst. The slow ones came late in a session of two hours, when the small host had begun to swap: while a machine
moves, its memory is there more than once.

The first time that a machine is copied Virtax saves all of its memory. Then the command needed 13 and 28 s until it was
ready to let everything stand still, instead of 4 to 10. How often a machine has been copied before makes no difference:
after fifty copies in a row it was away for 1.0 and 1.1 s.

In two of these trials, and in one of the next, the client from outside was on no network of Virtax and had come in by a
public port. All of them were with 1 GiB. With 2 GiB the database was away for 1.2 s, and four times with an earlier
build for 1.0 to 1.1 s; the first copy took 33 s.

## Killed at every step

`SIGKILL` for the command. In the middle column the second process is there to put things right. In the last one it was
killed as well, and the two halves were alone for twelve seconds; the tidying up came later, by `cleave settle`. Each of
these trials had to pass as the others do.

| Killed when | The second process is there | Nobody is there |
| --- | --- | --- |
| the journal was written | at home, 0.2 s | |
| the program was in the machine | at home, 0.1 s | |
| the copies beforehand were made | at home, 1.0 s | |
| everything stood still | at home, 0.8 s | at home, 10.3 s |
| the point was ready | at home, 2.0 s | at home, 11.4 s |
| the copy was made | in the copy, 2.5 s | in the copy, 1.3 s |
| the halves had decided | in the copy, 1.4 s | in the copy, 1.6 s and 1.2 s |
| the database ran in the copy | in the copy, 2.1 s | in the copy, 1.6 s |
| the copy had its own name | in the copy, 4.3 s | |

Where the database was in the end, and the app's longest silence. The 10 and 11 s are the patience of an original that
hears nothing from anybody.

## Other ways to part

`lab/more.sh`. Here too the app transfers money all the while, and every sum has to be right at the end.

| What leaves | Away |
| --- | --- |
| The app; the database stays | 1.28 s |
| The database and the report, together | 1.23 s |
| The database, and then the report as well: three machines | 0.97 s, 0.88 s |
| The database, and then both machines are stopped and started anew, twice | 0.88 s, 1.02 s |
| A Redis of another project on the same machine, which keeps nothing on disk | 1.84 s, 1.39 s |

After the restart each container was back in one place only, the sums were what they had been, and the app and the
client from outside reached the database by its new address.

The Redis, twice, left a client that counted with it, `INCR` after `INCR` on one connection: 4,000 answers, each number
once and in order. It left another client that had only subscribed and said nothing all the while: it heard what was
published at the end. The shop beside them went on.

Refused, before anything was touched:

| What was asked to leave | The answer |
| --- | --- |
| a container on two networks | what leaves has to be on one network, and is on 2: other, shop_default |
| one that uses the app's network; the app without it | … share a network, processes or memory: they can only leave together |
| one on the machine's own network | open shares the machine's network |
| one with the database's volume | shared and shop-db-1 share files, …: they can only leave together |
| one that is paused | asleep is paused |
| one that is not there | no container is called nobody |
| the database, `--to` a worker that is not there | there is no worker nowhere |
| the database, `--to` a control node | ctl-0 is not a worker |

## Learned on the way

- **What stands still must not be sent to.** With only the cables pulled and the processes frozen, what the kernels
  still send is lost, and repeated after 0.2, 0.4, 0.8 s and so on. Now the kernel forgets where the other side is, and
  keeps the packets until it finds out again. A client's silence came down from between 1.9 and 3.9 s to about the time
  that the database is away and half a second.
- **A copy on another worker comes late.** It first has to bring over all of its memory, and everybody would stand still
  meanwhile. In our lab that took more than the 10 s of patience: the halves gave up, everything went on where it was,
  and all three clients lived through a silence of 11 s. So `--to` makes the copy beside the original, and then moves
  it, live.
- **The memory comes later.** A copy runs before all of its memory has arrived, and is slow for some seconds after it.
  So the command waits three seconds before it begins to tidy up, and leaves those that left alone with their pages.
- **`docker pause` needs containers that run**, and these must not run any more. They are stopped with `SIGSTOP`,
  thawed, and then paused by Docker.
- **Docker answers for the name of a paused container, but not of a removed one.** Hence the paused containers on both
  sides.
- **Twice the script was wrong, and not the command.** Once it did not wait until the report had ended, and once it had
  not expected that the first copy of a new machine takes 28 s. All that it compared was right, and both are in the
  numbers.

## Not shown

- Real servers, more memory, and what that does to the times. The second worker is a container on the same host.
- Databases other than PostgreSQL and Redis, and services that share a volume.
