# `cleave off`, tried

On Virtax 0.1.19 with two workers, in the lab of [lab/README.md](../lab/README.md): a GitHub runner with 2 processors
and nested KVM, where everything shares one disk. `lab/town.sh` makes a machine with 2 processors and 1 or 2 GiB, and in
it a compose project: PostgreSQL 17, an app, a report. A second machine, on the other worker, is the client from outside.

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

@TABLE@

"Away" is the time from the order to stand still until the database runs again in the copy. The silences are the longest
that each client has seen, counted from answer to answer. For some ten seconds afterwards the app gets fewer transfers
through than before, while the copy's memory arrives and Docker is told who lives where; then it catches up. The live
move takes between 3 and 8 s, and nobody noticed more of it than another 0.4 s of silence.

## Killed at every step

`SIGKILL` for the command. In the first column of results the second process is there to put things right. In the last
one it was killed as well, and the two halves were alone for twelve seconds; the tidying up came later, by
`cleave settle`.

@KILLS@

## Other ways to part

@MORE@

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

## Not shown

- Real servers, more memory, and what that does to the times. The second worker is a container on the same host.
- Databases other than PostgreSQL, and services that share a volume.
