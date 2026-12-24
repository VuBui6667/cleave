# `cleave lift`, tried (24 December 2026)

On Virtax 0.1.19 on a GitHub runner (AMD EPYC 7763, 2 processors, nested KVM), one worker, with `lab/lift.sh` and
`lab/refuse.sh`. In every run a `pg_dump` of about 415 MB, read slowly, blocks an `ALTER TABLE` and that a shop with
40 orders a second. A run passes if the dump ends with 0, its file is that of a twin from the same snapshot, the
`ALTER` and the shop go on, and no machine, disk, point, network, journal or entry in the valve is left.

| | Runs | Passed |
| --- | --- | --- |
| Whole lifts, begun at different moments of the dump | 14 | 13 |
| Killed with `SIGKILL` at one of nine steps | 11 | 11 |
| Made to give up (`--patience 0`) | 1 | 1 |
| Sessions that must not leave | 6, twice | all refused |

The connection was held for 524 to 838 ms, and the dump's client heard nothing for 0.93 to 1.11 s at the longest. The
`ALTER` was through about 2.3 s after the command was given.

**The one that did not pass** gave up and undid itself: the dump ended at home, its file was right, nothing was left.
The kernel makes the directory of a new tap before the files in it, and the command read one of them in between. It now
waits for the file, and before the decision looks that the fence is still on the same device. Eight whole lifts were
made before the change, one of them this one, and one more is not counted because the test's own time ran out while it
was cleaning up; six were made after it, and all passed.

## Killed at every step

`SIGKILL` for the command; the process beside it puts things right. The last two steps around the decision were tried
again after the change, with the same result.

| Killed | The dump ended | Silence | Result |
| --- | --- | --- | --- |
| after the journal is written | at home | 0.16 s | passed |
| before the hold | at home | 0.22 s | passed |
| after the hold | at home | 0.26 s | passed |
| after the capture | at home | 0.29 s | passed |
| after the copy is made | at home | 0.36 s | passed |
| after the fence is up | at home | 0.63 s | passed |
| just before the decision | at home | 1.63 s | passed |
| just after the decision | in the copy | 1.02 s | passed |
| after the original's run is ended | in the copy | 1.05 s | passed |

Where the dump stayed at home the `ALTER` had to wait for its end, 14 to 19 s; where it left, about 2 s.

## Refused

A transaction that is not read only, one that has written, one with an advisory lock, a statement outside a read-only
transaction, a session from inside the machine, a name nobody has. Nothing was left behind.

## Not shown yet

- Each step was killed once or twice. There is no kill of the copy, of the original, of both processes at once, or of the worker.
- One worker, one client on the same network, one shape of data. No published port.
- The file is the proof that the client missed nothing; there is no record of the frames on each tap.
- `pg_dump` only. Another client in a read-only transaction should do, but has not been tried.
- The timings are those of a small nested host.
