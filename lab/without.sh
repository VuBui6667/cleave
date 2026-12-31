#!/usr/bin/env bash
# What one of Cleave's rules is good for: the trial `OF=rows REPLACE=1 lab/long.sh` with a program in which it is missing.
#
#   lab/without.sh WHAT MINUTES
#
# WHAT: silence (an original whose clients have left goes on speaking to others), clock (the kernel does not give anybody
# back), look (the copy is not asked what its server has begun meanwhile), port (what has started again may take the port
# of a connection that goes on in the copy), way (a copy has no way to anybody while it gets its address), end (nobody new
# is let in until somebody has told the copy of the ways), restart (an original that has nothing open with others may
# speak before it has started again), hush (what a copy says before there is a fence is heard), ports (the copy may begin a
# connection by the port of one that it has already), or nothing, for which the program is as it is. Each is a mistake in
# tests/broken.patch, by which the tests are tried as well, and for ports nothing is kept free either. The server does what
# this rule is there for as often as it can. For clock all of Cleave is killed in every second round when it is about to
# hold the clients, for end when it has just given them to the copy, for hush when Virtax has just made the copy, and for
# nothing in the first two ways in turn; and then nobody comes to help for longer than a client has patience.
set -euo pipefail
WHAT=${1:?} MINUTES=${2:?} TREE=$(mktemp -d)
cd "$(dirname "$0")/.."
export OF=rows REPLACE=1
case $WHAT in
nothing) TITLE='' ;;
silence) TITLE="An original that everybody has left goes on speaking"; export YOUNG=1 MANY=32 ;;
clock) TITLE="Nobody decides, and the kernel does not either" ;;
look) TITLE="The copy does not say what its server has begun while the machine was copied"; export YOUNG=1 MANY=32 ;;
port) TITLE="An original that has started again takes the port of a connection that its copy has"; export FEW=1 ;;
end) TITLE="If whoever tells the copy of the ways is gone nobody new is let in any more" ;;
restart) TITLE="An original that has nothing open with others may speak before it has started again"; export LATE=1 ;;
hush) TITLE="A copy is not born silent"; export LATE=1 EVERY=1 ONLY=created HELP=45 ;;
ports) TITLE="What the copy has begun by the port of another one goes on"; export FEW=1 YOUNG=1 MANY=32 PORTS="40000 40059" ;;
way) TITLE="Whoever begins something in the copy while that gets its address hears that there is no way"; export YOUNG=1 MANY=32 ;;
*) echo "what is $WHAT?" >&2; exit 1 ;;
esac
case $WHAT in clock) AIM=hold ;; end) AIM=given ;; nothing) AIM="hold given" ;; esac
[ -z "${AIM:-}" ] || export HELP=45 AIM
trap 'rm -rf "$TREE"' EXIT
tar -c --exclude=./target --exclude=./.git . | tar -x -C "$TREE"
if [ -n "$TITLE" ]; then
    awk -v title="# $TITLE" '$0 == title { on = 1 } on && /^$/ { exit } on' tests/broken.patch | tee /dev/stderr | patch -d "$TREE" -p1 --fuzz=0 >&2
fi
[ "$WHAT" != ports ] || sed -i '/^fn reserve(/a\    if true { return Ok(()); }' "$TREE/src/clients.rs"
CARGO_TARGET_DIR=$PWD/target/without cargo build --release --manifest-path "$TREE/Cargo.toml"
sudo install target/without/x86_64-unknown-linux-musl/release/cleave /usr/local/bin/cleave
lab/long.sh "without-$WHAT" "$MINUTES"
