# `cleave split`, tried

On Virtax 0.1.21, in the lab of [lab/README.md](../lab/README.md): GitHub runners with 2 processors, which are the two
threads of one core, and nested KVM. `lab/split.sh` makes a machine for each trial, with 1 processor and 512 MB to 2 GB
of memory. In it is a server out of its usual image, and its clients are in a machine beside it. The log is in
[trials](trials).

## What a trial is

So many clients are busy with one server. After twelve seconds `cleave split` divides its machine, and every second one
of them goes on with the copy. A trial passes if

- every client gets to the end of what it asked for, on the connection that it began with;
- what it has got is right: files by their checksum, answers of a language model by their end and their length, sums by
  counting again, a terminal by the number of its lines;
- those who come later are served as well;
- after `cleave drain` nothing is left: no machine, disk, point, network, journal, or file in the machine.

## What came out

| Trial | Server | Connected | Went on with the copy | Held for | Longest silence | The same before | For each, before and after |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `far-ai-10` | llama.cpp server | 32 | 16 | 1575 ms | 3.71 s | 0.45 s | 2.4 and 2.9 a second |
| `far-ollama-1` | Ollama | 8 | 3 | 1180 ms | 3.24 s | 0.14 s | 14.9 and 15.1 a second |
| `far-ssh-5` | OpenSSH | 8 | 4 | 1541 ms | 3.36 s | 1.23 s | 0.9 and 1.1 a second |
| `far-web-1` | nginx | 12 | 6 | 600 ms | 1.12 s | 0.07 s | 4.9 and 4.9 MB a second |
| `far-apache-2` | Apache httpd | 12 | 6 | 707 ms | 1.03 s | 0.07 s | 4.9 and 4.9 MB a second |
| `far-tomcat-2` | Tomcat | 12 | 6 | 923 ms | 1.03 s | 0.06 s | 4.9 and 4.8 MB a second |
| `far-tls-4` | Caddy | 8 | 4 | 951 ms | 1.15 s | 0.82 s | 5.5 and 5.3 MB a second |
| `book-5` | Jupyter | 4 | 1 | 3665 ms | 9.34 s | 0.76 s | 1.4 and 2.6 a second |
| `far-sums-2003` | a small one of ours | 2,000 | 1,000 | 3149 ms | 8.27 s | | |

The *longest silence* is that of the client who waited longest for the next piece, also of those who stayed, and *the
same before* is the longest one in the twelve seconds until the command. The copy went to the other worker in all of
these. The servers are the images that everybody gets, and `lab/split.sh` has the line that starts each of them.

The first four and Jupyter have more to do than one processor can. The downloads are held to 5 MB a second by their
clients, so there is nothing to gain, and what one sees is that nothing is lost.

**Is anything faster then?** With processors to spare it should be, and the lab has a single core with two threads. So
in the trials with `SHARE=45` each machine may use 45% of one thread, and the second machine brings another 45%. We had
the same 32 answers given with and without `split`. From the command on, all that was still to come took

| | Without | With `split` | |
| --- | --- | --- | --- |
| on one worker (`ai-6`) | 134.2 s | 75.6 s | 1.78 times as fast |
| to the other worker (`far-ai-10`) | 139.7 s | 78.4 s | 1.78 times as fast |

Two is what one could hope for, and the rest is the time of the hand-over. For `far-ai-3` to `far-ai-7` and
`far-ai-late` the log says 1.94 to 2.06, and that is too good: on the second worker, which is a container, our limit did
not take hold, and the copy had a whole thread. Since `far-ai-9` each trial measures what its machines have used.

**Many.** With 2,000 clients the connections were held for 3.1 s, and the longest silence was 8.3 s. The server is a
program in Python on one thread, which has to notice 1,000 connections that ended, in each half. The clients are on the
same core. We have not looked into which part takes how long.

**Again, with the program as it is now.** All of this once more, after the review that is told of below, on another
runner, which was faster (`18-virtax-0.1.21.log`):

| Trial | Server | Went on with the copy | Held for | Longest silence |
| --- | --- | --- | --- | --- |
| `ai-with` | llama.cpp server | 16 of 32 | 951 ms | 2.26 s |
| `ollama-1` | Ollama | 3 of 8 | 1031 ms | 2.72 s |
| `ssh-1` | OpenSSH | 4 of 8 | 709 ms | 1.85 s |
| `nginx-1` | nginx | 6 of 12 | 347 ms | 0.44 s |
| `apache-1` | Apache httpd | 6 of 12 | 626 ms | 0.71 s |
| `tomcat-1` | Tomcat | 6 of 12 | 426 ms | 0.48 s |
| `tls-1` | Caddy | 4 of 8 | 472 ms | 1.23 s |
| `book-1` | Jupyter | 1 of 4 | 2918 ms | 4.68 s |
| `many-1` | a small one of ours | 1,000 of 2,000 | 877 ms | 2.73 s |

What was still to come of the 32 answers took 49.4 s, and 83.3 s without `split`: 1.69 times as fast. So the pause
depends more on the computer than on anything else, and the README has the longer times.

## Killed at every step

`SIGKILL` for the command, with 200 clients whose every answer is checked. The second process, which it had started for
this, puts things right. In none of the trials did anybody lose the connection, or get a wrong answer.

| Killed after | Who goes on |
| --- | --- |
| the journal was written, the first capture, the holding, the capture, the copy's start, the fence, the look into the copy | the original, with everybody |
| the decision, the end of the others in the original | each half with its own clients |
| with `--to`: the decision, the valve's learning of the far way, the change to it, the move | each half with its own clients. The second process finishes what is missing. The copy may stay on this worker, and is reached all the same |

## From outside, and when the copy does not run

Tried with the same server, whose every answer is checked.

| Trial | What is different | What came out |
| --- | --- | --- |
| `published-1` | the clients are on no network of Virtax, and come by a public port; the copy goes to the other worker | nobody noticed more than a pause of 1.0 s |
| `published-2` | the same on one worker, and the server may not send mail to the outside | the same, 1.0 s, and the copy has the same rule |
| `paused-1` | the copy is paused for five seconds | its clients wait that long, and go on. Whoever came meanwhile was served by the original |
| `stopped-1`, `stopped-2` | the copy is stopped; in the second one the clients come by a public port | those whom it had hear at once that their connection is over, and nobody else does |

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

## On the way

What only a real Virtax showed, or tests that came from what it showed. [The log's own page](trials/README.md) has every
trial that went wrong.

- **A pause of 1.5 s was one of 3 s for the client.** TCP asks again after longer and longer intervals, and nobody told
  it that the pause was over. Now the valve [answers in the other end's name](design.md#lift) that nobody can be
  reached, and Linux goes on asking four or five times a second. (Not those who come by a published port of the
  worker's: to them this answer does not get.)
- **The copy moved while it was waking.** A copy reads its memory from the disk when it needs it, and the live move
  reads all of it. Both at once took 6 to 7 s for a language model. Now the copy moves once it has said something new to
  everybody whom it was given.
- **What the copy's card needs was in a file system** that only the command inside the machine saw. When the command had
  ended and the card was looked for there, nothing was found, and the copy was not reached any more: `far-sums-2`,
  `far-ai-2` and `far-ssh-1`. Now it is on the card itself.
- **Whoever only waits was not found by the far way.** Through whom a client is reached was learned from what he says.
  Somebody who has asked long ago, and says nothing until the answer is there, never got it. A test found that, and
  Virtax does not look at that address.
- **What runs in a machine that has too much to do waits as well.** The command's own program in the machine now goes
  first.

- **A copy that could reach nobody outside.** It begins with nothing allowed to the outside, so that nothing happens
  twice before it is decided. That was never opened again, and none of our trials asked for something out there. A
  review of the program found it, together with smaller things, such as a client who has gone without a word, for whom
  `drain` waited for ever. Most of them are mended, each with a test, and the others are among the
  [limits](design.md#limits).

## Not shown

- Both workers of this lab are on one computer, and the network between them is not a real one.
- One processor for each machine. A server with several threads is divided as well, but we have not measured it.
- Nothing here has a graphics card. What Virtax cannot copy, Cleave cannot divide.
- 2,000 connections are the most that we have tried on Virtax.
