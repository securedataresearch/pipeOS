# ---- The tester: tries the piece the builder offered. What works is
# merged; what does not is sent back with the reason, at most three times,
# and then a person is asked to look. Where the request said that a person
# merges (#389), what works is `passed` and nothing is merged: GitHub is
# asked on each round whether somebody merged it, and the team goes on then.
needs_the_assistant
needs_github

# merge_branch REPOSITORY BRANCH: merges the pull request of that branch, as
# one commit; one that is merged already is done. What stands against it goes
# where errors go.
merge_branch() {
    pull=$(pull_of "$1" "$2") || return
    case "$(printf '%s\n' "$pull" | jq -r 'if .merged_at then "merged" else .number end')" in
    merged) ;;
    '') echo "GitHub has no pull request for $2" >&2 && return 1 ;;
    *) gh api -X PUT "repos/$1/pulls/$(printf '%s\n' "$pull" | jq .number)/merge" -f merge_method=squash >/dev/null ;;
    esac
}

# try_it THREAD DETAIL
try_it() {
    id=$1 detail=$2
    subject=$(printf '%s\n' "$detail" | jq -r .thread.subject)
    title=${subject% \[*}
    repository=$(repository_of "$detail") || return
    piece=$(printf '%s\n' "$detail" | jq -r .thread.text | sed '1,/^$/d')
    url=$(printf '%s\n' "$detail" | jq -r '[.replies[].text | select(startswith("offered "))] | last | split("\n")[0] | ltrimstr("offered ")')
    times=$(printf '%s\n' "$detail" | jq '[.replies[].text | select(startswith("sent-back"))] | length')
    if [ "$times" -ge 3 ]; then
        printf 'could-not: this was sent back three times. Somebody should look at %s\n' "$url" | reply "$id"
        return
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
    git fetch -q --prune origin && git remote set-head origin -a >/dev/null 2>&1 || {
        say "the repository $repository could not be fetched"
        return
    }
    base=$(branch_named "$detail")
    if [ -n "$base" ]; then
        is_a_branch "$base" || {
            say "$repository has no branch $base"
            return
        }
        base=origin/$base
    else
        base=$(git symbolic-ref --short -q refs/remotes/origin/HEAD) || return
    fi
    # a person merged it before it was tried, and nothing was added since
    if person_merges "$detail" && git merge-base --is-ancestor "origin/$branch" "$base" 2>/dev/null; then
        printf 'merged %s\n\nIt is in already, all of it, so I did not try it.\n' "$url" | reply "$id" && say "in already: $title"
        return
    fi
    git checkout -q -f -B trying "origin/$branch" && git clean -qfd || {
        say "the branch $branch is not in $repository"
        return
    }
    prompt="You are the tester in a small team that writes software. The repository $repository is checked out in this folder, at what the builder offers for this piece of work:

$title

$piece

See what was changed, with: git diff $base...HEAD
Try it as somebody would who has to live with it: run its tests, and run the program itself if there is one. Change nothing, and do not merge."
    if [ -f CLAUDE.md ]; then
        # a repository that says how it is worked in says how it is tested
        prompt="$prompt

How this repository is worked in, and how its tests are run, is said in its file CLAUDE.md. Read that first and keep to it."
    fi
    prompt="$prompt

Say in a few plain sentences what you tried and what you found. Then end with one last line, which is exactly PASS, or FAIL: and the reason in one sentence."
    said=$(ask "" "$prompt" --permission-mode bypassPermissions) || {
        say "the assistant stopped: $(printf '%s\n' "$said" | tail -n 1)"
        sleep 60
        return
    }
    verdict=$(printf '%s\n' "$said" | tr -d '*`' | sed '/^[[:space:]]*$/d' | tail -n 1 | sed 's/^[[:space:]]*//')
    said=$(printf '%s\n' "$said" | tail -c 1500)
    case "$verdict" in
    PASS*)
        if person_merges "$detail"; then
            printf 'passed %s\n\n%s\n' "$url" "$said" | reply "$id" && say "passed, and a person merges it: $title"
            return
        fi
        refused=$(merge_branch "$repository" "$branch" 2>&1) || {
            printf 'could-not: it works, and GitHub did not merge it: %s\n' "$(printf '%s\n' "$refused" | tail -n 1)" | reply "$id"
            return
        }
        printf 'merged %s\n\n%s\n' "$url" "$said" | reply "$id" && say "merged: $title"
        ;;
    FAIL*)
        why=${verdict#FAIL}
        why=${why#:}
        printf 'sent-back%s\n\n%s\n' "$why" "$said" | reply "$id" && say "sent back: $title"
        ;;
    *)
        printf 'could-not: the tester did not say whether it works.\n\n%s\n' "$said" | reply "$id"
        ;;
    esac
}

# is_it_in THREAD DETAIL: a piece that passed and that a person merges. What
# GitHub says of its pull request is said on the board.
is_it_in() {
    url=$(printf '%s\n' "$2" | jq -r '[.replies[].text | select(startswith("passed "))] | last | split("\n")[0] | ltrimstr("passed ")')
    # https://github.com/OWNER/REPOSITORY/pull/N
    at=${url#https://github.com/}
    case "$(gh api "repos/${at%/pull/*}/pulls/${at##*/}" --jq 'if .merged then "merged" else .state end' 2>/dev/null)" in
    merged) printf 'merged %s\n\nA person merged it.\n' "$url" | reply "$1" && say "a person merged: $url" ;;
    closed) printf 'could-not: the pull request was closed and not merged: %s\n' "$url" | reply "$1" ;;
    esac
}

# Every request's first open piece is looked at, so one that waits for a
# person holds up no other request.
pass() {
    open=$(open_pieces) || return 0
    for one in $(printf '%s\n' "$open" | tr ' ' ':'); do
        # as it is now: trying the one before may have taken a while
        detail=$(thread "${one%:*}") || return 0
        case "$(state_of "$detail")" in
        offered)
            # one that names another box is that one's, whoever asked it
            case $(tester_named "$detail") in
            '' | "$BOX") ;;
            *) continue ;;
            esac
            time_for_a_piece
            try_it "${one%:*}" "$detail"
            ;;
        passed) is_it_in "${one%:*}" "$detail" ;;
        esac
        cd "$HOME" || exit 1
    done
}
work
