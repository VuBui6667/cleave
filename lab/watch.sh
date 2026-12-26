#!/usr/bin/env bash
# Look on in your browser while a machine divides: 32 clients ask a language
# model in a machine of its own, and a button on the page divides it. On the
# worker: lab/watch.sh, and then what it says; with TO=1 the copy goes to another
# worker. It ends with Ctrl-C, and takes away the server; lab/clean.sh crowd
# takes away the rest.
WATCH=${*:---port 8300} exec "$(dirname "$0")/split.sh" watch answers
