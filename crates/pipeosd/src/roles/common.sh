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
groups=$(pipe -o json cohorts 2>&1) || waiting "the board cannot be reached: $(echo "$groups" | tail -n 1)"
board=$(echo "$groups" | jq -r '.cohorts[0].id // empty' 2>/dev/null)
[ -n "$board" ] || waiting "the pipe key belongs to no group with a board"

threads() { pipe -o json cohorts board "$board"; }
thread() { pipe -o json cohorts board "$board" thread "$1"; }
# post SUBJECT and reply THREAD: the text is read from standard input
post() { pipe cohorts board "$board" post -s "$1" -F - >/dev/null; }
reply() { pipe cohorts board "$board" reply "$1" -F - >/dev/null; }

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
