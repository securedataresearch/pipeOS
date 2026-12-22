# ---- The tester: tries the piece the builder offered. What works is
# merged; what does not is sent back with the reason, at most three times,
# and then a person is asked to look.
needs_the_assistant
needs_github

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
    base=$(git symbolic-ref --short -q refs/remotes/origin/HEAD) || return
    git checkout -q -f -B trying "origin/$branch" && git clean -qfd || {
        say "the branch $branch is not in $repository"
        return
    }
    prompt="You are the tester in a small team that writes software. The repository $repository is checked out in this folder, at what the builder offers for this piece of work:

$title

$piece

See what was changed, with: git diff $base...HEAD
Try it as somebody would who has to live with it: run its tests, and run the program itself if there is one. Change nothing, and do not merge. Say in a few plain sentences what you tried and what you found. Then end with one last line, which is exactly PASS, or FAIL: and the reason in one sentence."
    said=$(claude -p "$prompt" --permission-mode bypassPermissions 2>&1) || {
        say "the assistant stopped: $(printf '%s\n' "$said" | tail -n 1)"
        sleep 60
        return
    }
    verdict=$(printf '%s\n' "$said" | tr -d '*`' | sed '/^[[:space:]]*$/d' | tail -n 1 | sed 's/^[[:space:]]*//')
    said=$(printf '%s\n' "$said" | tail -c 1500)
    case "$verdict" in
    PASS*)
        refused=$(gh pr merge "$branch" --repo "$repository" --squash 2>&1) || {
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

pass() {
    for id in $(pieces); do
        detail=$(thread "$id") || return 0
        case "$(state_of "$detail")" in
        merged | running) continue ;;
        offered) try_it "$id" "$detail" ;;
        esac
        cd "$HOME" || exit 1
        return 0
    done
}
work
