# ---- The builder: writes a piece of work that is not in yet, and offers it
# as a pull request. Within one request in order, each piece once the one
# before is in: the next may need it. While that one is tested, read and
# merged, the builder writes the next request's. A piece the tester sent
# back is written again before anything new, with the tester's reason. A piece whose thread names a branch starts from that
# branch and is offered against it.
needs_the_assistant
needs_github

# offer: sends the branch of the piece `build` is on, opens its pull request
# if there is none, and says so on the board.
offer() {
    refused=$(git push -q -f origin "$branch" 2>&1) || {
        # said on the board, so that it is not written again on every round:
        # it is kept here, and sent when a person replies sent-back
        # git's first line only says where it was sent; the one that says why
        # is marked
        why_not=$(printf '%s\n' "$refused" | grep -m 1 -e '^ *!' -e '^fatal:' -e 'error:') || why_not=$refused
        refused=$(printf '%s\n' "$why_not" | grep -v '^$' | head -n 1)
        printf 'could-not: it is written, and GitHub did not take the branch %s: %s\n' "$branch" "$refused" | reply "$id"
        say "the branch $branch could not be sent to $repository: $refused"
        return
    }
    url=$(gh pr view "$branch" --repo "$repository" --json url -q .url 2>/dev/null) || url=
    if [ -z "$url" ]; then
        url=$(gh pr create --repo "$repository" --head "$branch" --base "$base" --title "$title" --body "$piece" | tail -n 1) || url=
    fi
    [ -n "$url" ] || {
        say "the pull request for $title could not be opened"
        return
    }
    printf 'offered %s\n\n%s\n' "$url" "$said" | reply "$id" && say "offered: $title, $url"
}

# build THREAD DETAIL STATE
build() {
    id=$1 detail=$2
    subject=$(printf '%s\n' "$detail" | jq -r .thread.subject)
    title=${subject% \[*}
    repository=$(repository_of "$detail") || {
        printf 'could-not: the first line does not name a repository as owner/name.\n' | reply "$id"
        return
    }
    piece=$(printf '%s\n' "$detail" | jq -r .thread.text | sed '1,/^$/d')
    why=''
    if [ "$3" = sent-back ]; then
        why=$(printf '%s\n' "$detail" | jq -r '[.replies[].text | select(startswith("sent-back"))] | last')
    fi
    dir=$HOME/work/$repository branch=piece-$id
    if [ ! -d "$dir/.git" ]; then
        mkdir -p "$(dirname "$dir")"
        git clone -q "https://github.com/$repository.git" "$dir" || {
            say "the repository $repository could not be fetched"
            sleep 60
            return
        }
    fi
    cd "$dir" || return
    git fetch -q --prune origin || {
        say "the repository $repository could not be fetched"
        return
    }
    git remote set-head origin -a >/dev/null 2>&1 || true
    base=$(branch_named "$detail")
    if [ -n "$base" ]; then
        is_a_branch "$base" || {
            printf 'could-not: %s has no branch %s.\n' "$repository" "$base" | reply "$id"
            say "could not: $repository has no branch $base"
            return
        }
    else
        base=$(git symbolic-ref --short -q refs/remotes/origin/HEAD) || base=
        base=${base#origin/}
    fi
    if [ -z "$base" ]; then
        # a repository with nothing in it yet: it gets its first commit
        base=main
        git checkout -q -B main && git commit -q --allow-empty -m "Begin" && git push -q origin main || {
            say "the empty repository $repository could not be begun"
            return
        }
        git fetch -q origin
    fi
    # written before and never sent, as when GitHub refused the push: it is
    # sent as it is, and not written a second time. If GitHub refuses it
    # again after a person sent it back, it is what is in it: it is written on
    # from there, below
    unsent=''
    if git rev-parse -q --verify "refs/heads/$branch" >/dev/null && ! git rev-parse -q --verify "origin/$branch" >/dev/null \
        && [ -n "$(git rev-list "origin/$base..$branch" 2>/dev/null)" ]; then
        git checkout -q -f "$branch" && git clean -qfd || return
        if [ -z "$why" ] || git push -q -f origin "$branch" 2>/dev/null; then
            said="It was written before, and is sent now."
            offer
            return
        fi
        unsent=yes
    fi
    from=origin/$base
    if [ -n "$why" ] && git rev-parse -q --verify "origin/$branch" >/dev/null; then from=origin/$branch; fi
    if [ -n "$unsent" ]; then
        # as changes that are not committed yet: what GitHub refused may be
        # in any commit, and has to be gone from all of them
        git reset -q --soft "$(git merge-base "origin/$base" HEAD)" || return
    else
        git checkout -q -f -B "$branch" "$from" && git clean -qfd || return
    fi
    before=$(git rev-parse HEAD)
    prompt="You are the builder in a small team that writes software. The repository $repository is checked out in this folder, on a branch of its own. Do this piece of work, and nothing beyond it:

$title

$piece"
    if [ -n "$why" ]; then
        prompt="$prompt

You wrote this once, and the tester or a person sent it back, saying:

$why"
    fi
    if [ -f CLAUDE.md ]; then
        # a repository that says how it is worked in: that holds, and not
        # what an office's small program is told
        prompt="$prompt

How this repository is worked in is said in its file CLAUDE.md. Read that first and keep to it. Your branch began at the branch $base, and is offered against it."
    else
        prompt="$prompt

How it will be run: on a small machine that has Python 3 with its standard library, sqlite and the usual shell tools, where nothing else can be installed. If the repository has an executable file named run at its top, that is started, and has to serve HTTP on the port that the environment variable PORT names. If it has none, its files are served as a plain website, which has to have an index.html at its top. Keep to whichever is there, and for something new choose the simpler."
    fi
    prompt="$prompt

Write the code and tests for it, and run them. Do not push, and do not open a pull request: that is done for you when you finish. End with a short paragraph, in plain words, that says what you did."
    said=$(claude -p "$prompt" --permission-mode bypassPermissions 2>&1) || {
        say "the assistant stopped: $(printf '%s\n' "$said" | tail -n 1)"
        sleep 60
        return
    }
    said=$(printf '%s\n' "$said" | tail -c 1500)
    git add -A
    git diff --cached --quiet || git commit -q -m "$title" || return
    if [ "$(git rev-parse HEAD)" = "$before" ]; then
        printf 'could-not: nothing in the repository was changed.\n\n%s\n' "$said" | reply "$id"
        say "could not: $title"
        return
    fi
    offer
}

pass() {
    open=$(open_pieces) || return 0
    # one that is offered, passed and waiting for a person to merge it, or
    # that could not be done, holds the rest of its own request and no other
    next=$(printf '%s\n' "$open" | sed -n 's/ sent-back$//p' | head -n 1)
    [ -n "$next" ] || next=$(printf '%s\n' "$open" | sed -n 's/ new$//p' | head -n 1)
    [ -n "$next" ] || return 0
    # a piece can take most of the hour a run has, and one that is cut off is
    # lost: later than a quarter of an hour into it, a new run begins it
    [ "$(($(date +%s) + 2100))" -lt "$ends" ] || exit 0
    detail=$(thread "$next") || return 0
    build "$next" "$detail" "$(state_of "$detail")"
    cd "$HOME" || exit 1
}
work
