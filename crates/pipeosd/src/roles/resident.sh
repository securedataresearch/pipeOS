# ---- The resident: this box's own assistant (#440). It reads what is
# written to the box on the group's board, and does it: one Claude Code
# conversation for each thread, kept in this job's files, so that it knows
# on Tuesday what was said on Monday and after a restart. A private message
# to this box at pipe is done too, with one conversation for those, and is
# answered privately.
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
with what you did and what you found. The owner of the group can also
write to you privately; what you say to that goes back privately.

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

# converse NAME FIRST NEW: the assistant is told NEW, in the conversation
# kept under NAME, which begins with FIRST before it. What it says is in said.
converse() {
    mkdir -p "$HOME/work" && cd "$HOME/work" || return
    if [ -s "$1.session" ]; then
        said=$(ask "$1.spent" "$3" --resume "$(cat "$1.session")" --permission-mode bypassPermissions)
    else
        session=$(cat /proc/sys/kernel/random/uuid)
        echo '0 0 0' > "$1.spent"
        said=$(ask "$1.spent" "$2

$3" --session-id "$session" --permission-mode bypassPermissions) && echo "$session" > "$1.session"
    fi || {
        say "the assistant stopped: $(printf '%s\n' "$said" | tail -n 1)"
        sleep 60
        return 1
    }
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
    converse "$HOME/threads/$id" "On the board, in a thread with the subject \"$subject\", this was written to you:" "$new" || return
    printf '[%s] %s\n' "$BOX" "$said" | reply "$id" && echo "$count" > "$HOME/threads/$id.seen"
}

# ---- private messages (#440). pipe's daemon runs for as long as this job
# does, signed in under the box's own name; what it keeps about itself is in
# this folder, and so outlives a run and a restart. It goes to pipe through
# the box's port, as a WebSocket, and holds a word there, not the key.
export PIPE_NO_SPAWN=1
daemon=
of=
trap '[ -z "$daemon" ] || kill "$daemon" 2>/dev/null' EXIT
keep_pipe() {
    begun=
    # a daemon of the pipe that was here before pipe was fetched again is
    # stopped: the new pipe cannot read what the old daemon answers, and no
    # message would be taken in, with nothing to show for it (box-4,
    # 2026-12-25)
    if [ -n "$daemon" ] && [ "$(pipe --version 2>/dev/null)" != "$of" ]; then
        kill "$daemon" 2>/dev/null
        wait "$daemon" 2>/dev/null
    fi
    [ -z "$daemon" ] || ! kill -0 "$daemon" 2>/dev/null || return 0
    of=$(pipe --version 2>/dev/null)
    begun=now
    at=${PIPE_SERVER:-wss://pipe.online/ws}
    case $at in http://*) at=ws${at#http} ;; esac
    # pipe takes a ws:// address only when told that it may: it is the box's
    # own port, and from there on the box speaks TLS
    PIPE_SERVER=$at PIPE_INSECURE_TRANSPORT=1 PIPE_NO_SELF_UPDATE=1 PIPE_STUN_SERVERS='' pipe run > "$HOME/pipe-daemon.log" 2>&1 &
    daemon=$!
}

# The daemon says who it is to pipe through the box, which reads how pipe
# writes that and passes nothing on before it. A daemon that is not signed in
# is stopped, and so begun again in the next round: one that was asked to
# send while its link was down says that first when the link is back, is
# closed each time, and would stay so to the end of the run (box-4,
# 2026-12-25). If the new one is not signed in either (a later pipe that
# writes its sign-in otherwise, or a key pipe does not take), that is said,
# once in a run, and not left to be wondered at. A daemon begun just now is
# not asked: it has had a round, a minute, when it is.
again=
unsigned=
signed_in() {
    [ -z "$begun" ] || return 0
    if [ "$(pipe -o json status 2>/dev/null | jq -r '.status.authenticated' 2>/dev/null)" != false ]; then
        again=
    elif [ -z "$again" ]; then
        again=tried
        kill "$daemon" 2>/dev/null
    elif [ -z "$unsigned" ]; then
        unsigned=said
        say "pipe did not take this box's sign-in, so private messages are not read; the board is"
    fi
}

# Each private message that came is put by in a file, and judged from there:
# one whose key no Owner has spoken of waits, and is not lost with the run.
# (`pipe wait --only dm` returns at once, empty, while a post on a board is
# unread, so all is taken and the rest left.)
take_in() {
    got=$(pipe -o json wait --consumer resident --ack --max 100 2>/dev/null) || [ $? = 4 ] || return 0
    printf '%s\n' "$got" | jq -c '.recv.messages[]? | select((.convo | startswith("@")) and .transport != "local" and .kind != "invite")' |
        while IFS= read -r one; do
            printf '%s\n' "$one" > "$HOME/private/$(printf '%012d' "$(printf '%s' "$one" | jq -r .seq)").json"
        done
}

# send NICK WORDS: privately, in as many messages as pipe takes. It counts
# bytes, up to 8192 in one, and a letter is one to four of them
send() {
    printf '%s' "$2" | jq -Rrs 'reduce explode[] as $c ({parts: [], one: [], size: 0};
            (if $c < 128 then 1 elif $c < 2048 then 2 elif $c < 65536 then 3 else 4 end) as $n
            | if .size + $n > 8000 then .parts += [.one] | .one = [$c] | .size = $n
              else .one += [$c] | .size += $n end)
        | (.parts + [.one])[] | select(length > 0) | implode | @base64' |
        while read -r part; do
            pipe dm -- "$1" "$(printf '%s' "$part" | base64 -d)" >/dev/null || exit 1
        done
}
# tell_once MARK NICK WORDS
tell_once() {
    mark=$HOME/private/told-$(printf '%s' "$1" | tr -c 'A-Za-z0-9_.-' _)
    [ -e "$mark" ] || { send "$2" "[$BOX] $3" && : > "$mark"; }
}

# An answer is put by until it has gone: pipe does not send to whoever it
# cannot reach just then, and the work is not done again for that.
send_answers() {
    for file in "$HOME"/private/*.answer; do
        [ -f "$file" ] || continue
        if send "$owner" "$(cat "$file")"; then rm "$file"; else say "an answer could not be sent: it is tried again"; fi
    done
}

# A message is work when two things hold: its name is the owner's, and its
# key is one an Owner of this box said yes to. A name alone is never enough,
# and neither is pipe's word for how far it trusts it.
private() {
    mkdir -p "$HOME/private"
    keep_pipe
    signed_in
    take_in
    send_answers
    : > "$HOME/devices-waiting.new"
    set --
    for file in "$HOME"/private/*.json; do
        [ -f "$file" ] || continue
        from=$(jq -r .from "$file")
        if [ "$from" != "$owner" ]; then
            tell_once "other-$from" "$from" "I do work only for $owner, whose group this is. I have done nothing with what you wrote."
            rm "$file"
            continue
        fi
        # only a sealed or a direct message shows that its sender holds the key
        key=$(jq -r 'select(.transport == "relay_sealed" or .transport == "p2p") | .peer_key_hex // empty' "$file")
        if ! printf '%s\n' "$key" | grep -Eqx '[0-9a-f]{64}'; then
            say "a private message under $from's name carries no key that can be checked: nothing is done with it"
            rm "$file"
        elif grep -qx "yes $key" "$ASKED/devices" 2>/dev/null; then
            set -- "$@" "$file"
        elif grep -qx "no $key" "$ASKED/devices" 2>/dev/null; then
            rm "$file"
        else
            echo "$key $from" >> "$HOME/devices-waiting.new"
            tell_once "new-$key" "$from" "This is a device I have not seen before. An Owner of this box says yes or no to it on the Secrets page; until then I do nothing with what it writes."
        fi
    done
    sort -u "$HOME/devices-waiting.new" > "$HOME/devices-waiting"
    [ "$#" -gt 0 ] || return 0
    time_for_a_piece
    new=$(for file; do jq -r .text "$file"; echo; done)
    say "a private message from $owner"
    converse "$HOME/private/conversation" "In a private message, this was written to you:" "$new" || return 0
    printf '[%s] %s\n' "$BOX" "$said" > "${1%.json}.answer" && rm "$@"
    send_answers
}

pass() {
    private
    for id in $(threads | jq -r '.threads[]? | "\(.id) \(.subject)"' | while read -r id subject; do
        if mine "$subject"; then echo "$id"; fi
    done); do
        answer "$id"
    done
}
work
