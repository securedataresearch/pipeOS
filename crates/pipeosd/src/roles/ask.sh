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
