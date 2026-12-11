# The core

Status: **draft for review** (issue #385). Nothing here is built.

The core is what every box runs and what the reliability promise covers. If a
thing is not on this list it is an add-on, a lab tool, or gone. A single box
and a cluster run the same core; a box by itself is a cluster of one
(`docs/cluster.md`).

How to read the "from today" columns: **carry** means today's code is brought
in and reviewed as new code; **rebuild** means the part is written again and
today's code is reference only; **new** means nothing exists; **drop** means it
does not come along. Line counts are from the current version at commit
`19c634b`. The fate of each file is a proposal based on the 2026-12-07 size
research and the file's own description, not on a full read of every file.

## 1. The parts

| # | Part | What the owner gets | From today |
|---|---|---|---|
| 1 | Jobs and schedule | A job is a command or an assistant-built script, run on days and times in local time, with history (#386, #388, #392) | carry the schedule and job rules; rebuild the runner |
| 2 | Review and requests | Results wait for a Reviewer; staff ask for jobs (#389, #390) | new |
| 3 | Storage share | Inputs read from the office's server, read-only; approved results on the box's own share (#393) | carry |
| 4 | Users, roles and sign-in | Owner, Reviewer, Viewer; two Owners at most per box; a recovery code (#391) | rebuild |
| 5 | Secrets vault | Secrets for jobs, kept encrypted | carry |
| 6 | Usage and spending caps | What the assistant has cost, and a cap that never stops a script job | carry |
| 7 | Files browser | Look at what is on the box from the dashboard | carry |
| 8 | Backup | To a USB drive, a folder on the office's server, or a second disk (#243) | carry, re-scoped |
| 9 | Updates | Ask first; whole versions; two slots; return by itself; go back (#368) | rebuild |
| 10 | Health check | One verdict, with reasons (#394) | rebuild |
| 11 | Notices | Every notice in the dashboard, kept and acknowledged; a daily summary (#396) | new |
| 12 | Setup | The first hour, from a phone or a laptop (#398) | rebuild |
| 13 | Clustering | Equal boxes, one address, add a box from the dashboard (#425) | carry the primitive; rebuild what sits on it |
| 14 | Owner manual | One screen per routine task, on the box (#422) | new |
| 15 | What leaves this box | One page listing every service that sends data (#397) | new |

Built in, and off until the owner turns it on:

| Part | What it is | From today |
|---|---|---|
| The assistant | Builds and tests a job from a form; called back when a job breaks (#387, #405). No chat. | rebuild around a provider choice |
| pipe | Messages to the owner, for owners who use pipe | carry the daemon; drop the agent loop |
| A terminal | Behind an "advanced" switch (#395) | carry, off by default |

## 2. Services

| Today | Next | Note |
|---|---|---|
| `pipeos-web` | core, rebuild | The dashboard and its API. |
| `pipeos-identity` | core, carry | The box's permanent id from its hardware. |
| `pipeos-firewall` | core, carry | Local network only. |
| `pipeos-mdns` | core, carry and change | Announces the box's own name; `pipeos.local` by one holder (#428). |
| `pipeos-vault` | core, carry | |
| `pipeos-nas` | core, carry | The storage share; runs when the share is on. |
| `pipeos-workspace` | core, carry | Mounts the data volume. |
| `watchdog` | core, change | Fed only while the box is healthy, so a hang leads to a restart (#375). |
| `pipeos-selfcheck` | replaced | By the health check, which ends in a verdict within a time limit. |
| scheduler (today a cron tick) | core, rebuild | Runs jobs; records history. |
| notices, review | core, new | |
| `pipe-daemon` | built in, off | |
| `pipeos-terminals` | built in, off | |
| `sshd` | built in, off (proposed) | See question 1. |
| `pipeos-hot` | drop (proposed) | See question 3. |
| `pipeos-assistant` | drop | The assistant chat is not in the core. |
| `pipebox-listener` | drop | An agent answering pipe messages is a lab tool. |
| `pipeos-stream` | add-on, later | |

## 3. Pages

| Today | Next |
|---|---|
| Overview | core |
| Schedule | core, as **Jobs** |
| — | core, new: **Review**, **Requests**, **Notices**, **What leaves this box** |
| Files, Secrets, Usage, Users, Updates | core |
| System | core: health, backup, restart |
| Setup | core, rebuilt as the first hour |
| Docs | core, as the owner manual |
| Cluster | core; shown only when there is more than one box (#429) |
| Services | folded into settings; the core has no list of services to toggle |
| Pipe | a section of settings |
| Assistant (chat) | dropped |
| Streaming, Network | add-ons, later |

## 4. Commands

Every command goes through the same rules as the dashboard (#392); none is a
second way to do a thing.

- **Core:** `status`, `health` (today `verify`), `schedule`, `usage`, `vault`
  and `secrets`, `backup`, `share` (today `nas`), `user`, `updates`, `cluster`.
- **Dropped, replaced by slots and whole versions:** `selfupdate`, `flash`,
  `sync-media`, `pkg`, `snapshot`, `rollback`, `known-good`, `baseline`,
  `save`, `diff`.
- **Development boxes only, clearly marked (#378):** `deploy-overlay`.
- **Dropped with their feature:** `card`, `work`, `lan`, `assistant`,
  `watchdog`, `firewall`, `unclaim`.

## 5. Today's code, file by file

On-box scripts (`overlay/usr/local/bin`, 8,807 lines):

| File | Lines | Fate |
|---|---|---|
| `pipeos` | 730 | rebuild as a thin front end to the same rules as the dashboard |
| `pipeos-selfcheck` | 1,203 | rebuild as the health check; about a third checks fleet matters and goes |
| `pipeos-flash`, `pipeos-selfupdate`, `pipeos-sync-media`, `pipeos-deploy-overlay`, `pipeos-save` | 2,182 | drop; replaced by slots, the installer and whole versions |
| `pipeos-schedule-run` | 298 | rebuild (job runner) |
| `pipeos-backup`, `pipeos-restore-work` | 382 | carry, re-scoped to #243 |
| `pipeos-user`, `pipeos-firewall`, `pipeos-tls-init` | 356 | carry |
| `pipebox-setup` | 201 | rebuild as the first hour |
| `pipebox-card` | 802 | drop; settings replace the card |
| `pipeos-work` | 176 | drop with the hot set (question 3) |
| `pipebox-cohort-watch`, `pipebox-listener`, `pipebox-gh-notify`, `pipebox-claude-trust`, `pipeos-claude-attach` | 1,753 | drop; lab agent tools |
| `pipeos-assistant-run`, `pipeos-assistant-claude` | 126 | drop with the chat |
| `pipeos-stream-run` | 261 | add-on, later |
| `dev-push`, `extra-add`, `cargo` | 239 | drop; development on a box |
| `pipeos-term-run`, `pipeos-serial-getty`, `pipeos-reboot-firmware` | 74 | carry |

Timed jobs: `pipeos-gc`, `pipeos-worksweep`, `pipeos-checkout-refresh`,
`pipebox-report`, `pipebox-gh-notify`, `pipeos-autosave` and
`pipeos-work-flush` are dropped. Log rotation and the backup schedule stay.

Web layer (`overlay/usr/local/share/pipeos/web`, 14,251 lines):

| File | Lines | Fate |
|---|---|---|
| `webd.py` | 5,665 | rebuild: server, sign-in, sessions, roles. Handlers are carried part by part. |
| `static/app.js`, `style.css`, `index.html`, `copy.js` | 3,597 | rebuild on the style guide (#423) |
| `cluster.py` | 1,319 | carry the mutual-TLS primitive; rebuild membership and what a box may ask another |
| `ledger.py` | 854 | carry (usage and caps) |
| `vault.py` | 679 | carry |
| `mdnsd.py`, `lanid.py` | 781 | carry and change for the name holder |
| `schedctl.py`, `schedtick.py`, `cronspec.py`, `jobspec.py` | 732 | carry (one set of job rules) |
| `updates.py` | 346 | rebuild |
| `nasctl.py` | 49 | carry |
| `lan.py` | 229 | add-on, later (network view) |

Each carried file is checked against the known defects of the frozen version
(#406 to #420) before it lands, and gets a test for any that touch it.

## 6. Packages

Today's image lists 71 packages. Proposed rule: a package is in the core image
only if a core part calls it.

- **Stay:** the base system, `python3`, `openssl`, `ca-certificates`,
  `chrony`, `nftables`, `rsync`, `samba-server`, `samba-common-tools`,
  `e2fsprogs`, `sfdisk`, `partx`, `util-linux-misc`, `smartmontools`,
  `nvme-cli`, `doas`, `curl`, `coreutils`, `pipe`.
- **Built in with their part:** `claude-code` (the assistant), `ttyd` (the
  terminal), `openssh`.
- **Go with streaming:** `chromium`, `chromium-swiftshader`, `ffmpeg`, `xvfb`,
  the fonts, `intel-media-driver`, `libva`, `libva-utils`,
  `mesa-vulkan-intel`.
- **Go:** `cmatrix`, `figlet`, `fortune`, `nethack`, `sl`; `netgaze` (network
  view add-on); `hermes-agent`; `git`, `github-cli`.
- **To check one by one against the rule:** `bash`, `jq`, `tmux`, `vim`,
  `htop`, `iftop`, `iperf3`, `mtr`, `ncdu`, `nmap`, `tcpdump`, `bind-tools`,
  `ethtool`, `pciutils`, `usbutils`, `dmidecode`, `tree`, `ripgrep`, `gawk`,
  `less`, `file`, `findutils`, `diffutils`, `grep`, `sed`, `dbus`, `libgcc`,
  `libstdc++`.

## 7. Questions for Sam

1. **ssh.** Today management prefers ssh keys. Proposed: `sshd` is in the
   image and off; the Owner turns it on behind the advanced switch.
2. **Where the system lives: a USB stick or the internal drive.** Today a box
   runs from a USB stick, and the data volume is the rest of that stick. The
   decisions so far say today's boxes move "on new USB sticks" (#384) and that
   the previous version stays "on the boot media" (#374). The network install
   (#431) and the installer (#426) were written as installing onto "the
   machine's own disk", which has not been decided. Proposed: on shipped
   boxes the system and the data live on the internal drive, and a stick is
   only how the installer arrives. This settles the boot design, so it needs
   an answer before that document is written.
3. **The in-memory working set** (`pipeos-hot`, `pipeos-work`). It keeps logs
   and state in memory and writes them out hourly, to spare the stick. It
   carries a known defect (#413). Proposed: drop it if the answer to question
   2 is the internal drive; keep and fix it if boxes still run from a stick.
4. **A support toolkit.** The diagnostic packages are useful when something is
   wrong and nobody can log in to add them. Proposed: none in the image; the
   health check's report is what an owner sends.
5. **Other assistants.** `hermes-agent` is in today's image. Proposed: gone;
   the assistant choice is Claude, Antigravity or a compatible endpoint (#405).
