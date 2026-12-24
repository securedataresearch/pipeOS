# ---- The coordinator: turns what a person asked for, on this box's first
# page, into pieces of work, and puts each on the board for the builder.
needs_the_assistant
mkdir -p "$HOME/plans"

# plan ID: has the assistant split what was asked into pieces, and keeps
# them in plans/ID.json as [{"title": ..., "work": ...}]. An answer that
# cannot be read as that makes one piece of the whole.
plan() {
    asked=$(jq -r .text "$ASKED/$1.json")
    prompt="You are the coordinator of a small team that writes software. A person in an office asked for this:

$asked

Split it into the fewest pieces of work that still make sense, at most 5. Each piece is one pull request that a programmer can write and a tester can try by itself, and they are done in the order you give. A small request is one piece. Say everything a programmer needs who has not read the request. Answer with JSON and nothing else: a list of objects, each with \"title\" (a few words) and \"work\" (what to do, and how to tell that it is done)."
    # not --bare: with that, Claude Code reads no subscription's token, and a
    # box that holds only that is "Not logged in"
    answer=$(claude -p "$prompt" --tools "" 2>&1) || {
        say "the assistant did not answer: $(printf '%s\n' "$answer" | tail -n 1)"
        sleep 60
        return 1
    }
    ANSWER=$answer ASKED_FOR=$asked python3 -I -c '
import json, os
answer, asked = os.environ["ANSWER"], os.environ["ASKED_FOR"]
try:
    pieces = json.loads(answer[answer.index("["):answer.rindex("]") + 1])
    pieces = [{"title": str(p["title"])[:90], "work": str(p["work"])[:6000]} for p in pieces][:5]
    assert pieces and all(p["title"].strip() and p["work"].strip() for p in pieces)
except Exception:
    pieces = [{"title": " ".join(asked.split())[:60], "work": asked}]
for p in pieces:
    p["title"] = " ".join(p["title"].split())
print(json.dumps(pieces))' > "$HOME/plans/$1.new" && mv "$HOME/plans/$1.new" "$HOME/plans/$1.json"
}

pass() {
    for file in "$ASKED"/*.json; do
        [ -e "$file" ] || continue
        id=$(basename "$file" .json)
        [ -e "$HOME/plans/$id.done" ] && continue
        [ -s "$HOME/plans/$id.json" ] || plan "$id" || return 0
        list=$(threads) || {
            say "the board cannot be read"
            return 0
        }
        many=$(jq length "$HOME/plans/$id.json")
        n=0
        while [ "$n" -lt "$many" ]; do
            n=$((n + 1))
            mark="[$id $n/$many]"
            # there already, from a pass that was cut short
            if printf '%s\n' "$list" | jq -e --arg mark "$mark" 'any(.threads[]?; .subject | endswith($mark))' >/dev/null; then
                continue
            fi
            title=$(jq -r ".[$((n - 1))].title" "$HOME/plans/$id.json")
            {
                echo "repository: $(jq -r .repository "$file")"
                jq -r 'select((.branch // "") != "") | "branch: " + .branch' "$file"
                jq -r 'select(.person_merges == true) | "merges: a person"' "$file"
                echo "asked by: $(jq -r .by "$file")"
                echo
                jq -r ".[$((n - 1))].work" "$HOME/plans/$id.json"
            } | post "$title $mark" || {
                say "the board did not take: $title"
                return 0
            }
            say "handed out: $title $mark"
        done
        : > "$HOME/plans/$id.done"
    done
}
work
