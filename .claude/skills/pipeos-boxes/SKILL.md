---
name: pipeos-boxes
description: Look after Sam's pipeOS W27 boxes from this workstation - see whether each box is up and on which version, read why one is not, and run the box's own commands over ssh once an Owner has turned ssh on. Use for "are the boxes up", "which version is box 3 on", "why is that box silent", "update the boxes", "make the team", "what did the job say". Not for the old version's boxes (that is the pipeos-fleet skill on main).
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
| go back a version | `pipeos go-back`, read what it says, then `pipeos go-back --yes` |
| give a box a role | `pipeos role NAME` |
| turn the assistant or the board on | `pipeos assistant on`, `pipeos board on` |
| why did a job fail | `pipeos jobs`, then `pipeos log` |
| what a job asked to reach | `pipeos asked`, and `pipeos allow JOB SITE` only when Sam said yes to that site |
| turn ssh off again | `pipeos remote off` |

## Rules

- Update one box at a time, and only to a version Sam shipped. Nothing is
  installed that the version list does not offer.
- Change nothing by hand underneath the commands. The system is read-only
  and what is changed around it is gone at the next start.
- Keys and passwords are typed by Sam into the pages. Do not ask for
  them, and do not put one in a command line or a file.
- Over ssh the box refuses what only its pages may ask: accounts,
  passwords, the recovery code, and the box's own keys. That is meant.
- A box whose pages never came up has no ssh either. Read its port 80 and
  ask Sam what its screen says.
