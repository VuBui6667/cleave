# The tests

From the top of the repository:

```
cargo test --release         # the small parts, each by itself
tests/model.py               # every way in which a replacement can go, on paper
sudo tests/split.py          # all of split, also to another worker, killed at every step
sudo tests/valve.py 500      # 500 real TCP connections, each handed over at a random moment
sudo tests/broken.py         # would they notice a mistake? Takes hours
```

They need no Virtax, only Linux 6.6 or later on x86-64, and root for all but the first two. On Ubuntu 24.04 they need
`sudo apt-get install iproute2 psmisc python3 jq nftables tcpdump`. Network namespaces stand in for the machines, and a
script that answers like `vx` stands in for Virtax. What only a copy of memory can show is tried in `lab/`.

`split.py` runs as many tests at once as there are processors, and each of them is a small cluster. On a small machine
one of them may get no processor for some seconds, and then says that something took too long. If up to twelve are not
well they are run once more, each three times and with nothing beside it. They have to be well each time, and the last
line names them.

`model.py` is not the program but a model of it: one client, one piece of work at a database, and one `replace`. It goes
to every state that can be reached, 1,925 of them. Between any two steps whoever is at it may be killed, and somebody
comes after him or nobody does. The time may run out, the original's worker may start again at any moment, and the copy
may be gone. Nobody hears both of the two, the work is done once, and the connection always comes to have an owner. As
long as he needs the original's worker the client is cut off if that starts again, and then too nothing is done twice.
One thing is simpler than it is: an original that has to go on after all gives up its work together with its
connections, which [is not true of every server](../docs/design.md#limits). Then it leaves out each of thirteen rules
that the program keeps, one at a time, and has to find the shortest way to where that goes wrong.

A second model in the same file has a machine that is replaced three times, while those who came before may stay with
their copies: 17,823 states. Whoever stays with one of the copies may be killed at any moment, and so may the original's
worker while one hand-over is under way. Nobody new gets to an older copy when there is a later one, nor to a machine
that is about to stop. No port of a connection that one of the copies has is taken by something else. And each copy can
come to its end, in any order, with nothing left. It has five rules more to leave out. Both models know only the moments
that we thought of: the one between the copy and the fence around it was not among them until a trial had shown [what
may happen there](../docs/trials/diary.md). Nor do they have a network that loses and delays what is said. What [that
has shown](../docs/replace.md#on-a-bad-network) `split.py` plays.

`broken.py` makes 360 small mistakes in the program, one at a time, and runs the tests until one of them fails.
[broken.patch](broken.patch) has them all, and says which test noticed. 353 were noticed. Of the other seven it says why
not. In the end the same tests run once more without any mistake, for one that fails by itself notices nothing. On 30
December 15 of the 290 that there were then went by at first. Nothing was wrong in the program. The tests looked too
early, or in the wrong place, or were not run for that file, or there was none for it. They have been mended. Not all of
them have been run with the program as release 0.2.3 has it. Each was when it was written, and most of them again since,
with programs from before. On 1 January 2027 we began to run them all with that of release 0.2.2, half an hour for each,
and stopped after 115, as there was no time for it. 112 of these were noticed. Two are of the seven. And "So is whoever
only seems to begin by the original's worker" was not noticed this time, though a test had noticed it before.
