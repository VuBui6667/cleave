# Experiment 1: moving an open psql transaction to a copy of its machine

Run on 2026-12-24. Verdict: **passed** when the owner is set before either machine runs again.
**Failed** for busy connections when the owner is set 2 s later.

A QEMU guest (one CPU, 512 MB, Postgres 16 in RAM) is copied with live migration, and the original is
then resumed too. Both have the same MAC and IP. Two TCX programs (`flow.bpf.c`) send each connection
to its owner and drop what the other machine sends on it.

| Mode | Runs | Open transaction | COPY in progress | Constant small queries |
|---|---|---|---|---|
| `base`: no fork | 1 | works | complete, checksum right | works |
| `lift`: owner set while both are frozen | 3 | works, commits | complete, checksum right (3/3) | longest wait 209-328 ms |
| `noguard`: other machine's packets let out | 1 | connection lost | connection lost | connection lost |
| `late`: owner set 2 s after resuming | 1 | works (it was idle) | silent for 40 s, then given up | silent for 15 s, then given up |

In `lift`, the moved session keeps its backend PID, transaction ID, temp table and prepared statement.
An `ALTER TABLE` blocked by it finishes on the original 0.13-0.20 s after the original's side of the
session is ended. The uncommitted row is only on the copy; a row added later on the original is not there.
Connections that stay on the original waited 88-146 ms at most. QEMU reported 71-118 ms of downtime.

## What this does not show
- Virtax itself was not used: this is QEMU, and Virtax's own tap, ARP and fork code were not touched.
- There was no KVM on the test machine (software emulation), so the timings say little about real hardware.
- The guest has no disk. A shared or copied disk is untested.
- One client, one server, three `lift` runs. `noguard` and `late` ran once each.

## Run it
`KERNEL=<vmlinuz> OUT=<dir> ./build.sh`, then as root `OUT=<dir> ROWS=150000 ./isolated.sh lift`.
Needs qemu-system-x86, clang, libbpf-dev, iproute2, busybox-static, cpio and postgresql-16.
