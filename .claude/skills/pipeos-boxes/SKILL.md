---
name: pipeos-boxes
description: Look after Sam's pipeOS W27 boxes from this workstation, so that nobody has to open their pages - see whether each box is up and on which version, read why one is not, and over ssh run the box's commands and press any button of its pages (accept boxes, make the team, hand over keys, ask the team). Use for "are the boxes up", "which version is box 3 on", "why is that box silent", "update the boxes", "make the team", "what did the job say". Not for the old version's boxes (that is the pipeos-fleet skill on main).
---

# Looking after W27 boxes

A W27 box has two ways in, and no other. Its pages, which a person uses.
And ssh, which is **off until an Owner turns it on** with one public key
(Secrets page, "Managing this box from another computer"). Over ssh you
are the user `manage`: not root, and able to run the `pipeos` commands,
each of which does what a button on the pages does.

## What needs no key

Every box answers these to anyone on its network.

    curl -sk -m 5 https://ADDRESS/ready

- `ready` and `version X`: its pages are served.
- `not ready`, `waits for ...`: it started and cannot serve them; the line
  says why. In that state the same is on `http://ADDRESS/ready` (port 80)
  and on the box's own screen. A box before 2026.12.2 answers with a page,
  not these lines.
- no answer on 443 but a ping: read port 80. No answer to a ping: it is
  off, or has no address.

To find the boxes: `getent hosts pipeos.local` gives the one that holds
the name; `ip neigh` after a ping of the subnet shows the rest (Sam's
boxes are on Mellanox cards, whose addresses begin `24:8a:07`).

## With the key

The key is `~/.ssh/pipeos-boxes` on Sam's workstation. Its public half is
what Sam pastes on the Secrets page; the private half never leaves this
machine and goes in no file of the repository.

A box nobody has opened in a browser: the public half as the file
`pipeos-ssh-key.pub` at the top of the stick's first partition (the one a
computer shows as `PIPEOS-BOOT`) turns ssh on for it at the box's next
start. Copying it there is Sam's, or mine with the stick mounted by Sam;
writing a stick needs him.

    ssh -i ~/.ssh/pipeos-boxes manage@NAME.local pipeos COMMAND

`pipeos` with no command lists them all. The round of a cluster, for each
box:

    pipeos health        pass, or what failed and why
    pipeos versions      the version running, and what became of the last update
    pipeos role          what the box does in a team
    pipeos jobs          every job, when it runs next, how it last went
    pipeos log           the last of what the dashboard wrote about itself

What Sam asks for, and the command:

| Asked | Command |
|---|---|
| is there a newer version | `pipeos look`, then `pipeos updates` |
| install it on this box | `pipeos upgrade` (the box restarts; wait for `/ready` to say the new version before the next box) |
| install it on every box of the cluster | `pipeos press /updates/everywhere` on one box, then `pipeos show /updates` until it says where it is; it stops at the first box that does not come back healthy (boxes from 2026.12.4 on) |
| go back a version | `pipeos go-back`, read what it says, then `pipeos go-back --yes` |
| give a box a role | `pipeos role NAME` |
| turn the assistant or the board on | `pipeos assistant on`, `pipeos board on` |
| give the box a C compiler, make and Rust (some minutes, 1 GB) | `pipeos tools on` |
| why did a job fail | `pipeos jobs`, then `pipeos log` |
| what a job asked to reach | `pipeos asked`, and `pipeos allow JOB SITE` only when Sam said yes to that site |
| turn ssh off again | `pipeos remote off` |

## Any page, any button

Whatever has no command of its own is done as the pages do it:

    pipeos show PATH                      the page, as words
    pipeos press PATH FIELD=VALUE ...     one of its buttons

`show` prints each form as `[press PATH`, its fields, `]`: that is what
`press` takes. `pipeos pages` lists every path. Over ssh you are taken
for an Owner. `press` ends with "done" when the button did its work, and
otherwise prints the page, which says why not, and fails.

| Asked | Command |
|---|---|
| how is the cluster | `pipeos show /cluster` |
| accept the boxes that wait | `pipeos show /` gives each one's id and check digits; `pipeos press /cluster/accept ID=on ID=on` once Sam confirmed the digits are on those boxes' screens |
| make the team | `pipeos press /cluster/team` (every box on the same version first) |
| hand every box a key | `pipeos press /secrets/keep name=GH_TOKEN everywhere=on value=-` with the key piped in from Sam's file |
| have the boxes' assistants use Sam's Claude subscription | the same with `name=CLAUDE_CODE_OAUTH_TOKEN` (`claude setup-token` makes it; Sam runs that). A box that holds it uses it, and not `ANTHROPIC_API_KEY` (boxes from 2026.12.4 on) |
| give every box its own name at pipe | `pipeos press /secrets/pipe value=-` with the cluster key (`PIPE_CLUSTER_KEY=` in Sam's file) piped in. Not `PIPE_RELAY_TOKEN`: that is one name's key, and boxes that share it are one name |
| ask the team | `pipeos press /team/ask 'text=...' repository=owner/name` on the coordinator. For pipeOS itself add `branch=next person=on`: the work is offered against `next`, the tester says `passed` and merges nothing, and the team goes on once the pull request is merged from here, after `sh scripts/ci.sh` passed here (boxes from 2026.12.5 on) |
| send a piece back that failed here | a reply in its thread on the board that begins `sent-back:` and the reason, with the output under it |
| what the team's job says | `pipeos show '/jobs/one?job=team'` |

## Rules

- Update one box at a time, and only to a version Sam shipped. Nothing is
  installed that the version list does not offer.
- Change nothing by hand underneath the commands. The system is read-only
  and what is changed around it is gone at the next start.
- Keys come from the file Sam named (`~/pipeos-team-keys`) and from
  nowhere else. A key is piped in (`value=-`), never put in a command
  line, never printed, never copied to another file. Passwords are Sam's
  alone: do not ask for one.
- Over ssh the box refuses what is a person's: claiming a box, signing
  in, accounts, passwords and the recovery code. That is meant; those are
  done in a browser.
- A box whose pages never came up has no ssh either. Read its port 80 and
  ask Sam what its screen says.
