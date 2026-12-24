# `off` by hand (24 December 2026)

A shell script, `lab/off.sh`, not a command yet. It answers one question: can a database that runs in a container leave
its machine for a copy while others talk to it?

On Virtax 0.1.19 on a GitHub runner (nested KVM), one worker. `lab/town.sh` makes a machine with 2 processors, 2 GiB
and Docker, and in it a compose project: PostgreSQL 17, an app, a report. A second machine is the client from outside.

**It can.** With the script as it is now:

| | Trials | All connections lived, all sums right | Database away | A client heard nothing for at most |
| --- | --- | --- | --- | --- |
| First capture about 7 s before the freeze | 5 | 5 | 2.7 to 5.3 s | 7.1 s |
| First capture right before the freeze, under load | 3 | 3 | 1.5 to 2.2 s | 3.5 s |
| Control: the same without the tunnel | 1 | 0, everything hangs | | |

The design wants a client to be silent for 5 s at the most. The second row keeps to that and the first does not: the
longer ago the first capture, the more memory the second has to carry before the point is ready. So the command has to
capture again right before the freeze. A slow transaction of the app took up to 7.1 s in the first row and 3.4 s in the second.

Eight more trials were made while the script was being written. Three of them passed in full, before the wait described
below was put in. The others are not counted: in one the clients had finished before the move, one was the control, and
the other three were stopped by a fault of the script, by a worker without memory left and by a full pool.

## What a trial is

Three clients are connected and busy when the database leaves, and the trial fails if one of them was done before or
does not live through it:

- **the app**: `pgbench`, 4 connections, 100 money transfers a second, over the network of the containers;
- **the report**: one `COPY` of 490 MB, over the same network; its checksum has to be that of an earlier one;
- **the client from outside**: one `psql` by the published port, ten questions a second; the same backend has to answer
  before and after.

At the end the four sums of pgbench have to be equal, and the database has to hold as many transactions as the app
counted. New connections, from the app and by the published port, have to work.

## The steps

1. A first capture, so that the second has little memory to carry.
2. Every container is frozen by its cgroup and the bridge port of the database goes down. Capture.
3. When the point is ready the app and the report are thawed at home.
4. The copy starts with `--egress none`. In it the app and the report stay frozen and off the bridge, the bridge loses its
   address, and a Geneve tunnel to the original becomes a port of the bridge.
5. In the original the other end of the tunnel is put into the bridge, and the database in the copy is thawed.

## Learned on the way

- **The order to capture is answered before the machine is captured.** Thawed right after it, the app was running in the
  copy as well, in 1 of 5 trials that looked at it. The script now waits until the point is ready, which keeps the app frozen for a second
  or two longer, and checks in the copy that the app is frozen.
- `docker pause`, one container after the other, took 0.9 s. Writing to the cgroups takes about a tenth.
- Virtax's init mounts no cgroups, and Docker does not start without. The machine's own command has to mount them.
- When the pool of the worker is nearly full Virtax lets every write of a machine wait. One trial ended like that: the connections had
  recovered, and the clients stood still because they could not write to their disk. It is not counted.

## Not shown yet

- Nothing is undone when a step fails, and nothing was killed. That is most of the work of a command.
- One worker. A small database, 2 GiB of memory.
- Compose is not told: at home it still believes in its own, frozen database, and `compose up` there would bring that one back.
- The original has to stay: everybody reaches the database through it.
