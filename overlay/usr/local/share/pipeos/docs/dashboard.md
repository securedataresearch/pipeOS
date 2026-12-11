# The dashboard

Everything the box can do is on this page, one view per item in the side
panel (bottom tab bar on a phone).

## Overview

The cockpit: last boot verdict, uptime, disk, CPU load and temperature, plus
an alerts strip when something needs attention. **re-check now** runs a
read-only health check on demand. The full boot report is under Services.

## Streaming

Configure the video pipeline and its providers. See the Streaming page in
these docs for the details and the settled bitrates.

## Assistant

Pick the assistant backend the box runs (Claude or Hermes) and open the
browser terminal — the assistant's front door. It is on from the claim and
opens at `/terminal/` with the dashboard's own sign-in — no second prompt,
and the terminal itself listens only on the box's loopback; every
browser and every user terminal lands in the one conversation. **Open
terminal** in the sidebar goes there too.

## Files

A file explorer over `/data` and any mounted external drives: upload
(drag & drop works), download files or whole folders as `.tar.gz`, move,
rename, mkdir, delete. A chat pane rides along when Claude is enabled.

## Services

One switch per service. Switches write the persistent config and start or
stop the service immediately; what is on here is what starts at boot.

## Users

Admin only. Add dashboard accounts with the **admin** or **viewer** role,
reset passwords, disable or delete accounts. Viewers see everything and can
change nothing — the server enforces it, the grey controls are just the
honest signal.

## Schedule

Jobs the Machine runs on its own: a time (cron, box clock = UTC — or
**manual**: leave the time blank and the job runs only when you press Run
now), a prompt, a working dir under `/data`, which assistant. A job can
run a **script** instead of the assistant: a command line run by `sh` in the
working dir — no assistant, no tokens, and no usage cap ever pauses it. One job at a time;
each run DMs you over pipe when it starts and ends and writes its own log
(`Log` on the row, or Logs under System as `schedule-<job>`). Pause,
resume, run now, edit, delete. When the monthly usage cap is reached
nothing starts until the cap is raised.

## Secrets

Everything the Machine keeps to itself, in one sealed file: listed by
name, never by value. Add a secret a job needs; reveal one after re-typing
your password; delete one. If the stick booted in a different box the page
says *locked* and asks for the recovery phrase. The manual's Secrets page
has the whole story.

## Usage

What this Machine spent on its assistant: today, 7 days, 30 days, this
month; a chart per day; who spent it (the assistant, the dashboard chat,
each scheduled job, each pipe peer's conversation). Every figure is an
estimate from the published rates shipped with the box; the provider's
bill is authoritative. Admins set a **monthly cap**: one DM at 80%, and
at 100% scheduled jobs pause (a session you are sitting in is only
warned) until the cap is raised or the month turns. Each scheduled job
can carry **its own cap** too (Usage → each agent's own cap, or the
Schedule form): at 100% of its own spend that one job pauses and the
rest keep running. The most restrictive cap wins, and every pause says
which cap it was — on this page, in the DM, and in the job's log.

## Network and System

**Machines on this network** lists every Machine that answers on the LAN,
with a **Claim** link on the unclaimed ones. A Machine this box has seen
before but that is not answering now shows grey — *off · last seen …* —
with its last address and MAC and a **Wake** button, which sends a
magic packet (wake-on-lan). The box is back in the list within a minute
if its BIOS allows waking; the manual's hardware page has the switch.

Live metrics: addresses, throughput, CPU/memory/disk history as 24-hour
charts. **Save state now** (System) writes the current config to the boot
media without waiting for the 15-minute autosave.
