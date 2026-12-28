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

The three commands answer the three differently, because they take different things along.

|  | `split`: some of the clients | `lift`: sessions of PostgreSQL | `off`: containers, with all they have open |
| --- | --- | --- | --- |
| Silence | the worker drops the connections' frames | the same | the containers stand still, their cables are pulled |
| Who decides | an entry in a map in the worker's kernel | the same | the original, on its disk |
| The way to the copy | the worker turns the frames around, or gives them the original's address | the worker turns the frames around | a tunnel between the two machines |
| Where the command runs | as root on the machine's worker | the same | any x86-64 Linux where `vx` works |
| Can the copy change its worker? | yes, live | no | yes, live |
| Who comes later | goes to one of the two | goes to the original | goes where the service is |

## `split`

A machine divides. A part of those who are connected goes on with a copy of it, and whoever comes later goes to one or
the other. It uses the valve and the fence of `lift` (below), and takes nothing for granted about the server: the
machine's kernel says which connections there are, and nobody asks the program.

1. **Choose.** Who is connected to the port, and every second one of them, or whoever `--peer` names. If the program
   that holds their connections has a file open to write anywhere in it, or writes one by way of its memory (`mmap`), as
   it may long after it has closed it, `split` refuses: from then on each half would have its own, and neither would
   know of the other's. `--apart` says that this is as it should be. Files that a server only adds to, such as its log,
   are named, and no reason to refuse. So are other programs of the machine that write files. This is a look at what is
   open at that moment, and no proof: see [Limits](#limits).
2. **The address a second time, and a first capture** while everything runs, as with `lift`.
3. **Choose again**, for some have come meanwhile and some have gone, or a server may have begun to write, and **hold**
   those who leave. All others go on and notice nothing. If everybody from an address leaves, or everybody at all, so
   does whoever has only just come and waits for a busy server to accept him. He waits in the copy as he did here.
4. **Capture, and start the copy** behind the fence. If Virtax can make a copy that is silent from the start, which
   takes [our patch](../patches/README.md) today, `split` and `lift` ask for one.
5. **In the copy everybody else's connections are over.** A connection is ended the way its holder would do it, without
   the holder: the kernel lets one process take a second handle to what another one has open (`pidfd_getfd`), and to
   shut it down in both directions. The server reads that the client has hung up. That is something every server can
   deal with, and the reason why none has to be prepared. What it would answer does not get past the fence.
6. **Give**: one write, for all of them.
7. **In the original those who have left are over**, in the same way. Each half has half of the work now. That these
   connections are over is told to nobody outside, so nobody confirms it, and the kernel forgets them after three
   seconds instead of minutes. If the server had not accepted one of them yet it ends as soon as it is accepted.
8. **Share.** The valve sends whoever begins a connection to one of the two. Which one follows from what the first
   segment says, so that the same segment, sent again, goes to the same place. With `--together` it follows from the
   client's address alone, for servers that know their clients from one connection to the next. Those who were there
   before are where their others are.
9. **The copy is a machine like the original**, with an address of its own, and may send to the outside what the
   original may (`vx machine egress`). Until the decision it may send nothing.

A machine can divide again, and its copies are then taken turns with. `cleave drain` ends it: nobody new is sent to the
copy, and when the last one has hung up the copy is removed. `--within 60` hangs up for them after a minute.

**After a crash** the map says what to do, as with `lift`. The second process that every command starts stays for as
long as the copy is there, and looks after it. It asks the copy every five seconds whom it has. What the copy's kernel
does not know, twice in a row, is taken out of the table: somebody went without a word, or never came all the way. If
the copy is paused or hibernated, nobody new is sent there until it runs again. If it was stopped, or has started again
by itself, what it had is lost. Then the valve lets its clients through to the original, whose kernel does not know them
and says so: they hear at their next word that the connection is over, and can begin another one, as after any server
that has crashed.

**What must not run twice.** A machine is copied with all that goes on in it, also what has to do with no client, such
as a job that sends mail every hour. `--first` is a command that the copy runs before it is given anybody, and what it
ends there never speaks to anybody. `--then` is one for the original, once the others have left it.

**A request in the middle of its work is worked on twice.** Up to the decision the two are the same, so what a server
has begun for a client goes on in both, for him who leaves and for him who stays. He gets one answer: the other half
finds that he has hung up. If the answer is only computed or read, as from a language model or a file, one of the two
has worked in vain for a moment. If the request changes something elsewhere, say a row in a database on another machine,
that may happen twice, as when somebody asks again who got no answer. There the same helps as against that: a number
that each request has, and that counts once.

**With `--finish` no request is in the middle of its work.** If the server is itself connected to somebody when the
command begins, a database say, it is so without being asked for, with three seconds. While the first capture is made,
when everybody still speaks, the valve listens to who has the last word on each of the machine's connections. Then,
before anything is held, it lets nobody ask anything new by these ports: what brings the machine something to read is
answered "not now", as while a connection is held. Whoever only begins a connection gets in, what the machine says goes
out, and whoever is in the middle of asking may say the rest, as he is waited for. So the server comes to the end of
what it has. It has when it had the last word on each connection of a client's, and when nothing has come that nobody
has read, which the machine's own kernel knows. For the connections that the server itself has open to somebody else it
is the other way round: if it had the last word, it waits for an answer. When there is nobody who waits the machine is
copied, and once it is, everybody may ask again. If somebody still waits when the time is over nothing is divided. Nor
if nobody has listened for a while, because another command has been at the same machine: then it could not be known.
All of it ends by the kernel's clock if nobody is there who could end it.

It goes by who has spoken last, and knows nothing of what was said. So it is for servers whose clients ask, wait for the
answer, and ask again: HTTP/1.1, or Redis and PostgreSQL as most use them. It is not for those where many questions are
under way on one connection, as with HTTP/2: there the first answer counts for all of them. Nor for a server that owes
somebody an answer all the time, as with a long poll, or that writes a log to somebody who never answers: there it gives
up each time, and says whom it has waited for, and `--finish 0` is not to wait. An answer of which the beginning has
come counts as one, so a model that writes for a minute is not waited for. With TLS 1.3 what the server says when a
connection has just begun, that one may come back to it later, counts as one too, although the first question has come
already. And it does not see work that a server goes on with when it has answered everybody.

Those who have said nothing since the command began are known only from the machine's kernel, which says for how long
each side has been silent, by a clock that ticks a hundred to a thousand times a second. Whoever is near, was answered
within one tick and asked again within the same one looks like somebody who has his answer. So the command names those
of whom it cannot be told. What they may have asked has taken longer by then than anybody is waited for, and if the
server still works on it both will do it.

If the server has a connection of its own open, say to a database, it is over in the copy, as always. But nobody has
asked by it and waits. What the server makes of it is its own affair: some look before they use one again, and others
tell the next client that it went wrong.

**What a router says.** On the way to a client there may be a network that takes only smaller packets. The router before
it then says so, about the packet that was too long and to the address that it came from, and TCP says the same again in
smaller ones. But that address is the original's, which knows nothing of the connection any more, and the copy would go
on saying what never arrives. So the valve reads which connection it is about, and leads it to whoever has that one.

### The copy goes to another worker

A machine that has more to do than its worker can carry gains nothing from a copy beside it. So `--to WORKER` has it
move there, with Virtax's own live move. But by its tap it can be reached only on this worker, and between two workers
Virtax carries nothing but what machines say to each other by their own addresses. That is right, and it stays so. So
what a client says goes there as something that the original says to its copy:

```
             worker-0                                         worker-1
 client ──── tap of the original ──[valve]── original
                                      │
                                      └── from original:20817 to copy:80 ──[far end]── copy
```

- **The way.** Each connection gets a port of the original's that stands for its client, between 1024 and 32767, where
  machines take none for connections of their own. The valve writes the original's address and that port in the place of
  the client's, and the copy's address in the place of the original's.
- **The far end** is two small eBPF programs on the copy's own network card, inside the machine (`bpf/far.bpf.c`), and
  they move with it. They put the client's address back before the copy's kernel sees the segment, and do the reverse
  with what it answers. So the server still sees who its client is, and the connection is the one that it was.
- **Nothing grows.** Only addresses and ports change, and Virtax's network does not carry a longer frame. A connection
  that is new has to say whom its way stands for, and does so once: its first segment, which is short, has a second IP
  header around it, and the number of that header is the way. What a router says goes there in a second header too. It
  is short as well, and about the connection as the copy knows it.

They change over while everybody speaks, in three steps. First the valve understands both ways. Whoever begins a
connection in that moment is not answered, and asks again a second later, as TCP does. Then the copy answers by the far
way. Then the valve takes it too. Now it does not matter any more where the copy is, and it moves. It does so once it
has said something new to each of its clients, or after five seconds if one of them wants nothing. For the copy's memory
comes from the disk when it wakes, and the live move reads all of it as well: whoever waits for an answer would wait for
both.

If there is no room for it on the other worker it stays, and is reached all the same; `vx machine move` can be said
again later.

### Who comes from outside needs the original no more

By the far way a client of the copy's still needs the original's tap, and so its worker. If that stops, he hears nothing
more. But whoever comes from outside, by a public port, passes one of Virtax's ingress nodes first, and there he can be
led elsewhere. With `--edge "ssh ingress-0"` he is:

```
                              ┌── public port of the original ── worker-0 ── original
 client ── ingress ──[edge]───┤
                              └── public port of the copy ────── worker-1 ──[far end]── copy
```

- **The copy gets a public port of its own**, beside the one that the clients know, and nobody is told of it. A program
  on the ingress node's outside card (`bpf/edge.bpf.c`), ahead of Virtax's, puts the one in the place of the other, and
  back in the answers. The rest is Virtax's own work: it carries what comes by that port to the copy, wherever it is.
- **The copy answers everybody by the way he has come last.** So nothing has to be changed over in steps. The far end
  knows both ways, and whoever comes by the new one is answered by it from then on. If the ingress node forgets
  everything, they come by the original's worker again, and are answered there.
- **New ones are divided there**, by the first segment, as the valve does it. The valve must not do it again: so the
  segment gets a bit that nobody uses if it is the original's, and the valve takes that away.
- **If the original does not answer, the copy does.** Whoever gets no answer asks again after a second, as TCP does, and
  is the copy's then. It is the same if the original refuses him, because it runs and its server does not yet: he does
  not hear that. So nobody has to notice first that the original is gone. Should it answer after all, that is dropped:
  one connection has one other end.
- **What is said late does no harm.** The one who stays with the split says every 30 seconds all of what is to be, and
  what he says was true a moment ago. Meanwhile somebody may have hung up, and have come again by the same port to the
  other half. So each order bears the time at which it was found out, by the ingress node's own clock, and whoever has
  begun since is not meant by it. Only one process at a time speaks with the ingress nodes: whoever holds the split.

**When the original's worker starts again** the valve and all that it knew are gone. That the connections were given is
in the journal, and who they are the copy knows. `cleave settle`, or the second process if it lives, takes the split up
again from these two, and removes nothing. In the meantime the ingress node goes on by itself.

**Whether the original is there** decides who gets the new ones. As long as its tap is there, it is. If it has been
started again it has another tap, and then it has to run and its server has to wait at the port. If it does not say so,
what was known before still holds.

`cleave drain` says that new ones go to the original only once the ingress nodes know it. Then it waits for the others
as always, and in the end the port, the programs and their lists are gone from there. Only Cleave's own file stays, in
`/var/lib/cleave`.

### The original starts again

When nobody needs the original any more it can be stopped. `cleave replace` makes use of that: all of the clients leave,
not a part of them, and what comes back in the original's place may be something else.

1. **Everybody goes to the copy**, and so does whoever comes from then on. The valve and the ingress nodes know that
   before the connections are held. So there is no moment in which somebody could still begin one with the original, and
   nothing has to be noticed when it stops.
2. **Nobody needs the original.** That is looked at in three places: its own kernel has no client's connection, the
   valve knows nobody whom the ingress nodes do not lead, and the copy says that the last word of each has come
   directly. Whoever has nothing to say is asked something, as TCP asks whether somebody is still there. Whoever has
   only begun is waited for for five seconds: he has been answered three times by then, and if he still says nothing he
   has come by another way, or it was a stray segment. If anybody else is left after a minute the original is not
   stopped. All of this is looked at again when it has got what is new, just before it is stopped: that may have taken a
   while.
3. **It gets what is new, and starts again.** Virtax may start it on another worker. It keeps its address and its public
   port, and the ingress nodes send them on to wherever it is. Nothing of the valve is needed there.
4. **It has to serve** before anybody is sent there: its ports, and what `--ready` asks, twice in a row and two seconds
   apart. From then on whoever comes is the original's. Who is connected to the copy stays there. If no answer comes, or
   not all of it, from the original or from the copy, new ones go where they went before.
5. **The copy goes** when it has nobody any more, and the original has served for a minute without a break.

Each of these is written into the journal before it is begun, and is something that may be done twice. So whoever comes
after one that was killed goes on at the same place. The command itself does only the first of them, and then looks on.
There is one rule for new ones all through: the original's if it serves, and else the copy's.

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

**A pause that ends when it ends.** While nobody owns a connection its segments are dropped, and TCP says them again:
after 0.2 s, then 0.4, 0.8, 1.6 and so on. If the pause is over just after one of these, most of the next one is still
to come, and for the client a pause of 1.5 s is one of 3 s. So the valve answers each segment that it drops, in the name
of the other end: "host unreachable". For a connection that stands this is no error, and Linux takes it as a sign to go
on asking at the first interval ([RFC 6069][]): four or five times a second. Whoever only begins a connection gets no
such answer, for it would end his attempt. The same is said to the machine and to its copy. A client who comes by a
published port of the worker's does not get it: on the way back the address is translated for TCP and not for this. For
him it is as without it, and a pause can be up to twice as long as the hold.

1. **Check** that the session may leave, or all that are to leave together (below). For this the program itself goes
   into the machine, one static binary, so that nothing has to be installed there.
2. **Give the machine its own address a second time**, on its loopback. Virtax's init takes the old address off the
   copy's network card; the connection lives on through the second one. The copy must not ask its neighbours in the name
   of the old one, so for as long as it is there the machine asks only by the address of its card.
3. **Capture once while everything runs**, so that the next capture has little to save.
4. **Hold**: the owner is nobody. Frames are dropped in both directions, and TCP keeps what is not answered. This lasts
   for `--patience` seconds at most (10). Then a thread that waits for nothing else sends the connection home, even if
   Virtax does not answer. If that does not happen within one more second, as the command has been killed together with
   its second process, or stopped, the kernel does it: the valve has the time written down, and its own clock. So the
   decision has to be made there too. A program in the kernel makes the copy the owner, or the original, with one
   instruction that works only if nobody is, and whichever comes first is the decision.
5. **Capture, and start the copy**, on the same worker, on an empty network and with no way out. The fence goes up on
   its tap before it has sent a frame. If the tap's counter says otherwise the copy is thrown away and made again:
   nothing has been decided. That never was necessary in our trials, and with a Virtax that has [our
   patch](../patches/README.md) it can not be: there the copy says nothing until the fence is up and Virtax is told so.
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

**What only looks like the client.** A segment that begins a connection, or breaks one off, may have the client's
address and port and still not be his. TCP looks at its number and goes on, and only the kernel that has the connection
can do that. So the valve does not judge by such a segment. One that begins a connection goes to the copy, as long as
the old one is not over, and the copy answers as TCP does: if the client has really forgotten the old connection, he
breaks it off then, begins again, and gets through. That he breaks off counts only until he says something else, and the
connection is forgotten only once the copy, when it is asked, does not have it any more. With `split` new connections
are shared out by the first segment, before anybody knows whose it is. If the client then goes on far from the number
with which he seemed to begin, or has not heard the number with which the copy has answered, he has been connected to
the original all the while, and stays there. Until he goes on, what the original says to him gets through, unless it
might be the answer to somebody who begins: so he misses nothing if he only waits.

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

All commands begin by writing down what they are about to do, and start a second process that waits for a lock the
command holds. The kernel gives it the lock when the command ends, however it ends: also when somebody closes its
terminal. It then reads what has been decided and undoes or finishes. Everything made for a hand-over bears its name, so
that it is found without a list. If Virtax does not answer it tries again, for as long as it takes, and writes down why
in `/var/lib/cleave` (or `~/.local/state/cleave`, if the command did not run as root).

`cleave settle` does the same by hand, should both have been killed, and leaves alone what another process is still
working on.

## Why not another way

There are other ways, and most of them are better where they fit.

**Instead of `split`**, when a machine has more to do than it can:

- *Make it bigger.* `vx machine resize` does it while it runs, and changes nothing for anybody. Right for as long as its
  worker has room, and the server can use more processors than it was started with. Many cannot: `nginx` with a fixed
  number of workers, a model that computes with `-t 4`, anything with one thread.
- *Start another server beside it, and send the new ones there.* Right wherever connections are short: in a minute half
  of the load has moved. `split` is for those that last, such as an answer that takes a minute, a call, a terminal or a
  download. They stay where they are, and the machine stays full until they are over.
- *Move the whole machine to a bigger worker.* Virtax does it live. Right if there is one with room for all of it. Two
  halves find room more easily, and then have two workers' processors.
- *Let the clients connect again.* Right, if they do that by themselves and lose nothing by it. Whoever has read half of
  an answer has to ask again, and the server has to compute it again, when it has too much to do already.
- *A proxy in front that knows the protocol*, and can ask another server for the rest. Right where there is one. It has
  to be there from the start.

**Instead of `replace`**, when there is a new version:

- *Start a new machine from the new image, and [switch the public port over][switch].* Right when the new version is an
  image, as it mostly is, and when it does not matter how those end who are connected to the old one: the [ingress
  node][ingress] sends everybody to the new machine from then on, and every connection that is open breaks. `replace` is
  for a machine that has something that the image does not, on its disk or in how it was set up, and for clients who are
  to go on.
- *Tell the server to finish.* Many can: they take nobody new, and end when the last one has gone, or when a time is
  over, and then they cut off whoever is left. Right where all are done within that time, and nobody new has to be
  served meanwhile, or another one takes them. How long that is with others is [below](#earlier-work): 20 minutes in one
  place.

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

**All**:

- TCP over IPv4; machines with one network card; x86-64. Cleave is neither built nor tried on anything else.
- `oci` machines, those that are made from a container image. In an `efi` machine, which boots its own system, nothing
  of Virtax runs, so Cleave cannot reach the containers or the database there. The commands say so, and change nothing.
- The copy needs as much memory as the machine, and on the same worker, for as long as it is there.
- The first copy of a machine takes as long as Virtax needs to save all of its memory. Everything goes on meanwhile, but
  whoever waits for the command waits for that too.
- Three things that Cleave relies on are not in Virtax's documentation, and another release may have them otherwise. We
  have used 0.1.19 and 0.1.21 to 0.1.25, and no other. *How a tap is named*: if `lift` or `split` finds none of the name
  that it expects, it says that the machine runs elsewhere, and changes nothing. *The page that counts*: if it is not
  there, or of another version, the original does not go on by its own clock when nobody asks for the containers, but
  only when it is told to. The command tells it, or its second process, or `cleave settle`. *The hardware address* of a
  machine's network card, which follows from its address. Nothing checks that: if it were otherwise, those who are given
  to a copy would not reach it, and would lose their connection. `try.sh` shows it before anybody is at risk.
- If the command and its second process are both killed while connections are held, these are the original's again a
  second after the time that the command had for it (`--patience`), by the kernel's clock. What was made for the
  hand-over is left then, and `cleave settle` clears it away.
- TCP segments that a router cuts into fragments are not recognized, and come to the original, which does not have the
  connection any more. Linux forbids routers to do that unless it is set otherwise, and is told to say less at a time
  instead, which the valve passes on.

**`split`**:

- What a client's server knows is there twice from then on, and each half goes on with its own. That is right for
  everything that belongs to one client, or that nobody changes: a model, a file, a terminal, a talk. It is wrong for
  what all of them share and change. So whoever writes files is refused without `--apart`, but what a server shares only
  in its memory nobody can see from outside: a chat room would become two. A database is `off`'s business, or `lift`'s.
- Whether a server writes is asked of all programs that hold the clients' connections, and it is asked what they have
  open. One that opens its SQLite file for each request, a program behind the one that has the connections, such as PHP
  behind nginx, and a database in the same machine are not refused. Of what other programs have open to write at that
  moment, `split` says it; the rest is known to whoever runs the server.
- A request that changes something on another machine while the machine divides may do so twice, unless they come to
  their end first. Cleave waits for that by itself if the server has a connection to somebody else when the command
  begins. One that makes a new connection for each request may have none just then, and has to be given `--finish 3`
  ([above](#split)).
- In each half the clients of the other one have hung up, and the server does then what it always does. If that is felt
  elsewhere, it is wrong for those who are still connected to the other half: a seat that is given back in a database, a
  job that is called off at another machine, a line in a log that says who has left.
- If the server is itself a client of somebody else, a database say, the copy's end of that connection is over, and a
  request that is waiting for an answer there ends with an error. The next one connects again, by the copy's own
  address: a firewall or a list of who may come has to know it. `split` names these connections before it does anything.
- The kernel of a Virtax machine draws new random numbers when it has been copied. A program that keeps a generator of
  its own in its memory goes on with the same one in both, and two clients may get the same number for their session.
- Two machines do not become one again. `cleave drain` waits until nobody is connected to the copy, and what it knows
  goes with it.
- What the copy writes is thrown away with it. What is to be kept has to be elsewhere, or stay in the original.
- Whoever comes by a proxy, or many who share an address, are one client for `--together` and for `--peer` with an
  address.
- The original has to stay on its worker for as long as the copy is there, and so has the copy, unless it went elsewhere
  with `--to`. That one may move on, and [back](split.md#when-there-is-less-to-do-again). If the original stops, its
  clients at the copy hear nothing more, but for those who come [by
  `--edge`](#who-comes-from-outside-needs-the-original-no-more). If its worker starts anew, the valve is gone, and
  without `--edge` a copy elsewhere runs on for nobody until `cleave settle` is said there.
- A copy cannot be divided, only the original, and that again: into eight at most.
- With `--to` everything that these clients say and hear goes through the original's worker, twice through its network
  card. What moves away is the work, not the traffic. One machine has 31,744 ways, and so many connections at most at
  copies elsewhere. A way is free again a minute after its connection has ended, so a copy can go on for long with some
  500 new ones a second: of what comes beyond that the original has more than its part, and nobody says so. With
  `--edge` neither is so for those who come from outside.
- Docker in a machine has its own network inside it, and its containers' connections do not end at the machine's
  address. For these there is `off`.
- If the command is killed while `--then` runs, whoever comes after it runs it once more.

**`split` with `--edge`**:

- Clients that are machines of the cluster do not pass an ingress node. They go on by way of the original's worker, and
  end when that or the original does.
- Whoever has stayed with the original ends with it, as without Cleave.
- If an ingress node starts again, it knows nobody until it is told again, 30 seconds later at most. Those whom the copy
  was given go by the original's worker meanwhile, if that is there, from the next that they say. Whoever only listens
  hears nothing until then. But whoever has begun at the ingress node, and was the copy's from the start, loses his
  connection if he or the copy says something before that.
- `--edge` has to be given for each ingress node, or `split` refuses. One that the cluster gets later is not known:
  whoever comes by it comes to the original.
- If the machine has another copy, from a `split` without `--edge`, nobody new from outside gets to that one any more.
- The one who stays with the split runs on the original's worker. While that is away nobody tells the ingress nodes
  anything. They go on dividing, and whoever falls to an original that is not there gets to the copy when he asks for
  the second time, a second later.
- With `--together` new ones are divided by the valve as before, for only there it is known who belongs together. If the
  original is gone they all go to the copy.
- It is refused if the server listens at one address only, for whoever is led to the copy comes by another; and for a
  range of public ports whose answers the workers send out themselves (`answers = "from-worker"`), for those never pass
  the ingress node.
- A public port that carries TCP, not one of Virtax's *hosts*: there a proxy on the ingress node ends the connection.
- An ingress node knows 262,144 of the copies' connections. One that has only begun is forgotten when the copy gives it
  up, after a minute or so. If somebody sends that many beginnings and never goes on, whoever comes next is sent to the
  original. While `replace` starts that one again he is turned away.

**`replace`**:

- All that is said of `split` with `--edge`.
- What the copy writes, and what it has come to know, is lost when it goes. What the original's server had in its memory
  is lost when that stops, as whenever it is started again.
- Two versions serve at the same time, for as long as somebody stays with the copy. If both use a database elsewhere it
  has to suit both.
- Another machine of the cluster gets to the copy by the original's worker only. If it comes in the seconds in which the
  original is being stopped it loses its connection, as whenever a machine starts again.
- Somebody who has vanished without a word, as when a computer has been switched off, keeps the original from being
  stopped: nobody can tell him from one who is late. The command names him after a minute.
- Whoever begins while the connections are held waits until the copy has them, and knows how to reach everybody. TCP
  asks again every second.
- Nothing is taken back on the original's disk if the new version does not come up. A capture of the machine (`vx
  machine capture`) before that is a way back.
- `--new` runs while the original's server still does. It takes nobody new any more, but it may have work of its own.
- If the original's worker stops before the original has started again, nobody goes on with it until that worker is
  back. Everybody is served by the copy meanwhile.

**`lift`**:

- PostgreSQL 14 or later on x86-64, and read-only transactions. We have used 14 to 19.
- A `pg_dump -j --snapshot=…` whose other sessions have not come yet looks like one without `-j`: PostgreSQL knows of no
  difference. Lifted then, it leaves them to read without its locks. Wait until they are there. Without `--snapshot` it
  is refused for as long.
- The original has to stay on its worker while the connection is away; if it moves or stops, that client gets a reset or
  hears nothing more, but never wrong data. The copy stays on the same worker.
- If the copy dies while the client is there, the client gets an error, as from a server that has crashed, and has to
  begin again. The original has ended its run of the session by then.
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
  `cleave off` or `cleave part` in it. If a copy is made just while another `cleave off` is being refused in the
  original, the program of that one stays in the copy, some megabytes in a directory that nothing looks into.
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

**A server gets a copy when it has too much to do.** This is the nearest relative of `split`: [Kaleidoscope][] (2011)
copies the machine of a busy server within seconds, and a load balancer sends new clients to the copy. The connections
that are open stay with the original. The authors say so: it "does not attempt to hand these off to the clone", where
all connections drop. The patent of VMware's does lead open connections to the copy, but each program is in one of the
two halves in the end, and all of its connections with it. [Capybara][] (2023) moves single connections between servers
to even out the load, with a TCP in a library and a switch of its own, and [Split/Merge][] divides an appliance that has
been ported to it. Whoever serves language models moves single answers between servers from inside of the serving
program ([Llumnix][], 2024), and the clients talk to a front that knows of it.

**A server gets a new version.** As a rule the new process takes over the door, and the old one gets some time to come
to its end. nginx, HAProxy and Envoy do that by themselves. [Facebook][zdr] (2020) does it with its proxies, and gives
them 20 minutes. Whoever is connected still is cut off then, because to wait for the last one could take for ever, but
for those who speak a protocol by which another server can go on for them. [Chang and others][chang] (2007) keep the
connections: the servers are in virtual machines of one host, on a changed Xen and a changed Linux, which write down
what comes by each connection, so that another server can take it over. [Mvedsua][] (2019) gives a running program its
new code and lets the old one run beside it, to see whether both say the same. That program has to be prepared for it.
With `replace` nothing is taken over, and nothing is prepared: the old version goes on as it is, in a copy of its
machine, for as long as its clients like.

What we have found nowhere is a program that does this and that anybody can run, with the usual programs at both ends; a
server that divides together with those who are connected to it, without knowing anything of it; two halves of a machine
that settle by themselves which of them has a service, whoever dies on the way; a way for connections that never leave
the machine; and one session that leaves a server while the others stay.

[zdr]: https://doi.org/10.1145/3387514.3405885
[chang]: https://doi.org/10.1002/spe.808
[Mvedsua]: https://doi.org/10.1145/3297858.3304063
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
[Capybara]: https://doi.org/10.1145/3609510.3609813
[RFC 6069]: https://www.rfc-editor.org/rfc/rfc6069
[Kaleidoscope]: https://doi.org/10.1145/1966445.1966471
[Llumnix]: https://www.usenix.org/conference/osdi24/presentation/sun-biao
[Remus]: https://www.usenix.org/conference/nsdi-08/remus-high-availability-asynchronous-virtual-machine-replication
[CRIU]: https://criu.org/TCP_connection
[Paguro]: https://www.picillo.de/en/blog/kubernetes-pod-live-migration/
[switch]: https://docs.virtax.dev/build/switch-traffic.md
[ingress]: https://docs.virtax.dev/internals/ingress.md
