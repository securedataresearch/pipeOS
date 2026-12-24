# ---- The resident: this box's own assistant (#440). It reads what is
# written to the box on the group's board, and does it: one Claude Code
# conversation for each thread, kept in this job's files, so that it knows
# on Tuesday what was said on Monday and after a restart.
#
# A thread is for this box when its subject begins with the box's name and
# a colon, or with "everyone:". What a box writes begins with its name in
# brackets, and no box answers a box: only what a person wrote is work.
#
# And of the people, only one: the owner of the group, who put this box in
# it. pipe says who wrote each post, and only that name's are handed to the
# assistant. Anyone else who may write on the board is told so, in a
# sentence that is ours and not the assistant's, and nothing is done.
needs_the_assistant
mkdir -p "$HOME/threads"

cat > "$HOME/CLAUDE.md" <<NOTE
# This machine

You are the resident assistant of the pipeOS box named $BOX. You live on
it: this folder is yours and is kept across restarts. People write to you
on the board of the box's group at pipe, and what you say back is posted
there for them, so answer as you would in a message: plainly and briefly,
with what you did and what you found.

- You are an ordinary user, not root. The system itself is read-only and
  is replaced whole by an update; nothing is installed into it.
- You reach only the sites an Owner of the box allowed. A site that is
  refused (403 from the proxy) is asked about on the box's first page
  once this run has ended: say which site you need and why.
- Work in folders under $HOME/work. A repository is checked out there
  with git. When the box holds a GitHub key, git clone, fetch and push
  work as usual, and gh works for these things and no others, through gh api:
  list a branch's pull requests (gh api -X GET repos/OWNER/REPO/pulls
  -f head=OWNER:BRANCH -f state=all), open one (gh api repos/OWNER/REPO/pulls
  -f title=... -f head=BRANCH -f base=BRANCH -f body=...), read one (gh api
  repos/OWNER/REPO/pulls/N) and merge one (gh api -X PUT
  repos/OWNER/REPO/pulls/N/merge); and issues can be read, a list (gh api
  -X GET repos/OWNER/REPO/issues -f state=open) or one (gh api
  repos/OWNER/REPO/issues/N), and not changed. gh pr, gh repo, gh issue and
  the rest are refused.
- If an Owner allowed it (Secrets page), you manage this box: pipeos with
  no word lists its commands, pipeos show PATH prints one of its pages
  as words (pipeos show / to begin), and pipeos press PATH FIELD=VALUE
  presses a button of one. What is refused, an Owner has not allowed.
NOTE
# what it can build with, if an Owner turned the build tools on
if command -v cargo >/dev/null 2>&1; then
    cat >> "$HOME/CLAUDE.md" <<NOTE
- This box has build tools: cc, make, cargo and rustc ($(cargo --version 2>/dev/null)).
  There is no rustup and no other toolchain, and cargo fetches nothing
  that the job's sites do not allow: a checkout of pipeOS builds from its
  own vendor/ folder with cargo build --locked and is tested with
  cargo test --locked. Where cargo fmt and cargo clippy are there
  (boxes whose build tools were fetched from 2026.12.7 on), a change to
  pipeOS passes cargo fmt --check and cargo clippy --locked
  --all-targets -- -D warnings before it is offered. The slow checks that start virtual machines
  (scripts/check-image, scripts/check-start) are not for a box: say that
  they are still to be run.
NOTE
else
    cat >> "$HOME/CLAUDE.md" <<NOTE
- This box has no compiler. An Owner turns the build tools on (Secrets
  page, or pipeos tools on if you manage this box): say so when work
  needs them.
NOTE
fi

# mine SUBJECT: whether a thread with that subject is for this box
mine() {
    case $(printf '%s' "$1" | tr '[:upper:]' '[:lower:]') in
    "$(printf '%s' "$BOX" | tr '[:upper:]' '[:lower:]'):"* | everyone:*) return 0 ;;
    esac
    return 1
}

# answer THREAD: hands the assistant what people wrote there since it last
# answered, and posts what it says
answer() {
    id=$1
    detail=$(thread "$id") || return
    # what people wrote: the thread's own text, and each reply no box wrote
    people=$(printf '%s\n' "$detail" | jq -c '[.thread] + [.replies[]? | select(.text | startswith("[") | not)]')
    # somebody who is not the owner wrote: they are told once for each time
    others=$(printf '%s\n' "$people" | jq -r --arg owner "$owner" '[.[] | select(.nick != $owner)] | length')
    told=$(cat "$HOME/threads/$id.others" 2>/dev/null || echo 0)
    if [ "$others" -gt "$told" ]; then
        printf '[%s] I do work only for %s, whose group this is. I have done nothing with what others wrote here.\n' "$BOX" "$owner" \
            | reply "$id" && echo "$others" > "$HOME/threads/$id.others"
    fi
    all=$(printf '%s\n' "$people" | jq -r --arg owner "$owner" '.[] | select(.nick == $owner) | .text | @base64')
    count=$(printf '%s\n' "$all" | grep -c . || true)
    seen=$(cat "$HOME/threads/$id.seen" 2>/dev/null || echo 0)
    [ "$count" -gt "$seen" ] || return 0
    new=$(printf '%s\n' "$all" | tail -n "$((count - seen))" | while read -r one; do printf '%s' "$one" | base64 -d; printf '\n\n'; done)
    # what is asked can take most of an hour, and is lost if it is cut off
    time_for_a_piece
    subject=$(printf '%s\n' "$detail" | jq -r .thread.subject)
    say "thread $id: $subject"
    mkdir -p "$HOME/work" && cd "$HOME/work" || return
    if [ -s "$HOME/threads/$id.session" ]; then
        said=$(ask "$HOME/threads/$id.spent" "$new" --resume "$(cat "$HOME/threads/$id.session")" --permission-mode bypassPermissions)
    else
        session=$(cat /proc/sys/kernel/random/uuid)
        echo '0 0 0' > "$HOME/threads/$id.spent"
        said=$(ask "$HOME/threads/$id.spent" "On the board, in a thread with the subject \"$subject\", this was written to you:

$new" --session-id "$session" --permission-mode bypassPermissions) && echo "$session" > "$HOME/threads/$id.session"
    fi || {
        say "the assistant stopped: $(printf '%s\n' "$said" | tail -n 1)"
        sleep 60
        return
    }
    printf '[%s] %s\n' "$BOX" "$said" | reply "$id" && echo "$count" > "$HOME/threads/$id.seen"
}

pass() {
    for id in $(threads | jq -r '.threads[]? | "\(.id) \(.subject)"' | while read -r id subject; do
        if mine "$subject"; then echo "$id"; fi
    done); do
        answer "$id"
    done
}
work
