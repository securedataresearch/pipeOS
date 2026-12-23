# ---- The runner: what the tester merged is running here within a minute,
# at an address anyone in the office can open. A repository with an
# executable file named run at its top is started with that, which serves
# on the port in PORT; any other is served as a plain website. What ran
# before is stopped. It is a copy of the files without their history.
# A repository that has neither is nothing an office opens: it is left
# alone, and its piece stays merged.
needs_github
port=8080
address="http://$BOX.local:$port"
app=''
# the pieces left alone in this run, so that each is said once
left=' '

stop() {
    [ -n "$app" ] || return 0
    kill -TERM -- "-$app" 2>/dev/null
    sleep 1
    kill -KILL -- "-$app" 2>/dev/null
    app=''
}
# Starts what is in the folder app, and says whether it stayed up.
start() {
    stop
    cd "$HOME/app" || return 1
    if [ -x ./run ]; then
        PORT=$port setsid ./run >> "$HOME/app.log" 2>&1 &
    else
        setsid python3 -m http.server "$port" >> "$HOME/app.log" 2>&1 &
    fi
    app=$!
    cd "$HOME" || exit 1
    sleep 3
    kill -0 "$app" 2>/dev/null
}

# put_out THREAD DETAIL
put_out() {
    id=$1 detail=$2
    case "$left" in *" $id "*) return ;; esac
    repository=$(repository_of "$detail") || return
    dir=$HOME/work/$repository
    if [ ! -d "$dir/.git" ]; then
        mkdir -p "$(dirname "$dir")"
        git clone -q "https://github.com/$repository.git" "$dir" || {
            say "the repository $repository could not be fetched"
            sleep 60
            return
        }
    fi
    git -C "$dir" fetch -q --prune origin && git -C "$dir" remote set-head origin -a >/dev/null 2>&1 || {
        say "the repository $repository could not be fetched"
        return
    }
    tree=$(branch_named "$detail")
    tree=origin/${tree:-HEAD}
    if [ -z "$(git -C "$dir" ls-tree --name-only "$tree" run index.html 2>/dev/null)" ]; then
        left="$left$id "
        say "not put out: $repository has no file named run and no index.html, so there is nothing to open"
        return
    fi
    rm -rf "$HOME/app.new" && mkdir "$HOME/app.new" && git -C "$dir" archive "$tree" | tar -x -C "$HOME/app.new" || {
        say "what was merged in $repository could not be laid out"
        return
    }
    stop
    rm -rf "$HOME/app" && mv "$HOME/app.new" "$HOME/app" || return
    if start; then
        printf 'running %s\n' "$address" | reply "$id" && say "running: $repository at $address"
    else
        printf 'could-not: what was merged does not start.\n\n%s\n' "$(tail -c 1000 "$HOME/app.log")" | reply "$id"
    fi
}

pass() {
    for id in $(pieces); do
        detail=$(thread "$id") || return 0
        [ "$(state_of "$detail")" = merged ] && put_out "$id" "$detail"
    done
    # what stopped by itself is started again
    if [ -d "$HOME/app" ] && { [ -z "$app" ] || ! kill -0 "$app" 2>/dev/null; }; then
        app=''
        start || say "what is put out does not stay up: $(tail -n 1 "$HOME/app.log")"
    fi
}
: > "$HOME/app.log"
work
