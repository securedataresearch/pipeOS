# The core

Status: **accepted, open to change in review** (#385, decided 2026-12-10).
Each part is built when its issue is worked; `README.md` says what is there.

The core is what every box runs and what the reliability promise covers. If a
thing is not on this list it is an add-on, a lab tool, or gone. A single box
and a cluster run the same core; a box by itself is a cluster of one
(`docs/cluster.md`).

**The whole core is written in Rust (decided 2026-12-11, section 8).** None of
today's Python or shell is brought in as code.

How to read the "from today" columns: **carry** means the part keeps today's
behaviour and is rewritten in Rust from today's code, which is the reference
for what it must do; **rebuild** means the part is designed again and today's
code is reference only; **new** means nothing exists; **drop** means it
does not come along. Line counts are from the current version at commit
`19c634b`. The fate of each file is a proposal based on the 2026-12-07 size
research and the file's own description, not on a full read of every file.

## 1. The parts

| # | Part | What the owner gets | From today |
|---|---|---|---|
| 1 | Jobs and schedule | A job is a command or an assistant-built script, run on days and times in local time, with history (#386, #388) | carry the schedule and job rules; rebuild the runner |
| 2 | Review and requests | Results wait for a Reviewer; staff ask for jobs (#389, #390) | new |
| 3 | Storage share | Inputs read from the office's server, read-only; approved results on the box's own share. After W27 (#551); until then the Files page | later |
| 4 | Users, roles and sign-in | Owner, Reviewer, Viewer; two Owners at most per box; a recovery code (#391) | rebuild |
| 5 | Secrets vault | Secrets for jobs, kept encrypted; the key is sealed to the machine's TPM (#439) | carry, change how it is sealed |
| 6 | Usage and spending caps | What the assistant has cost, and a cap for the month and the day that never stops a script job | carry |
| 7 | Files browser | Work with the files on the box from the dashboard, with a bin for what is deleted (#521) | rebuild |
| 8 | Backup | To a USB drive, a folder on the office's server, or a second disk (#243) | carry, re-scoped |
| 9 | Updates | Ask first; whole versions; two slots; return by itself; go back (#376, #377) | rebuild |
| 10 | Health check | One verdict, with reasons (#394) | rebuild |
| 11 | Notices | Every notice in the dashboard, kept and acknowledged; a daily summary (#396) | new |
| 12 | Setup | The first hour, from a laptop (#398) | rebuild |
| 13 | Clustering | Equal boxes, one address, add a box from the dashboard (#400) | carry the primitive; rebuild what sits on it |
| 14 | Owner manual | One screen per routine task, on the box (#422) | new |
| 15 | What leaves this box | One page listing every service that sends data (#397) | new |

Built in, and off until the owner turns it on:

| Part | What it is | From today |
|---|---|---|
| The assistant | Builds and tests a job from a form; called back when a job breaks (#387, #405). No chat. A box with no assistant chosen works fully; only the form is absent. | rebuild around a provider choice |
| pipe | Messages to the owner, for owners who use pipe | carry the daemon; drop the agent loop |
| A terminal | Off. An Owner turns it on for a named person, who gets their own unprivileged user; never a root shell (#440) | rebuild |

## 2. Services

| Today | Next | Note |
|---|---|---|
| `pipeos-web` | core, rebuild | The dashboard (`pipeos-dashboard`). The same program answers for `NAME.local`, and for `pipeos.local` while this box holds it, and speaks to the other boxes (`docs/cluster.md`): where the pages are not served, the name must not lead. It says the name, the address and "who is there?" to the network, and nothing else (#528). While it cannot serve its pages yet, because `pipeosd` gives it no keys or certificates, port 80 says that the box is not ready, why, and the machine's serial number; `/ready` says the same in three lines for a program, and the box's screen says it too (#404). Once the pages are served, `/ready` also gives the health verdict, with the check that failed and not why (#394). |
| `pipeos-identity` | core, carry | The box's permanent id from its hardware. |
| `pipeos-firewall`, `pipeos-net` | core, carry | Every wired port asks for an address by itself, a port that appears after the start too. Only the local network gets in, only to services that are on, and IPv4 only. If the rules cannot be loaded the box stays off the network (#528). Nothing a job or the assistant sends leaves the box, but through `pipeosd` to the sites an Owner allowed that job (#571). |
| `pipeos-look` | core, new | Once a day, fetches the signed version list from GitHub. Installs nothing (#456). |
| `pipeos-clock` | core, new | Sets the clock from a public time server and keeps it right. `pipeosd` sets it when the Owner asks, and says when it cannot be right (#525). |
| `pipeos-vault` | core, carry and change | Sealed to the TPM, not to values read from the hardware (#439). |
| `pipeos-nas` | after W27 (#551) | The storage share. |
| `pipeos-workspace` | core, carry | Mounts the data volume. |
| `watchdog` | core, change | The machine's own timer. The start-up image starts it, and `pipeosd` holds it off only while it answers at its door, so a freeze ends in a restart within three minutes (#529). |
| `pipeos-selfcheck` | replaced | By the health check, which ends in a verdict within a time limit. |
| scheduler (today a cron tick) | core, rebuild | Runs jobs; records history. |
| notices, review | core, new | |
| `pipe-daemon` | built in, off | |
| `pipeos-terminals` | built in, off | |
| `sshd` | built in, off | The Owner turns it on with one public key, on the Secrets page; the service `pipeos-remote` runs it then, and port 22 is open only while it does. Whoever has the key logs in as the user `manage`: not root, no password, and answered by `pipeosd` what the command line asks, not what only the pages ask (accounts, passwords, the recovery code, the box's own keys). With `pipeos show` and `pipeos press` that user reads a page and presses its button as an Owner would, through a socket of the dashboard's that is for it alone; what is a person's (claiming, signing in, accounts, passwords, the recovery code) is refused there too. Built in #440's lines; `crates/pipeosd/src/remote.rs`, `crates/pipeos/src/web/pressed.rs`. |
| `dnsmasq` | built in, off | Tells a machine with no disk where its first program is and hands it over, while an Owner has "Let machines start from this box" on; the service `pipeos-netboot` runs it then. It gives out no addresses and answers no names. `docs/boot-and-update.md` section 15. |
| `pipeos-hot` | core, rebuild | The in-memory working set stays because boxes still run from a stick. Rebuilt with #413 fixed. |
| `pipeos-assistant` | drop | The assistant chat is not in the core. |
| `pipebox-listener` | drop | An agent answering pipe messages is a lab tool. |
| `pipeos-stream` | dropped, 2026-12-24 | |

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
| Streaming, Network | streaming dropped (2026-12-24); network an add-on, later |

### Tasks that still need a terminal (#422)

The routine tasks that have no button today, and where each goes in the
dashboard. **Proposed; a person has not agreed to this list yet.** Each help
page of the manual (`crates/pipeos/src/web/help.rs`) is written without them.

| Task | Command today | Where it goes |
|---|---|---|
| Make a pipeOS stick, for a new box or a replacement | `pipeos sticks`, `pipeos make-stick` | **Cluster**: "Make a stick", with the drives to choose from, shown on a box by itself too |
| Rename a box that is by itself | `pipeos name NEW` | A new **Box** part at the foot of **Home** (in a cluster: **Cluster**, as today) |
| Restart or switch off the box | the power button only | The same part of **Home**: "Restart" and "Switch off" |
| Read what the machine is (model, serial number, security chip) | `pipeos hardware` | The same part of **Home** |
| Send what the box wrote down to whoever helps | `pipeos log` | The same part of **Home**: "Get the report" |
| Update a box with no internet, from a file | `pipeos update FILE`, `pipeos updates LIST` | **Updates**: "Install from a file" |

Not on the list: what the dashboard does already (jobs, schedules, people,
keys, ssh, the clock, updates, going back, the assistant, the board, the build
tools), and what is for whoever develops pipeOS (fetching from another
address, `egress`, `write-out`).

## 4. Commands

Every command goes through the same rules as the dashboard (#386); none is a
second way to do a thing.

- **Core:** `status`, `health` (today `verify`), `schedule`, `usage`, `vault`
  and `secrets`, `backup`, `share` (today `nas`), `user`, `updates`, `cluster`.
- **Dropped, replaced by slots and whole versions:** `selfupdate`, `flash`,
  `sync-media`, `pkg`, `snapshot`, `rollback`, `known-good`, `baseline`,
  `save`, `diff`, `deploy-overlay`. A deploy of single files is not offered
  on any box (#378, decided 2026-12-12): a development box is updated like
  every other, from an image file with `pipeos update FILE`.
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
| `pipeos-work` | 176 | rebuild with the hot set (#413) |
| `pipebox-cohort-watch`, `pipebox-listener` | | rebuilt as the resident assistant (2026-12-22, #440): a job the box keeps running, which answers what is written to the box on its group's board, `crates/pipeosd/src/resident.rs`. Dropping these, as this row first said, left a box that could only receive work done elsewhere |
| `pipebox-gh-notify`, `pipebox-claude-trust`, `pipeos-claude-attach` | | drop; lab agent tools |
| `pipeos-assistant-run`, `pipeos-assistant-claude` | 126 | drop with the chat |
| `pipeos-stream-run` | 261 | dropped, 2026-12-24 |
| `dev-push`, `extra-add`, `cargo` | 239 | being rebuilt (#440). Built 2026-12-23: build tools an Owner turns on (section 6). To come: a box that tries an image it built with `pipeos update FILE`. A box develops, as the old ones did |
| `pipeos-term-run`, `pipeos-serial-getty`, `pipeos-reboot-firmware` | 74 | carry |

Timed jobs: `pipeos-gc`, `pipeos-worksweep`, `pipeos-checkout-refresh`,
`pipebox-report`, `pipebox-gh-notify` and `pipeos-autosave` are dropped. Log
rotation, the backup schedule and the working set's hourly write-out
(`pipeos-work-flush`) stay.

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

### Leftovers of removed features

`next` started empty and none of today's code is brought in as code, so a
leftover cannot arrive by itself. It can arrive when a part is rewritten from
today's code as its reference. These are the ones known in today's version,
each with what removes it:

| Leftover today | Removed by |
|---|---|
| `prompt()` and `alert()` dialogs in the page | the pages are rebuilt on the style guide (#423) |
| The card's `WOL=` and `BLINK=` fields, which outlived their services; `pipeos card set` taking a key it does not know | the card is dropped; settings replace it |
| Lab-only timed jobs that wake on every box (`pipeos-gc`, `pipeos-worksweep`, `pipeos-checkout-refresh`, `pipebox-report`) | dropped, in the list of timed jobs above |
| The same setting offered in two or three places | the Services page is folded into settings (section 3), and a command is never a second way to do a thing (section 4) |
| The health check's "went down" line about a service that is gone | the health check is rebuilt (#394) |
| The USB test VM never mounting the data volume | `scripts/check-start` starts the real image with its data volume mounted and written |
| The in-memory working set losing disk copies after a partial start | rebuilt with #413 fixed |

## 6. Packages

Today's image lists 71 packages. On 2026-12-10 the proposed rule was that a
package is in the image only if a core part calls it. **That rule is replaced
(2026-12-11).** It was written for a system that installs every package at
each start-up. With the system as one read-only image, a tool costs a little
space and nothing at start-up. There are now two lists.

**What the core depends on.** Small, and what the reliability promise covers:
the base system, `openssl`, `ca-certificates`, `chrony`, `nftables`,
`samba-server`, `samba-common-tools`, `e2fsprogs`, `sfdisk`, `partx`,
`util-linux-misc`, `smartmontools`, `nvme-cli`, `doas`, `tpm2-tools`, `cryptsetup`, `pipe`,
and `openssh` (off). `ttyd` and `claude-code` come with the terminal and the
assistant. Which of these the Rust programs still call, and which they
replace, is settled part by part.

**The toolbox.** A named, published list of tools every box has, for people
in the terminal and for job scripts alike. Every release runs each tool once.
A tool is added by a pull request that adds it to this list and to that test:
`image/toolbox`, which `scripts/check-image` runs inside the built image.

| Group | Tools |
|---|---|
| Shell and text | `bash`, `jq`, `ripgrep`, `gawk`, `grep`, `sed`, `findutils`, `diffutils`, `coreutils`, `less`, `file`, `tree` |
| Working in a terminal | `vim`, `nano`, `tmux`, `htop`, `ncdu` |
| Finding and viewing | `fd`, `fzf`, `bat`, `pv`, `parallel` |
| Data and transfer | `python3`, `curl`, `rsync`, `sqlite`, `zip`, `unzip`, `zstd`, `openssl` |
| Version control | `git`, `github-cli` |

**Tool bundles.** More tools come as add-on bundles (section 8, item 6), each
switched on by itself by an Owner. The add-on mechanism is built in the first
release, and the system tools bundle ships with it as its first user; the
other bundles follow. Switching on network tools shows a plain sentence about
what they can see on the office network, and the bundle is listed on "what
leaves this box" while it is on. *The names and contents are proposed, not
settled:*

| Bundle | Tools |
|---|---|
| System tools | `strace`, `lsof`, `iotop`, `sysstat`, `pciutils`, `usbutils`, `dmidecode` |
| Network tools | `nmap`, `tcpdump`, `mtr`, `iperf3`, `iftop`, `bind-tools`, `ethtool` |
| Media tools | `ffmpeg`, `imagemagick`, `poppler`, `pandoc` |
| Data science tools | R; not RStudio, and not Julia |
| Build tools | a C compiler, `make`, the Rust toolchain |

**Build tools are built (2026-12-23, #440)**, the first of these, since a
box whose assistant writes programs needs them before the rest: `cc`,
`make`, `cargo` and `rustc`, in every job's `PATH` once an Owner turned
them on (Secrets page, or `pipeos tools on`).

- The image carries no compiler. It carries a list, `image/build-tools.lock`
  (in the image, `/usr/share/pipeos/build-tools.lock`): each file's SHA-256
  and where it is fetched from. Alpine's own packages for the C compiler
  and `make`, and the Rust toolchain of `rust-toolchain.toml` as the Rust
  project packs it, about 400 MB to fetch and 1 GB on the stick.
- The dashboard's user fetches the files. `pipeosd` reads the list itself,
  copies each file to where only root writes, and takes them in only if
  every one has the checksum the list gives: all, or nothing. So what a
  job runs as a compiler is what this version of pipeOS named, whatever a
  site sent.
- Nothing is installed into the system, which cannot be changed: the
  packages are unpacked on the data volume (`build-tools/tools`), and each
  program is started by the C library's loader that came with them, as
  `scripts/c-compiler` does it on a build machine. Rust is the same
  version a release is built with, so a box builds pipeOS's programs as a
  release does: tried on 2026-12-23, the whole workspace in 48 seconds on
  the workstation with these tools alone.
- A job that builds is still a job: its own user, its own folder, no
  network but the sites an Owner allowed. Libraries come from the
  checkout's `vendor/`, so a build of pipeOS reaches nothing.
- Updating pipeOS does not change tools a box already has; turning them on
  again fetches what the new version's list names.

Still open: the final names and contents of the other bundles. Julia is out
(Sam, 2026-12-11): Alpine 3.24 packages R, in `community`, and does not
package Julia.

- **Go with streaming:** `chromium`, `chromium-swiftshader`, `ffmpeg`, `xvfb`, the
  fonts, `intel-media-driver`, `libva`, `libva-utils`, `mesa-vulkan-intel`.
- **Go:** `cmatrix`, `figlet`, `fortune`, `nethack`, `sl`; `netgaze` (network
  view add-on); `hermes-agent`.
- `dbus`, `libgcc` and `libstdc++` are in the image only if something above
  needs them.

## 7. Decided (2026-12-10)

Sam accepted these for now; any of them can be overturned in review.

1. **ssh.** `sshd` is in the image and off. The Owner turns it on behind the
   advanced switch. Built on 2026-12-22: the switch is on the Secrets page
   and takes one public key; the login is the user `manage`, never root and
   never with a password. Since 2026-12-23 there is a second way, which
   Sam chose on 2026-12-22: a file `pipeos-ssh-key.pub` with one public key
   at the top of the stick's first partition (FAT, so any computer can put
   it there) turns ssh on for that key at the next start. It is taken
   once: an Owner who then turns ssh off, or gives another key, is not
   undone by a later start. Whoever can put the file there holds the
   stick, and the stick is the box.
2. **Where the system lives.** On one disk, the box's own, of any kind: a
   USB stick, an NVMe drive, or a virtual machine's disk (Sam, 2026-12-30,
   #712; `docs/boot-and-update.md` section 14). Both system slots (#374) and
   the data live on it. A box that started from a stick has no driver for
   the drive inside its machine. Until 2026-12-30 this said a USB stick
   only, with the internal drive not used.
3. **The in-memory working set** (`pipeos-hot`, `pipeos-work`) stays, because
   it exists to spare the stick. It is rebuilt with its known defect (#413)
   fixed and a test for it. Sam confirmed this the same day. Built in #520
   (`crates/pipeosd/src/working.rs`): the history of jobs, logs and usage
   figures, in at most 128 MB of memory, written to the stick each hour and
   before a restart. A file on the stick is removed only if this start read
   or wrote it.
4. **A support toolkit.** No diagnostic packages in the image. The health
   check's report is what an owner sends. (2026-12-11: the probing tools
   become add-on bundles, section 6.)
5. **Other assistants.** `hermes-agent` is gone. (`git` and `github-cli`,
   listed as going on this date, are back in the toolbox as of 2026-12-11.) The assistant choice is
   Claude, Antigravity or a compatible endpoint (#405).

## 8. Decided (2026-12-11)

Sam, by answering questions.

1. **Build order.** Updates first, then the core, then the
   first hour, then clustering. A single box is complete before
   clustering is built. Pilots (#159) may go out at that point, before
   clustering, on a release that passes the single-box release test (#381).
2. **Hardware.** The M920q is the only machine pipeOS is shipped on and
   tested on in the first release (#404). Anything else is best effort.
3. **The assistant is optional in fact** (#405). Script jobs, schedules,
   review and the Files page all work on a box with no assistant chosen. Setup
   does not ask for one.
4. **Security in the first release** (#361, #438, #439, #360, #359): secrets encrypted at
   rest, the assistant and jobs not running as root, signed releases, and
   cluster join trust.
5. **The whole data volume is encrypted, and its key is sealed to the
   machine's TPM** (#439; the whole volume and not each secret by itself:
   Sam, 2026-12-24). Files, jobs, history and secrets alike.
   - Partition 4 is a LUKS2 volume, AES-256 in XTS mode. Two things open it:
     256 bits that the chip works out, and the recovery code. The box opens
     it at start-up with nobody present. `crates/pipeosd/src/volume.rs`, run
     by the service `pipeos-data`.
   - **The chip's secret is written nowhere**, not even closed (Sam,
     2026-12-24). In the volume's header is a question, 256 random bits, in a
     token of the kind `pipeos-chip` with a format number and the algorithm;
     the chip's answer, HMAC-SHA-256 under a key that never leaves it, is the
     secret (`crates/pipeosd/src/chip.rs`). The usual way, a secret sealed by
     the chip and kept on the disk, is only as strong as what the chip seals
     with: the four boxes have Infineon chips, which do that with AES-128
     alone (read 2026-12-24).
   - **A volume that holds something is never formatted.** A new stick's
     empty one is made into an encrypted one at the first start. While that
     is going on the partition is called `PIPEOS-MAKING`, and that name is
     the only other reason to format: a power cut is made good at the next
     start. A stick from before keeps its plain volume, and the first page
     says that it is not encrypted; a new stick is what changes that.
   - **In another machine**, or after the chip was cleared, the box starts
     and shows one page: it is locked, and takes the recovery code. After
     that the volume opens by itself there and no longer where it came from.
   - An update never locks it: the seal is not tied to how the machine
     started. Tying it to Secure Boot is a later step, after signed releases
     (#360). A new version under which it does not open is not kept.
   - **There is no second way of sealing.** On a box whose chip is off or
     missing nothing is written to the stick, and setup stops and shows how
     to switch it on. Either kind of chip is taken, discrete or Intel PTT.
   - **What it does not protect against:** somebody who takes the machine
     with its stick in it. It opens by itself for them too, and what they
     meet is the sign-in page. And XTS hides what is written and does not
     notice when it was changed; whoever has the stick can damage it.
   - The TPM is on in the firmware of all four boxes (read 2026-12-24).
     `crates/pipeosd/src/chip.rs` tries it at every start and `pipeos
     hardware` tells it: asked the same at the next start, it answers the same.
     Seen on one of the Infineon chips, box-4's, over two restarts
     (2026.12.9, 2026-12-24).
6. **Add-ons** (#444), which shape what the core must leave room for:
   - An add-on is one signed, read-only bundle on the data volume, with its
     own data folder. No containers, and no system packages.
   - Add-ons are released in lockstep with the core: every core release
     comes with a matching build of every add-on, and an update swaps both.
   - An update keeps the previous add-on bundle until the next update, so a
     go-back needs no download.
   - An add-on runs as its own unprivileged user, writes only its own
     folder, and opens only the ports it declares. Anything more is a named
     permission the Owner sees before switching it on.
   - A bundle is downloaded when the Owner switches the add-on on, or
     installed from a bundle file on a box with no internet.
7. **Rust.** The whole core is written in Rust, with plain shell only in
   the start-up image and service scripts. Nothing of today's code is carried
   as code. Nothing moves out of the first release to pay for it.
   - Outside libraries: a short reviewed list, each with a reason, with their
     source kept in the repository and pinned, so a release builds with no
     network.
   - Two programs: a small privileged one (installing, slots, the vault,
     users) and a larger unprivileged one (the dashboard and jobs) that asks
     the first to act. This is how "not root" in item 4 is held.
   - Each job runs as a user of its own, numbered from 10000, in a folder no
     other job can open. The assistant has its own user as well. The saved
     state, the vault and the certificate key are in directories closed to
     all of them (`crates/pipeosd/src/jobs.rs`, `scripts/check-jobs`, #438).
   - What a job leaves in its `$RESULTS` folder is for people. When the job
     has ended and everything it started is stopped, `pipeosd` copies it to
     where no job can reach it, and there it waits. A Reviewer or an Owner
     approves it, which is written down with their name, and only then does
     a Viewer see it. The dashboard reads results and changes nothing
     (`crates/pipeosd/src/results.rs`, #389). One run leaves at most 50
     files and 20 MB; 20 runs of a job may wait, and one file a job writes
     is at most 64 MB. Nothing is cleared by itself: an Owner clears a
     job's published results older than a month, a year, or all of them,
     which is written down too.
   - An Owner can have what is approved of a job put among the office's files
     too, on the job's page, which is written down. Each file is called after
     the job, `hours - week.txt`, so a job never takes the place of a file of
     another name. A person's file with that very name goes to the bin. A
     later run's file replaces an earlier one's, and not the other way round.
     It is said in the job's plan, which is root's, so the job cannot change
     it. If there is no room there for the files, the result waits still.
   - What one job keeps on the data volume, over all its runs, is at most
     2 GB: its folder, and its results that wait or are published. A team's
     builder, tester and runner and the box's own assistant may keep 20 GB.
     `pipeosd` adds up the room the files take before a run, every two
     seconds during it (less often if adding up takes long, so that it is
     never more than a hundredth of the time) and when it has ended. A job
     over it is stopped, or not started, and its run has failed. Nothing is
     deleted: a person makes room, by clearing old results or removing the
     job.
   - A Reviewer asks for a job in words; an Owner answers yes or no, and
     may open a new job with the request's name in it and no script. Nothing
     a request says is run, so it is not on the list a team is handed
     (`crates/pipeosd/src/job_requests.rs`, #389).
   - A job can be one the box keeps running: started again each time it
     ends, fifteen seconds after it last started at the soonest, and
     stopped after two hours if it has not ended. That is what a box's role
     in a team is (#578). An Owner types a key in once on the Secrets page:
     for Claude, for GitHub, for the pipe board, and no other name, so none
     can be one that changes how a program runs. It is kept in the vault,
     never shown again, and handed to the jobs the Owner ticks. No job
     holds one (#521): for each run and key a job gets a word, and its
     tool sends a request with that word to the run's port, or for gh to a
     socket only that job can open. The box builds a new request and sends
     it with the key to the one site the key is for, over TLS checked
     against the site, if that site is also on the job's list. Only listed
     requests go (`crates/pipeosd/src/egress/keyed.rs`): Claude's
     messages, git's fetch and push, of GitHub's API the list of a
     branch's pull requests, the opening, reading and merging of one, and
     the reading of issues (nothing of GraphQL, so no `gh pr`, `gh repo`
     or `gh issue`: the roles ask with `gh api`), and reading and posting
     on pipe's boards; and, for the box's resident alone, the one
     connection of pipe's daemon (below). A refusal says
     which request it was. An answer comes back with few of its
     headers, never as a redirect, and is cut off if the key is in it. A
     job can still use a key for all of that while it runs. A script that
     sends a key to a site itself, with curl say, holds only the word and
     is refused by the site. A key that is forgotten is taken from the jobs
     a person gave it to. The keys are in a backup (`scripts/check-jobs`,
     `scripts/check-backup`).
   - The assistant is off until an Owner turns it on, on the Secrets page
     or with `pipeos assistant on`. pipeOS ships nothing of Anthropic's:
     the box then fetches Claude Code from `downloads.claude.ai`, the
     newest build for Alpine's C library, about 300 MB. The dashboard's
     user fetches it, and `pipeosd` takes it in only if it has the
     checksum Anthropic's list of builds gives, and keeps it where only
     root can change it and any job can run it (`/data/assistant/claude`).
     The one before is kept beside it. What vouches for the program is
     Anthropic's site alone, over an encrypted connection: there is no
     signature of theirs that the box checks. Nothing updates it by
     itself; "Get the newest" does (`crates/pipeosd/src/fetched.rs`,
     `scripts/check-jobs`).
   - While the assistant is on, a job runs it by its name, `claude`. It is
     a job like any other: its own user, the keys it was handed, and no
     site until an Owner said yes, so the first run asks for Anthropic's.
     It is told to speak to no other site of Anthropic's (no usage
     reports, no updates of itself).
   - The board is the same again, for pipe: where the boxes of a team talk
     to each other and a person reads along (#578). It is off until an
     Owner turns it on, on the Secrets page or with `pipeos board on`.
     The box then asks `pipe.online` which version is the newest and what
     its digest is, fetches the program from `release.pipeterminal.com`,
     about 20 MB, and keeps it only with that digest
     (`/data/board/pipe`). The digest is a BLAKE3, the only one pipe
     publishes, and that is all BLAKE3 is used for here. The two come from
     two sites, so one of them alone cannot pass off another program; there
     is no signature. While it is on, a job runs it by its name, `pipe`,
     with the pipe key if it was handed it, and reaches pipe's servers
     only when an Owner said yes to them.
   - With the assistant and the board on, the box's resident (#440) keeps
     pipe's daemon running, so that a private message to this one box
     reaches it. It is signed in under the box's own name; its identity is
     in the resident's folder and stays across runs and restarts. The
     daemon holds a word like any other tool: it connects to the run's
     port and `pipeosd` answers it. Only when its first message is the
     sign-in with the word does `pipeosd` connect to pipe and send it on,
     with the key where the word was
     (`crates/pipeosd/src/egress/keyed/relay.rs`). Before that nothing
     reaches pipe, so another job that connects to the port gets nothing
     by it. After that what the daemon sends is passed on as it is, and
     what pipe sends a whole message at a time, so the resident can do
     there all that pipe lets the box's name do, private messages to
     anyone included: more than the boards, and only that job. A private
     message is done only if it is under the name of whoever owns the
     group and its key is one an Owner said yes to; the name alone is
     never enough, and neither is pipe's word "known". A new key waits on
     the Secrets page, with a notice on Home; over ssh it is
     `pipeos press /secrets/device key=KEY say=yes` (or `no`, or `forget`),
     and the resident cannot press that, so it cannot let a device in
     itself. The list is `pipeosd`'s, where no job writes
     (`crates/pipeosd/src/devices.rs`). A message with no key, or stored
     by a pipe that did not report keys, is never work: this needs a pipe
     that has `peer_key_hex` and `key_pinned`
     (securedataresearch/pipe#976). The answer goes back privately. What
     leaves the box: the messages, sealed so that pipe's servers cannot
     read the words, which do see who wrote to whom and when.
   - A job runs on days and at a time in a time zone, read from the
     system's own zone files (`crates/pipeosd/src/when.rs`, #386). A run
     that was missed because the box was off is made up once, when it is on
     again. Nothing runs by a clock that cannot be right.
   - A job's page shows its last five runs, each with when it started, how
     long it took and how it went, and above them the one going on. They are
     the job's history (section 7, point 3), so a power cut may lose up to an
     hour of them. A start is said in the time zone of the job's schedule, and
     in UTC, marked so, for a job with no schedule. Why a run did not work is
     said in plain words; the number the script ended with and what the system
     said stay in the history (`scripts/check-jobs`).
   - The dashboard and the command line accept and refuse the same jobs
     (#386). Both read what was typed the same way (`crates/door`): a name
     with capitals or spaces around it is the name in small letters without
     them, a time is `16:00` or `9:05`, spaces around a time or a time zone
     do not count, and a script's 32 KB are counted as it is kept, whatever
     line ends a browser sent. `pipeosd` judges the rest. "New job" on the
     page and `new-job` on the command line are refused if there is a job of
     that name; a job's own page and `set-job` change it (`set-job` also
     makes one that is not there). The script and its times are saved one
     after the other on both: with times that are refused, the script stays
     (`scripts/check-jobs`).
   - The uncommitted script-jobs work for the frozen version is the worked
     example the Rust job rules are written from (#386).
8. **The toolbox** (section 6). The package rule proposed on 2026-12-10 is
   replaced by two lists. A job may be anything the toolbox runs.
9. **The terminal.** Off by default. An Owner turns it on for a named
   person, who gets their own unprivileged user in their own folder.
10. **Look and feel** (#423). The style guide is `docs/style.md`.
    - A new look, not today's: comfortable, easy to trust and very easy to
      use, with the feel of a good GNOME desktop application (Sam,
      2026-12-15, from three drawn screens; it replaces "quiet and solid").
      It is later applied to pipe messaging and the website.
    - The word is **box**.
    - Voice: terse status. When something goes wrong, the status, then the
      cause, then the one thing to do. "Backup failed 02:10. Drive not
      found. Plug it in and press Back up now."
    - The first screen is one verdict, then what needs the owner, then
      one-click buttons: approve waiting results, run a job now, back up now,
      and update or go back.
    - Pages are plain HTML, CSS and JavaScript with no build step and nothing
      fetched from outside the box.
11. **The add-on mechanism is built in the first release** (#444), with one
    bundle, system tools, to prove it. An Owner may switch on any bundle;
    network tools carries a warning.
12. **The rest of the security audit (#361) is in the first release, as
    rules for the rewrite**: terminals behind the sign-in, strict origin
    checks, less in network announcements, limits on requests from people
    not signed in, stricter web headers. They are requirements on the new
    server and its tests, not a separate piece of work.
13. **How it is built.**
    - No date. Progress is counted in milestones: a full update in a VM
      with real images (Milestone A), a single box complete, then the
      cluster.
    - Sam and Claude, one issue at a time, in the order of the dependencies
      recorded on the issues.
    - Today's boxes stay off until the next version. The frozen version gets
      no more work; its known defects (#406 to #420) are closed by the
      rewrite.
    - One M920q has its firmware settings and TPM checked now; the other
      three are checked when the first image exists (#404).

### Decided on 2026-12-15

Sam, by answering questions.

1. **One recovery code.** It restores an Owner's access (#391), opens the
   vault on a replacement machine (#439) and opens an encrypted backup
   (#243). Where this document says recovery phrase, it is this code. Each
   use is recorded and shown to every Owner. It is 24 plain words (Sam,
   2026-12-23), 264 random bits, from the English list of BIP 39
   (`crates/pipeosd/src/words.txt`, MIT licence); a code made before is four
   words with numbers and goes on working until a new one is made. An Owner
   can make a new one, which ends the old; a backup made before that still
   opens with the code it was made under.
2. **What a power cut may lose** (#520): up to an hour of logs, usage figures
   and job history. Results, approvals and settings go straight to the
   stick, and so does when each job last started, so that a job is not run
   twice.
3. **Secrets are never shown again** once saved (#521).
   - A job that waits for one tells the Owner once, not on every run (#386;
     the frozen version's defect, #412). The box sends no message: Home
     shows an Owner one row under "Needs you" for each job that is handed a
     key the box does not hold, naming the keys. It is worked out from what
     the box holds each time the page is made, so no run adds to it and a
     restart changes nothing. It goes when the keys are typed in, and is
     there again if one is forgotten. Either of Claude's two keys does for a
     job handed both, and the box's own assistant does not wait for
     GitHub's. The job still runs at its times, without the key.
4. **The Files page does everything**: look, download, upload, change and
   delete, for Owners and Reviewers. A Viewer sees and downloads published
   results only. What is deleted stays in a bin for 30 days, and is emptied
   early, oldest first, if space runs short (#521).
   - Built so far (2026-12-20): one flat list of office files, each at most
     32 MB, that Owners and Reviewers add, open, replace and delete on the
     Files page; a replaced or deleted file is in the bin for 30 days. They
     are in `files/` on the data volume, which is the dashboard's: the one
     place where it changes something on the box by itself, because a file
     is larger than anything `pipeosd` is asked. Every job reads them at
     `$OFFICE` and can change none itself (what is approved of a job may be
     put there, see above); the bin is closed to jobs
     (`crates/pipeos/src/web/files.rs`, `scripts/check-web`,
     `scripts/check-jobs`).
   - Not yet: folders, a choice of which job reads what, and emptying the
     bin early when space runs short.
5. **Two spending limits**, one for each month and one for each day (#519).
6. **A job reaches nothing on the network unless an Owner allowed a site
   for it** (#571, changed 2026-12-18; it was "what the assistant may reach
   on the internet is not limited", #387).
   - Why: a job reads the office's files, and a script that was tricked, or
     written by a tricked assistant, could send them anywhere before anybody
     reviewed a result.
   - How: the firewall drops everything a job's user sends, and the
     assistant's (`firewall.nft`, `chain output`). A run of a job with
     allowed sites is let through to those by `pipeosd`
     (`crates/pipeosd/src/egress.rs`): HTTPS on port 443, to the site that
     was named, at a public address, speaking TLS 1.3. A site in the
     office, or one that speaks only TLS 1.2, needs an Owner's yes for that
     job, and so does every change of a job's sites; each is written down
     with who and when (`results/decisions`). What a run sent, where to, and
     what it was refused is in the job's history and beside its results.
   - Who says yes, and how (#386, 2026-12-20): nobody types a site's
     name. A job asks, is refused, and the box's first page asks an Owner
     in a sentence, with Allow and Not now; the command `pipeos allow` gives
     the same yes, for the pipeos skill. So every run has the way through
     `pipeosd`, also a job with no site allowed: that is where its asking is
     heard and refused.
   - What it does not stop: an allowed site that keeps what it is sent is a
     way out, for as much as a run may send (50 MB together with what
     it fetches, 500 MB for a job that is kept running, unless the Owner sets
     another limit). Allowing a site is trusting it with what the job can
     read.
   - Still as it was: the assistant is given only the files of the job it is
     building and never a secret's value, and the page of what leaves the
     box says the rest (#397). Giving a job a secret for one site, without
     the job seeing it, is its own piece (#521, #439).
7. **A new box sends two things**: is there a newer version, and what time
   is it (#397, #525).
8. **A failed backup changes the first screen at once** (#243, #394). Jobs
   keep running, and it does not decide whether an update is kept.
9. **Pilots wait for the whole single-box milestone** (#159), not for a
   smaller first version. Sam makes the sticks and brings them, there and to
   today's boxes (#384).
10. **Neither the packages nor their sources are kept with a release**
    (2026-12-24; `docs/releases.md`): the sources are the ones Alpine
    offers.

## 9. Cryptography: post-quantum from the first release

Decided 2026-12-11 by Sam, except lines marked *proposed* or *to check*.

**The rule.** Everything pipeOS designs is hybrid post-quantum from the first
release: a classical algorithm and a post-quantum one together, so the result
is never weaker than the classical one alone. Classical-only is refused
between our own components. Where a part we do not control cannot comply, it
is in the list of exceptions below, with what it exposes and what would
remove it.

| Use | What is used |
|---|---|
| Release signatures: the image, the version list, add-on bundles (#360) | Two signatures, Ed25519 and ML-DSA-87. Both must verify. The image carries both public keys from the first build. |
| The link between boxes (#359) | Hybrid key exchange (P-384 with ML-KEM-1024). Each box proves who it is twice, with an Ed25519 key and an ML-DSA-87 key; both must check. A peer that offers classical only is refused. |
| Browser to dashboard | Hybrid key exchange (X25519 with ML-KEM-768), which current browsers use when the server offers it. The certificate is classical; see the exceptions. |
| The data volume (#439) | AES-256 in XTS mode, which NIST approves for storage (SP 800-38E). It is not an authenticated mode. |
| Backups (#243) | Symmetric encryption with 256-bit keys, in an authenticated mode. A backup that must be encrypted to a public key uses a hybrid scheme. |

- **Strength.** The highest level (ML-KEM-1024, ML-DSA-87) wherever both
  ends are ours; the level browsers use (ML-KEM-768) where a browser is the
  other end.
- **What the highest level asks of the vault** (Sam, 2026-12-23: post-quantum
  at NIST's level). NIST's category 5 is as hard as finding an AES-256 key.
  So the data volume's key is 256 random bits, and everything that opens it
  has to be as strong. The chip answers with 256 bits (HMAC-SHA-256) and
  nothing it sealed is kept, so what it seals with does not matter. The
  recovery code of today is not strong enough: four
  words of 256, each with a number below 100, are about 58 bits. That holds
  against guessing at a sign-in page, and not against somebody who has the
  stick and guesses on machines of their own. So it is 24 words of 2048 now,
  264 bits (Sam, the same day). A code of the old kind is never let near the
  volume.
- **Key exchange between boxes** is P-384 with ML-KEM-1024. Checked
  2026-12-11: the TLS library (rustls) supports that group with aws-lc from
  version 0.23.49. It is not in the library's default list, so the
  cryptography module turns it on for the link between boxes and offers
  nothing else there.
- **Every signed or sealed format carries an algorithm identifier** beside
  its format number, so an algorithm is replaced by an ordinary update.
- **One module.** All cryptography in both programs goes through one small
  module of the workspace, `crates/crypto` (#436); no other crate may name
  a cryptography library (`scripts/check-libraries`). Behind it is aws-lc,
  through `aws-lc-rs` and, for connections, the Rust TLS library. It is C code, and the one stated exception to "the whole core is
  Rust": no Rust implementation of ML-KEM and ML-DSA has had an independent
  review (RustCrypto's says so itself; libcrux verifies only parts of ML-DSA
  and had a flaw in signature checking in 2026, RUSTSEC-2026-0077). The
  choice is looked at again at each release. No Rust replacement is being
  built by us.
- **Release keys.** Both keys, Ed25519 and ML-DSA-87, are in one encrypted
  file on the workstation that makes the releases, with one copy on a
  stick kept apart from it; a release is built and signed there, by
  `scripts/release`, under a passphrase typed at each one (Sam,
  2027-01-01, #454). The steps are in `docs/releases.md`. Both signatures
  are required on every release, for the post-quantum reason: a release
  stays genuine if either algorithm is broken. The keys are not held
  apart: whoever has that file and its passphrase can sign a release that
  every box accepts as genuine. Nobody at GitHub can: somebody who
  controls the repository or what GitHub runs can publish files, which no
  box accepts. Nor can a signed release make a box install it: an update
  waits for the Owner (#376).
  Superseded: both keys as repository secrets, with GitHub's hosted
  builders signing (2026-12-07, #380; 2026-12-11, #454). Withdrawn on
  2026-12-11 and not taken up again: the Ed25519 key on a separate device
  that it cannot be copied off.

- **Two keys per box.** Each box holds an Ed25519 and an ML-DSA-87 key and
  proves both to the box at the other end. The ML-DSA-87 key makes the
  connection. The Ed25519 key then signs a value that only the two ends of
  that connection can work out, so a proof cannot be carried to another one.
  The member list records both (`docs/cluster.md` section 4). *Proposed
  2026-12-17 (#359):* these are plain public keys (RFC 7250), not
  certificates as decided on 2026-12-11. The two proofs are the same. A
  certificate would add dates, which a box with a wrong clock would refuse,
  and nothing would read what else it says.
- **ML-DSA certificates are a stable part of the TLS library.** Checked
  2026-12-11: on by default with aws-lc since rustls 0.23.44, for private
  certificate hierarchies, and ML-DSA-87 is among the signature schemes.
  Checked by running it, 2026-12-13: `crates/crypto` signs and verifies
  with ML-DSA-87 through aws-lc-rs 1.19 (a 2592-byte key, a 4627-byte
  signature), in its tests and on every box as one of the health checks.
  Run 2026-12-17: an ML-DSA-87 key in a TLS connection, in the tests of
  `crates/crypto/src/tls.rs`. The library is pinned at 0.23.49 or later (#436).

**Exceptions.** These are also shown on the box, on the "what leaves this
box" page (#397).

| Exception | Why | What it exposes | Removed when |
|---|---|---|---|
| The dashboard's certificate, as a browser sees it | Browsers accept no post-quantum certificates | A future forger could pass as a box to a browser. Recorded traffic stays safe, because the key exchange is hybrid. | Browsers accept them |
| Sign-in keys for ssh | No post-quantum signatures in common use | Future impersonation only; ssh's key exchange is already hybrid | OpenSSH ships them |
| Outside services: the assistant's provider, GitHub | Their servers choose | Whatever they do not protect | They change |

**The TPM is not an exception.** What opens the volume is HMAC-SHA-256 under
a key the chip makes from its own secret seed (section 8, item 5). No RSA or
elliptic-curve key takes part, and nothing on the stick holds the secret in
any form. What rests on the chip is that it keeps its seed. The tools are asked
over no encrypted session: what goes between the processor and the chip can
be read by somebody with probes on the running machine, who has the machine
and its stick.
