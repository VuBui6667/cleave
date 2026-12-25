# The trials, as they were written down

This is what `lab/queue.sh` wrote while it ran the trials on a real Virtax: each order (`## …`), what the command said,
and what the trial made of it. The numbers in the [README](../../README.md), in [lift.md](../lift.md) and in
[off.md](../off.md) are counted from these files:

```
lab/count.py docs/trials/*.log
```

| File | When (UTC) | On | Cleave as of |
| --- | --- | --- | --- |
| `1-two-workers.log` | 25 December 2026, 05:45 to 07:32 | two workers | `af9d61e` to `6d5da0d`; what the trials showed was mended meanwhile |
| `2-two-workers.log` | 25 December 2026, 07:50 to 08:01 | two workers | `6d5da0d` |
| `3-one-worker.log` | 25 December 2026, 09:09 to 09:29 | one server with everything on it | the commit that brought these files here |
| `4-two-workers.log` | 25 December 2026, 09:37 to 09:55 | two workers | the same |
| `5-one-worker.log` | 25 December 2026, 10:05 to 10:21 | one server | the same; it begins with the lines of the README's "See both happen" |
| `6-one-worker.log` | 25 December 2026, 13:57 to 14:30 | one server | the commit that brought this file here: `lift` takes several sessions |

`demo-lift.tsv` and `demo-off.tsv` are what `lab/demo.sh` has written down during the fourth: time, who, and what they
saw. The two examples in the README and their pictures are made of these.

Between `6d5da0d` and that commit one thing has changed in what the program does: the original of an `off` trusts the
page that counts only if it is of the version that we know. The trials of file 5 from 10:13 on ran with that. All else
that has changed is what the program says. All of it ran on runners of GitHub Actions, which
[lab/README.md](../../lab/README.md) describes. In files 1, 2 and 4 lines are cut at 300 characters.

## What is not well in them

`lab/count.py` lists each line that says `BAD`, `FAILED` or `NO TRIAL`. Two trials of the sixth file are among them, the
first `parallel-1` and the first `parallel-3`: the dump was faster than Cleave, and ended as it would have done [without
it](../lift.md#a-whole-pg_dump--j). For the trials after them, whose names begin again at 1, the script slowed it down
more. All others are in the first file:

- **`whole-1-3` and `decided-1`: `no worker has room for the machine`.** The lab was too small for the copy just then,
  and so it was for `created-1`. The command gave up and everything went on where it was. The first two say `BAD`
  because they had expected a copy. They looked for the money there too, so it was not counted. The same was tried again
  later.
- **15 times `NO TRIAL: 22 GiB free`**, or 23. The lab's disk was nearly full, and Virtax lets every write wait then.
  The same was tried again after a clean-up.
- **`BAD, let go: writes to a program`**, and the `left behind` after it, twice: a fault of ours. A session in a `COPY …
  TO PROGRAM` was let go, because Virtax's kernel does not list the children of a process where others do. Mended in
  `6d5da0d`; from then on all twelve sessions of `refuse.sh` stay.
- **`again: BAD`.** After `docker compose down` and `up` in the old machine there was a second database, an empty one:
  the volume had no name, and for such a one Compose makes a new one each time. The shop's volume has a name since then,
  and the README says what happens to those that have none.
- **`Terminated`.** The trial `later` waited for a shop that the trial before it had left in pieces. We ended it, made
  the script put the shop up anew, and tried again.
- **In the first two runs of `refuse.sh`** five sessions stay, but not for the reason that was to be shown: the script
  had not waited for the session before to be gone, or came too late. The later runs have the right ones.

The first file was read in two pieces, and three lines between them were missing. They are lines 825 to 827, and come
from what the lab had printed on the way.
