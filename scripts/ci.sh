#!/bin/sh
# Run every check in scripts/. CI runs this on each pull request into `next`;
# run it here before pushing. A check is any executable scripts/check-*.
set -eu
cd "$(dirname "$0")/.."

# the system image is built once for the whole run: each check that needs it
# asks scripts/build-trial --once for it in this directory, new for this run
PIPEOS_TRIAL=$(mktemp -d)
export PIPEOS_TRIAL
trap 'rm -rf "$PIPEOS_TRIAL"' EXIT

# how long each check took goes after it, and on GitHub into the run's
# summary as well
times=${GITHUB_STEP_SUMMARY:-/dev/null}
printf '| Check | Seconds | |\n|---|---|---|\n' >> "$times"

ran=0
failed=0
began=$(date +%s)
for c in scripts/check-*; do
    [ -x "$c" ] || continue
    ran=$((ran + 1))
    echo "== $c"
    from=$(date +%s)
    if "$c"; then how=passed; else how=FAILED; failed=$((failed + 1)); fi
    took=$(($(date +%s) - from))
    echo "-- $c: $took s"
    echo "| \`$c\` | $took | $how |" >> "$times"
done

echo "$ran checks run, $failed failed, in $(($(date +%s) - began)) s"
[ "$failed" -eq 0 ]
