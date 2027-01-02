# What we learned about Virtax on the way

With Virtax 0.1.19, unless it says otherwise. What has "0.1.23" beside it we have looked at again with that release
([log](trials/27-found-0.1.23.log)), and it is still so. None of it stands in the way; all of it took us some time, and
may save somebody else's.

**For copies**

- **The answer to `vx machine capture` comes before the machine is captured** (0.1.23). Only `vx point wait` says that
  the point is behind you. A container that we let go on right after the answer was running in the copy as well, in 1 of
  5 trials. With 0.1.23 we made a file right after the answer, four times: twice it was in the copy, and twice it could
  not be made, because the machine was already paused.
- **A copy can know that it is one before its first instruction.** Virtax writes a page into its memory that counts how
  often the machine was carried on, at physical address `0xd0000` on x86-64. `/sys/kernel/virtax/restored` says the
  same, but a program that reads it early in the copy can still see the old count. Without this page two halves of a
  machine that nobody watches could not agree safely; this may be the most useful thing in Virtax that no page of the
  documentation points out. The count also rises when a machine wakes that had been hibernated. That one has kept its
  address, and a copy has another.

  What the documentation does point out is the [new generation
  id](https://docs.virtax.dev/concepts/points#start-a-machine-from-a-point), the standard sign for a copy. Virtax writes
  it at the same moment as the count. But Linux keeps it for its random numbers: in 6.18, which is the kernel of
  Virtax's machines, the [driver](https://github.com/torvalds/linux/blob/v6.18/drivers/virt/vmgenid.c) has no way for a
  program to read it. What a program can find is a line in the kernel's log, some time later.
- **A point costs as much as was written since the last one.** Only the first one saves all of the memory; the fiftieth
  is as fast as the second. Under load we capture several times while everything runs, until a capture gets no shorter,
  and only then stop anything.
- **A copy on another worker starts late, unless the point is kept there** (0.1.24, 0.1.28). It first brings the point's
  memory from the pool, all of it. With a machine of 512 MB, of which it used 100, we made three points one after the
  other, and two copies of each. Those beside the original answered after 0.2 to 0.3 s, and those on the other worker
  after 0.9, 1.5 and 1.8 s ([log](trials/32-virtax-0.1.24.log)). Since 0.1.28 `vx point pin POINT --on WORKER` keeps a
  point there. The next one of the same machine need not be kept: with one kept before, copies of a small machine
  answered on the other worker after 0.29 to 0.35 s, and beside the original after 0.27 s. With 1.5 GB in use it is 0.56
  to 0.61 s, and 0.37 s beside it. Without a point that is kept there these two took 0.8 and 5.5 s
  ([log](trials/72-virtax-0.1.28.log)). So `split` and `replace` make the copy where it is to be. A point is there after
  nine to eleven seconds as a rule, if it is asked for just after another one, however little is new in it: it seems
  that Virtax looks for new ones every ten. And it is not removed for as long as it is to be kept somewhere: `vx point
  unpin` first.
- **A machine takes nothing that bears its own address as the sender** (Linux). A copy still has the original's address,
  so whatever the original says to it is dropped by its kernel, a `ping` too. If one wants to know whether a copy is
  reached it has to be asked by another address, or answer before its kernel sees the question.
- **The extra addresses of a copy are gone.** Its init gives the network card the new address only. What is on the
  loopback stays, and connections live on through it.
- **For some ten milliseconds a copy has no network, while its programs run** (0.1.27). Its init takes the card down,
  gives it the new address, and takes it up again. Whoever begins a connection then hears "Network is unreachable" at
  once, which a program may take for more than a moment's trouble. We saw it for 9 to 15 ms in three copies of three. A
  second default route by the loopback, with the highest metric there is, turns that into a first segment that is lost,
  and is said again after a second.
- **Another worker does not know at once where a copy is** (0.1.28). A copy speaks a fraction of a second after it was
  made, sooner than any machine that has to start first. What a machine on another worker answers it in the first one or
  two seconds does not come by the way between the workers. It leaves as if it were for the outside, and gets that
  worker's own address in the place of the machine's, all but the very first segment. So the copy seems to be connected,
  then hears from somebody whom it does not know, and its kernel breaks that off. It looks like a database that hangs
  up, until every segment is written down. We saw it only on a network that loses and delays segments. If a copy does
  not say in its first seconds that it does not know somebody, nothing is lost.
- **A copy sends from its new address or not at all.** The worker drops everything else, so a tunnel or a program on the
  tap is needed to carry an old connection.
- `--egress eth0=none` leaves the machines of the same network reachable, as the documentation says (0.1.23). That is
  what a copy needs that must do nothing twice in the outside world, and still has to talk to its original. A copy that
  must not say a word to them either, until somebody has decided what is true in it, has no such option yet: we [tried
  one](../patches/README.md).

**For machines**

- Each `vx machine exec` has mounts of its own: what a command mounts is gone when it ends, and whatever hangs on it as
  well, such as an eBPF program that is pinned in a file system for BPF. Files on the disk stay.
- With less than 20 GiB free on the worker every write of every machine waits (0.1.23). On a small host it looks like a
  machine that hangs at boot, "init did not answer". Make room first. `vx machine get` says by now what it waits for.
- `vx machine create --wait` comes back with success for a machine whose command does not exist (0.1.23): it waits until
  the machine runs, not the command. `vx machine get` says a moment later that it "ended with code 127".
- Virtax's init mounts no cgroups, and Docker does not start without. The machine's own command can mount them: `mkdir
  -p /sys/fs/cgroup; mount -t cgroup2 none /sys/fs/cgroup`.
- A tap's name is the prefix and a hash of machine and net, cut at 15 characters, the kernel's limit. Nothing promises
  that it stays so.
- **What a machine has open when it is stopped stays open for the others** (0.1.28). It is switched off, and its server
  does not hang up. The next machine gets the same address soon, and if its server connects to the same database by the
  same port the database takes it for the one that is gone. We saw that where one copy came after the other, and their
  servers had only a hundred ports to choose from.
- **Two public addresses for one port of a machine may mix up two clients** (0.1.30). A client keeps his address and his
  port on the way in. If one computer, or all that are behind one router, comes by the same port of its own to both
  addresses, that is one connection for the machine, and one of the two hears nothing any more, or both. Nobody has to
  do anything wrong for that: Linux may give the same port to one connection for each address. With 32 clients at a time
  from one address 6 of 5,212 were lost in 36 minutes ([log](trials/80-release-0.2.6-two-ingress-nodes.log)). Twice both
  who had the same port were among them.
- **A public address is served by one ingress node** (0.1.30). We had given the same one to two nodes, and nothing
  complained. But only one of them gets to know where its public ports lead.
- `--timeout` takes whole units: `30s`, not `0.5s`.
- **What has just been started may be stopped again** (0.1.28). On a bad network we had a machine stopped and started,
  and it ran. When we wanted to do something in it a moment later its phase was `stopped`, though nobody had asked for
  that any more. That was once in 982 rounds. We believe that an order from before was still on its way, and have not
  proved it. Whoever starts a machine to use it looks once more whether it still runs.
- `vx machine move`, `get` and the others want a machine's id. With its name they answer "no such machine" (0.1.23).
- While a machine moves, its memory is there twice. On a small host that is easily more than there is.
- A pool in a file on the worker's disk only grows. What is removed is used again, but the file does not shrink.
- **A machine's disk keeps something of every capture** (0.1.27). The point is removed, the copy is removed, and the
  pool is still fuller than before, by some 0.5 GiB for each new version in our trials, though next to nothing was
  written to that disk. It is free again when the disk is removed. And the pool is handed out to the workers: of 80 GiB
  one had got 64 and the other one 16. After 23 new versions, with 67 GiB free in the pool as a whole, the machine on
  the second one could not start again: `the pool has 64 segments free and keeps 64 for what is new: a disk that exists
  already waits for room`. Look at `vx cluster pool`, at what is behind each worker's name, and give a machine that is
  replaced often a new disk before that is full ([log](trials/50-almost-0.2.1-two-servers.log), `aws-dies-2`).

**For several workers on one host**

- The second worker of our lab is a container with its own copy of Virtax's kernel module, under another name, because a
  module serves one worker. `lab/up.sh` shows how.
- With more than one worker the ingress node may not be on a worker's host, and the installer says so before it changes
  anything. It tells hosts apart by `/etc/machine-id`, which containers of one image have in common.
