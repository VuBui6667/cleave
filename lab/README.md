# The lab

Virtax needs a host with KVM and root, and has no uninstall. So the lab is a runner of GitHub Actions that is thrown
away afterwards, and is driven from here.

```
lab/start 2                       # a runner with Virtax and two workers; five to eight minutes
lab/do 600 <<'X'                  # runs there, in a checkout of the work tree as it is here, for up to 600 seconds
cargo build --release && sudo install target/x86_64-unknown-linux-musl/release/cleave /usr/local/bin/
lab/world.sh && lab/lift.sh first
lab/town.sh && LAST=60 lab/off.sh first
X
echo stop | lab/do                # the runner goes; without this after 25 minutes of silence, or two hours
```

`lab/do` sends what it reads as a commit to the branch `lab-in`, and the runner answers on `lab-out`. Both branches are
overwritten each time. It costs the runner's minutes, which are free for a public repository.

**What it is not.** The machines run in nested KVM, on two processors for everything (four if the repository is public).
The second worker is a container on the same host and kernel, with its own network, disk and processes and its own copy
of Virtax's kernel module; the ingress node is another; the pool is one device that both workers reach over NVMe/TCP. So
a machine that moves from one to the other does leave its host as far as Virtax is concerned, but not the building.
Timings are those of a small and busy host.

| Script | What it does |
| --- | --- |
| `up.sh` | installs Virtax for one worker, or two with `LAB_WORKERS=2` |
| `world.sh` | the machines for `lift`: a database, a client |
| `lift.sh NAME [STEP]` | one lift against a twin, with the command killed at STEP; it is no trial if it did not come that far |
| `lift-all.sh` | whole, killed at each step, with nobody left, given up, with a copy that dies, refused |
| `lift-many.sh COUNT` | one after the other at random moments, with a client beside it |
| `versions.sh TAG…` | `lift` with other versions of PostgreSQL |
| `refuse.sh` | twelve sessions that must not leave |
| `town.sh` | the machines for `off`: a compose project with app, database and report; a client outside |
| `off.sh NAME [STEP]` | one off, with everything busy; `KILL=both` leaves nobody to come after, here and in `lift.sh` |
| `off-all.sh` | whole, killed at each step, with nobody left, given up |
| `more.sh WHICH` | `app`, `two`, `twice`: others leave; `restart`: both machines started anew; `store`: a Redis from another project; `later`: both copied once more; `again`: started where it no longer lives; `lifted`: with its address a second time; `refused`: what must not leave |
| `outside.sh MACHINE PORT` | a client that is on no network of Virtax and comes in by a public port; `OUTSIDE=1` for `lift.sh` and `off.sh` |
| `clean.sh` | takes the machines of `world.sh` and `town.sh` away again |
| `queue.sh` | runs what is written into `~/queue`, line after line, so that the lab is never idle |
| `demo.sh lift` or `off` | one of each, with everything that anybody saw written down |

All but `up.sh`, `outside.sh` and `queue.sh` run on any cluster, with `cleave` in `/usr/local/bin`, `jq` and `bc`, and
with `VIRTAX_API` and `VIRTAX_API_KEY` set: `world.sh` and the trials of `lift` on a worker, the others wherever `vx`
runs. `LAST=60 lab/off.sh …` for the first one on a new machine: Virtax then saves all of its memory for the first time,
and the clients have to be busy for longer.
