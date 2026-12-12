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

ran=0
failed=0
for c in scripts/check-*; do
    [ -x "$c" ] || continue
    ran=$((ran + 1))
    echo "== $c"
    "$c" || failed=$((failed + 1))
done

echo "$ran checks run, $failed failed"
[ "$failed" -eq 0 ]
