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

Cleave answers the three on the worker: a program in its kernel drops the frames of those connections, an entry in a map
there decides, and the same program turns the frames around, or gives them the original's address on their way to
another worker. `split` does that for some of the clients. `replace` does it for all of them, and starts the original
again when they have left it.

Where each step stands, in the order in which it happens:

| Step | Where |
| --- | --- |
| it is refused, or somebody has to have his answer first | [may.rs](../src/split/may.rs), which looks into the machine with [clients.rs](../src/clients.rs) |
| everybody is held, the copy is made, and it is asked whom it has | [cross.rs](../src/split/cross.rs), [held.rs](../src/held.rs) |
| **it is decided**, by one write | `decide` and `cut_of` in [valve.bpf.c](../bpf/valve.bpf.c) |
| who speaks on a connection, as the worker's kernel has it | the same file, and [valve.rs](../src/valve.rs) |
| the copy is reached wherever it is, and speaks by its own address | [far.bpf.c](../bpf/far.bpf.c), [far.rs](../src/far.rs), [ways.rs](../src/valve/ways.rs) |
| whoever comes from outside is led past the original's worker | [edge.bpf.c](../bpf/edge.bpf.c), [edge.rs](../src/edge.rs), [lead.rs](../src/split/lead.rs) |
| what follows from the decision, and can be done again by whoever comes after a crash | [after.rs](../src/split/after.rs) |
| the original stops, gets what is new, and starts | [replace.rs](../src/replace.rs) |
| somebody stays with the copy, or comes after a crash | [tend.rs](../src/split/tend.rs), with the journal in [cut.rs](../src/cut.rs) |
| the copy is removed | [end.rs](../src/split/end.rs) |

## `split`

A machine divides. A part of those who are connected goes on with a copy of it, and whoever comes later goes to one or
the other. It uses a valve and a fence ([below](#the-valve)), and takes nothing for granted about the server: the
machine's kernel says which connections there are, and nobody asks the program.

1. **Choose.** Who is connected to the port, and every second one of them, or whoever `--peer` names. If the program
   that holds their connections has a file open to write anywhere in it, or writes one by way of its memory (`mmap`), as
   it may long after it has closed it, `split` refuses: from then on each half would have its own, and neither would
   know of the other's. `--apart` says that this is as it should be. Files that a server only adds to, such as its log,
   are named, and no reason to refuse. So are other programs of the machine that write files. A file that is open only
   for as long as it is written is not seen so. But the kernel counts what a program writes, and if that has become more
   when everything is ready, whatever is new on the disks since the first look is a reason too. That is what was written
   in these seconds, and no proof: see [Limits](#limits).
2. **The address a second time, and a first capture** while everything runs, so that the next one has little to save.
3. **Choose again**, for some have come meanwhile and some have gone, or a server may have begun to write, and **hold**
   those who leave. All others go on and notice nothing. If everybody from an address leaves, or everybody at all, so
   does whoever has only just come and waits for a busy server to accept him. He waits in the copy as he did here.
4. **Capture, and start the copy** behind the fence. If Virtax can make a copy that is silent from the start, which
   takes [our patch](../patches/README.md) today, Cleave asks for one.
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

**After a crash** the map says what to do: before the decision everything is undone, and after it the rest of the steps
is done. Each can be done twice. The second process that every command starts stays for as long as the copy is there,
and looks after it. It asks the copy every five seconds whom it has. What the copy's kernel does not know, twice in a
row, is taken out of the table: somebody went without a word, or never came all the way. But not whoever has asked again
since the copy was asked, for then it may know him by now. If the copy is paused or hibernated, nobody new is sent there
until it runs again. If it was stopped, or has started again by itself, what it had is lost. Then the valve lets its
clients through to the original, whose kernel does not know them and says so: they hear at their next word that the
connection is over, and can begin another one, as after any server that has crashed.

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

### The valve

```
                         worker
 client ──── tap of the original ──[valve]── original
                                      │
             tap of the copy ─────[fence]── copy
```

**The valve** is three eBPF programs on the taps of the two machines (`bpf/valve.bpf.c`), ahead of Virtax's own. For
each connection they look up which hand-over it belongs to, and whose that one is: the original's, nobody's, or the
copy's. The decision is one write into that second map, also for several connections. Nobody sees half of it, and it
survives the command that made it.

**A pause that ends when it ends.** While nobody owns a connection its segments are dropped, and TCP says them again:
after 0.2 s, then 0.4, 0.8, 1.6 and so on. If the pause is over just after one of these, most of the next one is still
to come, and for the client a pause of 1.5 s is one of 3 s. So the valve answers each segment that it drops, in the name
of the other end: "host unreachable". For a connection that stands this is no error, and Linux takes it as a sign to go
on asking at the first interval ([RFC 6069][]): four or five times a second. Whoever only begins a connection gets no
such answer, for it would end his attempt, and nor does what only says that something has been heard. The same is said
to the machine and to its copy, also on a connection of the machine's own of which Cleave does not know yet. A client
who comes by a published port of the worker's does not get it: on the way back the address is translated for TCP and not
for this. For him it is as without it, and a pause can be up to twice as long as the hold.

**The machine's own address a second time**, on its loopback: Virtax's init takes the old address off the copy's network
card, and the connections live on through the second one. The copy must not ask its neighbours in the name of the old
one, so for as long as it is there the machine asks only by the address of its card. And for some ten milliseconds the
card is down, and the copy has no way to anybody. Its server runs by then: if it began a connection just now, its kernel
would say at once that the network is unreachable. So the loopback also gets the last of all ways. Whoever begins
something in that moment sends his first word there, where nobody hears it, and says it again a second later by the
card. The way goes when the address goes.

**The hold ends by itself.** It lasts for `--patience` seconds at most (10). Then a thread that waits for nothing else
sends the connections home, even if Virtax does not answer. If that does not happen within one more second, as the
command has been killed together with its second process, or stopped, the kernel does it: the valve has the time written
down, and its own clock. So the decision has to be made there too. A program in the kernel makes the copy the owner, or
the original, with one instruction that works only if nobody is, and whichever comes first is the decision.

**The fence** goes up on the copy's tap before it has sent a frame. If the tap's counter says otherwise the copy is
thrown away and made again: nothing has been decided. That never was necessary in our trials. What the copy says once it
is decided gets the original's hardware address and goes in at the original's tap, so that Virtax's rules, its address
translation and its published ports apply to it as before. What comes back is turned around the same way.

**And a copy is born silent.** If everything of Cleave is killed when Virtax has just made the copy, nobody puts up a
fence, and nobody takes the copy away. It would go on with its work beside the original, and connect to whom it likes by
its own address. So before the machine is copied it gets a small program on its network card, inside (`hush` in
`bpf/far.bpf.c`), which of all IPv4 lets out only what is said by the machine's address, or by none. The machine says
nothing else, so for it that changes nothing. What is not IPv4 it does not look at: that is ARP, and IPv6 if somebody
has set that up in the machine, for Cleave knows nothing of it. The copy has the program from its first moment, as it
has everything that the kernel knows, and it has another address. So nobody hears it, and what it would say by the
original's address Virtax does not carry. Once the fence is up the program is taken away in the copy, and later in the
original too, so that whoever copies this machine for something else gets one that speaks. Virtax could do that better:
with [our patch](../patches/README.md) a copy says nothing until Virtax is told that it may.

**One on another worker finds out by itself when it may speak.** It has no fence, only that program. As soon as it is
decided that it has its clients it has to speak by its own address as well, or what its server begins with the database
gets nowhere. Whoever has decided that tells it so some hundredths of a second later. But everything of Cleave may be
killed in between, and then it waited until somebody came after, and its server gave up after ten seconds: five clients
of 4,331 were told so in [one of our trials](trials/diary.md). So whoever tells a copy by which ways it is reached
leaves a small process in it, which listens. The valve sends nobody there before it is decided, so the first word of a
client says that it is, and if all of them are silent it asks some of them every quarter of a second. Then it takes the
program away, and ends. In a copy that is given nobody it hears nothing, and goes with it. Such a word may also be the
first that is said on a connection since the hold. So that the valve knows then to which hardware address it has to go,
the machine tells by whom it reaches each client before anything is held (`Hops` in `src/clients.rs`).

**And at first it is patient.** Its server may begin something new at once, such as one more connection to its database,
and that may be on a worker that has not heard yet where the copy is. We have seen that take up to two seconds. Until
then the answers go out as if they were for somebody outside the cluster, and so by the worker's own address. The copy's
kernel has no connection with that address, and says so, as TCP does; the worker leads that back to the database, and
what has just begun is broken off. So for its first ten seconds the copy does not say that it does not know somebody, by
its own address (`young` in `bpf/far.bpf.c`). The database says it again a moment later, and is heard. But to whomever
it has begun something itself it does say so. He may believe that he has a connection by these very ports: an earlier
copy had this address, and is gone. Then he answers as one does on a connection that stands, and only when he hears that
it is over can a new one begin. What goes astray comes from another address, the worker's, so the two can be told apart
(`knows_nobody_yet`).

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

### The copy goes to another worker

A machine that has more to do than its worker can carry gains nothing from a copy beside it, and whoever is with such a
copy is lost with it if their worker dies. So with `--to WORKER` it goes to that worker. But between two workers Virtax
carries nothing but what machines say to each other by their own addresses. That is right, and it stays so. So what a
client says goes there as something that the original says to its copy:

```
             worker-0                                         worker-1
 client ──── tap of the original ──[valve]── original
                                      │
                                      └── from original:20817 to copy:80 ──[far end]── copy
```

- **The way.** Each connection gets a port of the original's that stands for its client, between 1024 and 32767, where
  machines take none for connections of their own. The valve writes the original's address and that port in the place of
  the client's, and the copy's address in the place of the original's.
- **The far end** is two small eBPF programs on the copy's own network card, inside the machine (`bpf/far.bpf.c`). If
  the copy is moved they go with it. They put the client's address back before the copy's kernel sees the segment, and
  do the reverse with what it answers. So the server still sees who its client is, and the connection is the one that it
  was.
- **Nothing grows.** Only addresses and ports change, and Virtax's network does not carry a longer frame. A connection
  that is new has to say whom its way stands for, and does so once: its first segment, which is short, has a second IP
  header around it, and the number of that header is the way. What a router says goes there in a second header too. It
  is short as well, and about the connection as the copy knows it.

**With `replace` it is made there**, and with `split --there`. Everybody waits while the copy is made, so whatever takes
long or may go wrong comes before the hold, or at least before the decision:

- **Its memory is there.** A worker that has to fetch all of a point first has a copy that begins late. So while
  everybody still speaks one point is kept there (`vx point pin`, Virtax 0.1.28), and that takes some seconds, since
  Virtax looks for new ones every ten. The last point, for which everybody waits, brings only what has been written
  since. In the lab such a copy of a small machine answers after 0.3 s, and one beside the original after as long
  ([log](trials/72-virtax-0.1.28.log)).
- **If it has more than 1 GiB it is tried.** One copy is made there while everybody still speaks. It says nothing to
  anybody, and is removed when it has answered. If that has taken longer than two seconds the real one is made beside
  the original, and moves. With more than 2 GiB that is done at once: to bring as much to that worker takes ever longer,
  and meanwhile it has to hold it once more.
- **It is asked whether it is reached**, from the original's tap, by the way by which the clients are to come to it. The
  copy has the original's address as well, so its kernel takes nothing that bears it, and a small program on its card
  answers in its place. That is all that gets out of it until the decision.
- **It knows the ways.** It is told of them before the decision, and from the decision on the valve takes no other. So
  nothing has to change over, and nobody is reached by the copy's tap first. Its kernel may use a way too early, to say
  once more what the original had said to somebody. The valve drops that: it is not decided yet.
- **Whoever is to lead those from outside waits there.** On each ingress node, and on each worker that `--worker` names,
  a process has put the programs where they belong, and waits for one line: who they are. It gets that as soon as it is
  decided. If the line never comes it takes away what it has brought.

So after the decision the original's worker is needed for half a second to two seconds more by those who come from
outside, or for eight with 5,000 clients, and not for as long as a machine takes to move. If there is no room on the
other worker, or the copy there is not reached within a second, one is made beside the original in the same pause, and
the command says so.

**With `split` it is made beside the original, and then it moves.** That is ready at once. To make it ready on the other
worker takes ten seconds and more, and of the clients who are to leave then nobody may be left: with some servers they
stay for less. `replace` does not mind, for with it everybody leaves who is there. It is done so as well when there is
no room, and with a Virtax before 0.1.28, which cannot keep a point on another worker. The copy is given everybody by
its tap. Then they change over to the far way while everybody speaks, in three steps: the valve understands both ways,
the copy answers by the far one, the valve takes it too. From then on the fence lets nothing of it through to them any
more: whoever it still answers by its tap is somebody of whom it was not told. Whoever begins a connection in that
moment is not answered, and asks again a second later, as TCP does. As whoever does this may be killed in between, it
has an end by the kernel's clock as well: after three seconds new ones come by the copy's tap again, and whoever goes on
with it tells the copy anew. If three seconds were not enough the next try has twice as long. Now it does not matter any
more where the copy is, and it moves, with Virtax's own live move. It does so once it has said something new to each of
its clients who wants something, at the latest after five seconds: for the copy's memory comes from the disk when it
wakes, and the live move reads all of it as well, so whoever waits for an answer would wait for both. If there is no
room for it on the other worker it stays, and is reached all the same. The command says that this worker is needed
still, and whoever stays with the split tries it again every 30 seconds.

### Who comes from outside needs the original no more

By the far way a client of the copy's still needs the original's tap, and so its worker. If that stops, he hears nothing
more. But whoever comes from outside, by a public port, passes one of Virtax's ingress nodes first, and there he can be
led elsewhere. With `--edge "ssh ingress-0"` he is:

```
                              ┌── public port of the original ── worker-0 ── original
 client ── ingress ──[edge]───┤
                              └── public port of the copy ────── worker-1 ──[far end]── copy
```

- **The copy gets a public port of its own**, beside the one that the clients know, and nobody is told of it. It has
  that before anything is decided. A program on the ingress node's outside card (`bpf/edge.bpf.c`), ahead of Virtax's,
  puts the one in the place of the other, and back in the answers. The rest is Virtax's own work: it carries what comes
  by that port to the copy, wherever it is.
- **Nobody is led to that port before the node knows it.** Virtax tells its ingress nodes over the network where a new
  public port leads. One that does not hear that for some seconds has its own kernel answer whoever comes by the port,
  and that refuses him. Or it leads him to the machine that had the port before. So the program there looks into
  Virtax's own list of these ports first. Until that has the copy everybody goes on by way of the original's worker. An
  address is served by one ingress node, and only that one has its ports. So the others are not waited for.
- **The copy answers everybody by the way he has come last.** So nothing has to be changed over in steps. The far end
  knows both ways, and whoever comes by the new one is answered by it from then on. If the ingress node forgets
  everything, they come by the original's worker again, and are answered there. But something may be on its way when he
  is led over, and come by the old way after he has come by the new one. So for a second after that nothing leads him
  back. And if the old way says then that it knows no such connection it is not he who says so: it is the kernel of an
  original that has started again. Nobody had thought of these two before [every order had been
  tried](../tests/README.md).
- **New ones are divided there**, by the first segment, as the valve does it. The valve must not do it again: so the
  segment gets a bit that nobody uses if it is the original's, and the valve takes that away.
- **If the original does not answer, the copy does.** Whoever gets no answer asks again after a second, as TCP does, and
  is the copy's then. It is the same if the original refuses him, because it runs and its server does not yet: he does
  not hear that. So nobody has to notice first that the original is gone. Should it answer after all, that is dropped:
  one connection has one other end. Whom the original has answered belongs to it, also when he asks again, since he has
  not heard that. But not once all of its clients have left: from then on nothing gets out that it says, and the answer
  that he has not heard may have been the copy's.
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
   valve knows nobody whom neither an ingress node nor a worker leads, and the copy says that the last word of each has
   come directly. Whoever has nothing to say is asked something that his kernel answers and he does not notice. It is
   not what TCP asks to see whether somebody is still there, though that would do: the kernel counts how often he has
   not answered, and breaks the connection off after nine times. We ask five times in a second, and whoever had no
   network for two would lose his connection by that. Whoever has only begun is waited for for five seconds: he has been
   answered three times by then, and if he still says nothing he has come by another way, or it was a stray segment. If
   anybody else is left after a minute the original is not stopped. All of this is looked at again when it has got what
   is new, just before it is stopped: that may have taken a while.
3. **It gets what is new, and starts again.** Virtax starts a machine wherever there is most room, and that may be
   another worker. The valve is here, and the next `cleave replace` is said here. So the original is moved back, live,
   before anybody new is sent to it. If it cannot be, for want of room, it stays there, and the command goes on: it
   keeps its address and its public port, and the ingress nodes send them on to wherever it is. If it has been stopped
   again before it serves, by an order that Virtax does late, it is started once more. Once it has served, whoever stops
   it wants that.
4. **It has to serve** before anybody is sent there: its ports, and what `--ready` asks, twice in a row and two seconds
   apart. From then on whoever comes is the original's. Who is connected to the copy stays there. If no answer comes, or
   not all of it, from the original or from the copy, new ones go where they went before.
5. **The copy goes** when it has nobody any more, and the original has served for a minute without a break.

Each of these is written into the journal before it is begun, and is something that may be done twice. So whoever comes
after one that was killed goes on at the same place. The command itself does only the first of them, and then looks on.
There is one rule for new ones all through: the original's if it serves, and else the copy's.

### What the server has with other machines goes along

A server has connections of its own, to a database say. With `split` they stay with the original, because both halves go
on and only one can have them. When everybody leaves that is not so: the original starts again, and needs nothing of
what it had. So `replace` hands these over too, by the same decision as the clients. The copy goes on with them wherever
they are, also in the middle of a question or of a transaction, and the database notices nothing but the pause. Three
things follow from that:

- **The original says nothing any more**, from the moment in which everybody is held until it has started again,
  whatever it has open with whom. It has the same work under way as the copy, and what it says of it is dropped at its
  tap: on the old connections, on new ones and by anything that is not TCP. Only ARP gets through, and what the machine
  says by TCP from a port on which somebody listens in it: by those that `--port` does not name, for their clients were
  not to leave, and by those that it names on a connection that the valve does not know, or of which it has heard no
  more than that somebody seems to begin it. There should be none: whoever is connected by them in that moment is handed
  over, and whoever comes later is the copy's. That comes before every other rule, also when it begins something by a
  port that an older copy has. So nothing is done twice, whatever the server was doing for whom, and nobody has to have
  his answer first. That does not hold if the original has to go on after all, because the copy is lost before that, or
  somebody ends it: see the [limits](#limits).
- **It starts afresh before it gets what is new.** `--new` may want the network, and is not to run beside a server that
  believes it is in the middle of all that. So the machine starts once, gets what is new, and starts again. Without
  `--new` once is enough. Until 30 December it was once as well if the server had nothing open with any other machine
  just then. That was a fault: a server may be at work for a client, and connect to its database only when that is done.
  Then both machines did it ([what we saw](trials/diary.md)).
- **It may want a port that the copy still has.** The machine that has started again connects to the same database, and
  may take the port of a connection that goes on in the copy: for the database that would be one and the same. So the
  valve is on its new tap as soon as that is there. (Virtax starts a machine where there is most room. If that is on
  another worker there is no valve until Cleave has moved it back, which it does at once. If it begins something by such
  a port in these seconds the two may get in each other's way. That has happened in [two of our
  trials](trials/diary.md), and in one of them somebody lost his connection by it.) It puts another port in the place of
  that one, there and back, for as long as the connection lasts. If the machine is replaced once more by then, that goes
  along with the connection: the next copy has it by the port that the machine knows, and the database by the other. Nor
  does the copy take a port for something new that the original had. Once the connection of the copy is over the
  original may have that port as it is. If the other machine's worker has not seen the end of it, that worker still
  leads what comes back to the copy. But whoever answers one who begins has nothing left of the connection before. So
  that answer goes to the original, and all that follows. And if the other machine still remembers that connection it
  says only how far it has heard it, which whoever begins has to hear too, to break it off and begin again. It says the
  same about one that the copy still has, and that is not to be broken off. So the valve writes into what it lets out
  that it has looked (a number in the IP header that nobody needs there), and without that the answer is the copy's. If
  the worker of the original has lost its power meanwhile, it does not remember which ports these are. So the copy is
  asked before the original starts there, and the valve is told.

**It can be replaced again while older copies are there.** Whoever is with one of them stays there, and the next ones
get a copy of their own. Each copy has a cut of its own, and so its own journal, its own place in the kernel's tables,
and its own process that stays with it. What there is between them:

- *Nobody new gets an older version.* While the machine starts again, and whenever it does not run later on, whoever
  comes is for the copy that was made last. So each older cut is told that it is past before the next one lets anybody
  be sent to its copy, and that is in its journal.
- *What has started again takes no port of any of them.* The valve is put on the new tap once, for all. Before the
  machine starts it has to know what each copy has with other machines. If the worker has lost its power, and one of
  them has not been taken up again yet, the machine waits for that.
- *Of a copy that is being removed nothing is said any more.* The next one may have its address and its public port
  soon. So what leads to a copy is taken away while it is there still, and that is written down. Whoever goes on after a
  crash begins behind that line.
- *What an older one clears away is its own.* It has left a program in the machine, and had kept some ports free there.
  The program is taken away only while the machine runs, and the ports are left alone if it has started again since:
  they may be those that are kept free for the next copy.

**Other machines are led at their own taps.** They pass no ingress node. But the program that stands there can stand
anywhere: on the workers it is on the tap of each machine that comes to the copy, and leads what it says there, with the
hardware address that belongs to the copy's. That goes for a database that the server is connected to, for clients that
are machines of the cluster, and for whoever comes new from there. On its own worker Cleave does that by itself, and on
the others if `--worker "ssh worker-1"` says how to get there. If somebody is connected to it on a worker that nobody
has named, `replace` says so, and changes nothing. He would get to the copy by the original's tap, and that is gone if
Virtax starts the original elsewhere.

**What the server begins just then.** While everybody is held the machine is asked what it has, and then it is copied.
In between its server goes on, and may begin one more connection. Its first word is dropped, as all that the original
says by then, so nobody has heard of it but the copy, whose kernel says it again and again. So the copy is asked once
more, when it has its own address: what its server has begun with a machine of the cluster is held and handed over with
the rest. What it has begun with anybody else is ended there, and the server hears that at once and begins anew.

**And by no port that it has already.** The copy goes on with a connection of the machine's by the machine's address,
and may begin another one with the same database by its own. For its kernel these are two, even if both have the same
port. But at the database the first one is led there from the copy's own address, and then nothing tells them apart. So
the ports of all that goes along are kept free in the machine's kernel before it is copied, and nobody there gets one of
them by chance. If the server has begun one by such a port all the same it is ended before anybody goes on, and the
server begins anew.

**When the copy goes everything ends that it has open**, what it was given and what its server has begun since. Virtax
switches a machine off, and nobody in it has time to say goodbye. Then a database would keep a place for somebody who is
gone, for two hours as PostgreSQL comes, and would take the next copy for him if that gets the same address. So the copy
begins nothing any more (`last` in `bpf/far.bpf.c`), ends what there is, and waits for a moment until the others have
heard it (`Errand::Part` in `src/clients.rs`).

A copy that is lost can tell nobody, like any machine that loses its power. Who was there hears from the original that
it is over as soon as he says something. One does not: another machine with which the new version has a connection of
the same two ends by then. That machine finds out by its own patience.

### Who has them at which moment

Everything that is done after a crash follows from what the kernel and the journal say. The original's worker is needed
until the fifth line. After that it may die too, for as long as it likes.

| The journal says | The connections are | Who may speak | If all of Cleave is killed now | If the original's worker dies now | Tried by |
| --- | --- | --- | --- | --- | --- |
| nothing yet, or that it has begun | the original's | the original | what has been made is left, and the next `cleave settle` clears it away | they are lost, as without Cleave | `journal`, `ready` |
| the same, and everybody is held | nobody's | nobody | the kernel gives them back to the original after `--patience` and a second | they are lost | `silent`, `held`, `captured`, `created`, `taught`, `checked` |
| the same, and the copy has them | the copy's | the copy, by what it was given | they go on, by way of the original's worker, and the copy [finds out by itself](#the-valve) that it may begin something with the cluster's machines. With anybody outside it can only once somebody comes after | they are lost: nobody leads them past that worker yet | `given` |
| `leaves`: everybody is led to it directly | the copy's | the copy | they go on, by way of the original's worker as long as they are not led | whoever still goes by that worker is lost: from outside nobody after half a second to two seconds, or eight with 5,000 clients | `speaks`, `led`, `direct` |
| `stops`, `starts`: nobody needs the original any more | the copy's | the copy | they go on, and whoever comes goes to the copy | they go on. When the worker is back `cleave settle` goes on there | `left`, `stopped`, `started` |
| `new`: it has started afresh, and gets what is new | the copy's | the copy, and the original, which has nothing of it any more | the same | the same | `guarded`, `new` |
| `stops`, `starts`, `started`: once more, with what is new | the copy's | both | the same | the same | `up` |
| `started`, and since when it serves | the copy's; whoever comes is the original's | both | they go on | those who came new are lost, and the others go on | the next round, which begins then |

At each of the steps in the last column the command, or whoever comes after it, is killed again and again
([replace.md](replace.md#killed-at-each-step)). The hold gives everybody to nobody, by one write. From then on `decide`
and `cut_of` in [valve.bpf.c](../bpf/valve.bpf.c) are the only two places where somebody gets them, and both are the
same instruction. [valve.rs](../src/valve.rs) writes a cut as well, and never gives it to anybody else than who has it:

- `hold` makes it, and is the write that gives everybody to nobody.
- `leads_there` says where a copy on another worker is, before anybody has decided, and only as long as it is nobody's.
  If the time for it is over in that very moment, the next packet finds that out again.
- `change`, in [ways.rs](../src/valve/ways.rs), says by which way the copy is reached, and `put` that the original has
  started again and has another tap. Both only when the copy has it, and from then on nobody else ever does.
- `regain` writes what was decided and is in the journal, after a crash of the worker, when its kernel knows nothing.

The journal learns of the decision only after the kernel has made it, and a little later still if there are older
copies, whose journals are changed first. If the worker dies in between nothing of the decision is left. Then the copy
is removed when the worker is back, although it had won, and those who were connected are lost with it, as they are for
some moments more in any case.

If the copy is made beside the original, as `split` does it, it dies with that worker until it has moved. Then three
steps more are between `given` and `led` (`understands`, `understood`, `moved`), and the [tests](../tests/README.md)
kill at each of them.

## The one who comes after

All commands begin by writing down what they are about to do, and start a second process that waits for a lock the
command holds. The kernel gives it the lock when the command ends, however it ends: also when somebody closes its
terminal. It then reads what has been decided and undoes or finishes. Everything made for a hand-over bears its name, so
that it is found without a list. If Virtax does not answer it tries again, for as long as it takes, and writes down why
in `/var/lib/cleave` .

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

## Limits

**All**:

- TCP over IPv4; machines with one network card; x86-64. Cleave is neither built nor tried on anything else.
- `oci` machines, those that are made from a container image. In an `efi` machine, which boots its own system, nothing
  of Virtax runs, so Cleave cannot look into it. The commands say so, and change nothing.
- The copy needs as much memory as the machine, for as long as it is there: with `replace` on the other worker, and with
  `split` on the same one, unless it is told to go elsewhere.
- The first copy of a machine takes as long as Virtax needs to save all of its memory. Everything goes on meanwhile, but
  whoever waits for the command waits for that too.
- Four things that Cleave relies on are not in Virtax's documentation, and another release may have them otherwise. We
  have used 0.1.19, 0.1.21 to 0.1.25, 0.1.27, 0.1.28 and 0.1.30, and no other. *How a tap is named*: if Cleave finds
  none of the name that it expects, it says that the machine runs elsewhere, and changes nothing. *The hardware address*
  of a machine's network card, which follows from its address. Nothing checks that: if it were otherwise, those who are
  given to a copy would not reach it, and would lose their connection. `try.sh` shows it before anybody is at risk.
  *What Virtax's program on an ingress node is called*, and *its lists of the public ports*, where each leads and whose
  answers the workers send out: if one of them is not there `--edge` refuses.
- A worker knows 65,536 connections in all of those that its machines have given to copies or are about to give. If
  there is no room for those who are to leave, nothing changes. Whoever comes new while a copy is there takes a place
  with his first segment. So somebody who begins that many and never goes on can fill the table. After a `split` whoever
  comes next is the original's then. While a `replace` is under way the original is nobody's any more: he hears nothing,
  and comes in when he asks again and there is room.
- If the command and its second process are both killed while connections are held, these are the original's again a
  second after the time that the command had for it (`--patience`), by the kernel's clock. What was made for the
  hand-over is left then, and `cleave settle` clears it away.
- If somebody copies a machine with `vx` while Cleave is about to divide or replace it, that copy says nothing on its
  network until it starts again: it is [born silent](#the-valve), and nobody comes to change that.
- TCP segments that a router cuts into fragments are not recognized, and come to the original, which does not have the
  connection any more. Linux forbids routers to do that unless it is set otherwise, and is told to say less at a time
  instead, which the valve passes on. The same is true of segments whose IP header has options, which hardly anybody
  sends.

**`split`**:

- What a client's server knows is there twice from then on, and each half goes on with its own. That is right for
  everything that belongs to one client, or that nobody changes: a model, a file, a terminal, a talk. It is wrong for
  what all of them share and change. So whoever writes files is refused without `--apart`, but what a server shares only
  in its memory nobody can see from outside: a chat room would become two, and so would a database.
- Whether a server writes is asked of all programs that hold the clients' connections: what they have open, and whether
  they have written anything while the copy was made ready. One that opens its SQLite file for a request that comes
  later, a program behind the one that has the connections, such as PHP behind nginx, and a database in the same machine
  are not refused. Of what other programs have open to write at that moment, `split` says it; the rest is known to
  whoever runs the server.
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
- What the copy writes the original never gets. When nobody needs the copy any more it looks for whatever on its disks
  is newer than itself. If there is something, it is switched off and kept, and is for you to look at: see
  [commands.md](commands.md#cleave-replace). Nothing of that comes together by itself, as nobody but the server knows
  how. What is in `/tmp`, `/run`, `/var/log` and `/var/cache` does not count, nor the bytecode that Python keeps, and
  that a file was deleted is not seen.
- Whoever comes by a proxy, or many who share an address, are one client for `--together` and for `--peer` with an
  address.
- The original has to stay on its worker for as long as the copy is there, and so has the copy, unless it went elsewhere
  with `--to`. That one may move on, and [back](split.md#when-there-is-less-to-do-again). If the original stops, its
  clients at the copy hear nothing more, but for those who come [by
  `--edge`](#who-comes-from-outside-needs-the-original-no-more). If its worker starts anew, the valve is gone, and
  without `--edge` a copy elsewhere runs on for nobody until `cleave settle` is said there.
- If a copy is made beside the original there is a moment, before it moves, in which it has been told of the ways and
  the valve does not take them yet. If the command and the one who stays with it are both killed just then, whoever is
  there goes on. But if somebody hangs up, and comes again later by the same port of his, he is not heard until somebody
  says `cleave settle`.
- A copy cannot be divided, only the original, and that again: into eight at most.
- With `--to` everything that these clients say and hear goes through the original's worker, twice through its network
  card. What moves away is the work, not the traffic. One machine has 31,744 ways, and so many connections at most at
  copies elsewhere, all of its copies taken together: if there are not enough for those who are to leave nothing
  changes, and that is seen only while they are held. Whoever comes new gets one by chance, in 16 tries. So if nine of
  ten are taken about one in five has to ask again. A way is free again a minute after its connection has ended, so a
  copy can go on for long with some 500 new ones a second: of what comes beyond that the original has more than its
  part, and nobody says so. With `--edge` neither is so for those who come from outside.
- Docker in a machine has its own network inside it, and its containers' connections do not end at the machine's
  address. Cleave cannot divide those.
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
- If there are several they are told one after the other. So for some hundredths of a second, or for as long as the one
  who comes after needs if Cleave is killed just then, somebody may get the older version by one of them when somebody
  else has got the newer one by another.
- If the machine has another copy, from a `split` without `--edge`, nobody new from outside gets to that one any more.
- The one who stays with the split runs on the original's worker. While that is away nobody tells the ingress nodes
  anything. They go on dividing, and whoever falls to an original that is not there gets to the copy when he asks for
  the second time, a second later.
- With `--together` new ones are divided by the valve as before, for only there it is known who belongs together. If the
  original is gone they all go to the copy.
- It is refused if the server listens at one address only, for whoever is led to the copy comes by another; and for a
  range of public ports whose answers the workers send out themselves (`answers = "from-worker"`), for those never pass
  the ingress node.
- What a router says to the machine of too long a packet does not follow whoever is led to the copy. Through a public
  port of Virtax's such a client hears nothing without Cleave either, as we have seen
  ([`narrow-without2`](trials/diary.md)).
- A public port that carries TCP, not one of Virtax's *hosts*: there a proxy on the ingress node ends the connection.
- An ingress node knows 262,144 of the copies' connections. One that has only begun is forgotten when the copy gives it
  up, after a minute or so. If somebody sends that many beginnings and never goes on, whoever comes next is sent to the
  original. While `replace` starts that one again he is turned away.

**`replace`**:

- All that is said of `split` with `--edge`, but for clients that are machines of the cluster and for what the server
  has open itself: [these go along](#what-the-server-has-with-other-machines-goes-along).
- Who goes along is whoever is connected by a port that `--port` names, and the connections with other machines of the
  cluster. If somebody is connected by another port the command is refused, unless `--without` says that he may be cut
  off.
- What the server has open to somebody outside the cluster does not go along. That is over in the copy, as with `split`,
  and the server has to connect again. So everybody has his answer first, within three seconds, or nothing is changed.
- Only TCP is handed over. What the copy says by UDP it says from its own address.
- What goes on in the machine and concerns nobody outside, such as a job that writes to its own disk, goes on in both
  until the original has started again.
- What the copy has come to know is lost when it goes, and what it has written is not where the original would find it.
  What the original's server had in its memory is lost when that stops, as whenever it is started again.
- Two versions serve at the same time, for as long as somebody stays with the copy. If both use a database elsewhere it
  has to suit both.
- Each new version leaves something of its point in the pool, as long as the machine has its disk: some 0.5 GiB in our
  trials. A machine that got 23 new versions one after the other had no room to start again after that
  ([found.md](found.md)). The copy went on for everybody.
- There is one copy for each version that somebody still uses, and each takes the memory of a machine on the worker
  where it is. `cleave drain` gives those who are with one of them a time.
- If something that is to go along has the same two ends as something that an older copy still has, nothing could tell
  the two apart. Then the next `replace` changes nothing, and names the connection and that cut: say it again once this
  one is over, or end that cut with `cleave drain`. It comes to that if the server, when it started again, had a
  connection with the same machine by the same port as the one before it. Linux chooses among 28,000, so it is rare,
  unless the server always takes the same one. In our short trials it was so twice, each time with a third version in a
  row, with the releases 0.2.2 and 0.2.4
  ([log](https://github.com/VuBui6667/cleave/blob/21c3cf2/docs/trials/67-release-0.2.4.log), the first `rows-four-2`).
- If somebody removes the original just when it is to start again, Cleave goes on trying to start it, and `cleave drain`
  does not come to an end either. We met this when we tidied up after a trial. The process that stays with it (`cleave
  settle --until-done`) has to be ended by hand then, and its journal in `/var/lib/cleave` deleted.
- If the original's worker loses its power in the first seconds, when Cleave is at work in the machine, its program may
  stay there: a directory `/var/lib/cleave/split-…` of 4 MB. When the worker is back `cleave settle` finds a machine
  that does not run yet, says so, and leaves it. If that machine is divided by `split` later on it also keeps its own
  address a second time, on its loopback, until it starts again. Nobody notices either of the two. The directory can be
  deleted while nothing of Cleave's is open.
- A machine of the cluster that is not connected yet, on a worker that nobody has named with `--worker`, gets to the
  copy by the original's worker only. If it comes new in the seconds in which the original starts again it may lose its
  connection, as whenever a machine starts again.
- If a machine that the server is connected to is itself divided just then, `replace` refuses, and names it. The other
  way round it is the same: a machine that is led to the copy of another one, a database say, cannot be divided or
  replaced before that copy has gone.
- Somebody who has vanished without a word, as when a computer has been switched off, keeps the original from being
  stopped: nobody can tell him from one who is late. The command names him after a minute.
- If it stops halfway like that and you end it with `cleave drain`, or the copy is lost before the original has started
  again, then the original goes on as it is. What its server had open with other machines is over, because the copy has
  gone on with it, and the server has to connect again. One that then does by itself once more what it had not heard the
  end of does it twice, and so does one that is still at work for somebody who has left and connects to its database
  only when it is done. The command says that the original goes on without having started again.
- What has started again may want a port that the copy still has, and then goes by another one
  ([above](#the-original-starts-again)). Such a connection needs the valve for as long as it stands, also when the copy
  has gone. If the machine is moved to another worker, or a new version of Cleave makes its lists in the kernel anew, it
  breaks, and the server has to connect again. The same if a worker has more than 65,536 of them: it forgets the one
  first that has been silent the longest. What a router says of too long a packet on it does not reach the server.
- That other port is one from 1024 to 32767 that no such connection has yet. If the machine has been told to take ports
  below 32768 itself, it may have one of its own by the same port to the same door, and then one of the two breaks.
- Whoever begins while the connections are held waits until the copy has them, and knows how to reach everybody. TCP
  asks again every second.
- Nothing is taken back on the original's disk if the new version does not come up. A capture of the machine (`vx
  machine capture`) before that is a way back.
- `--new` runs while the original's server does, which has started again by then. Nobody comes to it, but it may have
  work of its own. It may take as long as it likes: the command waits, and whoever comes gets the old version, until it
  is done or `cleave drain` ends it.
- If the original's worker stops before the original has started again, nobody goes on with it until that worker is
  back, and somebody there says `cleave settle` ([a unit for systemd](commands.md#cleave-settle-cleave-show) does). As
  soon as the command has said that nobody needs the original any more, everybody is served by the copy meanwhile.
  Before that they need that worker: then they are cut off, as they are without Cleave. Those who come from outside need
  it until the hold is over, and half a second to two seconds more, or eight with 5,000 clients. If the copy had to be
  made beside the original it is until that has moved.
- If an ingress node, or a worker that `--worker` has named, does not answer, Cleave cannot know who is led where. So
  the original is not stopped, and what has been made is not cleared away, until it answers. If it never comes back
  somebody has to decide that by hand.
- A machine of the cluster that has been led to the copy but has said nothing by the new way, though it was asked, is
  waited for 20 s and no longer. It is led all the same, and has been told; that is only not proved then.

## Why it is not a service of Virtax's

Virtax lets an operator put services of their own on every worker. That would be the place for Cleave, but such a
service runs as a user who may not touch the taps. What would help is a way to put a program of one's own on the tap of
one machine. Then Cleave would not have to know how Virtax names its taps.

## Earlier work

**One machine becomes two.** [SnowFlock][] (2009) forks a running machine to have more hands, [FlurryDB][] (2011) that
of a database, behind a proxy that knows of it, and [HyPer][] (2011) forks a database's process for reports. The copies
are there for new work, and nobody who is connected goes along.

**One machine is taken apart.** A [patent of VMware's][vmware], filed in 2009 and granted in 2017, copies a running
machine, ends in each of the two the programs that go on in the other, and has a router, which may be a part of the
hypervisor, lead each open TCP connection to the machine that its program is in now. The patent does not say what
happens when something fails on the way, how the two learn which of them they are, or who keeps both quiet while the
copy is made; nor does it speak of connections between two programs of the same machine. A [patent of
Ericsson's][ericsson], filed in 2010, splits a machine into two, and one of them moves on. It gives the new half a new
address and leaves it to the programs to live with that, says that a tunnel may be used, and wants the guest's system
changed for it. A [thesis][] of 2014 has built such a thing: it copies the machine, with its memory, and ends each
program in one of the halves. What was connected is lost, or a proxy in front makes a new connection.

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

What we have looked for and not found is a program that anybody can run which hands the open connections of an
unprepared server to a copy of its machine, whether the original then goes on beside it or starts again.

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
