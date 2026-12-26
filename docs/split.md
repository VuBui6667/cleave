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

@@TABLE@@

The *longest silence* is that of the client who waited longest for the next piece, also of those who stayed. Without
Cleave it is @@BEFORE@@ s with the language model on such a machine.

**Is anything faster then?** On a machine with processors to spare it should be, and one core has none. So for these
trials `SHARE=45` gives each machine 45% of one thread, and the second machine brings its own 45%. We ran the same 32
answers twice, with and without `split`. From the moment of the command on, the rest of them took 75.6 s with it and
134.2 s without: 1.78 times as fast. Two is what one could hope for. The rest is the time of the hand-over, and that
the two machines are still on one core.

**Many.** The connections are held for as long as Virtax takes for a capture and the start of a copy, and until
everybody is sorted. With 2,000 clients that is @@MANY@@ s, mostly because a program in Python has to notice 1,000
connections that ended. The longest silence is twice as long there, because TCP asks again after one, three and seven
seconds.

## Killed at every step

`SIGKILL` for the command, with 200 clients whose every answer is checked. The second process, which it had started for
this, puts things right. In none of the trials did anybody lose the connection, or get a wrong answer.

@@KILLED@@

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

@@BOOK@@

## On the way

@@MENDED@@

## Not shown

- Both workers of this lab are on one computer, and the network between them is not a real one.
- One processor for each machine. A server with several threads is divided as well, but we have not measured it.
- Nothing here has a graphics card. What Virtax cannot copy, Cleave cannot divide.
- 2,000 connections are the most that we have tried on Virtax.
