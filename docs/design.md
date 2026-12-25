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

|  | `lift`: one connection | `off`: containers, with all they have open |
| --- | --- | --- |
| Silence | the worker drops the connection's frames | the containers stand still, their cables are pulled |
| Who decides | an entry in a map in the worker's kernel | the original, on its disk |
| The way to the copy | the worker turns the frames around | a tunnel between the two machines |
| Where the command runs | as root on the machine's worker | anywhere `vx` does |
| Can the copy change its worker? | no | yes, live |

## `lift`

```
                         worker
 client ──── tap of the original ──[valve]── original
                                      │
             tap of the copy ─────[fence]── copy
```

**The valve** is three small eBPF programs on the taps of the two machines (`bpf/valve.bpf.c`), ahead of Virtax's own.
For each connection they look up its owner: the original, nobody, or the copy. The decision is one write into that map.
Nobody sees half of it, and it survives the command that made it.

1. **Check** that the session may leave (below). For this the program itself goes into the machine, one static binary,
   so that nothing has to be installed there.
2. **Give the machine its own address a second time**, on its loopback. Virtax's init takes the old address off the
   copy's network card; the connection lives on through the second one.
3. **Capture once while everything runs**, so that the next capture has little to save.
4. **Hold**: the owner is nobody. Frames are dropped in both directions, and TCP keeps what is not answered.
5. **Capture, and start the copy**, on the same worker, on an empty network and with no way out. The fence goes up on
   its tap before it has sent a frame. If the tap's counter says otherwise the copy is thrown away and made again:
   nothing has been decided.
6. **In the copy**: is the session still there, and still read only? From here on the database can confirm no write.
7. **Give**: the owner is the copy. Its frames get the original's hardware address and go in at the original's tap, so
   that Virtax's rules, its address translation and its published ports apply to them as before. What comes back is
   turned around the same way.
8. **The original ends its run of the session.** The locks are free. What it still says on the connection is dropped.
9. When the client has hung up, the copy is removed.

**What may leave.** The copy's database lives on a copy of the disk, and nothing that it writes would ever come back. So
the session has to be in a `READ ONLY` transaction, without a transaction id and without a lock above `ACCESS SHARE`.
PostgreSQL shows the last two in its views. The first is in no view: it is a variable in the backend's memory, and is
read there, at the place that the symbols of PostgreSQL's own program give. A session with a second TCP connection is
refused as well, since the copy could not go on with it.

**After a crash** the map says what to do. Before the decision everything is undone, and the original goes on. After it
the rest of the steps is done; each can be done twice.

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

1. **Check** that they can be parted: they share no volume, no namespace and no socket of Docker with those that stay,
   and are on one bridge network.
2. **Bring the program into the machine.** It is one static binary, and from here on a process that stays, *the half*.
   When the machine is copied there will be two.
3. **Capture until a capture has little to carry**, five times at most, while everything runs.
4. **Stand still.** The half pulls the cables of those that leave, freezes every container by its cgroup, and takes the
   addresses of the parted sides out of each other's neighbour tables. That last thing makes the kernel keep what is
   sent meanwhile, instead of sending it into nothing and trying again a second later.
5. **Capture.** Now there are two halves in which everything stands still. The original's other containers go on as soon
   as the point is ready; those that leave stand still in both.
6. **The halves agree** on who goes on (next section).
7. The copy takes the original's addresses off its bridge, pulls the cables of the others, opens its end of a VXLAN
   tunnel and thaws those that left. The original puts its own end where their cables were.
8. **Tidying up.** On both sides the others stay as paused containers with their cables pulled, because Docker answers
   for the names of paused containers but not of removed ones. The restart policies are set so that each container comes
   back in one place only.

The copy is an ordinary Virtax machine from then on. `vx machine move` takes it to another worker, live, and the tunnel
goes along, because it is a connection between two addresses that Virtax keeps. `--to WORKER` does that at the end. The
copy could also be started over there in the first place, but there it has to bring all of its memory before it runs,
and everybody would stand still for as long.

### Who decides, when the one who decides is copied

The original does, by writing one block to its disk. But at the moment of the copy both halves are the same in every
bit, and both believe to be the original. The danger is a copy that wakes late, finds that its time is up, and goes on
by itself while the original does the same.

What tells them apart is that Virtax writes into a copy's memory *before its first instruction runs*: a page that counts
how often the machine was carried on from a saved state. The half reads the count before everything stands still, and
again before it does anything by its own clock. Only one that finds it unchanged may go on by itself.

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

**The rules are a function** from a phase and an event to a new phase and things to do (`src/protocol.rs`), with no
clock, no file and no socket in it. The running halves call this very function, and so does a test that takes it through
everything that can happen: every message lost, late, doubled or out of order; the command, either half and either
machine dying at any point; the orders of a dead command arriving late. The containers never run in both halves, and
from every state there is a way to an end in which they run in exactly one. The test also has to find five planted
mistakes, among them the copy that goes by its clock alone.

## The one who comes after

Both commands begin by writing down what they are about to do, and start a second process that waits for a lock the
command holds. The kernel gives it the lock when the command ends, however it ends. It then reads what has been decided
and undoes or finishes. Everything made for a hand-over bears its name, so that it is found without a list. `cleave
settle` does the same by hand, should both have been killed.

## Why not something simpler

- **"Cancel the `ALTER`."** That is right, unless it is tonight's fix and the backup has hours left.
- **"Dump from a fork in the first place."** Right for the next backup. `lift` is for the one that is already hours in.
- **"Give every service its own machine from the start."** Right as well. `off` is for the machine that was not planned
  that way, and it needs no downtime.
- **"Use the database's own replication."** Works, for a database, with a second one set up beside it and a switch that
  ends all sessions.

## Limits

**Both**: TCP over IPv4; machines with one network card. The first copy of a machine takes as long as Virtax needs to
save all of its memory. Everything goes on meanwhile, but whoever waits for the command waits for that too.

**`lift`**: PostgreSQL, read-only transactions. The original has to stay on its worker while the connection is away; if
it moves or stops, that client gets a reset or hears nothing more, but never wrong data. The copy stays on the same
worker.

**`off`**:

- Docker with cgroup v2; what leaves is on one bridge network and shares no volume with what stays.
- The link between the two machines lives as long as both run. After a restart of either, each container comes back in
  its own half, but they no longer find each other by the old name: then the app has to be told the new machine's
  address. Until then the original carries the traffic, also that of published ports.
- Compose does not know that something has left. As long as its old half is paused, `docker compose up` refuses to start
  it, with an error. After a restart of the machine the old half is stopped instead, and `up` would start it, on the old
  data: before that the services that left have to come out of the compose file.
- Docker keeps the memory of the paused containers. `docker rm -f` frees it, and with it goes the name.
- Processes of the machine that are not in containers go on in both halves. The copy starts without a way to the outside
  (`--egress none`), so that they do nothing twice there; the containers that left reach the outside through the
  original.
- Should the copy die in the first seconds, after waking them and before the restart policies are set, Docker may start
  the others there once more, cut off from everybody.
- On aarch64 Virtax puts the page with the count elsewhere. There the original does not go on by itself, but only when
  it is told to.

## Earlier work

HyPer (2011) forks the database process for new reports; SnowFlock (2009) and FlurryDB (2011) fork virtual machines to
add capacity; LARD (1998), Migratory TCP (2002) and tcpcp (2004) hand over one connection with a program written for it;
Remus (2008) hands over every connection when a server dies; CRIU and the tools built on it move whole containers. We
have found nothing that hands an open connection, with the unmodified program behind it, to a copy of the machine while
the original goes on with all the others.
