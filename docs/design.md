# How Cleave works

A copy of a running machine has everything the machine has, except its place in the network. The copy gets an address of
its own, Virtax drops what it sends from any other, and the other end of a connection does not know that there are now
two candidates for this end. TCP can have only one.

So a hand-over is three things:

1. **Nobody speaks on the connection while the copy is made.** Otherwise the original has said something that its copy
   does not know of, and the copy will say something else at the same place in the stream.
2. **One place decides who goes on, once.** The memory of a machine cannot be that place: it is copied too, and the
   decision with it.
3. **The network follows the decision**, and with it the packets of both sides.

TCP does the rest. It repeats what was not answered, so a pause of a second loses nothing, and the program at the other
end notices no more than the pause.

`lift` and `off` answer the three differently, because they take different things along.

|  | `lift`: one connection, or several | `off`: containers, with all they have open |
| --- | --- | --- |
| Silence | the worker drops the connections' frames | the containers stand still, their cables are pulled |
| Who decides | an entry in a map in the worker's kernel | the original, on its disk |
| The way to the copy | the worker turns the frames around | a tunnel between the two machines |
| Where the command runs | as root on the machine's worker | any x86-64 Linux where `vx` works |
| Can the copy change its worker? | no | yes, live |

## `lift`

```
                         worker
 client ──── tap of the original ──[valve]── original
                                      │
             tap of the copy ─────[fence]── copy
```

**The valve** is three small eBPF programs on the taps of the two machines (`bpf/valve.bpf.c`), ahead of Virtax's own.
For each connection they look up which hand-over it belongs to, and whose that one is: the original's, nobody's, or the
copy's. The decision is one write into that second map, also for several connections. Nobody sees half of it, and it
survives the command that made it.

1. **Check** that the session may leave, or all that are to leave together (below). For this the program itself goes
   into the machine, one static binary, so that nothing has to be installed there.
2. **Give the machine its own address a second time**, on its loopback. Virtax's init takes the old address off the
   copy's network card; the connection lives on through the second one. The copy must not ask its neighbours in the name
   of the old one, so for as long as it is there the machine asks only by the address of its card.
3. **Capture once while everything runs**, so that the next capture has little to save.
4. **Hold**: the owner is nobody. Frames are dropped in both directions, and TCP keeps what is not answered. This lasts
   for `--patience` seconds at most (10). Then a thread that waits for nothing else sends the connection home, even if
   Virtax does not answer or the command's own terminal is stopped.
5. **Capture, and start the copy**, on the same worker, on an empty network and with no way out. The fence goes up on
   its tap before it has sent a frame. If the tap's counter says otherwise the copy is thrown away and made again:
   nothing has been decided.
6. **In the copy**: is the session still there, and may it still leave? From here on it ends with this transaction (see
   below). The original is asked too, whether the session is still in the same transaction, and whether somebody else
   has come to need its locks. If several leave, the others in the copy are told to end first, and whoever waits for a
   lock there has to be gone: they could be in the way. If one leaves, they are told afterwards.
7. **Give**: the owner is the copy. Its frames get the original's hardware address and go in at the original's tap, so
   that Virtax's rules, its address translation and its published ports apply to them as before. What comes back is
   turned around the same way.
8. **The original ends its run of the session.** The locks are free. What it still says on the connection is dropped.
   Should it not end at once, it is told again until it does.
9. When the client has hung up, or the last of several, the copy is removed. Should a client begin a new connection by
   the port of one that has left, the valve lets it through to the original: the old one is over.

**What may leave.** The copy's database lives on a copy of the disk, and nothing that it writes would ever come back. So
the session has to be in a `READ ONLY` transaction

- that has no transaction id and no lock above `ACCESS SHARE`;
- that is not within a savepoint, where it may be read only for the moment, and has read something. Before that it could
  still say `READ WRITE`, and would see another moment than at home;
- on whose locks no session relies that stays (next paragraph);
- that writes no file (`COPY … TO '/a/file'`) and has started no program (`COPY … TO PROGRAM`);
- with one TCP connection, which comes from outside, by the card that has the machine's address.

PostgreSQL shows some of this in its views. The rest is in variables of the backend, and is read in its memory, at the
places that the symbols of PostgreSQL's own program give. All of it is looked at twice: before anything is changed, and
in the copy, before the decision.

**Several that belong together.** A `pg_dump -j 8` is nine sessions. The first one holds a lock on every table, and
exports its snapshot. The others read by that snapshot, each one table after the other, and rely on the first one's
locks: should they go, an `ALTER TABLE` could write a table anew behind their backs, and by the old snapshot the new one
looks empty. The dump would end well, with rows missing. So `--app pg_dump` takes all sessions of that name, by one
decision or not at all, and whoever would be left behind without those locks keeps the others from leaving, too.

PostgreSQL does not say who reads by whose snapshot. But it leaves traces. An exported snapshot is a file, which names
the oldest transaction that counts for it. Whoever reads by it has the same one as `backend_xmin` until the end, and an
isolation level that reads at one moment, which is in the backend's memory. Whoever has both is taken for one of them. A
dump with `--snapshot` has its snapshot from somebody else, and its first session exports none; there the same is asked
of sessions that also have the same `application_name` and come from the same address. This can be wrong in one
direction: on a quiet database two dumps that have nothing to do with each other may look as if they had. Then they can
only leave together.

Two moments are left. Before the others have come: the first session has exported its snapshot and nobody reads by it
yet, so it stays. And between the last look and the end of the original's run: from there on the snapshot's file says
nothing any more, and whoever has just begun to read by it ends first, with an error instead of a wrong answer.

There is one more reason to take them all. For each table a `pg_dump -j` asks for a lock again, does not wait for it,
and ends with an error if somebody else is waiting there. So it does not live through an `ALTER TABLE` that waits for
it, unless it leaves before it comes to that table. In the copy nobody waits any more.

**It ends with its transaction.** A client that has got its rows could go on and begin another transaction, in a machine
that is about to be thrown away. It would read what was, or write something and be told that it is done. So the copy
sees to it that there is no other one. The function that every transaction of PostgreSQL begins with is overwritten in
the memory of this one backend, with the few instructions that PostgreSQL itself obeys when somebody terminates a
session; and an `idle_session_timeout` of a millisecond ends one that says nothing more. A `pg_dump` has hung up by
then. A `psql` that asks for more is told `terminating connection due to administrator command`, or `… due to
idle-session timeout`, and connects again, as after a restart.

**After a crash** the map says what to do. Before the decision everything is undone, and the original goes on. After it
the rest of the steps is done; each can be done twice. Several lifts may go on at the same time, also from one machine:
they take turns where they touch the same thing, and the second address stays until the last one is over.

## `off`

A compose project: an app, a database, a report. The database is to leave.

```
 original                                    copy
 ┌───────────────────────────────┐           ┌───────────────────────────────┐
 │ app ─────┐                    │           │                    ┌───── db  │
 │ report ──┤ bridge ── tunnel ──┼───────────┼── tunnel ── bridge ┤          │
 │ (db) ─ ✂ ┘                    │           │                    └ ✂ ─ (app)│
 └───────────────────────────────┘           └───────────────────────────────┘
```

Here both ends of most connections are inside the machine, and never touch the worker. But a container has a network
card and a cable of its own. If the cable is pulled in one half and a tunnel put in its place, the others do not see
that their neighbour is now in another machine: it has the same address, the same hardware address, the same
connections, the same processes.

1. **Check** that they can be parted: they share no namespace, no socket of Docker and no files that one of them writes
   with those that stay, and are on one bridge network.
2. **Bring the program into the machine.** It is one static binary, and from here on a process that stays, *the half*.
   When the machine is copied there will be two. A machine has one `off` at a time; the next is refused until it is
   over.
3. **Capture until a capture has little to carry**, five times at most, while everything runs.
4. **Stand still.** The half pulls the cables of those that leave, freezes every container by its cgroup, and takes the
   addresses of the parted sides out of each other's neighbour tables. That last thing makes the kernel keep what is
   sent meanwhile, instead of sending it into nothing and trying again a second later. It is also told to ask for an
   address for a minute; by itself it gives up after three seconds, and tells the programs.
5. **Capture.** Now there are two halves in which everything stands still. The original's other containers go on as soon
   as the point is ready; those that leave stand still in both.
6. **The halves agree** on who goes on (next section).
7. The copy looks whether everything in it stands still, as the original has left it; if not it says no, and everything
   goes on at home. It takes the original's addresses off its bridge, pulls the cables of the others, opens its end of a
   VXLAN tunnel (UDP port 14789) and, once it has them, thaws those that left. The original puts its own end where their
   cables were. Each end sends only from its own machine's address, and never learns another one: whoever copies one of
   the two machines later copies its end too, which is dead there. A packet grows by 50 bytes in the tunnel, and one
   that fills the network does not fit any more. So as long as there is a tunnel, each machine tells whoever sends from
   outside that packets have to be smaller (its bridge has a smaller MTU), and TCP sends them again in pieces that fit.
8. **Tidying up.** On both sides the others stay as paused containers with their cables pulled, because Docker answers
   for the names of paused containers but not of removed ones. The copy gets an address of its own on the containers'
   network, so that whoever comes to it by a published port finds the way. The original has chosen that one, and two
   more for later, before it was copied: as long as machines are joined they are all on one network, and there may be a
   third from an earlier `off`.
9. **Nobody shall start one of them a second time**, on the data that it left behind. In place of its program there is
   now Cleave's own, the *stand-in*: that is what starts if Docker starts the container. That goes for a container that
   may only read its own files as well. The data of the Docker volumes that only it used has another name
   (`_data.left`), and where it was there is a file that says where the container lives. Docker mounts no file where an
   image has a directory, so it starts nothing new on that either. If there can be no stand-in, because the container's
   program is not in its own files or something is mounted within its volume, Docker is kept from starting the container
   at all: there is a file where its `/proc` would have to be. The command says so, and then nobody is found by that
   name in this machine once the two have parted.

The copy is an ordinary Virtax machine from then on. `vx machine move` takes it to another worker, live, and the tunnel
goes along, because it is a connection between two addresses that Virtax keeps. `--to WORKER` does that at the end. The
copy could also be started over there in the first place, but there it has to bring all of its memory before it runs,
and everybody would stand still for as long.

### Until the two part

The tunnel is there for what was open when the containers left: only the same addresses at both ends keep a connection
alive. But it lasts no longer than the two machines run, and each needs the other for everything. So the half stays and
watches over it, and the two *part*

- when Docker has started one of those that live in the other machine: after a restart of the machine or of Docker
  itself, or because somebody has said `docker restart`;
- when the other machine has parted;
- when somebody says `cleave part`. As long as a connection is open through the tunnel it refuses to, and says whose it
  is; `--cut` ends them.

The half then ends what is still open, so that both ends hear of it, removes the tunnel, gives the copy's network its
own gateway back, has Docker start the stand-ins, and is gone. In the copy it stays a little longer if somebody has come
to that machine by its own address. To the containers such a connection comes from the address that the copy had on
their network until then. So the copy keeps this one address, alone and without a network, until the last of these
connections has ended, and nobody who has one notices that the two have parted. From then on new connections go another
way:

```
 original                                    copy
 ┌───────────────────────────────┐           ┌───────────────────────────────┐
 │ app ──── stand-in for db ─────┼───────────┼─── door ──── db               │
 └───────────────────────────────┘           └───────────────────────────────┘
```

**The stand-in** is the old container with Cleave's program in it. So it has the name, the address and the published
ports of the one that left. It listens where that one listened, also on its sockets in the file system, where a health
check may ask. **The door** is a small container of Cleave's own, at port 14789 of its machine. It lets in whoever says
the word that only these two machines know, and leads to the container that is asked for. Docker keeps both running, and
starts them after a restart. Nothing has to be changed in the app or in the compose file: `db` is a name in both
machines, and so is `app`.

That way could not take over what is open, because a connection that is led on by a program is two connections. This is
why there is a tunnel first, and the other way later.

The two need not agree on when to part. The door's cable is pulled until its own machine has parted, so that it answers
is all the sign that the other half needs; it asks every two seconds. Whoever has begun goes on until it is done, also
if Docker does not answer at first. A machine that hibernates keeps its tunnel. A copy that somebody makes of one of the
two later has another address, and its half sees that and leaves.

### Who decides, when the one who decides is copied

The original does, by writing one block to its disk. But at the moment of the copy both halves are the same in every
bit, and both believe to be the original. The danger is a copy that wakes late, finds that its time is up, and goes on
by itself while the original does the same.

What tells them apart is that Virtax writes into a copy's memory *before its first instruction runs*: a page that counts
how often the machine was carried on from a saved state. The half reads the count before everything stands still, and
again before it does anything by its own clock. Only one that finds it unchanged may go on by itself. (There is a
standard sign for this as well, the generation id of the machine. Virtax renews it at the same moment, but [Linux shows
it to no program](found.md).)

```
     copy                              original
      | hello ------------------------->|  the network carries both ways
      |<------------------------- hello |
      | arrived ----------------------->|  decides: moved. Writes it down,
      |                                 |  opens its end of the tunnel
      |<------------------------- yours |
      | wakes them                      |
```

Nobody outside is needed for this. If the command and everybody around it dies while all stand still, the halves finish
among themselves: either the copy arrives and has them, or the original's patience ends (10 s, `--patience`) and
everything goes on where it was. Whoever comes later finds the decision on the original's disk and tidies up.

Somebody may copy the same machine for a reason of their own, just then. That copy, too, wakes up as a half and asks for
the containers. So the command tells the original which copy is meant, and it listens to no other. If nobody is there to
say so, it takes the first one that has asked for a second.

Once it is decided there is no way back, so what then does not work is tried again until it does: Docker may be slow to
answer, the machine may start anew in between. A decision that cannot be written, because the disk is full or broken,
has not been made, and everything goes on at home.

**The rules are a function** from a phase and an event to a new phase and things to do (`src/protocol.rs`), with no
clock, no file and no socket in it. The running halves call this very function, and so does a test that takes it through
every state that the rules can get into, 1,533 of them: messages are lost, late, doubled or out of order; the command,
either half and either machine dies at any point; the orders of a dead command arrive late. In none of these states do
the containers run in both halves, and from each there is a way to an end in which they run in exactly one. The test
also has to find five planted mistakes, among them the copy that goes by its clock alone. It says that the rules are
right, and not that Docker, the kernel and the disk do as they are told: that is what the trials are for.

## The one who comes after

Both commands begin by writing down what they are about to do, and start a second process that waits for a lock the
command holds. The kernel gives it the lock when the command ends, however it ends: also when somebody closes its
terminal. It then reads what has been decided and undoes or finishes. Everything made for a hand-over bears its name, so
that it is found without a list. If Virtax does not answer it tries again, for as long as it takes, and writes down why
in `/var/lib/cleave` (or `~/.local/state/cleave`, if the command did not run as root).

`cleave settle` does the same by hand, should both have been killed, and leaves alone what another process is still
working on.

## Why not another way

There are other ways, and most of them are better where they fit.

**Instead of `lift`**, when a long read holds a lock that somebody waits for:

- *End the backup, or give up the `ALTER`.* Right, unless hours are lost by the one and the other is tonight's fix.
- *Set a `lock_timeout`, and try again until it works.* Right for every change of a table, and for readers that are done
  soon. Each try holds up everybody for as long as the timeout says; while the backup reads, none gets through.
- *Read somewhere else.* A backup of the files takes no locks of tables. A replica can be dumped, though the `ALTER`
  that arrives there ends the dump, or has to wait for it. A fork of the machine can be dumped too, and Virtax makes one
  in a second. All of that is right for the next backup. `lift` is for the one that is hours in already, and for a
  reader who has not asked.

**Instead of `off`**, when something has to leave a machine that others live in:

- *Make the machine bigger.* `vx machine resize` does it while the machine runs. Right, as long as its worker has room
  and nobody needs to get away from the others.
- *Give every service its own machine from the start.* Right as well. `off` is for the machine that was not planned that
  way.
- *Replicate, and switch over.* For a database that is the proven way, also to another version or another kind of
  computer. It needs a second server beside the first until both have the same, and at the switch every session ends.
  Clients that connect again by themselves live through that. If a proxy such as PgBouncer has always been between them,
  they do not even notice, unless they are in the middle of a transaction: then the switch has to wait for them, or they
  break off. And there has to be something that replicates: a program that has its state only in memory has nothing.
- *Move the container with CRIU.* It takes a set of processes with its open TCP connections and sets it up again
  elsewhere: Podman does it for a container (`checkpoint --tcp-established`), Paguro for a pod of Kubernetes. No machine
  is copied for it, so where all of a container may leave, and its kernel has CRIU, this is the lighter way, and no
  slower. The kernel that Virtax starts for `oci` machines has none. We have [tried the two side by side](criu.md).

And CRIU takes sets of processes that have no ties to others. The session of a PostgreSQL server shares its memory with
all the others, so in the place of `lift` it would have to copy the whole server and leave it running
(`--leave-running`). Then there are two, as here, and everything on this page would still have to be done: who keeps
both silent, who decides, and who leads the packets.

## Limits

**Both**:

- TCP over IPv4; machines with one network card; x86-64. Cleave is neither built nor tried on anything else.
- `oci` machines, those that are made from a container image. In an `efi` machine, which boots its own system, nothing
  of Virtax runs, so Cleave cannot reach the containers or the database there. Both commands say so, and change nothing.
- The copy needs as much memory as the machine, and on the same worker, for as long as it is there.
- The first copy of a machine takes as long as Virtax needs to save all of its memory. Everything goes on meanwhile, but
  whoever waits for the command waits for that too.
- Two things that Cleave relies on are not in Virtax's documentation, and another release may have them otherwise. We
  have used 0.1.19 and 0.1.21, and no other. *How a tap is named*: if `lift` finds none of the name that it expects, it
  says that the machine runs elsewhere, and changes nothing. *The page that counts*: if it is not there, or of another
  version, the original does not go on by its own clock when nobody asks for the containers, but only when it is told
  to. The command tells it, or its second process, or `cleave settle`.

**`lift`**:

- PostgreSQL 14 or later on x86-64, and read-only transactions. We have used 14 to 19.
- A `pg_dump -j --snapshot=…` whose other sessions have not come yet looks like one without `-j`: PostgreSQL knows of no
  difference. Lifted then, it leaves them to read without its locks. Wait until they are there. Without `--snapshot` it
  is refused for as long.
- The original has to stay on its worker while the connection is away; if it moves or stops, that client gets a reset or
  hears nothing more, but never wrong data. The copy stays on the same worker.
- If the copy dies while the client is there, the client gets an error, as from a server that has crashed, and has to
  begin again. The original has ended its run of the session by then.
- The map has no clock. If the command and its second process are both killed while a connection is held, it stays held
  until somebody runs `cleave settle`, or the client gives up.
- What the client still does within its transaction happens in the copy. A read-only transaction may say `NOTIFY` as
  well, and then only the copy hears it. In `READ COMMITTED`, where each statement sees what is there when it begins,
  that is what was there when the machine was copied. A `COPY … TO '/a/file'` that begins only then writes the file into
  the copy, and it is gone with it.
- A machine that is stopped while a session is away keeps a directory of a few megabytes, `/var/lib/cleave/session-…`.

**`off`**:

- Docker with cgroup v2; what leaves is on one bridge network and shares nothing that either writes with what stays. The
  network may not be an internal one, nor Docker's default one, where nobody has a name: once the two have parted each
  needs the other's name, and a way out to its machine.
- As long as there is a tunnel, the two Dockers know nothing of each other's new containers. Start one in each machine
  on that network, and both may get the same address. Then one of them is not found. Part the two first, or give them
  addresses that you choose.
- A container that Docker starts anew in the second between the decision and the end of the command, because its program
  has just ended, may start once more in the machine where it no longer lives.
- When the two part, what is open between them ends, as after any restart. Until then the original carries the traffic
  of those that left, also that of published ports, and what they say to the outside.
- After that only TCP is led on. Whoever answers on UDP is reached at the other machine's address, and no longer by
  name. The server sees the door's address, and not that of its client. The way between the two machines is as open as
  Virtax's network is: nothing is encrypted there that was not before.
- As long as there is a tunnel, `docker compose up` fails for those that live in the other machine: they are paused.
  After that it finds them running and changes nothing.
- `docker compose down` throws the stand-ins away, and `up` after it makes new containers, as it does when an image or
  the compose file has changed. In the machine where a service no longer lives, that fails for one that has a volume
  with a name. **One without starts a second time**: one that has no volume at all, one whose volume has no name and is
  new and empty then, and one whose data is a directory of the machine, which stays where it is in both. So a service is
  changed or updated in the machine where it lives, and there by its name: `docker compose up -d db`.
- Docker keeps the memory of the paused containers until the two part.
- A machine that has started again keeps a directory of a few megabytes, `/var/lib/cleave/cleave-…`, until the next
  `cleave off` or `cleave part` in it.
- Processes of the machine that are not in containers go on in both halves. The copy starts without a way to the outside
  (`--egress eth0=none`), so that they do nothing twice there. But that rule leaves the machines of the same network
  within reach, as the two halves have to be for each other: what writes to one of them then writes twice, and has to be
  stopped before.
- That rule stays with the new machine until somebody opens the way, with `vx machine egress ID eth0 --all`. The
  containers that left do not need it at first, because they reach the outside through the original. Once the two have
  parted they do.
- Should the copy die in the first seconds, after waking them and before the restart policies are set, Docker may start
  the others there once more, cut off from everybody.

## Why it is not a service of Virtax's

Virtax lets an operator put services of their own on every worker and into every machine. A service in a machine can be
told of three moments: before a capture, after a start from a point, and after a wake. That sounds like what `off`
needs, and does not suffice, in 0.1.19 and in 0.1.21:

- **The original is not told when the capture is over.** It is the one that has to go on then with all that stays, and
  the one that decides. The copy is told, but it does not have to be: it sees by the page that counts who it is.
- **Before a capture everybody is told**, whoever captures and for whatever reason, and the capture waits for the
  answer. The containers may only stand still for a capture of Cleave's own.
- **It is set up once for the whole cluster**, by its operator. `off` works for whoever may use a machine, and leaves
  nothing in the others.

A service on the workers, which is the place for `lift`, runs as a user who may not touch the taps. What would help both
is a hook *after a capture* in the original, and a way to put a program of one's own on the tap of one machine. Then
Cleave would not have to know how Virtax names its taps.

## Earlier work

**One machine becomes two.** [SnowFlock][] (2009) forks a running machine to have more hands, [FlurryDB][] (2011) that
of a database, behind a proxy that knows of it, and [HyPer][] (2011) forks a database's process for reports. The copies
are there for new work, and nobody who is connected goes along.

**One machine is taken apart.** This is where `off` has its nearest relatives. A [patent of VMware's][vmware], filed in
2009 and granted in 2017, copies a running machine, ends in each of the two the programs that go on in the other, and
has a router, which may be a part of the hypervisor, lead each open TCP connection to the machine that its program is in
now. So the idea of `off` is older than we are. The patent does not say what happens when something fails on the way,
how the two learn which of them they are, or who keeps both quiet while the copy is made; nor does it speak of
connections between two programs of the same machine. A [patent of Ericsson's][ericsson], filed in 2010, splits a
machine into two, and one of them moves on. It gives the new half a new address and leaves it to the programs to live
with that, says that a tunnel may be used, and wants the guest's system changed for it. A [thesis][] of 2014 has built
such a thing: it copies the machine, with its memory, and ends each program in one of the halves. What was connected is
lost, or a proxy in front makes a new connection.

**One connection gets another end.** [LARD][] (1998), [Migratory TCP][] (2002), [tcpcp][] (2004) and [Prism][] (2021)
hand an open connection to another computer. Each has a protocol, a kernel or a switch made for it, and programs that
take part. [Split/Merge][] (2013) divides the flows of a network appliance among its replicas while the network leads
the packets after them; the appliance has to be ported to it.

**Everything goes at once.** Every live move takes a machine with all its connections. [Remus][] (2008) keeps a second
machine ready, which takes over all of them when the first one dies. [CRIU][] takes a container, and what is built on it
takes it to another host, lately [Paguro][] with programs in eBPF that lead the packets. The one who was there before is
gone then, or stands still for good.

What we have found nowhere is a program that does this and that anybody can run, with the usual programs at both ends;
two halves of a machine that settle by themselves which of them has a service, whoever dies on the way; a way for
connections that never leave the machine; and one session that leaves a server while the others stay.

[SnowFlock]: https://doi.org/10.1145/1519065.1519067
[FlurryDB]: https://doi.org/10.1145/1987816.1987818
[HyPer]: https://doi.org/10.1109/ICDE.2011.5767867
[vmware]: https://patents.google.com/patent/US9817695B2/en
[ericsson]: https://patents.google.com/patent/US20130212281A1/en
[thesis]: https://wcl.cs.rpi.edu/theses/jonathangoldszmidt-master.pdf
[LARD]: https://doi.org/10.1145/291069.291048
[Migratory TCP]: https://doi.org/10.1109/ICDCS.2002.1022294
[tcpcp]: https://www.kernel.org/doc/ols/2004/ols2004v1-pages-9-22.pdf
[Prism]: https://www.usenix.org/conference/nsdi21/presentation/hayakawa
[Split/Merge]: https://www.usenix.org/conference/nsdi13/technical-sessions/presentation/rajagopalan
[Remus]: https://www.usenix.org/conference/nsdi-08/remus-high-availability-asynchronous-virtual-machine-replication
[CRIU]: https://criu.org/TCP_connection
[Paguro]: https://www.picillo.de/en/blog/kubernetes-pod-live-migration/
