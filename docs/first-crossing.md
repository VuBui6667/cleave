# The first crossing (24 December 2026)

Step 1 of the order of work, `lift` by hand: `lab/cross.sh` on Virtax 0.1.19, on a GitHub runner
(2 processors, nested KVM). **It holds: go on.** `off` has not been tried.

A shop inserts into `orders`. A `pg_dump` of that table, read slowly, blocks an `ALTER TABLE`, which blocks
the shop. The dump's connection goes to a copy of the machine; its file is compared with that of a twin taken
from the same snapshot beforehand.

| | Result |
| --- | --- |
| Client reset | never |
| Longest silence of the dump | 0.89 to 1.07 s (limit: 5 s) |
| Connection held | 742 to 866 ms |
| Copy's postmaster | not restarted; the dump's backend keeps its pid |
| Same file as the twin | 4 of 4, about 415 MB each |
| Frames of the copy before the fence was up | 0, every time |
| Orders each second | about 40, then 0, then about 40 again once the ALTER was through |
| Hold left out on purpose | noticed: the dump never ended (1 of 1) |

One run before these also crossed and `pg_dump` ended with 0, but its files cannot be compared: the client's
disk was full. It is not counted.

## Not shown yet

- Five crossings in all, always at about the same moment, one table, one client on the same worker.
- Most of the hold is waiting for the copy to answer and ending its other sessions (0.6 to 0.8 s), not the capture.
- The checks of step 1 (read-only, no transaction id, locks) are not made; the script picks the backend by name.
- No kills, no second worker, no published port, no client outside the network.
- `synchronous_standby_names` and `default_transaction_read_only` are not set in the copy.

## Found on the way

- Virtax lets every write of a machine wait while its worker's disk has less than 20 GiB free. A runner starts
  with 13: machines hang at boot with "init did not answer". `lab/up.sh` makes room first.
- `vx machine create --wait` came back at once for machines that never began their command.
- A tap's name is cut at 15 characters, and its prefix on an installed worker is `virtax-x`.

## Again

Push to `lab-session` for a lab, then `echo 'bash lab/world.sh' | lab/do 100` and
`echo 'NAME=a bash lab/cross.sh' | lab/do 75`. `FAULT=hold` leaves the hold out.
