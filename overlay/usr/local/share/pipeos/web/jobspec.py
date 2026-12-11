"""jobspec — what a scheduled job runs.

Validated in one place for the dashboard (webd.schedule_upsert) and the
operator verb (schedctl), so the two can never disagree:

    kind      "assistant" (a prompt for the box's assistant — the default,
              and not written to the job) or "script" (a command run by sh:
              no assistant, no tokens, never paused by a usage cap)
    prompt    the assistant job's prompt, up to PROMPT_MAX characters
    command   the script job's command line, up to COMMAND_MAX characters

Stdlib only.
"""

KINDS = ("assistant", "script")
COMMAND_MAX = 4000
PROMPT_MAX = 8000


def is_script(job):
    return job.get("kind") == "script"


def apply(job, fields, prompt_max=PROMPT_MAX):
    """Fold `fields` (kind, command, prompt — only the ones present change)
    into `job`. Returns "" or why not. `prompt_max`: the operator verb has
    always taken a longer prompt than the dashboard's form."""
    if "kind" in fields:
        if fields["kind"] not in KINDS:
            return "kind is one of: " + ", ".join(KINDS)
        job["kind"] = fields["kind"]
    if "command" in fields:
        c = fields["command"]
        if not isinstance(c, str) or len(c) > COMMAND_MAX or "\0" in c:
            return "a command, up to %d characters" % COMMAND_MAX
        job["command"] = c.strip()
    if "prompt" in fields:
        p = fields["prompt"]
        if not isinstance(p, str) or len(p) > prompt_max or "\0" in p:
            return "a prompt, up to %d characters" % prompt_max
        job["prompt"] = p.strip()
    if is_script(job):
        if not job.get("command"):
            return "a script job needs a command"
        job["prompt"] = ""          # what it was asked as an assistant job is not kept, or shown, once it runs a command
    else:
        job.pop("kind", None)       # the default is not written: a job made before script jobs reads the same
        job.pop("command", None)
        if not job.get("prompt"):
            return "a prompt, up to %d characters" % prompt_max
    return ""
