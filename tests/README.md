# The tests

From the top of the repository:

```
cargo test --release         # among others the rules of off, through all 1,533 states that its two halves can reach
sudo tests/split.py          # all of split, also to another worker, killed at every step
sudo tests/valve.py 500      # 500 real TCP connections, each handed over at a random moment
sudo tests/halves.sh         # two halves in network namespaces: moving, giving up, dying
sudo tests/off.sh            # all of off with a real Docker, killed at every step
sudo tests/lift.sh           # all of lift with a real PostgreSQL, killed at every step
sudo tests/backend.sh        # what lift asks of a PostgreSQL backend
sudo tests/broken.py         # would they notice a mistake? Takes hours
```

They need no Virtax, only Linux 6.6 or later on x86-64, and root for all but the first. On Ubuntu 24.04 they need `sudo
apt-get install iproute2 psmisc python3 postgresql jq nftables tcpdump busybox-static`, and Docker with compose. Network
namespaces stand in for the machines, and a script that answers like `vx` stands in for Virtax. What only a copy of
memory can show is tried in `lab/`.

`broken.py` makes 424 small mistakes in the program, one at a time, and runs the tests until one of them fails.
[broken.patch](broken.patch) has them all, and says which test noticed. 413 were noticed. Of the other eleven it says
why not. In the end the same tests run once more without any mistake, for one that fails by itself notices nothing.
