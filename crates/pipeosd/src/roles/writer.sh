# ---- Writes the script an Owner asked for (#387), in a job of its own.
# What it is given is the file `prompt`, which the box wrote: the task, the
# names of the box's programs, and the files the Owner named. The assistant
# has no tool that reads this box or runs anything on it, so that file is
# all it sees, and it never sees the key it is paid for with. It may ask
# for a page of a site, which the box refuses unless an Owner allowed that
# site for this job. What it answers is left in the file `answer`.
cd "$HOME" || exit 1
command -v claude >/dev/null 2>&1 || { echo "the assistant is off"; exit 3; }
if [ -n "${CLAUDE_CODE_OAUTH_TOKEN:-}" ]; then unset ANTHROPIC_API_KEY; fi
[ -n "${ANTHROPIC_API_KEY:-}${CLAUDE_CODE_OAUTH_TOKEN:-}" ] || { echo "this box has no Claude key"; exit 3; }
ask '' --tools WebFetch --allowedTools WebFetch --strict-mcp-config < prompt > answer \
    || { tail -n 3 answer; exit 1; }
echo "the assistant has answered"
