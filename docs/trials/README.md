# The trials, as they were written down

What the README says is counted from these:

| What | File |
| --- | --- |
| servers as their makers ship them, with Cleave and without, four versions at once, bigger machines, and a load balancer instead | [67](67-release-0.2.6.log) |
| one new version after the other, and Cleave is killed all the while | [68](68-release-0.2.6-twelve-runners.log) |
| the same on a bad network | [69](69-release-0.2.6-bad-network.log), and before what it has shown was mended [66](66-before-0.2.2-bad-network.log) |
| the original's server loses its power once nobody needs it any more | two servers at AWS: [77](77-release-0.2.4-two-servers.log), and with release 0.2.1 [56](56-almost-0.2.1-two-servers.log) and [60](60-release-0.2.1-two-servers.log); in the lab [71](71-release-0.2.6-power-loss.log) |
| the same before that | [70](70-release-0.2.6-early-power-loss.log), and at AWS in 77 |
| a machine of 2.5 GiB, one new version after the other | [75](75-release-0.2.6-above-2-gib.log) |
| the load balancer itself gets a new version | [79](79-a-load-balancer.log) |
| Virtax itself gets a newer release, and then the machine gets the kernel that came with it | [82](82-release-0.2.6-a-newer-virtax.log) |
| a cluster with two ingress nodes | [80](80-release-0.2.6-two-ingress-nodes.log) |
| the load balancer again and again | [81](81-release-0.2.6-a-load-balancer-again.log) |
| what a packet costs that passes Cleave | [78](78-what-a-packet-costs.log) |
| Cleave without one of its rules | [57](57-without-one-rule.log), [64](64-without-two-rules-more.log) |

All others are from the way there, with programs that had faults or that did less. [What went wrong in them](diary.md),
and whose fault it was, is told for each.

This is what `lab/queue.sh` wrote while it ran the trials on a real Virtax: each order (`## …`), what the command said,
and what the trial made of it. The numbers in the [README](../../README.md), in [split.md](../split.md) and in
[replace.md](../replace.md) are counted from these files. Until release 0.1.6 the program had two experiments more,
`off` and `lift`, and many of these trials are theirs: they are told of in that release's
[off.md](https://github.com/VuBui6667/cleave/blob/v0.1.6/docs/off.md) and
[lift.md](https://github.com/VuBui6667/cleave/blob/v0.1.6/docs/lift.md).

```
lab/count.py docs/trials/?-*.log docs/trials/1[0-4]-*.log    # Virtax 0.1.19
lab/count.py docs/trials/1[5-9]-*.log docs/trials/20-*.log    # Virtax 0.1.21
lab/count.py docs/trials/19-*.log docs/trials/20-*.log        # the program of release 0.1.0
lab/count.py docs/trials/2[12]-*.log                          # the program that asks for a silent copy
lab/count.py docs/trials/2[34]-*.log                          # Virtax 0.1.22
lab/count.py docs/trials/2[56]-*.log                          # Virtax 0.1.23, and the program of release 0.1.3
lab/count.py docs/trials/2[89]-*.log                          # split --edge
lab/count.py docs/trials/30-*.log                             # everything else, with the same program
lab/count.py docs/trials/31-*.log                             # cleave replace, while it was made
lab/count.py docs/trials/3[2-4]-*.log                         # Virtax 0.1.24
lab/count.py docs/trials/3[56]-*.log                          # Virtax 0.1.25
lab/count.py docs/trials/38-*.log                             # the same, with release 0.1.6
lab/count.py docs/trials/39-*.log                             # the same, while release 0.2.0 was made
lab/count.py docs/trials/4[0-5]-*.log                         # what was to be release 0.2.0, three times
lab/count.py docs/trials/4[67]-*.log                          # what was to be release 0.2.0
lab/count.py docs/trials/4[89]-*.log docs/trials/5[0-7]-*.log # what was to be release 0.2.1, with Virtax 0.1.27
lab/count.py docs/trials/5[89]-*.log docs/trials/6[0-5]-*.log # the last one of these, from file 62 on with Virtax 0.1.28 too
lab/count.py docs/trials/66-*.log                             # before release 0.2.2, for the first time on a bad network
lab/count.py docs/trials/6[7-9]-*.log docs/trials/7[0145]-*.log # release 0.2.6, with Virtax 0.1.30
lab/count.py docs/trials/79-*.log                             # a load balancer, with release 0.2.6 and then with 0.2.5
lab/count.py docs/trials/77-*.log                             # release 0.2.4, on two servers
lab/count.py docs/trials/80-*.log                             # release 0.2.6, with two ingress nodes
lab/count.py docs/trials/81-*.log                             # the same, for a load balancer
```

| File | When (UTC) | On | Cleave as of |
| --- | --- | --- | --- |
| `1-two-workers.log` | 25 December 2026, 05:45 to 07:32 | two workers | `af9d61e` to `6d5da0d`; what the trials showed was mended meanwhile |
| `2-two-workers.log` | 25 December 2026, 07:50 to 08:01 | two workers | `6d5da0d` |
| `3-one-worker.log` | 25 December 2026, 09:09 to 09:29 | one server with everything on it | the commit that brought these files here |
| `4-two-workers.log` | 25 December 2026, 09:37 to 09:55 | two workers | the same |
| `5-one-worker.log` | 25 December 2026, 10:05 to 10:21 | one server | the same; it begins with the lines of the README's "See both happen" |
| `6-one-worker.log` | 25 December 2026, 13:57 to 14:30 | one server | the commit that brought this file here: `lift` takes several sessions |
| `7-two-workers.log` | 25 December 2026, 16:02 to 16:44 | two workers | work on the parting of two machines; from the line `=== the build of the trials that count` on it is the commit that brought this file here |
| `8-two-workers.log` | 25 December 2026, 16:53 to 17:27 | two workers | the same commit; the README's example for the database is in it, after `## ./example.sh`, a few lines that ran just these commands |
| `9-two-workers.log` | 25 December 2026, 18:12 to 19:01 | two workers | live streams. Up to `first: BAD` it is the build of the eighth file, and from `second` on the one with the mend that `first` showed to be needed. The last order was cut off when we stopped the lab |
| `10-two-workers.log` | 25 December 2026, 19:07 to 19:23 | two workers | the commit that brought this file here: two more live streams, and once more some of the earlier kinds, as the tunnel had changed |
| `11-one-worker.log` | 25 December 2026, 19:31 to 19:38 | one server | the same: the lines of the README's "See both happen", as they stand there |
| `12-criu.log` | 25 December 2026, 20:48 to 21:32 | two workers | no Cleave at first: the same tasks with Podman and CRIU, for [criu.md](https://github.com/VuBui6667/cleave/blob/v0.1.6/docs/criu.md). From `## ./live.sh beside-criu` on four trials of Cleave in the same lab, by the build of the tenth file |
| `13-two-workers.log` | 26 December 2026, 06:12 to 06:54 | two workers | `580c88b`, after a second review; the trials `direct` and `bound` are new |
| `14-two-workers.log` | 26 December 2026, 07:01 to 07:28 | two workers | `dd41a61`, and from the line `from here on with the mend of what eleventh showed` on the commit that brought this file here |
| `15-virtax-0.1.21.log` | 26 December 2026, 08:07 to 08:28 | two workers, with **Virtax 0.1.21**, as in all that follow; those before are with 0.1.19 | `c11b575`, the program of the end of the file before |
| `16-virtax-0.1.21.log` | 26 December 2026, 09:38 to 10:38 | one server | work on `split`, about as in `d0be608` |
| `17-virtax-0.1.21.log` | 26 December 2026, 10:56 to 12:43 | two workers | `split --to`, from `044ea51` to `d06108d`. From the line `from here on with the answer of RFC 6069` on about as in `7851895`, and from `from here on the copy moves once it has answered` on it is the program of `d06108d` |
| `18-virtax-0.1.21.log` | 26 December 2026, 13:20 to 14:05 | two workers | `a2f527a`: `split` after a review of its program, with some new kinds of trials |
| `19-virtax-0.1.21.log` | 26 December 2026, 14:27 to 16:01 | two workers | `d22c9f2`, whose program is that of release 0.1.0: `try.sh` as somebody would use it, from a release, and then every kind of trial of `split` twice |
| `20-two-servers.log` | 26 December 2026, 14:58 to 16:25 | **two servers at AWS**, `m8i.large`, on different hardware, as `lab/servers.sh` makes them | the same program: every kind of trial of `split`, then `off`, `lift` and `try.sh` |
| `21-two-servers.log` | 26 December 2026, 17:08 to 17:14 | the same two servers, installed anew | the commit that brought this file here. It asks for a silent copy, which this Virtax does not know, and does without: a few trials to see that all is as before |
| `22-silent-copies.log` | 26 December 2026, 17:22 to 18:25 | the same, but **with our [change to Virtax](../../patches/README.md)**. In the first trial the cluster has not yet agreed on its new rules, and so the copy is an ordinary one; in all others it is silent until it may speak | the same |
| `23-virtax-0.1.22.log` | 26 December 2026, 18:39 to 21:02 | two servers of the same kind, new ones, with **Virtax 0.1.22** as it is released | the same as in 21, and from the line `from here on the program that leads on what routers say` on `f820a1e` |
| `24-silent-copies-0.1.22.log` | 26 December 2026, 21:03 to 21:26 | the same two, but **with our [change to Virtax](../../patches/README.md)**, made anew for 0.1.22. In `quiet-not-yet-2` the cluster has not yet agreed on its new rules. At the end `try.sh`, with one worker and with two | `f820a1e` |
| `25-virtax-0.1.23.log` | 27 December 2026, 05:26 to 06:26 | two workers on a runner of GitHub's, with **Virtax 0.1.23** | `680c53f`, whose program is that of release 0.1.3, after a [review](../split.md#after-the-trials). Only the two trials with `0.1.2` in their names are with the release before. `stray` is new: each connection gets seven segments that its client has not sent |
| `26-virtax-0.1.23.log` | 27 December 2026, 08:35 to 11:41 | **two servers at AWS** again, new ones, with **Virtax 0.1.23** | release 0.1.3. [What one can do without Cleave](../split.md#beside-what-one-can-do-without-it), beside `split`, and one server for an hour, nginx and then llama.cpp |
| `27-found-0.1.23.log` | 27 December 2026, 14:16 to 14:24 | two workers on a runner of GitHub's, with **Virtax 0.1.23** | no Cleave: [what we learned about Virtax](../found.md), looked at again with `vx` alone. Put together from what the lab had printed |
| `28-direct.log` | 27 December 2026, 17:10 to 17:57 | two workers and an ingress node on a runner of GitHub's, with **Virtax 0.1.23** | `split --edge` while it was made: `3d962cc`, and from the lines that say so on `00e34cf` and `bff63c4`. Put together from what the lab had printed. That two of them lost everybody was [the lab's doing](../split.md#from-outside-without-the-original) |
| `29-direct.log` | 27 December 2026, 18:03 to 18:52, 20:27 to 20:41 and 22:33 to 22:39 | the same | `17d6592`, whose program is that of `bff63c4`, and from the lines that say so on `f94a3a3` and `7a47e63` |
| `30-everything.log` | 27 December 2026, 20:49 to 21:28 | the same | `7a47e63`: every kind of trial of `split` without `--edge`, then `off`, `lift` and `try.sh`, as the program in the kernel had changed |
| `31-replace.log` | 28 December 2026, 04:33 to 06:07 | the same | `cleave replace` while it was made: `a4c90b4`, and from the lines that say so on `e1a9628`, `fc58a7a` and `d232c22`. Between them some trials that were to explain something, without Cleave or with `split`. Put together from what the lab had printed |
| `32-virtax-0.1.24.log` | 28 December 2026, 06:38 to 08:43 | two workers and an ingress node on a runner of GitHub's, with **Virtax 0.1.24** | `814049f`: `replace`, every kind of trial of `split`, `off`, `lift` and `try.sh`, and then the search for what was wrong in `model-2` |
| `33-virtax-0.1.24.log` | 28 December 2026, 08:49 to 09:26 | the same, in a new lab | `187ad41`, whose program is that of release 0.1.5: every kind of trial of `replace` |
| `34-release-0.1.5.log` | 28 December 2026, 16:40 to 16:56 | the same, in a new lab | **release 0.1.5**, as anybody gets it: `try.sh`, one trial of `replace` with each of two servers, and then the search for what was wrong, with somebody who comes every 0.04 s |
| `35-virtax-0.1.25.log` | 28 December 2026, 17:07 to 17:50 | the same, in a new lab, with **Virtax 0.1.25** | `258245f`: every kind of trial of `replace`, with that mended |
| `36-virtax-0.1.25.log` | 28 December 2026, 17:51 to 18:59, and 19:07 to 20:07 | the same lab, and then a new one | what became release 0.1.6, from commit to commit, as it says: with `--finish`, with a clock in the kernel for when nobody is left, and with two more servers, a chat room and one before a database. At the end an hour of new versions, one after the other. `36-replace.tsv` and `36-restart.tsv` are what the clients of two of them have written down: `lab/draw.py` made [the picture](../replace.svg) of them |
| `37-virtax-0.1.25.log` | 28 December 2026, 20:07 to 22:03 | the same, in the lab of the hour before and in a new one | `ef1d4ad`: every kind of trial of `split` and of `replace`, `off`, `lift` and `try.sh`, and twelve times somebody who comes every 0.04 s |
| `38-release-0.1.6.log` | 28 December 2026, 22:32, to 29 December, 02:25 | the same, in three new labs, with Virtax 0.1.25 | the program of **release 0.1.6**, in which a server that is itself connected to somebody answers everybody first without being told: all of that again, ten times more with 1,000 clients, and one server that got a new version again and again for an hour |
| `39-virtax-0.1.25.log` | 29 December 2026, 06:43 to 14:01 | the same, in seven new labs, with Virtax 0.1.25 | what became release 0.2.0, from commit to commit, as it says. First the program of release 0.1.6 without `off` and `lift`, and then what the server has with other machines goes along with those who are connected. From `long.sh rows-hour-1` on PostgREST gets one version after the other, and Cleave is killed at any moment. The lab had not printed the orders of the first three of these, and they were put in later |
| `40-almost-0.2.0.log` | 29 December 2026, 14:07 to 16:01 | the same, in two new labs, with Virtax 0.1.25 | `16720df`, which was to be release 0.2.0: every kind of trial of `replace`, and the same servers started again without Cleave. The next file showed a fault in it, so all of this was done once more with that mended |
| `41-almost-0.2.0-ten-runners.log` | 29 December 2026, 14:05 to 17:33 | ten runners of GitHub's at once, each with a Virtax 0.1.25 of its own | the same commit: PostgREST gets one version after the other for 100 minutes on each, and Cleave is killed at random moments. From the lines that say so on it is that program beside the one with the mend, on two runners each, with a server that begins connections all the time |
| `42-almost-0.2.0.log` | 29 December 2026, 17:24 to 18:35 | two workers and an ingress node on a runner of GitHub's, with Virtax 0.1.25 | `9680f85`, with that mended: all of the fortieth once more. The next file showed another fault, and so there is a forty-fourth |
| `43-almost-0.2.0-more-runners.log` | 29 December 2026, 16:56 to 19:18 | twelve runners of GitHub's at once, and then six more | the same commit, for 100 minutes on each of the twelve. The six are for half an hour, two of them with the program of `16720df`, and each call of `vx` is written down. At the end it is looked what a killed call leaves in a machine |
| `44-almost-0.2.0.log` | 29 December 2026, 19:29 to 22:04 | two workers and an ingress node on a runner of GitHub's, in two new labs, with Virtax 0.1.25 | `edba844`, with that mended too: all of it a third time, and `split` with it. The next file showed that one of the mends was a mistake |
| `45-almost-0.2.0-twelve-runners.log` | 29 December 2026, 19:24 to 21:13, and 22:37 to 30 December, 00:46 | twelve runners of GitHub's at once, and then 27 more | the same commit, for 100 minutes on each of the twelve. The others are for 45 minutes, and the command is killed just after it has given the clients to the copy: 16 of them with `3780378`, in which that mistake is taken back, to find what was wrong with `rows-7`, and eleven with `d67bdc2`, in which it is mended |
| `46-release-0.2.0.log` | 30 December 2026, 01:26 to 04:28 | two workers and an ingress node on a runner of GitHub's, in two new labs, with Virtax 0.1.25 | **what was to be release 0.2.0**, `252ccf9`. There never was one of that number, for Virtax 0.1.27 came the same morning, and with it 0.2.1 was begun: every kind of trial of `replace` and of `split`, the same servers started again without Cleave, `try.sh`, and an hour of new versions |
| `47-release-0.2.0-twelve-runners.log` | 30 December 2026, 01:05 to 03:07 | twelve runners of GitHub's at once | the same commit: 100 minutes on each |
| `48-almost-0.2.1.log` | 30 December 2026, 09:44 to 11:12, and 11:28 to 14:22 | two workers and an ingress node on a runner of GitHub's, and from the line that says so on **two servers at AWS**, both with **Virtax 0.1.27**. From the line `208874e, in a new lab` on two new labs on a runner | what became release 0.2.1, from commit to commit: for the first time the original's worker loses its power, again and again, and two faults of ours showed. Then `208874e`, which was to be that release: every kind of trial of `replace` and of `split`, the same servers started again without Cleave, `try.sh`, and an hour of new versions |
| `49-almost-0.2.1-twelve-runners.log` | 30 December 2026, 11:15 to 13:14 | twelve runners of GitHub's at once, with Virtax 0.1.27 | `208874e`: 100 minutes on each. Three of them showed two faults more |
| `50-almost-0.2.1-two-servers.log` | 30 December 2026, 11:15 to 19:06 | the two servers at AWS | the same commit: the original's server loses its power 95 times. At the end the faults of the forty-ninth file are looked for, and one more is found. From the line that says so on it is `0a282cd`, in which all of that is mended: the server loses its power 93 times more, 30 of them before anybody is safe. Then one trial is with `9a4c7d0`, and the last ones with `6f8adef`, which was to be the release then: 66 times more, 15 of them early, and [a fault that none of the others had shown](diary.md) |
| `51-almost-0.2.1.log` | 30 December 2026, 14:40 to 15:54 | two workers and an ingress node on a runner of GitHub's, with Virtax 0.1.27 | `0a282cd`, which was to be the release then: every kind of trial of `replace`, `try.sh`, and the same servers started again without Cleave |
| `52-almost-0.2.1-twelve-runners.log` | 30 December 2026, 14:33 to 16:58 | twelve runners of GitHub's at once, with Virtax 0.1.27 | the same commit: 100 minutes on each. Nobody lost anything, and yet they showed [one thing more](diary.md) |
| `53-almost-0.2.1-without-one-rule.log` | 30 December 2026, 15:06 to 16:53, and 17:28 to 18:16 | six runners of GitHub's at once, and then seven, with Virtax 0.1.27 | the same commit, for 40 minutes on each. On five of them one of Cleave's rules is taken out of the program first (`lab/without.sh`), to see what it is good for. The seven are the same with `6f8adef`, and six of them without a rule |
| `54-almost-0.2.1.log` | 30 December 2026, 18:50 to 19:02, 19:34 to 19:59, and 20:09 to 21:05 | two workers and an ingress node on a runner of GitHub's, in two new labs, with Virtax 0.1.27 | `579f103`, which was to be release 0.2.1: every kind of trial of `replace` and of `split`, and `try.sh`. The same servers started again without Cleave are from the hour before, with the commit before that: no Cleave runs in them |
| `55-almost-0.2.1-twelve-runners.log` | 30 December 2026, 19:25 to 21:16 | twelve runners of GitHub's at once | the same program: 100 minutes on each. Two of them showed [the last two faults](diary.md) |
| `56-almost-0.2.1-two-servers.log` | 30 December 2026, 19:18 to 21:39 | the two servers at AWS | the same program: Cleave is killed at each of its steps, then a server that works first, and then the original's server loses its power 53 times once nobody needs it any more, and 30 times before that |
| `57-without-one-rule.log` | 30 December 2026, 20:56 to 22:00 | eight runners of GitHub's at once | the same program, for 40 minutes on each, and on seven of them without one of its rules |
| `58-release-0.2.1.log` | 30 December 2026, 21:49 to 23:42, and 23:46 to 31 December, 00:03 | twelve runners of GitHub's at once, each with two workers, an ingress node and Virtax 0.1.27 | **what was to be release 0.2.1**, `5a4e00a`, with these two faults mended. There never was one of that number, for now a machine can be replaced again while older copies are there: every kind of trial of `replace` and of `split`, the same servers started again without Cleave, and `try.sh` (`lab/short.sh`). Three of these stopped to look too early (`dies-started`, `twice-1` and `sick-1`), and from the line that says so on they are there once more, with the others of their runners. `58-replace.tsv` is what everybody got in `model-1` and when, for the picture in the README |
| `59-release-0.2.1-twelve-runners.log` | 30 December 2026, 21:43 to 23:47 | twelve runners of GitHub's at once | the same program: 100 minutes on each. On three of them the server works first and connects to the database only then, on four Cleave is killed at each of its steps in turn, and on two others the server begins something with the database all the time |
| `60-release-0.2.1-two-servers.log` | 30 December 2026, 21:39 to 22:31 | the two servers at AWS | the same program: what has shown the two faults, once more, and then the original's server loses its power 14 times |
| `61-what-else.log` | 31 December 2026, 00:21 to 01:09 | a runner of GitHub's, with Virtax 0.1.27 | the same program beside [what else one can do](../replace.md#beside-a-load-balancer): a load balancer and a second machine, or a live move |
| `62-virtax-0.1.28.log` | 31 December 2026, 00:24 to 01:24 | twelve runners of GitHub's at once, with **Virtax 0.1.28** | the same program, and every short trial that is in file 58 |
| `63-early-power-loss.log` | 31 December 2026, 01:09 to 02:11 | twelve runners of GitHub's at once, with Virtax 0.1.27 | the same program: the original's worker is ended at any moment of the command, 992 times in all, until nobody needs it any more |
| `64-without-two-rules-more.log` | 31 December 2026, 00:35 to 02:35 | two runners of GitHub's at once, with Virtax 0.1.27 | the same program without two rules that the trials of file 57 did not know yet: a copy that is born silent, and ports that are kept free |
| `65-silent-copies-0.1.28.log` | 31 December 2026, 00:50 to 02:34 | three runners of GitHub's at once, with Virtax 0.1.28 and our [change to it](../../patches/README.md) | the same program, and Virtax's own tests of what the change touches |
| `66-before-0.2.2-bad-network.log` | 31 December 2026, 05:21 to 06:28, 07:15 to 08:26, and 09:13 to 10:46 | twelve runners of GitHub's at once, then eight, then twice twelve again, with Virtax 0.1.28 | `ecfb3e4`, with which a machine can be replaced again while older copies are there, for the first time on a [bad network](../replace.md#on-a-bad-network), and from the lines that say so on `4bd5d8d`, `b0b991d` and `7fc1463`. Five faults of ours showed, with which somebody was cut off, [and one of the script's](diary.md) |
| `67-release-0.2.6.log` | 2 January 2027, 09:47 to 10:51 | fourteen runners of GitHub's at once, each with two workers, an ingress node and **Virtax 0.1.30** | **release 0.2.6**, `38c39d0`: every kind of trial of `replace` and of `split`, a server whose copy has written files that are kept (`lab/kept.sh`), the same servers started again without Cleave, three new versions one after the other, bigger machines, what else one can do, and `try.sh` (`lab/short.sh`). `67-replace.tsv` is what everybody got in `model-3` and when, and `67-restart.tsv` the same without Cleave, for the picture in the README. The same with release 0.2.5 is [in the tag `v0.2.6`](https://github.com/VuBui6667/cleave/tree/v0.2.6/docs/trials), with these numbers, and so are files 68 to 71, 74 and 75 |
| `68-release-0.2.6-twelve-runners.log` | 2 January 2027, 10:44 to 11:54, and 11:33 to 12:41 | six runners of GitHub's at once, and then six more | the same program: an hour on each. On nine of them up to two older copies are there when the next version comes |
| `69-release-0.2.6-bad-network.log` | 2 January 2027, 11:33 to 13:08 | twelve runners of GitHub's at once | the same program: 40 minutes on each, on a bad network |
| `70-release-0.2.6-early-power-loss.log` | 2 January 2027, 12:21 to 13:28 | the same | the same program: the original's worker is ended at any moment of the command, 1,089 times in all, until nobody needs it any more |
| `71-release-0.2.6-power-loss.log` | 2 January 2027, 10:44 to 11:31 | four runners of GitHub's at once | the same program: the original's worker is ended once nobody needs it any more, 170 times in all, on two of the runners with older copies there |
| `72-virtax-0.1.28.log` | 31 December 2026, 19:31 | a runner of GitHub's, with Virtax 0.1.28 | no program of ours: how long Virtax takes for a copy on another worker, [with and without a point that is kept there](../found.md) |
| `73-before-0.2.2-twelve-runners.log` | 31 December 2026, 13:41 to 14:14, 18:43 to 20:31, and 22:39 to 23:50, and 1 January 2027, 01:05 to 02:46 | nine runners of GitHub's at once, and then three times twelve | `e849980` for 25 minutes on each, `19c2e87` for 100, `780a846` until we ended it, and `944db30` for an hour. Six of them went wrong, [by four faults of ours](diary.md). After `LOST in round 91` stands everything that there was to see on that runner when it happened the last time. With these mended the same was right twice, with release 0.2.2 and in file 68 |
| `74-release-0.2.6-silent-network.log` | 2 January 2027, 12:41 to 13:45 and 13:08 to 14:09 | twice four runners of GitHub's at once | the same program: half an hour on each on a network that is [silent for up to twenty seconds at a time](../replace.md#on-a-network-that-is-silent-for-long), and then 40 minutes without Cleave. 23 clients were lost with Cleave, 18 of them at one moment, and three without |
| `75-release-0.2.6-above-2-gib.log` | 2 January 2027, 09:09 to 10:38 | six runners of GitHub's at once | the same program: new versions again and again for 45 minutes, for a machine of 2.5 GiB, [whose copy is made beside the original and moves](../replace.md#bigger-machines-and-more-clients) |
| `76-silent-copies-0.1.30.log` | 1 January 2027, 18:47 to 19:56 | three runners of GitHub's at once, with Virtax 0.1.30 and our [change to it](../../patches/README.md) | the program of release 0.2.3, and Virtax's own tests of what the change touches |
| `77-release-0.2.4-two-servers.log` | 1 January 2027, 18:51 to 21:57 | two servers at AWS, `m8i.large`, in two racks, with Virtax 0.1.30 | release 0.2.4: [the original's server loses its power](../replace.md#the-originals-server-loses-its-power) once nobody needs it any more, in eight trials, and at any moment before that in one. And new versions again and again for 40 minutes. The first of the eight has no end: there was no more room in the pool |
| `78-what-a-packet-costs.log` | 1 January 2027, 22:01 to 22:13 | the same two servers | release 0.2.4: [what a packet costs](../replace.md#what-a-packet-costs) that passes Cleave, twice. This is no trial of `replace` |
| `79-a-load-balancer.log` | 2 January 2027, 13:24 to 13:52, and before that 04:59 to 05:35, 02:25 to 03:35, 03:24 to 03:50, and 07:25 to 07:47 | eight runners of GitHub's at once, each with two workers, an ingress node and Virtax 0.1.30, and before that four, four, one, and three | release 0.2.6: [a load balancer gets a new version](../replace.md#the-balancer-itself), with up to 10,000 clients, and the same without Cleave. From the line that says so on it is the program of release 0.2.5. In the third and the fourth part some of them ask as fast as they can, and 5,000 of these are too many for a runner |
| `80-release-0.2.6-two-ingress-nodes.log` | 2 January 2027, 09:04 to 10:00, 08:24 to 08:55, 08:15 to 08:43, and 07:54 to 08:13 | six runners of GitHub's at once, each with two workers, two ingress nodes and Virtax 0.1.30, and before that three, three, and two | the program of release 0.2.6: [new versions again and again with two ingress nodes](../replace.md#with-two-ingress-nodes). In the third part nothing is replaced. In the fourth it is almost the program of release 0.2.5. In both of these clients of two addresses could come by the same port, and some were lost |
| `81-release-0.2.6-a-load-balancer-again.log` | 2 January 2027, 08:53 to 09:49 | six runners of GitHub's at once, each with two workers, an ingress node and Virtax 0.1.30 | the same program: new versions again and again for 45 minutes, [for a load balancer](../replace.md#the-balancer-itself) |
| `82-release-0.2.6-a-newer-virtax.log` | 2 January 2027, 11:06 to 11:35 | seven runners of GitHub's, each with two workers and an ingress node, which begin with Virtax 0.1.25 and get 0.1.30 | the same program: [the machine gets the kernel that came with a newer Virtax](../replace.md#a-newer-virtax-and-the-kernel-that-comes-with-it). In the last one it is started again without Cleave |

Between `6d5da0d` and that commit one thing has changed in what the program does: the original of an `off` trusts the
page that counts only if it is of the version that we know. The trials of file 5 from 10:13 on ran with that. All else
that has changed is what the program says. All of it ran on runners of GitHub Actions, which
[lab/README.md](../../lab/README.md) describes. In files 1, 2 and 4 lines are cut at 300 characters.

## All of them, in one table

Until release 0.1.6 there were 1,114 trials on Virtax 0.1.19 and 0.1.21 to 0.1.25, with clients who were busy all the
while. Most were in labs on GitHub's runners: two processors, nested KVM, and either one server with everything on it or
two workers, which share one computer there. Others were on two servers at AWS, on different hardware. At the end of
each trial what the clients had got was compared byte for byte, and the money was counted. This directory has the log of
every one, and says which version of Cleave it was: 52 are with release 0.1.3, 53 with that of release 0.1.4, 25 with
that of release 0.1.5 and 64 with that of release 0.1.6, which were built from the same sources but for their numbers.
**All of the last 64 were right, and the 60 before them.** `lab/count.py` counts.

| | Virtax | Trials | Right | Held, or away | The others |
| --- | --- | --- | --- | --- | --- |
| `split` | 0.1.21 to 0.1.25 | 488 | 455 | 0.6 s as a rule, 4.8 s at most | In five connections were lost, by two faults that are mended. In seven the client's machine had no room for more connections, and in one our own server let too few new clients wait at its door. In 18 nothing was divided, the script was wrong, we ended it, or it was to be shown what goes wrong without `--together`. In two the ingress node of the lab was not as one is on a host |
| `replace` | 0.1.23 to 0.1.25 | 205 | 182 | 0.5 s as a rule, 1.3 s at most | Twelve by the script and some of the servers, and eleven by faults that are mended. Nobody lost a connection in them |
| `off`, a database and its app | 0.1.19 | 133 | 119 | 1.1 s as a rule, 1.6 s at most | Two by a fault that is mended, nine by the script, and three had no room for the copy |
| `off`, live video | 0.1.19 | 25 | 19 | 1.2 s as a rule, 2.3 s at most | Two by faults that are mended, two by the script, and in two the lab was too slow, and a viewer missed some pictures |
| `lift` | 0.1.19 | 121 | 121 | 0.8 s as a rule, 1.5 s at most | |
| `lift`, a whole `pg_dump -j` | 0.1.19 | 26 | 24 | 1.4 s as a rule, 1.8 s at most | Twice the dump was faster than Cleave, and ended with an error, as it does without |
| `off` and `lift` | 0.1.21 to 0.1.25 | 116 | 116 | 0.3 to 0.7 s between the two servers | |

In 286 of those that were right the command or its second process was killed, at every step there is, and in 32 of these
both. The connection or the service always ended up in one place, and of what Cleave makes in a cluster for a hand-over
nothing was left. 59 trials were with [our change](../../patches/README.md) to Virtax, and all others with Virtax as it
is.

Since then there were 352 more, all with Virtax 0.1.25 on GitHub's runners:

| | Trials | Right | The others |
| --- | --- | --- | --- |
| `replace`, with what was to be release 0.2.0 (files 46 and 47) | 33 | 33 | |
| the same for a long time, 21 hours in all | 13 | 13 | |
| `split`, with the same | 15 | 15 | |
| `replace`, before that (files 39 to 45) | 173 | 169 | By the script. In none of them anybody lost anything |
| the same for a long time | 92 | 63 | One by the script, and 28 by faults of ours that are mended. Eighteen of these were there to show a fault, with the program as it was before the mend |
| `split`, while that was made | 26 | 26 | |

And 288 with Virtax 0.1.27, on GitHub's runners and between two servers at AWS:

| | Trials | Right | The others |
| --- | --- | --- | --- |
| `replace`, with release 0.2.1 (file 58) | 50 | 47 | Three by the script, which had stopped to look too early. They were done once more |
| the same for a long time, 21 hours in all (files 59 and 60) | 15 | 15 | |
| `split`, with release 0.2.1 | 15 | 15 | |
| `replace`, while that was made (files 48 to 56) | 102 | 97 | Five by the script. They were done once more, with more time |
| the same for a long time | 76 | 56 | Nine by faults of ours that are mended, eight by the script or because they lost what has to be lost, and three we ended |
| `split`, while that was made | 30 | 30 | |

With Virtax 0.1.28 there were 48, 33 of `replace` and 15 of `split`, and all of them were right (file 62). So were three
more of `replace` with 0.1.27, beside a load balancer (file 61).

With our change to Virtax 0.1.28 there were eight more of `replace`, one of `split`, and two for an hour each, and all
of them were right too (file 65). With the one to 0.1.30 there were as many, and they were right as well (file 76).

And with what became release 0.2.2, on Virtax 0.1.28 as it is released. Its own logs had the numbers that those of
release 0.2.5 have now, and are in the tag `v0.2.2`:

| | Trials | Right | The others |
| --- | --- | --- | --- |
| `replace`, with release 0.2.2 | 53 | 52 | In one the third new version was refused, and nothing changed: what had started again had a connection with the database by the same port as a copy from before. All that this runner does was done once more |
| the same for a long time | 16 | 16 | |
| the same for a long time, on a bad network | 12 | 12 | |
| `split`, with the same | 17 | 17 | |
| `replace` for a long time, while that was made (file 73) | 45 | 28 | Six by four faults of ours that are mended. Eleven we ended after an hour, when the twelfth had shown the third of these, and nobody had lost anything in them |
| `replace` for a long time, on a bad network, while that was made (file 66) | 44 | 22 | Twenty by faults of ours that are mended, or by one of the script's. In two the new version did not come up |

Between these the short ones were done once more, and all of them were right. Three times runners wrote down every
segment on the bad network, to find the last two of these faults, and we ended them as soon as they had. Neither of
these is counted, and their logs are not here.

With what was to be release 0.2.3, on Virtax 0.1.30. The logs are [in commit
`3aa2982`](https://github.com/VuBui6667/cleave/tree/3aa2982/docs/trials), with these numbers:

| | Trials | Right | The others |
| --- | --- | --- | --- |
| `replace` (file 67) | 52 | 52 | |
| the same for a long time (files 68 and 71) | 16 | 16 | |
| the same for a long time, on a bad network (file 69) | 12 | 12 | |
| the same for half an hour, on a network that is silent for long (file 74) | 4 | 1 | In three somebody lost his connection, two or three each. Without Cleave that was so in two of four |
| `split` | 17 | 17 | |

With release 0.2.4, on Virtax 0.1.30. The logs are [in commit
`21c3cf2`](https://github.com/VuBui6667/cleave/tree/21c3cf2/docs/trials), with these numbers:

| | Trials | Right | The others |
| --- | --- | --- | --- |
| `replace` (file 67) | 56 | 55 | In one the third new version was refused, and nothing changed, as once with release 0.2.2. All that this runner does was done once more |
| the same for a long time (files 68 and 71) | 16 | 16 | |
| the same for a long time, with a machine of 2.5 GiB (file 75) | 12 | 12 | |
| the same for a long time, on a bad network (file 69) | 12 | 12 | |
| the same for a long time, between two servers at AWS (file 77) | 9 | 8 | In one Virtax's pool had no more room after 14 new versions. Nobody lost anything, and we ended it |
| the same for half an hour, on a network that is silent for long (file 74) | 4 | 2 | In two somebody lost his connection, one and two. Without Cleave that was so in one of four |
| `split` | 17 | 17 | |

With release 0.2.5, on Virtax 0.1.30. All but file 79 are [in the tag
`v0.2.6`](https://github.com/VuBui6667/cleave/tree/v0.2.6/docs/trials), with these numbers, for here they are with
release 0.2.6:

| | Trials | Right | The others |
| --- | --- | --- | --- |
| `replace` (file 67) | 56 | 55 | In one Cleave was to be killed at a step, and the script missed it, so nobody was. All that this runner does was done once more |
| the same for a load balancer, and for 5,000 clients who ask at a pace (file 79) | 42 | 33 | In five of them 5,000 clients asked as fast as they could, and some hundreds got next to nothing any more at the end. It was so without Cleave, too, with fewer of them. In four there were 10,000 clients, who are too many for a runner, with Cleave and without |
| the same for a long time (files 68 and 71) | 16 | 16 | |
| the same for a long time, with a machine of 2.5 GiB (file 75) | 12 | 12 | |
| the same for a long time, on a bad network (file 69) | 12 | 12 | |
| the same for half an hour, on a network that is silent for long (file 74) | 4 | 0 | In all four somebody lost his connection, one to three each. Without Cleave that was so in one of four |
| `split` | 17 | 17 | |

And with release 0.2.6, on Virtax 0.1.30:

| | Trials | Right | The others |
| --- | --- | --- | --- |
| `replace` (file 67) | 52 | 52 | |
| the same for a load balancer, and for 5,000 clients who ask at a pace (file 79) | 28 | 25 | In three there were 10,000 clients, who are too many for a runner. It was so in two of three without Cleave, too |
| the same once Virtax itself has got a newer release (file 82) | 6 | 6 | |
| the same for a long time (files 68 and 71) | 16 | 16 | |
| the same for a long time, with a machine of 2.5 GiB (file 75) | 6 | 6 | |
| the same for a long time, on a bad network (file 69) | 12 | 12 | |
| the same for half an hour, on a network that is silent for long (file 74) | 4 | 0 | In all four somebody lost his connection: one each in three, and twenty in the fourth, [18 of these at one moment](../replace.md#on-a-network-that-is-silent-for-long). Without Cleave that was so in three of four |
| the same for a long time, with two ingress nodes (file 80) | 9 | 9 | |
| the same for a long time, for a load balancer (file 81) | 6 | 5 | In one everything of Cleave was killed while all were held, and [the balancer took its servers for dead for 3 s](../replace.md#the-balancer-itself) |
| `split` | 17 | 17 | |

While 0.2.3 was made all the short ones were done twice, the second time on Virtax 0.1.30, and were right. Once more,
with a program that keeps what a copy has written, three were not: it took the bytecode that Python writes for something
of the server's, and kept the copy. And before that some runners tried the silent network, with Cleave and without, and
wrote down every segment, to see what loses somebody there. The logs of these are not here.

Not counted are those that end the original's worker while somebody still needs it (`DIES=early`), those in which the
same servers were started again without Cleave, those with a load balancer or a live move in its place, and those in
which one of Cleave's rules had been taken out of it.

**And three servers for an hour each**, between two servers at AWS. Clients come, stay for a while and leave. The
machine divides, the copy goes to the other server and ends when its clients have left, and then it divides again. In
every fifth round the command is killed, at another step each time. After each round nothing of it was left.

| Server | At a time | In all | What they got | Rounds | Went on with a copy | Held for | Longest wait |
| --- | --- | --- | --- | --- | --- | --- | --- |
| nginx | 60 | 6,105 | 47,125 files, each with the right checksum | 60 | 1,590 | 0.4 s | 0.9 s |
| llama.cpp server | 24 | 4,700 | 4,700 answers, no word missing | 147 | 1,536 | 0.4 to 0.7 s | 2.6 s |
| ours, which adds up numbers | 200 | 22,399 | 215 million sums, each of them right | 50 | 4,280 | 0.5 to 0.8 s | 1.3 s |

Nobody lost a connection in any of them. The language model gave 78 answers a minute, against 61 when nothing divides,
and then nobody waits longer than 0.6 s. The first two are with release 0.1.3 on Virtax 0.1.23
([log](26-virtax-0.1.23.log)), the third is with an earlier one on 0.1.22 ([log](23-virtax-0.1.22.log)).

**Segments that nobody has sent.** A review of the program found that a stray TCP segment with a client's address and
port could cost him his connection. On Virtax 0.1.23 we sent seven of these for each of 200 clients, once their machine
had divided. With release 0.1.2 155 and 181 of them lost their connection, and since 0.1.3 nobody does, in four trials.
Four smaller faults that the review showed are mended too, and only the tests below show these
([docs/split.md](../split.md#after-the-trials)).
