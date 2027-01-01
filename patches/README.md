# A copy that says nothing until it may

`virtax-0.1.30-silent.patch` is a small change to Virtax itself, to its newest release as we write. **Cleave does not
need it**: everything in this repository runs on Virtax as it is released. With it, one thing that Cleave has to do by
being quick is done by Virtax.

## The problem

A machine that is started from a point begins in the middle of what it was doing. It is sure that all connections of the
machine it was copied from are its own, that it is in the middle of a request to its neighbour, and that whatever it was
about to write has not been written yet. Somebody has to decide which of this is still true, *before* it says a word.

`vx machine create --egress eth0=none` keeps it from the outside. It does not keep it from the machines of its own
network, and that is where its clients and its database are. We asked a neighbour on the same network what he hears of a
copy in its first two seconds ([`lab/silent.sh`](../lab/silent.sh), which uses `vx` and nothing else):

```
the neighbour has heard the machine 178 times
a copy with --egress eth0=none: he has heard it 378 times
a copy with --egress eth0=silent: it has said 578 things, and he has heard 0 of them
and after vx machine egress --none he hears it: 199 times in a second, the first 17 ms after the command began
```

The machine speaks two hundred times a second. The first two lines are Virtax as it is, the last two are with the
change.

So Cleave works out what the copy's tap will be called, waits for it to appear, and attaches a program of its own to it.
If the copy was quicker, it is thrown away and another one is made. In our trials it never was quicker. But nothing
promises that, and nothing says what a tap is called.

## The change

One more word where `all`, `none` and rules stand today:

```
vx machine create DISK --point POINT --net eth0=NET --egress eth0=silent   # it runs, and says nothing to anybody
# … decide what the copy may go on with: look into it, attach a program to its tap, tell it who it is …
vx machine egress COPY eth0 --none                                         # or --all, or --rule …: now it may speak
```

What is sent *to* a silent machine arrives, `vx machine exec` works in it, and it gets its address. What it says is
dropped by Virtax's own program on its tap, and counted there with what else an egress has forbidden.

| Where | What |
| --- | --- |
| `machine/proto/…/model.proto` | `bool silent = 3` beside `everything` and `rules` |
| `worker/ebpf`, `worker/network` | one more verdict, looked at before the packet's destination is; and a net's verdict is written before the net is, so that there is no moment in which its network knows it and its verdict is missing |
| `control`, `cluster` | the word is refused, with the names of the nodes in question, while a node of the cluster runs a build that does not know it (rules 17). An older worker would read it as `none`: as less than what was asked for |
| `cli`, `sdk/rust` | `--egress NET=silent`, `vx machine egress --silent`, and how it is shown |

Without the tests these are about 150 lines. The SDKs for TypeScript and Python and the console do not know the word
yet.

## What Cleave does with it

If `vx` knows the word, Cleave asks for a silent copy. They attach their program as before, and tell Virtax then that
the copy may speak, while they wait for it to wake. It does not matter any more who was quicker. With a `vx` or a
cluster that does not know it, everything is as before (`tests/split.py PROGRAM silent` goes through both, without
Virtax).

We have tried it with 0.1.30 on three runners of GitHub's, on a cluster with two workers on each
([log](../docs/trials/76-silent-copies-0.1.30.log)):

- `silent.sh`, three times with the neighbour on the same worker and three times on the other one: the silent copies
  said 595 to 600 things, and he heard none of them. Of copies with `--egress eth0=none` he heard 395 to 398.
- `split` once and `replace` eight times, with the servers and clients of our other trials. All were right.
- One server for an hour on each of two runners, which got one new version after the other while Cleave was killed at
  any moment, or at each of its steps in turn: 101 new versions, 8,677 clients, 332,126 rows. None is missing, none is
  there twice, and nobody lost a connection.

With the change for 0.1.28 the same was tried the day before, and came out the same
([log](../docs/trials/65-silent-copies-0.1.28.log)).

Before these there was the same change for 0.1.21 and for 0.1.22, and we had tried it on two servers at AWS, with the
patched Virtax on both. First with 0.1.21 ([log](../docs/trials/22-silent-copies.log)):

- `silent.sh`, three times, with the neighbour on the same worker and on the other one: he hears nothing of a silent
  copy, and the first word 17 to 21 ms after `vx machine egress` began, which takes that long itself.
- `split` 17 times and [`lift`](https://github.com/VuBui6667/cleave/blob/v0.1.6/docs/lift.md), an experiment of that
  time, 22 times, with the same servers and clients as in our other trials; five times the command was killed on the
  way. All were right. The connections were held about as long as with a Virtax as it is released.
- One server for 25 minutes, whose machine divided and came together again in 22 rounds while clients came and went, two
  hundred at a time; in four of the rounds the command was killed. 9,369 clients had 85 million answers, each of them
  right, and nobody lost a connection.
- `split` once more while the cluster had not yet agreed on the new rules. `vx` knows the word then, and the cluster
  refuses it. Cleave made an ordinary copy, and all went well.

Then with 0.1.22, on two new servers of the same kind ([log](../docs/trials/24-silent-copies-0.1.22.log)): `silent.sh`
twice, `split` seven times, one of them before the cluster had agreed and one in which the command was killed, and
`lift` eleven times. All were right, and the neighbour again heard nothing of a silent copy.

## Trying it

`git push origin HEAD:lab-patched`, in a fork of this repository, does all of it on GitHub's runners: it builds Virtax
with the patch, does Virtax's own tests, puts it on a cluster with two workers, and has `silent.sh` and Cleave try it
([patched.yml](../.github/workflows/patched.yml)). By hand, on Ubuntu 24.04, for a cluster that has 0.1.30 and that you
can do without:

```
git clone --branch v0.1.30 https://github.com/boxd-sh/virtax && cd virtax
git apply .../patches/virtax-0.1.30-silent.patch
./setup && cargo build --release -p virtax-cli -p virtax-control -p virtax-worker -p virtax-ingress
```

Then stop `virtax-control`, `virtax-worker`, `virtax-storage` and `virtax-ingress` on every server, put the new programs
into `/usr/local/bin`, and start them again ([lab/patched.sh](../lab/patched.sh)); `vx node list` shows `5-17` under
RULES. The cluster agrees on the new rules when that has lasted an hour, or as many seconds as `raise_after` says in the
`[common]` part of its configuration. Do all this while no machine runs. There is no way back: a cluster that has once
agreed on rules 17 does not take the released 0.1.30 any more. And a later release of Virtax will have rules 17 of its
own, about something else: so it was with 16, which ours were with 0.1.28.

Its tests: `cargo test -p virtax-network --test programs -- --include-ignored silent` loads the changed programs into
the kernel and sends frames through them, as root; `cargo test -p virtax-control silent`, `-p virtax-client egress` and
`-p virtax-cli egress` are for the rest. Virtax's own tests of all that the patch touches pass with it: 2,807 of them,
and 347 of these are the ones of `virtax-network` that load programs into the kernel.

## Its licence

The patch changes files of Virtax, and each of its parts is under the licence of the file that it changes: the programs
in the kernel under GPL-2.0-only, the command line, the SDK and the protocol under Apache-2.0, and the rest under
Virtax's [core licence](https://github.com/boxd-sh/virtax/blob/v0.1.30/LICENSE). Virtax takes issues and no pull
requests, so this is not one. It shows that what we ask for is small, and that it does what we say.
