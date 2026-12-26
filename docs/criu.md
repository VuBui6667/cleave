# Cleave and CRIU

[CRIU][] writes down a set of processes with all that the kernel knows of them, their open TCP connections too, and sets
them up again, on another computer if need be. [Podman][] does that for a container. Of all other ways this comes
closest to `cleave off`, so we have given both the same tasks, on the same Virtax.

**In short.** A container that may leave as a whole, and that lives on a kernel with CRIU, is moved by CRIU as fast as
by Cleave and with far less: some megabytes, instead of a second machine. Whoever has such a container, and can prepare
the network, the files and the other machine, does not need `cleave off`. Cleave is for the other cases:

- **The kernel has no CRIU.** On Virtax that is every machine that is made from a container image, on x86-64. The kernel
  that it has for arm64 can do it, but Cleave does not run there.
- **The service has files**, and they have to be there at the very moment at which it goes on.
- **Nobody has prepared anything**: no tunnel, no second machine, no copy of the files.
- **Whoever moves it may die on the way**, and the service has to go on all the same.
- **One client has to leave a server, and the others stay.** That is `cleave lift`, and CRIU has nothing for it.

## The live stream

The [broadcast of `lab/live.sh`](off.md#a-live-stream) once more: the same server, video, viewers and orders, on the
same two workers. This time Podman 5.4 and CRIU 4.1 take the server from one machine to another.

| | CRIU (4 broadcasts) | Cleave (15 broadcasts of the same day, one of them in the same lab) |
| --- | --- | --- |
| Pictures that anybody missed | none | none in these 15; in two of all 17 that day a viewer missed 24 and 57 |
| The server was away for | 1.0, 1.4, 1.4 and 1.8 s | 1.1 to 2.3 s |
| The longest time without a picture, by RTMP | 1.5 s, and once 3.2 s | 1.0 to 3.1 s |
| mpv stands still for | 0.05 to 0.09 s | 0.05 to 0.11 s |
| What has to be sent | 10 to 16 MB | a machine with 1 GiB of memory, and what its disk has changed |

They take the same time, and CRIU sends a hundredth of what Cleave does. And CRIU's server is on the other worker then,
while Cleave's copy is beside the old machine at first, and moves on live. Everything runs meanwhile, but it takes more
seconds, and twice the lab's small host did not keep up and a viewer missed some pictures. For Cleave these are the
broadcasts in which nobody missed anything; [off.md](off.md#a-live-stream) tells of the other four, and those two are
among them.

## The database

The shop's database with 571 MB of files, while the app makes 100 transfers of money a second. Podman can put a volume
into the archive, but it does so while the container stands still: in our first try, by hand, that alone took a minute,
and then the database did not start, because Podman had made its directory with other rights than PostgreSQL wants. So
we did what somebody would do who knows both well. `rsync` copies the files twice beforehand, and once more, only what
has changed, while the database stands still. The app is the only one that is busy in both. Three moves by Cleave with a
report and a client from outside besides, in the same lab as those by CRIU, took 1.1, 1.2 and 1.3 s.

| | CRIU and `rsync` | Cleave |
| --- | --- | --- |
| The database was away for | 3.1 and 3.7 s | 1.1, 1.4 and 1.5 s |
| The same, before we had vacuumed the big table beforehand and told `rsync` to write in place | 20.2 and 21.1 s | |
| Before that, while everything runs | 32 to 45 s for the files, by hand | 5 to 12 s for the first copies of the machine, by the command |
| Transfers lost or booked twice | none | none |

The app felt more of Cleave than those numbers say. While the machine is copied beforehand, and while the copy's memory
arrives, it gets less done: with Cleave there were 13, 17 and 19 seconds of the 60 with fewer than 70 transfers instead
of 100, and with CRIU, in the two good moves, 3 and 4. Afterwards it catches up, and at the end of the minute it has
done about as many as with CRIU.

The time goes into the files. In the two good moves the database was written down and set up again in 2.5 and 3.1 s, and
the last `rsync` took 0.6 s. In the first two moves that one took 15 and 17 s: if a big file has changed at all, `rsync`
reads all of it on both sides, and writes it anew if it is not told otherwise. A copy of a machine has the disk as it
was at that moment, however large it is. It is on the same worker at first, here too. Four other databases [moved
on](off.md#what-came-out) to the other one while everybody was busy, and that was one more silence, of 0.6 s at most.
Where the files are on storage that both machines reach, or on a disk that can be taken from one and given to the other,
nothing has to be copied, and CRIU loses that handicap.

## When whoever moves it is killed

Between "written down" and "set up again" the service runs nowhere. In `lab/criu.sh killed` the move stops there, as if
whoever does it had been killed: the script just goes no further. Ten seconds later the server was still nowhere: ended
in the old machine, unknown in the new one. Then we set it up again by hand, from the archive, where it had been.
Everybody still had their connection, and nobody missed a picture, but they had waited 11.4 and 11.6 s, and would have
waited until somebody came. mpv stood still for 7.3 and 7.4 s.

That is no fault of CRIU, which does what it is told. But somebody has to know which of the two machines may set it up,
and that the other has not. That is what most of Cleave is: a second process that goes on when the command dies, and two
halves that come to one decision even without it. In five of the broadcasts above Cleave was killed as well, at five
steps, and nobody missed anything.

## One session out of a server

A session of PostgreSQL is one process, so we asked CRIU for that one, in a container, as `cleave lift` takes it:

```
$ criu dump --tree PID --tcp-established --leave-running …
Error (criu/namespaces.c:1117): Can't dump a pid namespace without the process init
```

It takes the whole container or nothing. Without a container, which we have not tried, the session still shares its
memory and its locks with all the others of that server, and could not go on without them. One would have to write down
the whole server, leave it running, and set up a second one beside it. Then there are two, as with a copied machine, and
all that `lift` does would still have to be done: who keeps both silent, who decides, and who leads the packets.

## What each of them needs

| | CRIU, with Podman | `cleave off` |
| --- | --- | --- |
| The kernel | one with `CONFIG_CHECKPOINT_RESTORE`, as the distributions have it. On Virtax that is an `efi` machine, which boots its own | Virtax's own, which on x86-64 has none: an `oci` machine. In an `efi` machine nothing of Virtax runs, and so Cleave does not work there |
| Containers of | Podman. Docker has `docker checkpoint`, which it [calls][docker] experimental and made for a single host | Docker |
| The other machine | has to be there, with the same image and the same runtime | is made by the command |
| Room | next to none | for a second machine of the same size, on the same worker, until it has moved |
| The network | by hand: a tunnel, the same address on both sides, and rules for the published ports, which Podman takes away with the container | done by the command, and taken away by `cleave part` |
| The files | by hand | all of the disk goes along |
| Which programs | those whose every resource CRIU knows | any, as long as they share nothing with those that stay: it copies the machine |
| Afterwards | no container is left behind in the old machine, but the tunnel and the rules are | paused containers in both, and a tunnel, until the two part; then a small program for each |

What `criu check` says in an `oci` machine is near the end of [the log](trials/12-criu.log). In both cases whoever comes
by the old address is still led through the old machine.

## How fair this is

- **CRIU was helped where we could.** The clock starts when everything by hand is done: the tunnel, the images, the
  first two copies of the files. The archive is in memory and not compressed. While the server is away, new connections
  wait: at first they did not, and a viewer by HLS who asked for the next piece in that second was refused, and gave up.
- **The machines differ in the kernel**, as they have to: Debian 13 with its own, and Virtax's. All else is the same
  kind of computer: two processors, which both workers and all machines share. But of the 15 broadcasts of Cleave's only
  one was in the same lab as CRIU's; the others were earlier that day, in labs of their own, and the three moves of the
  database that its table counts were on the morning after. No time here says how fast either is on a real server.
- **We know Cleave better than CRIU.** What we have not tried: writing down most of the memory beforehand
  (`--pre-checkpoint`), Kubernetes, [Paguro][], and the database's files on a Virtax disk of their own, which is taken
  from the one machine and given to the other. With that CRIU should do as well as with the live stream.
- **"Away" is not measured quite alike.** Cleave's clock stops when the copy is told to go on, and CRIU's when `podman
  container restore` has come back, which is a little later. What the clients saw is in the first table, and does not
  depend on that.
- Four broadcasts and four moves of a database are not many. Before them we had tried all of it by hand, to learn how it
  is done best. There are no logs of that here.

To see it for yourself, after `lab/town.sh`: `lab/criu-world.sh`, then `lab/criu.sh live NAME`, or `killed`, `db` or
`one`.

[CRIU]: https://criu.org/TCP_connection
[Podman]: https://docs.podman.io/en/latest/markdown/podman-container-checkpoint.1.html
[docker]: https://docs.docker.com/reference/cli/docker/checkpoint/
[Paguro]: https://www.picillo.de/en/blog/kubernetes-pod-live-migration/
