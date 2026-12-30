#!/usr/bin/env bash
# What one of Cleave's rules is good for: the trial `OF=rows REPLACE=1 lab/long.sh` with a program in which it is missing.
#
#   lab/without.sh WHAT MINUTES
#
# WHAT: silence (an original whose clients have left goes on speaking to others), clock (the kernel does not give anybody
# back), look (the copy is not asked what its server has begun meanwhile), port (what has started again may take the port
# of a connection that goes on in the copy), way (a copy has no way to anybody while it gets its address), or nothing, for
# which the program is as it is. Each is a mistake in tests/broken.patch, by which the tests are tried as well. The server
# does what this rule is there for as often as it can. For clock, and for nothing, all of Cleave is killed in every second
# round when it is about to hold the clients.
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
way) TITLE="Whoever begins something in the copy while that gets its address hears that there is no way"; export YOUNG=1 MANY=32 ;;
*) echo "what is $WHAT?" >&2; exit 1 ;;
esac
# If all of Cleave is killed nobody comes to help for longer than a client has patience.
case $WHAT in nothing | clock) export HELP=45 AIM=hold ;; esac
trap 'rm -rf "$TREE"' EXIT
tar -c --exclude=./target --exclude=./.git . | tar -x -C "$TREE"
if [ -n "$TITLE" ]; then
    awk -v title="# $TITLE" '$0 == title { on = 1 } on && /^$/ { exit } on' tests/broken.patch | tee /dev/stderr | patch -d "$TREE" -p1 --fuzz=0 >&2
fi
CARGO_TARGET_DIR=$PWD/target/without cargo build --release --manifest-path "$TREE/Cargo.toml"
sudo install target/without/x86_64-unknown-linux-musl/release/cleave /usr/local/bin/cleave
lab/long.sh "without-$WHAT" "$MINUTES"
