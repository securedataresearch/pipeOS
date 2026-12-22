#!/bin/sh
# pipeOS: this box's role in a team (#578). pipeOS writes this file, and
# puts back what is changed in it. It runs as a job: with its own user, the
# keys the role is handed, and no site that an Owner has not allowed.
#
# The team talks on one board, a group's at pipe, that a person can read.
# A piece of work is a thread there. Its subject ends in a mark,
# [REQUEST N/OF], its first line names the repository, and each box says
# in a reply what it did with it.
set -u
PATH="$HOME/bin:$PATH"
export PATH

say() { echo "$(date -u +%H:%M:%S) $*"; }
# Something a person has to do first. It is said, and looked at again in a
# minute.
waiting() {
    say "waiting: $*"
    sleep 60
    exit 0
}

command -v pipe >/dev/null 2>&1 || waiting "the board is off. An Owner turns it on, on the Secrets page"
[ -n "${PIPE_RELAY_TOKEN:-}" ] || waiting "this box has no pipe key. An Owner types it in, on the Secrets page"
groups=$(pipe -o json cohorts 2>&1) || waiting "the board cannot be reached: $(printf '%s\n' "$groups" | tail -n 1)"
board=$(printf '%s\n' "$groups" | jq -r '.cohorts[0].id // empty' 2>/dev/null)
[ -n "$board" ] || waiting "the pipe key belongs to no group with a board"

threads() { pipe -o json cohorts board "$board"; }
thread() { pipe -o json cohorts board "$board" thread "$1"; }
# post SUBJECT and reply THREAD: the text is read from standard input
post() { pipe cohorts board "$board" post -s "$1" -F - >/dev/null; }
reply() { pipe cohorts board "$board" reply "$1" -F - >/dev/null; }

# The threads that are pieces of work, the oldest first: their numbers.
pieces() {
    threads | jq -r '[.threads[]? | select(.subject | test("\\[[0-9]+-[0-9]+ [0-9]+/[0-9]+\\]$")) | .id] | sort | .[]'
}
# state_of THREAD, as `thread` gives it: the first word of the last reply
# that says what was done with the piece, or new. A person can write such a
# reply too, and the team goes by it.
state_of() {
    printf '%s\n' "$1" | jq -r '[.replies[]?.text | split("\n")[0] | split(" ")[0] | rtrimstr(":")
        | select(. == "offered" or . == "merged" or . == "sent-back" or . == "running" or . == "could-not")] | last // "new"'
}
# The repository a piece is for, as its first line says; nothing if that is
# not an owner and a name.
repository_of() {
    printf '%s\n' "$1" | jq -r .thread.text | sed -n '1s/^repository: //p' | grep -Ex '[A-Za-z0-9_][A-Za-z0-9_.-]*/[A-Za-z0-9_][A-Za-z0-9_.-]*'
}
needs_github() {
    [ -n "${GH_TOKEN:-}" ] || waiting "this box has no GitHub key. An Owner types it in, on the Secrets page"
    git config --global user.name "pipeOS $ROLE"
    git config --global user.email "$ROLE@pipeos.local"
    gh auth setup-git >/dev/null 2>&1 || true
}

needs_the_assistant() {
    command -v claude >/dev/null 2>&1 || waiting "the assistant is off. An Owner turns it on, on the Secrets page"
    [ -n "${ANTHROPIC_API_KEY:-}" ] || waiting "this box has no Claude key. An Owner types it in, on the Secrets page"
}

# Does the role's work, `pass`, again and again for most of an hour. Then
# the box starts this script afresh.
work() {
    ends=$(($(date +%s) + 3000))
    while [ "$(date +%s)" -lt "$ends" ]; do
        pass
        sleep 20
    done
}
