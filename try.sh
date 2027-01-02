#!/usr/bin/env bash
# One command, on a worker of your own Virtax: a server gets a new version while
# people are connected to it, and nobody is cut off.
#
#   ./try.sh              the server gets a bigger model while 8 people read, and
#                         nobody is cut off. For this it takes two workers, an
#                         ingress node, and docker, in which the people live, as
#                         they have to come from outside. How to run something on
#                         the ingress node: EDGE="ssh ingress-0" ./try.sh
#   ./try.sh split        a page in your browser: the machine divides while 32
#                         clients read, and you press the button
#   ./try.sh terminal     no page: it divides by itself, and says what came of it
#   TO=1 ./try.sh split   the copy goes to another worker of the cluster
#
# It installs nothing. If there is no cleave in the PATH it takes the one that
# was built here, or else the one of our release, and checks its sum. All that it
# makes in the cluster has the label cleave-lab, and is taken away at the end.
# What stays: what it has downloaded, in ~/.cleave-lab, and on this worker the
# valve's maps, in /sys/fs/bpf/cleave until it starts again, and empty lock files
# in /var/lib/cleave.
set -uo pipefail
WHAT=${1:-replace}
cd "$(dirname "$0")" || exit
FROM=${CLEAVE_RELEASE:-https://github.com/VuBui6667/cleave/releases/latest/download}
stop() { echo "try.sh: $*" >&2; exit 1; }
[ "$(uname -sm)" = "Linux x86_64" ] || stop "this has to be a worker of your cluster, on x86-64"
command -v vx >/dev/null || stop "there is no vx here: run this on a worker, where vx works"
MISSING=; for tool in jq bc python3 curl sudo; do command -v $tool >/dev/null || MISSING+=" $tool"; done
[ -z "$MISSING" ] || stop "this needs$MISSING: sudo apt-get install$MISSING"
[ ! -f "$HOME/virtax/env" ] || . "$HOME/virtax/env"
vx node list >/dev/null || stop "vx does not reach the cluster: sign in, or set VIRTAX_API and VIRTAX_API_KEY"
HERE=$(ip -o -4 addr | awk '{sub("/.*", "", $4); print $4}')
vx node list --json | jq -r '.members[] | select(.kind == "worker") | .at' | grep -qxF "$HERE" || stop "none of the cluster's workers is this computer"

if ! command -v cleave >/dev/null; then
    CLEAVE=$PWD/target/x86_64-unknown-linux-musl/release
    if [ ! -x "$CLEAVE/cleave" ]; then
        CLEAVE=$HOME/.cleave-lab/bin; mkdir -p "$CLEAVE"
        for file in cleave SHA256SUMS; do
            curl -fsSL "$FROM/$file" -o "$CLEAVE/$file" || stop "no $file at $FROM: build it, as the README says"
        done
        (cd "$CLEAVE" && sha256sum --quiet -c SHA256SUMS) || { rm -f "$CLEAVE/cleave"; stop "what came is not what was released"; }
        chmod +x "$CLEAVE/cleave"
    fi
    PATH=$CLEAVE:$PATH
fi
echo "with $(cleave --version), $(command -v cleave)"

if [ "$WHAT" = replace ]; then
    command -v docker >/dev/null || stop "this needs docker, for the clients"
    [ -n "${EDGE:-}" ] || EDGE="docker exec -i ingress-0" # as in our lab
    export INGRESS=$EDGE
    [ -n "$(sudo $EDGE uname 2>/dev/null)" ] || stop "say how to run something on your ingress node, as root here and there: EDGE=\"ssh ingress-0\" ./try.sh"
fi
[ "$WHAT" = replace ] || [ "$(nproc)" -ge 4 ] || [ -n "${TO:-}" ] || echo "with $(nproc) processors here two machines get little more than one: it divides, but nobody is served faster"
trap : INT # it ends with Ctrl-C, and then there is something to take away
echo "Virtax gets the images, and a language model of 145 MB is fetched: some minutes, the first time"
case $WHAT in
terminal) lab/split.sh try answers ;;
replace)
    echo "two models, of 145 and 386 MB: it begins with the small one, and gets the other"
    docker inspect crowd >/dev/null 2>&1 && MINE= || MINE=crowd
    lab/replace.sh try answers
    [ -z "$MINE" ] || docker rm -f "$MINE" >/dev/null ;;
split)
    echo "then the page is at http://127.0.0.1:8300; from another computer: ssh -L 8300:127.0.0.1:8300 $(hostname)"
    echo "Ctrl-C ends it"
    lab/watch.sh ;;
*) stop "what is $WHAT?" ;;
esac
lab/clean.sh crowd
