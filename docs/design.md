# Cleave: design after three rounds of review (24 December 2026)

Entry idea for the Virtax Holiday Hackathon. Hand-in closes 3 January 2027, 05:59 Vietnam time. `lift` is built for one worker (lift.md); the rest below is on paper, checked against virtax 0.1.19's source and docs.

**In one sentence:** virtax copies a running machine in about 0.3 s, but every open connection stays with the original; Cleave gives each open connection exactly one owner and lets you hand it, with the program behind it, to the copy.

## What it shows

**Act 1, `cleave lift db --app pg_dump`.** A shop on PostgreSQL takes orders. A backup (pg_dump) that has hours left holds a lock. Tonight's fix, one ALTER TABLE, waits for that lock, and every query on the table waits behind it: 0 orders a second. One command, and the backup leaves with a copy of the machine, on its old connection, at the byte where it was. The lock goes, the fix goes through, the shop is back. The backup's file is identical to that of a twin taken from the same snapshot.

**Act 2, `cleave off shop db --on worker-2`.** App and database run on one machine with docker compose, money transfers all the time. The database gets a machine of its own, then moves to another server. Same connection, same backend pid.

## How `lift` works

1. Checks: the session is in a READ ONLY transaction (no view shows it: read `XactReadOnly` from `/proc/PID/mem`), has no transaction id, no lock above ACCESS SHARE, no outgoing connection.
2. In the original: add its address to `lo` and set `arp_announce=2`, so the copy has the old address from the start (init wipes extra addresses from eth0).
3. Two TCX programs, first in the chain, on the original's tap (both directions) and the copy's tap (ingress); return `TCX_NEXT`; links and maps pinned.
4. Hold: drop the connection's frames in both directions. TCP repairs it. (A queue for the client's frames only shortens the silence; later.)
5. Two captures, the first while everything runs, so that the second has little to save.
6. Start the copy on an empty network with `--egress eth0=none`, behind our program on its tap. If the program was not up before the copy's first frame, throw the copy away and make it again: nothing is decided yet.
7. In the copy: end the ALTER and all other client sessions with SIGTERM (never SIGKILL: the postmaster would restart everything); set `default_transaction_read_only=on` and `synchronous_standby_names='*'`.
8. The decision: one compare-and-swap in a map outside both copies. Before it the original goes on as if nothing had happened; after it the copy owns the connection.
9. The copy's frames get the original's MAC and re-enter at the original's tap (`bpf_redirect` with `BPF_F_INGRESS`, marked with `skb->mark`), so virtax's NAT, published ports and rules apply unchanged.
10. The original ends its own run of the session; lock and snapshot are free; what it still says to the client is dropped until two minutes after the end.
11. The client hangs up: the copy and its disks are deleted (each capture keeps 64 MiB of pool per disk until then, virtax #1936).

Limits: TCP only; read-only sessions only; the original has to stay on its worker while a connection is away, otherwise that client gets a reset, never wrong data; the daemon is root on the workers. A copy on another worker needs our own Geneve device between workers.

## How `off` works

1. Freeze every container and pull the database's cable (bridge port down); capture; thaw the original's other containers. Both halves are born with the database frozen and unplugged.
2. Start the copy on the same network with `--egress eth0=none`, on the same worker; move it with `vx machine move` afterwards (starting it elsewhere at once would wait for the pool while the database is frozen).
3. In the copy: other containers off the bridge; remove the bridge's address and change its MAC; `bridge-nf-call-iptables=0`; a Geneve device (MTU 1500, so that it answers "fragmentation needed") to the original as a port of the bridge.
4. The daemon writes one line in its journal: moved, or home. Until then both halves wait. After a crash it finishes in the direction written; every step can be repeated.
5. Thaw the database in the copy; in the original plug the tunnel in where the database was. There the database stays paused, so Docker still resolves its name; restart policies off on both sides; the stale data directory renamed.

Limits: UDP may lose a packet; no shared volume, shared memory or Unix socket across the cut; a reboot of the original or `compose up` on it is not supported; the halves cannot be merged again.

## Proof to hand in

- Lifts at random moments under load; every file compared with its twin's. The twin is finished before the ALTER starts (it holds the same lock); both use `--snapshot`, `--restrict-key`, `--no-statistics`, plain format; `setval` lines are filtered, because sequences ignore snapshots.
- Planted faults: leave out the hold, then the fence; the test has to fail.
- Tool, daemon, copy and original killed at every step; a small exhaustive model of the handover.
- A packet record per tap: which machine sent each byte.
- What the other clients feel, the silence on the moved connection, both against memory size.
- For first place: the same on two real servers, other clients paused under 50 ms, the same at 1 GiB and at 16 GiB.

## Order of work

1. By hand, first: a pg_dump and a waiting ALTER, crossing on a runner, the map flipped with bpftool. **Stop or change the idea if the client is reset, is silent for more than 5 s, or the copy's postmaster restarts.** The same day `off` as a shell script with pgbench, one large COPY and a published port.
2. The daemon and `lift` from end to end.
3. Kills at every step, planted faults, the first hundreds of lifts.
4. A second worker.
5. `off` as a product, only if `lift` and its proof stand by 29 December.
6. A second kind of server: one download out of nginx.
7. Numbers, README, video.

Dropped: handing the connection back afterwards, moving a user's shell, planning cuts, all services at once. Last if at all: Ctrl-C (use the packet's length field; it cannot be read when encrypted) and `pg_dump --jobs`.

## Objections to answer

- "Cancel the ALTER, that is free." Not when it is tonight's fix and the backup has hours left.
- "I dump from a fork." Right for the next backup; `lift` is for the one that is already hours in.
- "One machine per service from the start." Right; `off` is for the machine that was not planned that way.
- "Renice it." That frees neither the lock nor the old snapshot.

## Say it exactly

- About 0.27 s for a copy, not "a fifth of a second"; 1 to 2 s for a whole lift on a small nested runner.
- "Nothing left the worker before the decision", not "the copy said nothing": the worker itself answers ARP and DNS.
- "Read-only sessions", not "every connection".

## Earlier work found

HyPer (2011) forks the database process for new reports; SnowFlock (2009) and FlurryDB (2011) fork virtual machines to add capacity; LARD (1998), Migratory TCP (2002) and tcpcp (2004) hand over one connection with a program written for it; Remus (2008) and the rival entry Understudy hand over every connection when a server dies; CRIU, Cast AI, DevZero and mWarp move whole containers; an abandoned Ericsson patent application (US20130212281A1) describes splitting a virtual machine without keeping connections. Nothing found that hands one open connection, with the unmodified program behind it, to a copy while the source keeps the others.

## Scores from independent AI judges (to compare ideas and find holes, not odds)

| Round | Finished | After nine days | Smallest | Any prize | First |
| --- | --- | --- | --- | --- | --- |
| 1 (split by container) | 8.5 | 7 | 5.5 | 22 % | 7 % |
| 2 (one owner per connection) | 9 | 7 | 6 | 35 % | 12 % |
| 3 (this version) | 9 | 7 | 6 | 35 % | 10 % |

Engineer's odds of having it work by the end: `lift` 85 %, `off` 80 %, `off` on a second worker 75 %, `lift` across workers 50 %, both acts 70 %.
