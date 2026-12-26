#!/usr/bin/env bash
# vx, and when each call began and ended, in seconds. Cleave calls this instead
# if a trial has VX_TIMES=FILE in its environment.
began=$(date +%s.%N); vx "$@"; code=$?
printf '%s %s %s\n' "$began" "$(date +%s.%N)" "$(cut -c1-150 <<<"${*//$'\n'/ }" | head -1)" >>"$VX_TIMES"
exit $code
