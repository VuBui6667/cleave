# `cleave off`, tried

On Virtax 0.1.19, in the lab of [lab/README.md](../lab/README.md): GitHub runners with 2 processors and nested KVM,
where everything shares one disk. `lab/town.sh` makes a machine with 2 processors and 1 or 2 GiB, and in it a compose
project: PostgreSQL 17, an app, a report. A second machine, on the other worker if there is one, is the client from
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

The numbers are those of 25 December 2026, when what three reviews had found was mended: 40 trials with `lab/off.sh` and
twelve with `lab/more.sh`. Three times there was no room for the copy, and in one trial an empty second database came
up; both are told below. The other 48 were right. The logs are in [trials](trials). Earlier builds had gone through some
forty before that, of which there is no log here.

## What came out

| The database leaves, 9 times, with two workers | In the middle | At most |
| --- | --- | --- |
| It was away | 1.1 s | 1.5 s |
| The app's longest silence | 1.4 s | 1.9 s |
| The longest silence for the client outside | 1.4 s | 1.8 s |
| The report's longest silence | 1.8 s | 2.5 s |

"Away" is the time from the order to stand still until the original has decided; the copy wakes the database right after
that. The silences are the longest that each client has seen, counted from answer to answer. For some ten seconds
afterwards the app gets fewer transfers through than before, while the copy's memory arrives and Docker is told who
lives where; then it catches up.

In the trials with `lab/off.sh` the app made more than 160,000 transfers altogether, and each of them was in the
database once.

The live move is Virtax's own. Three of the nine databases moved to the other worker afterwards, while everybody was
busy. That was one more silence, of 0.4 s at most, and so it was in [demo-off.tsv](trials/demo-off.tsv), where the move
took 10 s. On the day before, of which there is no log here, it was 2 s in the worst case, late in a session of two
hours, when the small host had begun to swap: while a machine moves, its memory is there more than once.

**The first copy of a machine.** Virtax then saves all of its memory. Until the command was ready to let everything
stand still it needed from 10 to 31 s, instead of 2 to 14. How often a machine has been copied before makes no
difference: after fifty copies in a row it was away for 1.0 and 1.1 s.

**No room.** The copy needs as much memory as the machine, and on the same worker. Three times our small lab did not
have it, and Virtax said `no worker has room for the machine`. The command gave up, and everything went on where it was;
the app had waited for 0.9 to 1.3 s. In two of the three the script had expected a copy, and looked for the money there:
of these the log says that all clients lived through it, but not what the sums were.

In two of these trials the client from outside was on no network of Virtax and had come in by a public port.

## Killed at every step

`SIGKILL` for the command. In the middle column the second process is there to put things right. In the last one it was
killed as well, and the two halves were alone for twelve seconds; the tidying up came later, by `cleave settle`. Each of
these trials had to pass as the others do.

| Killed when | The second process is there | Nobody is there |
| --- | --- | --- |
| the journal was written | at home, 0.2 s | |
| the program was in the machine | at home, 0.1 s | |
| the copies beforehand were made | at home, 2.3 s | |
| everything stood still | at home, 0.7 s | at home, 10.0 s |
| the point was ready | at home, 1.3 s | at home, 10.3 s |
| the copy was made | at home, 1.5 s, 1.6 s, 1.9 s | in the copy, 2.1 s |
| the halves had decided | in the copy, 1.1 s, 1.6 s | in the copy, 1.2 s |
| the same; the client outside by a public port | in the copy, 1.6 s | |
| the database ran in the copy | in the copy, 1.8 s | in the copy, 1.2 s |
| the copy had its own name | in the copy, 1.4 s | |

Where the database was in the end, and the app's longest silence. The 10 s are the patience of an original that hears
nothing from anybody. When the copy was just made, two are at it: the second process, which wants everything home, and
the copy, which will ask for it as soon as it wakes. Three times the first was faster. Either is right, and the original
sees to it that only one of them gets it.

## On one server

One server that is the only worker and has the control plane and the pool on it as well, as on [Virtax's page for
that](https://docs.virtax.dev/setup/install/one-server). A live move needs a second worker, and so does `--to`. The rest
is as it is elsewhere.

| | Where the database was in the end | Away | The app's longest silence |
| --- | --- | --- | --- |
| Whole, the first copy of its machine, three times | in the copy | 1.0 s, 0.6 s, 0.6 s | 1.6 s, 0.7 s, 0.8 s |
| Whole | in the copy | 1.3 s | 1.8 s |
| Killed when the copy was made | at home | | 1.5 s |
| Killed when everything stood still, and the second process as well | at home | | 10.0 s |
| Killed when the halves had decided | in the copy | | 2.3 s |
| The same, and the second process as well, twice | in the copy | | 1.5 s, 0.8 s |
| Whole, and then both machines are stopped and started anew | in the copy | 1.0 s | |
| A Redis leaves instead of the database | at home | 1.3 s | |

## Other ways to part

`lab/more.sh`. Here too the app transfers money all the while, and every sum has to be right at the end.

| What leaves | Away |
| --- | --- |
| The app; the database stays | 0.95 s |
| The database and the report, together | 0.85 s |
| The database, and then the report as well: three machines | 0.82 s, 0.94 s |
| The database, and then both machines are stopped and started anew | 0.84 s |
| A Redis of another project on the same machine, which keeps nothing on disk | 1.16 s |
| The database, from a machine that has its address a second time, as `lift` leaves it while it works | 0.89 s |
| The database, and then somebody starts it where it no longer lives | 0.77 s, 0.76 s |
| The database, and then somebody makes a copy of each of the two machines, on the same network | 0.85 s, 1.14 s |

After the restart each container was back in one place only, the sums were what they had been, and the app and the
client from outside reached the database by its new address.

**Started where it no longer lives.** `docker compose up` in either machine, and `restart`, or `down` and `up`, in the
old one: all of them fail with an error, and there is one database as before.

```
up, in either:         cannot start a paused container, try unpause instead
restart, old one:      Cannot restart container …: failed to create task for container: …
down and up, old one:  open /var/lib/docker/volumes/shop_data/_data: no such file or directory
```

The first of the two trials failed at the last of these. The shop's volume had no name then, and for such a volume
Compose makes a new, empty one after `down`, as it always does: there was a second database, with nothing in it. The
volume has a name now.

**Copied later.** The copies have no part in what goes on between the two. All the app's transfers arrive in the one
database. The copied app finds none, and the copied database has what was in it when it was copied.

**A program in the machine, but in no container**, runs on in both. We tried it by hand, so no log here has it: the
program told a neighbour on the same network three times a second that it is there, and looked whether it reaches the
internet. Afterwards the neighbour heard it from both machines. From the new one it did not reach the internet, until we
opened the way with `vx machine egress ID eth0 --all`. The database itself did reach it at first, through the old
machine. After the new one had been started anew, it needed the same.

**The Redis** left a client that counted with it, `INCR` after `INCR` on one connection: 4,000 answers, each number once
and in order. It left another client that had only subscribed and said nothing all the while: it heard what was
published at the end. The shop beside them went on.

Refused, before anything was changed:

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

## What was mended

Three reviews went through all of it, as a judge, a newcomer and an engineer would. What they found in `off`, and what
we found while mending that, has been mended, and each of it has a test:

- **A copy made later of one of the two machines** took part in the tunnel between them: the app could have talked with
  the wrong database. Now each end sends only from its own machine's address.
- **`docker compose down` and `up` in the old machine** started the database a second time, on the data that it had left
  there. Now Docker starts nothing of it.
- **Two `off` at the same time** in one machine, or one too soon after another, could leave a service in both. The
  second is refused now.
- **A container that came to its end meanwhile** left the others frozen. Now it is left out, and the others get back
  what happens to them.
- **The new machine did not answer at its own address**, and that was the way that we had written down for after a
  restart.
- **A machine from which a session had been lifted** could never part, nor one whose firewall let the tunnel not
  through: the command waited, and did not say why. The first works now, and the second is told which port it is.
- **A half that died in the copy just then** pulled the tunnel's cable when it began again.
- **A full disk** ended the half that everything waited for, because it could not write into its log.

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
  not expected that the first copy of a new machine takes half a minute. All that it compared was right.

## Not shown

- Real servers, more memory, and what that does to the times. The second worker is a container on the same host.
- Databases other than PostgreSQL and Redis, and services that share a volume.
