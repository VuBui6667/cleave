# `cleave split`, tried

On Virtax 0.1.21, between two servers at AWS and on GitHub's runners ([lab/README.md](../lab/README.md)). `lab/split.sh`
makes a machine for each trial, with 1 processor and 512 MB to 2 GB of memory. In it is a server out of its usual image,
and its clients are in a machine beside it. The logs are in [trials](trials).

## What a trial is

So many clients are busy with one server. After twelve seconds `cleave split` divides its machine, and every second one
of them goes on with the copy. A trial passes if

- every client gets to the end of what it asked for, on the connection that it began with;
- what it has got is right: files by their checksum, answers of a language model by their end and their length, sums by
  counting again, a terminal by the number of its lines;
- those who come later are served as well;
- after `cleave drain` nothing is left: no machine, disk, point, network, journal, or file in the machine.

## What came out, between two servers

Two servers at AWS, `m8i.large`: two threads of one core and 8 GB each, on different hardware, 0.4 ms from each other,
with Virtax in nested KVM. `lab/servers.sh` has installed them. In all of these trials the copy went to the other
server, and all were right, from the first to the last ([log](trials/20-two-servers.log)):

| Server | Trials | Went on with the copy | Held for | Longest wait | For each, before and after |
| --- | --- | --- | --- | --- | --- |
| llama.cpp server | 4 | 16 of 32 | 453 to 514 ms | 1.9 to 2.4 s | 6.9 and 9.9 a second |
| the same, with `--together` | 3 | 6 of 12 | 481 to 535 ms | 1.4 to 1.9 s | 12.5 and 15.1 a second |
| Ollama | 2 | 4 of 8 | 542 to 551 ms | 1.9 to 2.0 s | 16.9 and 18.0 a second |
| OpenSSH | 4 | 4 of 8 | 767 to 1075 ms | 1.5 s | 1.6 and 3.2 a second |
| Jupyter | 3 | 1 of 4 | 1080 to 1151 ms | 5.3 to 6.5 s | 1.3 and 3.1 a second |
| nginx | 3 | 6 of 12 | 353 to 380 ms | 0.4 to 0.5 s | 4.9 and 4.9 MB a second |
| Apache httpd | 2 | 6 of 12 | 423 ms | 0.5 to 0.6 s | 4.9 and 4.9 MB a second |
| Tomcat | 2 | 6 of 12 | 353 to 385 ms | 0.5 s | 4.9 and 4.9 MB a second |
| Caddy | 3 | 4 of 8 | 518 to 638 ms | 0.9 to 1.1 s | 5.6 and 5.3 MB a second |
| a small one of ours, which adds up numbers | 3 | 1,000 of 2,000 | 1013 to 1380 ms | 2.1 to 2.4 s |  |

The *longest wait* is that of the client who waited longest for the next piece, also of those who stayed. The servers
are the images that everybody gets, and `lab/split.sh` has the line that starts each of them. The downloads are held to
5 MB a second by their clients, so there is nothing to gain, and what one sees is that nothing is lost.

![Every word that each of the 32 clients got, before and after: 16 stay with the original, and 16 go on with the copy, which moves to the other server. After that the words come faster to all of them](split.png)

This is one of the four with llama.cpp. Each mark is a word that has come to somebody, and the red ones were said by the
copy, on the connection that the client had opened to the original. [A page](https://vubui6667.github.io/cleave/) plays
the same run, and so does [an earlier one](https://vubui6667.github.io/cleave/watch.html), with every answer as it came.

**Is anything faster then?** Yes: the copy has a processor of its own over there. We had the same 32 answers given
without `split`. From the command on, all that was still to come took 29 to 30 s without and 17 s with it: 1.74 to 1.76
times as fast, the hand-over included. Two is what one could hope for. The people at work over SSH, each of whom runs
something that takes a processor, got twice as much done.

**Many.** With 2,000 clients the connections were held for 1.0 to 1.8 s. The server is a program in Python on one
thread, which has to notice 1,000 connections that ended, in each half. In one such trial, on Virtax 0.1.22, we have
written down when each call of `vx` began and ended (`VX_TIMES`). Of 1165 ms the capture took 0.15 s and making the copy
0.1 s, and 0.1 s later it answered. To end the others' 1,000 connections in the copy took 0.7 s. With 100 connections,
held for 606 ms, that was 0.2 s, and the others were as long. Until the twenty-fifth log this server let only 64 wait at
its door, and whoever came to 2,000 busy ones had to wait for some seconds, also without Cleave
([more](trials/README.md#what-is-not-well-in-them)).

**For an hour.** `lab/long.sh` has one server, and clients who come, stay for a while and leave. Its machine divides,
the copy goes to the other worker and ends when its clients have left, and then it divides again. In every fifth round
the command is killed, at the next of twelve steps each time, seven of which are before the decision: then nobody goes
on with a copy. After each round nothing of it was left, on the workers or in the machine.

| | nginx | llama.cpp server | a small one of ours |
| --- | --- | --- | --- |
| Virtax | 0.1.23 ([log](trials/26-virtax-0.1.23.log)) | 0.1.23 (the same) | 0.1.22 ([log](trials/23-virtax-0.1.22.log)) |
| Clients at a time, and in all | 60, 6,105 | 24, 4,700 | 200, 22,399 |
| What they got | 47,125 files | 4,700 answers | 215,205,969 sums |
| How it was checked | SHA-256 of each | the server's own number of each piece | each of them added up again |
| Wrong, or lost a connection | nobody | nobody | nobody |
| Rounds, of these killed | 60, 12 | 147, 29 | 50, 10 |
| Went on with a copy | 1,590 | 1,536 | 4,280 |
| Held for | 378 to 434 ms | 441 to 702 ms | 541 to 847 ms |
| Longest wait | 0.85 s | 2.63 s | 1.32 s |

The files are fetched at 1 MB a second, one after the other on one connection. The language model gave 78 answers a
minute. The same clients had 61 a minute in ten minutes in which nothing divides, and nobody waited longer than 0.62 s
there: the machine that divides again and again answers more, and now and then it is silent for two seconds. It has to
be told not to keep old answers in memory (`--cache-ram 0`): without that it stood still after some minutes, also when
nothing divides ([more](trials/README.md#what-is-not-well-in-them)).

## Beside what one can do without it

The same 32 people ask the same model, on a machine with one processor. After 12 seconds, when each has about a third of
an answer of 250 pieces, something is done about it. A second later eight more come. Seconds are counted from the moment
at which it is done, *made again* is how many pieces somebody had already and had to wait for once more, and each number
is the middle one of three trials ([log](trials/26-virtax-0.1.23.log)). No two of three were further apart than 1.2 s.

| What is done | The 32 have their answers, on average | The last of them | Made again | Longest wait | The eight get |
| --- | --- | --- | --- | --- | --- |
| nothing | after 37.5 s | after 37.5 s | | 0.2 s | 6.2 pieces a second |
| `vx machine resize`, to two processors | 36.4 s | 36.4 s | | 0.2 s | 6.5 |
| the same, with a server that was started for two | 33.2 s | 33.3 s | | 0.2 s | 7.2 |
| `vx machine move`, to the other worker | 39.3 s | 39.4 s | | 1.3 s | 6.1 |
| a second server, for whoever comes next | 31.3 s | 31.3 s | | 0.2 s | 20.5 |
| the same, and 16 of the 32 hang up and ask it again | **24.9 s** | 32.2 s | 1,165 | 1.0 s | 8.1 |
| `cleave split --to` | 26.7 s | **28.2 s** | none | 1.9 s | 9.8 |

And the same after 30 seconds, with answers of 350 pieces, of which each has more than half by then:

| What is done | The 32 have their answers, on average | The last of them | Made again | Longest wait | The eight get |
| --- | --- | --- | --- | --- | --- |
| nothing | after 41.4 s | after 41.5 s | | 0.2 s | 6.9 pieces a second |
| a second server, and 16 of the 32 ask it again | 33.7 s | 48.1 s | 2,897 | 1.0 s | 7.5 |
| `cleave split --to` | **30.5 s** | **32.4 s** | none | 2.7 s | 10.4 |

- **To ask again costs what one had already.** Early on, and with a model as small as this one, that is little: on
  average they were done sooner than with `split`, because the other 16 have the server for themselves at once, while
  `split` needs four seconds until both halves compute. Later it is much, and the last of them waited longer than if
  nobody had done anything.
- **`split` has the longest silence of all**, about two seconds. Who cannot bear that should not use it.
- **A second server is the best there is for those who come next.** `split` sends them to one of two machines that both
  have 16 to serve.
- **Both ways with a second server need one that has loaded its model and stands ready.** Ours did, before the clock
  began. `split` needs none, only room for the copy.
- **`resize` could not show here what it can do.** The worker has one core with two threads, and the clients need some
  of it too. Where cores are free it is the first thing to try. The machine has to be made for it, with `--most-cpus`:
  one that is not cannot be grown, as our first trial found out.
- **`move` goes to a worker that is no bigger**, so nothing is gained. It is here for its pause.

## The same on one computer

Before that, and for most of the trials, both workers were on one of GitHub's runners: two threads of one core for
everything. The pause depends more on the computer than on anything else. Here are two such runners, a fast one and a
slow one:

| Server | Went on with the copy | Held for | Longest wait |
| --- | --- | --- | --- |
| llama.cpp server | 16 of 32 | 951 and 1575 ms | 2.3 and 3.7 s |
| Ollama | 3 of 8 | 1031 and 1180 ms | 2.7 and 3.2 s |
| OpenSSH | 4 of 8 | 709 and 1541 ms | 1.9 and 3.4 s |
| nginx | 6 of 12 | 347 and 600 ms | 0.4 and 1.1 s |
| Apache httpd | 6 of 12 | 626 and 707 ms | 0.7 and 1.0 s |
| Tomcat | 6 of 12 | 426 and 923 ms | 0.5 and 1.0 s |
| Caddy | 4 of 8 | 472 and 951 ms | 1.2 s |
| Jupyter | 1 of 4 | 2918 and 3665 ms | 4.7 and 9.3 s |
| a small one of ours | 1,000 of 2,000 | 877 and 3149 ms | 2.7 and 8.3 s |

There a second machine brings nothing, as there is no processor left for it. So in the trials with `SHARE=45` each
machine may use 45% of one thread, and the second machine brings another 45%. What was still to come of the 32 answers
was there 1.69 to 1.78 times as fast. For `far-ai-3` to `far-ai-7` and `far-ai-late` the log says 1.94 to 2.06, and that
is too good: on the second worker, which is a container, our limit did not take hold, and the copy had a whole thread.
Since `far-ai-9` each trial measures what its machines have used.

## Killed at every step

`SIGKILL` for the command, with 200 clients whose every answer is checked. The second process, which it had started for
this, puts things right. In none of the trials did anybody lose the connection, or get a wrong answer.

| Killed after | Who goes on |
| --- | --- |
| the journal was written, the first capture, the holding, the capture, the copy's start, the fence, the look into the copy | the original, with everybody |
| the decision, the end of the others in the original | each half with its own clients |
| with `--to`, before release 0.2.2: the decision, the valve's learning of the far way, the change to it, the move | each half with its own clients. The second process finishes what is missing. The copy may stay on this worker, and is reached all the same |
| with `--to`, since then: the decision, the copy's first word by its own address, the leading of those from outside | the same, and the copy is on the other worker from the beginning ([the tests](../tests/README.md), and [with `replace`](replace.md#killed-at-each-step)) |

## From outside, and when the copy does not run

Tried with the same server, whose every answer is checked.

| Trial | What is different | What came out |
| --- | --- | --- |
| `published-1` | the clients are on no network of Virtax, and come by a public port; the copy goes to the other worker | nobody noticed more than a pause of 1.0 s |
| `published-2` | the same on one worker, and the server may not send mail to the outside | the same, 1.0 s, and the copy has the same rule |
| `paused-1` | the copy is paused for five seconds | its clients wait that long, and go on. Whoever came meanwhile was served by the original |
| `stopped-1`, `stopped-2` | the copy is stopped; in the second one the clients come by a public port | those whom it had hear at once that their connection is over, and nobody else does |

## From outside, without the original

With `--edge` whoever comes by a public port gets to the copy without the original and its worker
([how](design.md#who-comes-from-outside-needs-the-original-no-more)). What the trials ask, with clients whose every
answer is checked:

- does everybody go on when the machine divides, and are those who come later served by both;
- with `THEN=off`: the original is stopped, and everything that Cleave has on its worker is taken away, as if that had
  started again. Do the copy's clients go on, do others get in, and does `cleave settle` find the split again;
- killed at each step: does somebody finish it;
- is anything left, at the ingress node as well.

On Virtax 0.1.23, with two workers and an ingress node on a runner of GitHub's, the copy on the other worker
([log](trials/29-direct.log)). In all but the last everybody whom the copy had went on, on the connection that he began
with:

| What happens after the division | Trials | Clients | Went on with the copy | Longest wait of theirs | Whoever came later |
| --- | --- | --- | --- | --- | --- |
| nothing | 16 | 40 | 20 | 0.9 s | is served by either |
| the same | 1 | 200 | 100 | 1.0 s | the same |
| **the original is stopped, and all of Cleave on its worker taken away** | 8 | 40 | 20 | 0.9 s | is connected within 1.1 s |
| the same | 4 | 200 | 100 | 1.1 s | the same, 60 at once |
| the ingress node starts again | 4 | 40 | 20 | 13.5 s | |
| the copy moves to the original's worker and back | 1 | 40 | 20 | 0.9 s | is served by either |
| for each connection come seven segments that nobody has sent | 6 | 40 | 20 | 0.9 s | the same |
| the same | 1 | 200 | 100 | 1.0 s | the same |
| the command was killed, at `given`, `moved`, `doors` and `direct` | 12 | 24 | 12 | 0.9 s | the same |
| the copy is stopped | 1 | 40 | 20 | | its 20 hear that it is over, and nobody else |

They were held for 0.4 to 0.6 s. That second for whoever comes later is TCP's own: half of them ask the original first,
which is not there, and ask again. In the first two trials with the original stopped each waited until the one before
him was connected, and so the last of twenty for ten seconds; from the third on they come at once.

**When the ingress node starts again** nobody gets anything until it is there. Without Cleave that was 6.6 and 13.4 s in
this lab, and with it 13.0 to 13.5 s. It does not know then who is the copy's, and is told 29 s after its start. Until
then they go by the original's worker. Our first two trials of this lost everybody, and so did one without Cleave: this
lab's ingress node is a container, which has its network before Virtax has seen to it that nothing is answered for
machines, as it does on a host when that starts. Since then nobody hears what it says before
([log](trials/28-direct.log)).

Five things were found by the tests before that, which play an ingress node in namespaces:

- **The copy counted the original's clients as its own.** After the division its kernel still waits for a few seconds
  for the end of those who stayed at home. That did no harm as long as the valve knew who is whose. Once the original's
  worker has forgotten everything only the copy is asked, and it named six too many.
- **`drain` said something to the ingress node, and so did the one who stays with the split.** Whichever was slower had
  the last word, and could put back what the other one had just taken away. Now only one of them speaks.
- **A stray segment took somebody from the original.** It seems to begin a connection, by the address and port of one
  who is connected, and half of these come to the copy. That then named him among those whom it has, and he was led
  there with all that he said. Now whoever only begins is not named. Nor does the original's worker name him, by whom
  such a segment comes as long as the ingress node knows nothing: that was the same once more, and has been found later.
- **When the ingress node forgot everything, connections broke off.** The copy goes on speaking, and its clients hear it
  by the port that nobody was told of. A client's kernel answers that it knows no such connection, and the copy took
  that for the end of the one that it has. Now such an answer counts only if it has come by our program there.
- **An original that runs does not serve yet.** Once it had been started again it got its part of the new ones, and
  refused them until its server was there.

One test still failed about once in 600 runs, and for that we had blamed the wrong thing. So we made it worse: 48
clients of the original's, 40 stray segments for each of them, and a record of what goes by. Now 84 of 360 runs failed,
and the record showed two causes:

- **The number of a stray segment was nearly the client's own.** What he said next looked as if he went on from there.
  It went to the copy, and the copy broke his connection off. For one stray segment that is a chance of 1 in 65,536, and
  it happened to six clients. Now he must have heard the number with which the copy has answered as well.
- **Whoever was waiting for the original went on waiting.** As long as somebody seemed to have begun, what the original
  said to him was dropped, and if he had nothing to say himself nobody found out. Now it gets through, unless it might
  be the answer to somebody who begins.

## Servers that remember

Some servers know their clients from one connection to the next. `llama-server` keeps what it has read of a talk in one
of its slots, and the next question, on a new connection, is answered at once if it gets there. When it divides, each
half has all the talks up to then, and from then on only its own.

In this trial two people in each of six machines ask, get an answer, and ask again about it, on a new connection each
time. The server says how many words it had to read anew.

| | Knew the talk | Had to read it again |
| --- | --- | --- |
| `--together` | 12 of 12 | none |
| without | 3 of 12 | 9 |

Those nine got their answers too, only later. For a server that does not have the talk anywhere else it would be an
error.

## Somebody gets a machine of his own

Four people compute in notebooks on one Jupyter server, on one processor, each in a Python process of his own, and in
the middle of a cell. One of them is to have the other worker's processor for himself:

```
cleave split box --port 8888 --peer ADDRESS --apart --to worker-1 --first 'END THE OTHER NOTEBOOKS' --then 'END THIS ONE'
```

His cell went on where it was, with all its variables, at 5.2 steps a second instead of 1.4, and that of the three
others at 1.8. The connection was held for 3.7 s here, as the copy first ends three processes that together use most of
the memory, and somebody waited for 9.3 s. In the log the two commands are written out.

## When there is less to do again

At night one server is enough. By the far way it does not matter where the copy is, so it can come home as it left,
live, with everybody who is connected to it:

```
vx machine move COPY --to worker-0
cleave drain 1
```

After the first line the other server is free. The second sends nobody new to the copy, and removes it when the last one
there has hung up.

Tried three times with 200 clients whose every answer is checked, and 60 who came later (`THEN=home`,
[log](trials/23-virtax-0.1.22.log)): the copy came home, left once more, and came home again. Each of these moves took
0.3 to 0.5 s from the command on. All stayed connected, all answers were right, and nobody waited longer than 0.9 s, the
hand-over itself included.

That is not two machines becoming one. The two halves have gone their own ways since they parted, and nobody can say
what one memory would have to be made of both. So the copy goes as its clients go. Whoever stays connected for hours
keeps it there for as long, on the first server now, with all of its memory. `--within 60` hangs up for them after a
minute.

## On the way

What only a real Virtax showed, or tests that came from what it showed. [The log's own page](trials/README.md) has every
trial that went wrong.

- **A pause of 1.5 s was one of 3 s for the client.** TCP asks again after longer and longer intervals, and nobody told
  it that the pause was over. Now the valve [answers in the other end's name](design.md#the-valve) that nobody can be
  reached, and Linux goes on asking four or five times a second. (Not those who come by a published port of the
  worker's: to them this answer does not get.)
- **The copy moved while it was waking.** A copy reads its memory from the disk when it needs it, and the live move
  reads all of it. Both at once took 6 to 7 s for a language model. Then the copy moved only once it had said something
  new to everybody whom it was given. Since release 0.2.2 it is made where it is to be, and does not move at all.
- **What the copy's card needs was in a file system** that only the command inside the machine saw. When the command had
  ended and the card was looked for there, nothing was found, and the copy was not reached any more: `far-sums-2`,
  `far-ai-2` and `far-ssh-1`. Now it is on the card itself.
- **Whoever only waits was not found by the far way.** Through whom a client is reached was learned from what he says.
  Somebody who has asked long ago, and says nothing until the answer is there, never got it. A test found that, and
  Virtax does not look at that address.
- **A client behind a narrower network got only short answers from the copy.** If a packet is too long for what comes
  next on its way, a router says so to whom it came from. That was the original, which knows nothing of this connection
  any more. The copy never heard it, and said the same thing over and over. None of our clients had such a network, and
  somebody who read the program pointed at it. We made one that takes 1300 bytes at most. Of 100 long answers each, the
  7 clients that the copy had got none, and the 5 of the original's got all; from the other worker it was the same. Now
  the valve [leads what a router says to whoever has the connection](design.md#split), and everybody gets everything:
  tried six times with 260 clients in such a network (`NARROW=1`), three of them with the copy on the other worker.
- **What runs in a machine that has too much to do waits as well.** The command's own program in the machine now goes
  first.

- **A copy that could reach nobody outside.** It begins with nothing allowed to the outside, so that nothing happens
  twice before it is decided. That was never opened again, and none of our trials asked for something out there. A
  review of the program found it, together with smaller things, such as a client who has gone without a word, for whom
  `drain` waited for ever. Most of them are mended, each with a test, and the others are among the
  [limits](design.md#limits).

## After the trials

A review of the program has found what no trial had shown, and the tests that we wrote for it have found one thing more.
All of it is mended in release 0.1.3, and in each case there is a test that fails with the program of 0.1.2:

- **A stray segment that begins a connection** took a client away from the copy, if it had his address and port. What he
  said next came to the original, which knew nothing of it, and he heard that his connection was over. TCP takes no
  notice of such a segment.
- **The same, the other way round**: it could take a client from the original as well, for new connections are shared
  out between the two, and the valve did not know that he was connected already.
- **A stray segment that breaks a connection off** counted, whatever its number was. The client went on, but if he then
  said nothing for a minute, or for three seconds while the copy was to end, the valve forgot him.
- **Ctrl-Z while connections were held** stopped the clock by which they go home as well.
- **`cleave drain` just when a `split` ended** could undo what the other one had written in the journal, and wait for
  ever.
- **A child of the server** that has the clients' connections too, and writes a file, was not asked what it writes.

How the valve tells a stray segment now: [design.md](design.md#the-valve). On Virtax we have tried that with
`THEN=stray`: 200 clients are connected, and for each of them come six segments that begin a connection and one that
breaks it off. With 0.1.2 155 and 181 of them lost their connection. With 0.1.3 nobody noticed anything, in all four, on
one worker and on two ([log](trials/25-virtax-0.1.23.log)).

## Not shown

- More than two servers, bigger ones, and servers that are further from each other than two in one data centre.
- One processor for each machine. A server with several threads is divided as well, but we have not measured it.
- Nothing here has a graphics card. What Virtax cannot copy, Cleave cannot divide.
- 2,000 connections are the most that we have tried on Virtax.
