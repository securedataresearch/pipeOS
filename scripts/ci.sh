#!/bin/sh
# Run the checks in scripts/ that this change can reach. Run it here before
# pushing. Nothing is run at GitHub (since 2027-01-01). A check is any
# executable scripts/check-*.
#
#   scripts/ci.sh [--all | --unchecked | --long] [--only CHECK | --not CHECK]
#
# A check that takes more than about three minutes here says so in a line
# of its own:
#
#   # long
#
# and is left out of a run before a merge, which is this script with no
# option: that run is to take minutes, and a merge waits for it. The long
# ones run after the merge, where nobody waits: --long runs them alone,
# those that have not passed on these files, as --unchecked does; and --all
# and --unchecked run both kinds. --only runs the check it names, long or not. A check
# made short enough loses the line (CLAUDE.md).
#
# --only check-start runs that check alone and --not check-start every
# other one, so two machines can share a run between them. Which checks
# the change reaches is decided the same way in both.
#
# A check says what it depends on in one line near its top:
#
#   # inputs: PATH PATH ...
#
# each a file or a directory (ending in /), from the top of the repository,
# or one of the two lists below by its name: @programs, @image. A check
# names every script it calls; scripts/check-ci compares.
# The check runs when a file that differs from `next` is one of them or is
# under one of them, or is the check itself. A check with no such line
# always runs.
#
# What differs is everything between this checkout as it stands, committed
# or not, and the commit where it left `next` (origin/next, or the branch
# named in PIPEOS_CI_BASE).
#
# A check that passed is remembered, by the content of the check and of its
# inputs, and is not run again while both are the same: not after a rebase,
# not for the next branch of a stack, not for a second push that changed
# something else. The check with no inputs line is remembered by the content
# of everything. What is remembered is kept under ~/.cache/pipeos/passed
# (PIPEOS_CI_PASSED) for thirty days, and holds for this machine alone and
# for one way of starting virtual machines.
#
# Whatever differs from `next` is left out of it when: this script or
# anything in .github/ is among the changes; the commit where this left
# `next` cannot be found; or --unchecked is given. Then every check runs
# that is not remembered to have passed on these files: --unchecked is for
# `next` itself after a merge, where nothing differs from `next`.
#
# --all, or PIPEOS_CI_ALL=1, runs every check, remembered or not: it is
# what finds an inputs line that leaves something out, and it is run before
# a release. When in doubt, a check runs.
#
# A run of the long checks on `next` itself (--long, --unchecked or --all,
# with neither --only nor --not) writes how it ended to
# ~/.cache/pipeos/after-merge (PIPEOS_CI_AFTER): the commit, and its last
# line. scripts/pieces merges nothing while that says a check failed.
set -eu
cd "$(dirname "$0")/.."

# what the two programs are built from
programs="Cargo.toml Cargo.lock crates/ vendor/ rust-toolchain.toml rustfmt.toml .cargo/ image/tools.lock scripts/c-compiler scripts/fetch-packages"
# what the system image is built from. Not crates/: a check of the image
# builds the programs for itself, and a change to them alone is seen by the
# checks of the programs (CLAUDE.md)
image="Cargo.toml Cargo.lock vendor/ rust-toolchain.toml .cargo/ image/ scripts/build-trial scripts/release-steps scripts/build-release scripts/assemble-image scripts/make-boot-partition scripts/fetch-packages scripts/c-compiler scripts/as-root scripts/make-stick scripts/sign-release .gitignore LICENSE NOTICE"

# inputs_of CHECK: what its inputs line says, with the lists written out
inputs_of() {
    for input in $(sed -n 's/^# inputs: //p' "$1"); do
        case $input in
        @programs) echo "$programs" ;;
        @image) echo "$image" ;;
        *) echo "$input" ;;
        esac
    done | tr '\n' ' '
}
if [ "${1:-}" = --inputs ] && [ $# = 2 ]; then
    inputs_of "$2"; echo
    exit
fi

# the system image is built once for the whole run: each check that needs it
# asks scripts/build-trial --once for it in this directory, new for this run
PIPEOS_TRIAL=$(mktemp -d)
export PIPEOS_TRIAL
trap 'rm -rf "$PIPEOS_TRIAL" "$PIPEOS_TRIAL.side" "$PIPEOS_TRIAL.building"' EXIT

# how long each check took goes after it, and on GitHub into the run's
# summary as well
times=${GITHUB_STEP_SUMMARY:-/dev/null}
printf '| Check | Seconds | |\n|---|---|---|\n' >> "$times"

all=no
again=no
only=
not=
# no: the long checks are left for after the merge. yes: both kinds. only:
# the long ones alone
long=no
usage() { echo "usage: scripts/ci.sh [--all | --unchecked | --long] [--only CHECK | --not CHECK]" >&2; exit 2; }
while [ $# -gt 0 ]; do
    case $1 in
    --all) all=yes; again=yes; long=yes ;;
    --unchecked) all=yes; long=yes ;;
    --long) long=only; all=yes ;;
    --only) [ $# -ge 2 ] && [ -z "$only$not" ] || usage; only=$2; long=yes; shift ;;
    --not) [ $# -ge 2 ] && [ -z "$only$not" ] || usage; not=$2; shift ;;
    *) usage ;;
    esac
    shift
done
if [ -n "$only$not" ] && [ ! -x "scripts/$only$not" ]; then
    echo "ci.sh: there is no scripts/$only$not" >&2
    exit 2
fi
[ "${PIPEOS_CI_ALL:-}" != 1 ] || { all=yes; again=yes; long=yes; }
changed=$(mktemp)
trap 'rm -rf "$PIPEOS_TRIAL" "$changed"' EXIT
if [ "$all" = no ]; then
    if left=$(git merge-base HEAD "${PIPEOS_CI_BASE:-origin/next}" 2>/dev/null) &&
        git diff --name-only "$left" > "$changed" 2>/dev/null &&
        git ls-files --others --exclude-standard >> "$changed" 2>/dev/null; then
        if grep -q '^scripts/ci\.sh$\|^\.github/' "$changed"; then all=yes; fi
    else
        all=yes
    fi
fi

# reaches CHECK: whether the change can reach this check
reaches() {
    [ "$all" = no ] || return 0
    inputs=$(inputs_of "$1")
    [ -n "$inputs" ] || return 0
    for input in $1 $inputs; do
        if awk -v p="${input%/}" '$0 == p || index($0, p "/") == 1 { found = 1 } END { exit !found }' "$changed"; then
            return 0
        fi
    done
    return 1
}

# What is here now, committed or not, as one tree: a check's inputs are
# looked up in it. Without it nothing is remembered, and nothing is skipped
# for having passed before.
passed=${PIPEOS_CI_PASSED:-$HOME/.cache/pipeos/passed}
now=
index=$(mktemp)
trap 'rm -rf "$PIPEOS_TRIAL" "$changed" "$index"' EXIT
if cp "$(git rev-parse --git-path index)" "$index" 2>/dev/null &&
    GIT_INDEX_FILE=$index git add -A 2>/dev/null &&
    now=$(GIT_INDEX_FILE=$index git write-tree 2>/dev/null) &&
    mkdir -p "$passed" 2>/dev/null; then
    find "$passed" -type f -mtime +30 -delete 2>/dev/null || true
else
    now=
fi

# record CHECK: where it is written that this check passed on these files
record() {
    [ -n "$now" ] || return 1
    inputs=$(inputs_of "$1")
    {
        echo "$1 ${PIPEOS_NO_KVM:-} $(uname -m)"
        # everything, for the check that says no inputs
        [ -n "$inputs" ] || echo "$now"
        for input in scripts/ci.sh $1 $inputs; do
            git rev-parse -q --verify "$now:${input%/}" || echo "not there: $input"
        done
    } > "$index.key" 2>/dev/null || return 1
    record=$passed/$(sha256sum < "$index.key" | cut -c1-64)
    rm -f "$index.key"
}

ran=0
failed=0
later=''
broken=''
skipped=0
began=$(date +%s)
# The checks are run side by side where there are processors for it: each
# works in a folder of its own, and those that make users or networks do it
# in namespaces of their own. One at a time on a small machine, such as
# GitHub's builder, or with PIPEOS_CI_ONE_AT_A_TIME=1.
side=$PIPEOS_TRIAL.side
mkdir "$side"
together=no
[ "$(nproc 2>/dev/null || echo 1)" -lt 8 ] || [ "${PIPEOS_CI_ONE_AT_A_TIME:-}" = 1 ] || together=yes
# tell CHECK: how it ended and how long it took, and that it passed is kept
tell() {
    read -r ended took < "$side/${1#scripts/}.ended"
    record=$(cat "$side/${1#scripts/}.record")
    if [ "$ended" = 0 ]; then
        how=passed
        [ -z "$record" ] || echo "$1 $(date -u +%Y-%m-%dT%H:%MZ) $(git rev-parse --short HEAD 2>/dev/null)" > "$record"
    else
        how=FAILED; failed=$((failed + 1))
    fi
    if [ "$how" = passed ]; then
        echo "-- $1: $took s"
    else
        echo "-- $1: $took s, FAILED"
        broken="$broken $1"
    fi
    echo "| \`$1\` | $took | $how |" >> "$times"
}
for c in scripts/check-*; do
    [ -x "$c" ] || continue
    # another machine's share of the run: not run here, and not counted
    if [ "$c" = "scripts/$not" ] || { [ -n "$only" ] && [ "$c" != "scripts/$only" ]; }; then
        continue
    fi
    if grep -q '^# long$' "$c"; then
        if [ "$long" = no ]; then
            # said only of one this change reaches and that has not passed
            record=
            if reaches "$c" && { ! record "$c" || [ ! -e "$record" ]; }; then later="$later $c"; fi
            continue
        fi
    elif [ "$long" = only ]; then
        continue
    fi
    if ! reaches "$c"; then
        skipped=$((skipped + 1))
        echo "-- $c: skipped, none of its inputs changed"
        echo "| \`$c\` | | skipped |" >> "$times"
        continue
    fi
    record=
    record "$c" || record=
    if [ "$again" = no ] && [ -n "$record" ] && [ -e "$record" ]; then
        skipped=$((skipped + 1))
        echo "-- $c: skipped, it passed on the same files before"
        echo "| \`$c\` | | passed before |" >> "$times"
        continue
    fi
    ran=$((ran + 1))
    name=${c#scripts/}
    echo "$record" > "$side/$name.record"
    if [ "$together" = yes ]; then
        # each beside the others; what it says is kept and shown in its turn
        {
            from=$(date +%s)
            "$c" > "$side/$name.said" 2>&1 && ended=0 || ended=1
            echo "$ended $(($(date +%s) - from))" > "$side/$name.ended"
        } &
        continue
    fi
    echo "== $c"
    from=$(date +%s)
    # shown as it comes, and kept for the last lines of the run
    { "$c" 2>&1 && echo 0 > "$side/$name.rc" || echo 1 > "$side/$name.rc"; } | tee "$side/$name.said"
    echo "$(cat "$side/$name.rc") $(($(date +%s) - from))" > "$side/$name.ended"
    tell "$c"
done
if [ "$together" = yes ]; then
    wait
    for c in scripts/check-*; do
        [ -e "$side/${c#scripts/}.said" ] || continue
        echo "== $c"
        cat "$side/${c#scripts/}.said"
        tell "$c"
    done
fi

# the rows that failed, again, where the run ends: nobody searches what
# twenty checks said for them
for c in $broken; do
    echo "failed: $c"
    grep '^FAIL \|^after row [0-9]* a wait ran out' "$side/${c#scripts/}.said" | sed 's/^/  /' | grep . \
        || echo "  no row of it failed: it ended badly by itself, see what it said above"
done
[ -z "$later" ] || echo "left for after the merge (sh scripts/ci.sh --long):$later"
ended="$ran checks run, $failed failed, $skipped skipped, in $(($(date +%s) - began)) s"
if [ "$long" != no ] && [ -z "$only$not" ] && here=$(git rev-parse HEAD 2>/dev/null) &&
    [ "$here" = "$(git rev-parse "${PIPEOS_CI_BASE:-origin/next}" 2>/dev/null)" ]; then
    after=${PIPEOS_CI_AFTER:-$HOME/.cache/pipeos/after-merge}
    mkdir -p "$(dirname "$after")"
    printf '%s\n%s\n%s\n' "$failed" "$here" "$ended" > "$after"
fi
echo "$ended"
[ "$failed" -eq 0 ]
