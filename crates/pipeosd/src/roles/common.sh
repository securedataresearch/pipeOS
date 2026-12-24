#!/bin/sh
# pipeOS: this box's role in a team (#578). pipeOS writes this file, and
# puts back what is changed in it. It runs as a job: with its own user, the
# keys the role is handed, and no site that an Owner has not allowed.
#
# The team talks on one board, a group's at pipe, that a person can read.
# A piece of work is a thread there. Its subject ends in a mark,
# [REQUEST N/OF], its first line names the repository, and each box says
# in a reply what it did with it. The lines after the first, up to the
# empty one, say what else was asked: `branch: NAME` for a branch that is
# not the repository's main one, and `merges: a person` when the tester is
# to merge nothing (#389).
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
# The sites this role needs, and no other. One that an Owner has not said
# yes to is refused by the box (403), and what a run was refused is what
# the first page asks about when the run has ended. So each is tried now,
# and all of them are asked for at once, not one in each hour.
case $ROLE in
coordinator) sites="pipe.online api.anthropic.com" ;;
runner) sites="pipe.online github.com" ;;
*) sites="pipe.online api.anthropic.com github.com api.github.com" ;;
esac
closed=
for site in $sites; do
    [ "$(curl -s -m 5 -o /dev/null -w '%{http_connect}' "https://$site/" 2>/dev/null)" != 403 ] || closed="$closed $site"
done
[ -z "$closed" ] || waiting "this box may not reach$closed yet. The first page asks an Owner, who says yes to each"

# what pipe said, on one line, and how it ended: a program that ends badly
# and says nothing, or says it before an empty line, is still told of
groups=$(pipe -o json cohorts 2>&1) || waiting "the board cannot be reached (pipe ended with $?): $(printf '%s' "$groups" | tr '\n' ' ' | tail -c 300)"
board=$(printf '%s\n' "$groups" | jq -r '.cohorts[0].id // empty' 2>/dev/null)
[ -n "$board" ] || waiting "the pipe key belongs to no group with a board"
# whose group it is: the name at pipe that put this box in it
owner=$(printf '%s\n' "$groups" | jq -r '.cohorts[0].owner // empty' 2>/dev/null)
# said once a run, so that a job that is well does not say nothing
say "on the board of the group $(printf '%s\n' "$groups" | jq -r '.cohorts[0].name // empty' 2>/dev/null), which is $owner's"

threads() { pipe -o json cohorts board "$board"; }
thread() { pipe -o json cohorts board "$board" thread "$1"; }
# post SUBJECT and reply THREAD: the text is read from standard input
post() { pipe cohorts board "$board" post -s "$1" -F - >/dev/null; }
reply() { pipe cohorts board "$board" reply "$1" -F - >/dev/null; }

# The threads that are pieces of work, the oldest first: their numbers.
pieces() {
    threads | jq -r '[.threads[]? | select(.subject | test("\\[[0-9]+-[0-9]+ [0-9]+/[0-9]+\\]$")) | .id] | sort | .[]'
}
# Says so in a thread of the owner's that is written as a piece of work and
# has no mark, which no role would ever take up: once, as nobody has replied
# there yet.
say_what_has_no_mark() {
    for id in $(threads | jq -r --arg owner "$owner" '.threads[]? | select(.nick == $owner and .reply_count == 0 and ((.text // "") | startswith("repository: ")))
            | select(.subject | test("\\[[0-9]+-[0-9]+ [0-9]+/[0-9]+\\]$") | not) | .id'); do
        printf 'could-not: the subject does not end in a mark such as [1-0 1/1], so no box takes this up. Post it again with one.\n' | reply "$id" && say "no mark: thread $id"
    done
}
# state_of THREAD, as `thread` gives it: the first word of the last reply
# that says what was done with the piece, or new. A person can write such a
# reply too, and the team goes by it: `dropped` is a person's alone, and
# ends a piece for every role, as merged does, with nothing put out. What
# is finished stays so: a reply that was on its way when the piece was
# merged or dropped sets nothing going again (#389).
state_of() {
    printf '%s\n' "$1" | jq -r '[.replies[]?.text | split("\n")[0] | split(" ")[0] | rtrimstr(":")] as $said
        | ([$said[] | select(. == "merged" or . == "running" or . == "dropped")] | last)
        // ([$said[] | select(. == "offered" or . == "passed" or . == "sent-back" or . == "could-not")] | last) // "new"'
}
# The pieces a role may take up, the oldest first, each as `ID STATE`: of
# every request the first piece that is not finished. The pieces of one
# request are done in order, since the next may need the one before; a
# request waits for no other.
open_pieces() {
    held=' '
    for id in $(pieces); do
        detail=$(thread "$id") || return 1
        state=$(state_of "$detail")
        case "$state" in merged | running | dropped) continue ;; esac
        request=$(printf '%s\n' "$detail" | jq -r .thread.subject | sed -n 's/.*\[\([0-9]*-[0-9]*\) [0-9]*\/[0-9]*\]$/\1/p')
        case "$held" in *" $request "*) continue ;; esac
        held="$held$request "
        echo "$id $state"
    done
}
# The repository a piece is for, as its first line says; nothing if that is
# not an owner and a name.
repository_of() {
    printf '%s\n' "$1" | jq -r .thread.text | sed -n '1s/^repository: //p' | grep -Ex '[A-Za-z0-9_][A-Za-z0-9_.-]*/[A-Za-z0-9_][A-Za-z0-9_.-]*'
}
# The branch a piece is for, if its thread names one; as it is written
# there, which may be no branch at all.
branch_named() {
    printf '%s\n' "$1" | jq -r .thread.text | sed -n '/^$/q;s/^branch: //p' | head -n 1
}
# The box a piece is to be tried by, if its thread names one.
tester_named() {
    printf '%s\n' "$1" | jq -r .thread.text | sed -n '/^$/q;s/^tester: //p' | head -n 1
}
# is_a_branch NAME, in a repository's folder after a fetch: whether GitHub
# has that branch.
is_a_branch() {
    git check-ref-format --branch "$1" >/dev/null 2>&1 && git rev-parse -q --verify "refs/remotes/origin/$1" >/dev/null
}
# Whether a person merges what passed, and not the tester.
person_merges() {
    printf '%s\n' "$1" | jq -r .thread.text | sed '/^$/q' | grep -qx 'merges: a person'
}
needs_github() {
    [ -n "${GH_TOKEN:-}" ] || waiting "this box has no GitHub key. An Owner types it in, on the Secrets page"
    git config --global user.name "pipeOS $ROLE"
    git config --global user.email "$ROLE@pipeos.local"
    gh auth setup-git >/dev/null 2>&1 || true
}

needs_the_assistant() {
    command -v claude >/dev/null 2>&1 || waiting "the assistant is off. An Owner turns it on, on the Secrets page"
    # with a subscription's token the key that is paid for by use is put
    # away: Claude Code would take that one first
    if [ -n "${CLAUDE_CODE_OAUTH_TOKEN:-}" ]; then unset ANTHROPIC_API_KEY; fi
    [ -n "${ANTHROPIC_API_KEY:-}${CLAUDE_CODE_OAUTH_TOKEN:-}" ] || waiting "this box has no Claude key. An Owner types it in, on the Secrets page"
}

# Before a piece is begun, which can take most of an hour: one that is cut
# off when the run's time is over is lost, and done again from the start.
# Later than a quarter of an hour into a run it is left to a new one, which
# the box starts at once.
time_for_a_piece() {
    [ "$(($(date +%s) + 2100))" -lt "$ends" ] || exit 0
}

# ask SPENT ARGS...: `claude -p ARGS...`. It prints what that prints and
# ends as that ends; asked for its answer in a form a program reads, the
# assistant also says what the call used, which is left as one line in
# $HOME/.assistant-usage for the box to read and take away: when, the
# model, the tokens in and out, and the price in millionths of a dollar, or
# - for a price it did not give. Never a word of what was asked or answered.
# A call that was cut off says nothing, and has no line.
# SPENT is for a conversation that is gone on with, and empty for a call by
# itself. The assistant's totals are of the whole conversation, so the last
# ones are kept in that file and taken off.
ask() {
    spent=$1
    shift
    # what it says beside its answer goes where the answer does, first
    { answer=$(claude -p "$@" --output-format json 2>&3); ended=$?; } 3>&1
    if words=$(printf '%s\n' "$answer" | jq -er 'select(type == "object" and .type == "result") | .result // ((.errors // [.subtype]) | join("; "))' 2>/dev/null); then
        used "$spent" "$answer"
        printf '%s\n' "$words"
    elif [ -n "$answer" ]; then
        printf '%s\n' "$answer"
    fi
    return "$ended"
}
# used SPENT ANSWER: the line for one call.
used() {
    was=
    # gone on with, and nothing kept of before: what this call cost is not known
    [ -z "$1" ] || was=$(cat "$1" 2>/dev/null) || was='?'
    counted=$(printf '%s\n' "$2" | jq -r --arg was "$was" '
        ([.modelUsage[]? | .inputTokens + .cacheReadInputTokens + .cacheCreationInputTokens] | add // 0) as $in
        | ([.modelUsage[]?.outputTokens] | add // 0) as $out
        | (.total_cost_usd | if . == null then null else . * 1000000 | round end) as $cost
        | ((.modelUsage // {}) | to_entries | max_by(.value.costUSD) | .key // "-") as $model
        | (if $was == "?" then
               [(.usage | .input_tokens + .cache_read_input_tokens + .cache_creation_input_tokens), .usage.output_tokens, null]
           else
               ($was | split(" ") | map(tonumber)) as $before
               | if ($before | length) == 3 and $in >= $before[0] and $cost >= $before[2]
                 then [$in - $before[0], $out - $before[1], $cost - $before[2]]
                 else [$in, $out, $cost] end
           end) as [$used_in, $used_out, $price]
        | select($used_in > 0 or $used_out > 0 or ($price // 0) > 0)
        | "\(now | floor) \($model) \($used_in) \($used_out) \($price // "-")", "\($in) \($out) \($cost // 0)"
    ') && [ -n "$counted" ] || return 0
    printf '%s\n' "$counted" | sed -n 1p >> "$HOME/.assistant-usage"
    [ -z "$1" ] || printf '%s\n' "$counted" | sed -n 2p > "$1"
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
