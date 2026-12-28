# Orders for the two machines of criu-world.sh, by ssh from the town's client.
# Each new world begins with an empty /known: its machines may have the addresses
# of the last one's.
SSH="ssh -i /key -o UserKnownHostsFile=/known -o StrictHostKeyChecking=accept-new -o LogLevel=ERROR"
on() { local at=$1; shift; run "$GUEST" $SSH -n "root@$at" "$@"; }
put() { local at=$1; shift; vx machine exec --no-terminal --input "$GUEST" -- $SSH "root@$at" "$@"; }
