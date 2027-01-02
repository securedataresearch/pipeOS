# Boot and update

Status: **draft for review** (issues #372, #373, #374, #379, #426; it also
fixes what #375, #377 and #378 build on). Nothing here is built and nothing
here has been run. Lines marked *proposed* are mine; everything else is
decided, with the issue it is recorded on. Section 10 lists what has to be
tried in a VM or measured on an M920q before the build work starts.

## 1. In one paragraph

A box runs from a USB stick. The stick holds a small start-up partition, two
system slots and the data volume. Each slot holds one complete version of
pipeOS as a single signed file. An update writes the slot that is not running,
tells the boot loader to try it once, and restarts. If the new version comes
up and passes the health check, it becomes the version the box starts from. If
it does not, the next restart is into the old version, which was never
touched. The box's settings and data live on the data volume, outside both
slots, and carry a version number so that an older system knows what it can
read.

## 2. What is decided

- The system and the data are on one disk, the box's own, of any kind: a USB
  stick, an NVMe drive, or a virtual machine's disk (#712, section 14). Until
  2026-12-30 this said a USB stick only, with the internal drive not used
  (#374, #426). "The stick" below means that disk, whatever it is.
- Two system slots, and an update never writes the slot the box started from
  (#374).
- A slot holds the released, signed file, unchanged. The same file is what the
  installer writes and what a box serves to install another machine (#374,
  #426, #431).
- A small try-once mechanism on GRUB, after RAUC's design, not an adopted
  update tool (#373).
- Updates are whole versions, offered and never applied without the Owner
  (#376, #378). That is the only way a box's system changes: there is no
  package upgrade, no setting for one, and the image names no package
  repository (`scripts/check-image`). A package added by hand on a running
  box is in memory and is gone at the next restart. Going back is a button (#377) and also happens unattended when
  the new version is not healthy (#375).
- Today's boxes move on new sticks; no stick is converted in place (#384).
- A release is offered to every box at once. The protection is that updates
  ask first and that a release can be withdrawn from the signed version list
  (#382).
- The M920q is the only machine the promises in this document are measured
  on (#404).

## 3. The stick

GPT, four partitions (`scripts/make-stick` makes it):

| # | Name | Format | Size | Holds | Written when |
|---|---|---|---|---|---|
| 1 | `PIPEOS-BOOT` | FAT32 | 64 MB | GRUB, its menu, its saved settings | install; one small write per update and per go-back |
| 2 | `PIPEOS-A` | none (the image itself) | 3 GB | system slot A | install, and when A is the idle slot of an update |
| 3 | `PIPEOS-B` | none (the image itself) | 3 GB | system slot B | when B is the idle slot of an update |
| 4 | `PIPEOS-DATA` | ext4 in an encrypted volume (LUKS2) | the rest | data, saved state, backups' working copies | all the time |

- **The data partition has a name today's sticks do not carry** (Sam,
  2026-12-11, #455). `PIPEOS-DATA` is the proposed name, to match the other
  three. A stick of the frozen version has a partition named `PIPEWORK`, and
  during the move both sticks are in one machine (#384).
- **The running system finds its slot and its data volume by the ID of the
  disk it started from, never by a name** (#455). A second stick is not the
  system's own, whatever its partitions are called. **The ID is the unique
  ID of partition 1** (its GPT PARTUUID), which the kernel reports for each
  partition without any tool. The boot loader passes it as `pipeos.disk=`
  with `pipeos.slot=a` or `b`, and the start-up image takes partition 2 or 3
  of the disk that partition 1 is on (`docs/releases.md`, "The start-up
  image"; tried in a VM with a second stick carrying the same names,
  2026-12-11). GRUB reads that ID with `probe --part-uuid` from the
  partition it was itself loaded from (`image/grub/grub.cfg`).
- **The data volume is mounted at `/data`**, by the system's own service
  (`docs/releases.md`, "What the system starts"), from partition 4 of that
  same disk.
- **A slot is 3 GB** (Sam, 2026-12-11). The first real image is 255 MB, with
  no firmware and none of our services in it yet, so there is room for it to
  grow about twelve times. The size is fixed when a stick is made.
- Shipped boxes use a 32 GB stick. On
  such a stick this layout leaves about 25 GB for data, where today's leaves
  about 27 GB.
- **Why a slot is a partition and not a file.** If both versions were files on
  one FAT partition, an interrupted write of the new one could damage the
  partition's tables and take the old one with it. With one partition each,
  writing slot B cannot touch a byte of slot A, and the FAT partition is
  written only a few bytes at a time.
- The data volume is created by the installer, not on first boot as today.
  Today's first-boot carving is where the stick's partition table has been
  damaged before.
- **The data volume takes the rest of its stick** (#426, decided
  2026-12-22). A stick is written from a file made for a small stick, so
  the volume it comes with is small. At a start that finds room after
  partition 4, the mounting service (`image/system/etc/init.d/pipeos-data`)
  makes that one partition longer in the table, tells the kernel its new
  length, and has ext4 grow while mounted. Nothing is created, moved or
  made smaller, the other three partitions are not written, and a start
  cut short between the steps is finished by the next. If a step fails the
  box says so and starts with the room it had. This writes the table once
  on a stick's first start, which the line above set out to avoid; it is
  the one write, and it only lengthens the last partition.

## 4. What is in a slot

The released file is a read-only compressed filesystem image
(squashfs) of the complete installed system: kernel, start-up image, kernel
modules, every package, and pipeOS's own code. A detached signature is
released beside it (#360). The installer writes the file's bytes to the slot
partition and the signature after it. Nothing is unpacked, so what is in the
slot is the released file, byte for byte.

At start-up the box mounts that image read-only and puts a layer in memory on
top of it for everything written while running. This is still "running from
memory": pulling the power loses nothing but what was in memory, exactly as
today.

This replaces how today's version starts, and it is the largest change in
this document:

| | Today | Next |
|---|---|---|
| The system at start-up | Alpine's packages are installed into memory from a repository on the stick, then a saved-state archive is unpacked over them | One image, built once by CI, mounted read-only |
| pipeOS's own code | Inside the saved-state archive (`/usr/local`), so it is "settings" | Inside the image, so it is "system" |
| What a version is | The packages, plus whatever the archive holds on that box | One file with one checksum, the same on every box |
| Live package upgrades | Possible, and used | None (#378): the image names no package repository, and the system is read-only |
| Kernel modules | A separate file (`modloop`) | Inside the image |

What it buys: the version a box runs is exactly the version that was tested;
start-up no longer depends on installing packages; and a slot is one file that
can be checked, copied and served.

What it costs: the release build has to produce the image (#380 becomes
"build a root filesystem", not "build a repository and an archive"), and the
start-up image needs to mount it. Alpine's own start-up image has an option
for a read-only root with a memory layer on top (`overlaytmpfs`); whether it
does all that is needed here is on the list in section 10.

## 5. Starting, and trying a new version once

GRUB lives on the first partition. It reads the kernel and the start-up image
straight out of the slot's image, so the first partition never holds a copy of
either.

GRUB keeps two saved settings (in its environment file, a fixed 1 KB file):

- `good`: the slot the box starts from, `a` or `b`.
- `try`: empty, or the slot to start once.

At each start:

1. If `try` is set, GRUB empties it, saves, and starts that slot.
2. Otherwise it starts the `good` slot.
3. If the saved settings cannot be read, it starts slot A, and offers slot B
   as a second menu entry.

The same two values are also kept on the data volume, written safely (new
file, then rename). **That copy is the authority.** GRUB's file is not safe
against a power cut during a write (#373), so every start-up compares the two.

### The copy on the data volume, and the repair

The copy is one file, `/data/system/slots`, with a format number. It holds:

- `good` and `try`, as in GRUB's file;
- with `try`: the version being tried, whether this is an update or a
  going back, and `handed-over`, set once GRUB's file has been written;
- `previous`: the version this box ran before the one it is on, and the slot
  it is in. It is written when a version that was tried passes its health
  check, and taken away before an update writes the first byte to that
  slot. It is what going back goes back to.

It is **not part of the saved state**: it is not copied before an update and
never put back after a failed one. Putting it back would undo the record of
what was tried.

Every write is in the same order: **the data volume first, then GRUB's
file.** So after a power cut the copy is never behind GRUB's file.

At each start, before the saved state is touched, `pipeosd` reads the slot
it is running from (`pipeos.slot=`), the copy, and GRUB's file, and does the
first of these that fits:

| The box is running | The copy says | What happened | What it does |
|---|---|---|---|
| `good` | no `try` | An ordinary start | If GRUB's file is damaged, or disagrees, it is rewritten from the copy. Nothing else |
| the `try` slot | `try` set | The new version started | The health check runs. Pass: `good` becomes this slot and `try` is cleared, in the copy and then in GRUB's file. Fail: the reason is recorded and the box restarts; GRUB has already cleared its `try` |
| `good` | `try` set, handed over | The new version was started and did not last: a panic, a hang, a failed check, a power cut | `try` is cleared. The saved state is put back (section 7). What was tried, and that it did not stay up, is recorded for the Owner |
| `good` | `try` set, not handed over | The power went between the two writes; nothing was tried | `try` is cleared and the update is recorded as interrupted. It is not resumed: the Owner asks again |
| neither `good` nor `try` | anything | GRUB's file was damaged and GRUB fell back to slot A | GRUB's file is rewritten from the copy and the box restarts into `good`. The saved state is not touched from the wrong slot |

- **With no copy to read** (#495): the data volume is not mounted, or
  cannot be written. A version in that state cannot know whether it is being
  tried, and can give no verdict. It reads GRUB's file alone: if that says
  the box starts from the other slot, GRUB started this one to try it and
  has already cleared its `try`, so the box restarts and GRUB starts the
  other. The old version then finds the third line of the table. If GRUB's
  file cannot be read either, or names this slot, the box stays up and its
  health check fails.
- **One repair, not a loop.** The copy counts a repair that was followed by
  another start from the wrong slot. After one, the box stays up where it
  is, and the health check fails and says GRUB's file cannot be written.
- **If the copy itself cannot be read** (it is renamed into place, so this
  means a damaged volume, or a new stick): `good` is taken from GRUB's file
  if that can be read, otherwise it is the running slot; the copy is written
  again, and the health check says so.
- A power cut between the pass and the write of GRUB's file leaves the copy
  saying the new slot is `good` and GRUB starting the old one. That is the
  last row: one repair, one restart, and the box is on the new version.
- *Hardware only:* whether an M920q's firmware lets GRUB save its file at
  all is the first hardware try (`docs/hardware-tries.md`). If it does not,
  GRUB cannot clear `try`, and this section changes (section 10).

### The version list (#382, #456)

A release is withdrawn by taking it off the signed version list. An older
copy of the list is still validly signed and still names that release, so
the list itself says how new it is.

- The list carries **a number that only goes up** and **a date after which
  it is stale**. Both are covered by both signatures (#360).
- **A box refuses a list with a lower number than one it has accepted**,
  however well it is signed. The highest number accepted is kept in the
  saved state, and neither going back (#377) nor restoring saved state lets
  it go down.
- **A list is stale a year after it is signed** (Sam, 2027-01-01; it was
  90 days from 2026-12-11). A stale list is not used to offer an update,
  and the Updates page and the health check say the list is out of date.
  The cost of a year: a box that is handed an old list goes on taking it
  for longer, so a release that was withdrawn can be offered to it for up
  to a year, if the box has not seen a newer list.
- So the list is signed again at least once a year, even when there is no
  release. A scheduled workflow does it on the 1st of each month: the same
  versions, the next number, new dates. A failed run shows as a failed run
  (Sam, 2026-12-12).
- **A box whose clock cannot be trusted uses a floor** (Sam, 2026-12-12). It
  never takes the date to be earlier than its running image's build date, or
  than the signing date of the newest list it has accepted, and a list is
  judged stale against that. A clock that is ahead makes a list stale early,
  which is the safe side.
- **A box whose clock is behind refuses a list signed on a day it has not
  reached** (Sam, 2026-12-15; `docs/releases.md`). So a slow clock must be
  noticed and easy to put right: the box sets its clock from a public time
  server (#525: a wrong clock is reported beside the health verdict and not
  in it, or a flat battery would reject every update), and the Updates page says when the clock is the reason and
  lets an Owner set it from their own device (#376).

### An update, step by step

1. The Owner presses the button (#376). The box checks that the version is on
   the signed version list and not withdrawn (#382), and that the list is
   one it accepts (above).
2. The image and its signature file are fetched from the release, by the
   dashboard's user and not by root, into a directory on the data volume
   that is that user's alone (`updates/incoming`), never into memory.
   `pipeosd` takes the image only if both release keys signed it and its
   length and SHA-512 are the ones the list gives for that version: all of
   it before the first byte is written to the idle slot. What was fetched is
   removed after, whatever came of it. (`pipeos upgrade` is the same without
   the button; `pipeos update FILE` takes a file that is on no list.)
3. The slot is read back and checked against the signature (#360). A failure
   stops here; the idle slot is marked empty and the box carries on as it was.
4. A copy of the saved state is taken (section 7).
5. `try` is set to the idle slot, on the data volume first and then in GRUB's
   file, and the copy is marked handed over. The box restarts.
6. The new version starts, upgrades the saved state if it needs to, and runs
   the health check (#394), which must end in pass or fail within a set time.
7. **Pass:** `good` becomes the new slot. The update is done.
8. **Fail, a hang, a kernel panic or a power cut before step 7:** the box
   restarts, `try` is already empty, and GRUB starts the old slot. The old
   version puts back the saved state from step 4, records which version was
   tried and why it was rejected, and tells the Owner (#375).

A power cut at any step leaves the box able to start the version it was
running: until step 7 the `good` slot is the old one and nothing has written
to it.

| The cut falls | The next start | Shown by |
|---|---|---|
| while the slot is written | An ordinary start of the old version. Nothing was tried, and the next update writes over the part of an image | `scripts/check-start`, in a virtual machine |
| after the copy says `try`, before GRUB's file does | The update is dropped and recorded as interrupted | `scripts/check-update` |
| while GRUB's file is written | GRUB cannot read it and starts slot A; `pipeosd` rewrites it from the copy, and restarts if slot A is not `good` | `scripts/check-start` (GRUB), `scripts/check-update` (the repair) |
| while the new version starts | The old version starts, and records that the new one did not stay up | `scripts/check-update` |
| after the pass, before GRUB's file says so | One repair, one restart, and the box is on the new version | `scripts/check-update` |

In a virtual machine a power cut is the machine stopped at once: what the
system had not yet sent to the stick is gone. What a real stick leaves
behind when it loses power in the middle of a write is on the hardware list
(section 10).

### What makes step 8 happen

Getting back needs a restart, and three things provide one:

- The kernel restarts the box on a panic.
- The hardware watchdog is started by the start-up image before it looks for
  the disk, and waits three minutes. From then on only `pipeosd` holds it
  off, every few seconds, and only while it answers at its own door (#529). A
  wrong health verdict is not what stops it: that has its own restart.
- The health check has a deadline; missing it is a fail.

One try per update. A version that fails once is not tried again
until the Owner asks.

### Going back by button (#377)

The same switch made on purpose: `try` is set to the other slot, and the
saved-state rule in section 7 decides what is kept. The other slot stays as it
is until the next update overwrites it, so the Owner can go back at any time
before then.

- **Only to a version this box ran and kept.** The other slot can also hold
  nothing, a version that was tried and rejected, or part of an image whose
  write was cut off. None of those is "the previous version", so the box
  goes back only to what the copy calls `previous`, and only while the slot
  still says it holds that version. Otherwise it refuses and says why.
- **It asks first.** `pipeos go-back` says which version the box would
  restart into and names each part of the saved state that would be as it
  was before the update (section 7), and changes nothing.
  `pipeos go-back --yes` does it. The dashboard's button shows the same and
  asks the same.
- Going back is tried once, as an update is: the earlier version stays if
  it passes its health check, and then the version left behind is the one
  to go back to.

## 6. System and saved state

The line: **if it is the same on every box running a version, it is system
and lives in the slot. If it differs from box to box, it is saved state and
lives on the data volume.**

| System (in the slot) | Saved state (data volume, `state/`) | Data (data volume) |
|---|---|---|
| Kernel, packages, pipeOS's code, page files, defaults | The box's name and identity, certificates, accounts and roles, the member list, which services are on, schedules and job definitions, the sealed vault, share settings, network and firewall choices | Files on the share, job results and history, logs, backups in progress |

- Saved state is a fixed list of named parts, each one file or folder with a
  known format. It is not "whatever changed under `/etc`", which is how
  today's archive ended up holding the product's code, agent sign-ins and, on
  one box, session transcripts.
- At start-up one service reads the saved state and writes the running
  system's settings from it. Nothing else may write a setting without going
  through that service, so "saved" has one meaning. This replaces today's
  save command, which can report success having saved nothing (#419).
- A change is saved when it is made. There is no separate "save" step for an
  Owner to forget.
- Saved state moves from the FAT partition, where today's archive lives, to
  the data volume, which can rename a file safely.
- The in-memory working set stays (see `docs/core.md`): logs and other
  constantly rewritten files are kept in memory and written out hourly, to
  spare the stick. Saved state is not part of it; it is written at once.

## 7. Settings versions (#379)

- Each part of the saved state carries a format number. The system knows, for
  each part, which numbers it can read and which it writes.
- **Upgrading.** Before a new version first touches the saved state, the
  whole of it is copied to `state/before-<version>/`. The new version then
  upgrades the parts whose format changed. The copy is kept until the next
  update replaces it.
- **Going back, when the Owner asks** (#377). The old version looks at each
  part. If it can read the part's format, it keeps the part as it is, with
  every change made since. If it cannot, it takes that part from the copy
  made before the upgrade, and the changes made to that part since are lost.
  Before the Owner confirms, the page names each part that would be taken
  from the copy, in plain words: "schedules changed since the update will be
  lost".
- **Back by itself, after a rejected update** (#375, step 8 in section 5).
  The old version puts back the whole copy: every part is as it was before
  the update, and a part that was not there then is taken away. Nothing the
  rejected version wrote is trusted, and what was changed while it was being
  tried is lost; the notice names those parts. The old version knows which
  rule applies from how it was started: a version gone back to on purpose is
  itself being tried, and one that is back because the update did not last
  is not.
- Neither rule may lower the highest version-list number the box has
  accepted (section 5, #456). When that number is built it is kept where
  the copy of the slot words is, outside what is copied and put back.
- **The rule for whoever changes a format:** add, do not alter. A new field
  that an old version ignores does not need a new format number, and then
  going back loses nothing. A new number is for a change an old version would
  misread.
- Data is not versioned this way. A release that changes how data is stored
  has to say so in its notes, and going back across it is refused or warned
  about, per release.

## 8. The installer (#426)

One program, inside every image, so a running box always has the installer
for its own version.

What it does, however it was started:

1. Lists the sticks it could write to, and refuses to go on until one is
   named and confirmed. It never offers the disk the box is running from.
   Started as the installer (`softlevel=installer`), it also lists the drives
   inside the machine (#712), each erased only when its name is typed as
   shown; `pipeosd` holds to both, whatever asks. Only a drive of a kind
   the start-up image has a driver for is listed, an NVMe drive or a
   virtual machine's disk, and the menu written to it names that kind.
2. Checks the image against the release key before writing anything.
3. Writes the partition table, the first partition with GRUB, the image into
   slot A, an empty slot B, and an empty data volume.
4. Reads slot A back and checks it again.
5. Sets `good` to `a` and leaves `try` empty.

Built for a running box (`crates/pipeosd/src/installer.rs`; `pipeos sticks`
and `pipeos make-stick`). Three things about how:

- A stick is named by what the kernel calls it and a number that is new each
  time one is plugged in (`sda-17`), so a stick put in another's place is not
  the one that was confirmed. Only USB sticks of 8 GB or more are listed.
- Every image carries the first partition ready made, so the box needs no
  tool for GRUB or FAT. The image itself is copied from the running slot,
  after both its signatures have been checked.
- The partition table is written last. A stick cut off half way has none,
  starts nothing, and is made again.

Three ways to start it:

- **From a bootable installer**, to make the first stick: the release
  includes `pipeos-installer-VERSION.img`, about 300 MB, that anyone can
  write to a stick with an ordinary tool. Started in the machine, it
  installs onto a second stick. No Linux workstation is needed.
  It is the same signed image, on a stick with the first partition and a
  slot a, and no slot b or data volume. Its menu starts the runlevel
  `installer` (`softlevel=installer`), which has no network and asks on the
  screen which stick to make (`crates/pipeos/src/install.rs`).
- **From a running box**: put a blank stick in a spare port and choose "make
  a stick" on the dashboard. In the first release; it is how a spare or a
  replacement stick is made on site.
- **Over the network** (#431): the new machine starts the same image from a
  member, runs the same installer against the blank stick in it, and fetches
  the image from that member. Phase 4.

The installed stick is identical whichever way it was made, and the release
test (#381) checks that by comparing them.

## 9. What running from a stick costs

(Of a box whose disk is a USB stick. An NVMe drive wears far less and is
faster to write; the layout and the working set are the same on it.)

Stated plainly, because the decision was made knowing some of it and not all:

- **Wear.** Flash sticks tolerate far fewer writes than a drive. A slot is
  rewritten only on an update, a few times a year. The data volume is written
  constantly, which is what the in-memory working set limits. The health
  check should report a stick that has started returning errors (#394).
- **A stick pulled or knocked while running.** The system carries on from
  memory but cannot save anything. The health check has to say so loudly, and
  the box must not report a save or a job result as stored.
- **Speed.** Reading the image from a stick at start-up, and writing a 3 GB
  slot during an update, are slow on USB 2 sticks. The update page needs an
  honest progress display.
- **Size.** The stick is the limit on data. A box that needs more uses the
  share on other storage or the backup drive (#243, #393).
- **One stick is one point of failure.** Both slots are on it. Two slots
  protect against a bad version, not against a dead stick; the protection
  against that is the backup (#243) and a spare stick made from the box.
- **The backup, as built so far (#243, 2026-12-20).** An Owner presses
  "Back up now" beside a USB drive of 8 GB or more. The drive is given
  over to backups whole, as a stick is given over to pipeOS: the box reads
  no file system from it, so a drive somebody prepared cannot trick it. It
  holds two backups in two halves and a new one is written over the older,
  so one that fails half-way leaves the last good one alone
  (`crates/pipeosd/src/backup.rs`).
  - In it: the box's name, accounts, certificates, membership and the time
    chosen for the backup, and of
    the data volume the jobs, what they left, the office's files, the bin
    and the keys an Owner typed in for jobs. Not in it: the rest of the
    saved state, which is this machine's own, such as the newest version
    list it accepted.
  - It is sealed with AES-256-GCM in pieces of 1 MB, under a key worked
    out from the recovery code when a code is made and kept in the vault
    (`crates/crypto/src/sealed.rs`). The code itself is not kept, so a box
    that got its code before this was built has no key, and says so, until
    an Owner makes a new code.
  - A box nobody has claimed offers "Bring this box back from a backup" on
    its first page: the drive and the recovery code. All of the backup is
    read and checked before anything on the box changes, and then the box
    restarts as the one the backup is of.
  - After the first backup, which chooses the drive, the box makes one by
    itself a day after the last. It knows its drive by its own mark on it,
    whichever socket it is in. A backup that is due with that drive not
    plugged in has failed; one that failed is tried again every hour, and
    until one works the first page's verdict is "Backup failed".
  - An Owner can choose a time of day and its time zone, as for a job's
    schedule. A backup is then due at that time each day, once whatever the
    clocks do in spring and autumn, and one missed while the box was off is
    made once when it is on. Until then it is a day after the last. The
    choice is in the backup: a box brought back keeps it.
  - Not yet: the office's server and a second disk as places, a drive the
    box can start from, and a restore tried on a stick made by the
    installer. The page waits while a backup is made by hand, which for
    much data is long. A job that runs during a backup may be caught
    half-way.
- **Anyone holding the stick can change it.** Nothing checks the image at
  start-up, because Secure Boot is off, as today. The signature protects the
  download and the install, not a stick someone has taken away and edited.

## 10. Not yet known

Tried in a VM on 2026-12-10 (QEMU with UEFI firmware, Debian's GRUB 2.12,
Alpine 3.24 kernels, a toy system in each slot; the disk attached once as a
plain disk and once as a USB stick):

- [x] GRUB reads the kernel and start-up image out of a squashfs image
      written straight to a partition. It works with xz, gzip and lzo
      compression. **It does not work with zstd or lz4**: GRUB reports an
      unknown filesystem. The image is built with xz.
- [x] Alpine's own start-up image mounts the slot read-only with a memory
      layer on top (`overlaytmpfs=yes`). Two limits were found:
      it cannot find the slot by partition ID, only by device name; and the
      start-up image Alpine publishes for network boot has no USB disk
      driver. The release build therefore makes its own start-up image, with
      the disk driver in it and a small change to find the slot by ID.
      Finding it by device name is not good enough: with two sticks in a
      machine the names are not fixed.
- [x] GRUB reads and saves its settings file on the FAT partition under
      UEFI, on a plain disk and on a USB disk.
- [x] Try once, healthy: the new slot starts, marks itself good, and is the
      slot started from then on.
- [x] Try once, broken on purpose (the system panics): the box restarts by
      itself into the old slot.
- [x] Settings file filled with garbage: GRUB starts slot A.

Tried in a VM on 2026-12-11 with the real image and our own start-up image
(`scripts/check-start`; QEMU loads the kernel, there is no GRUB in it yet):

- [x] A machine starts from a USB stick, from either slot, finding the slot
      by the ID of the disk and never by a name. With a second stick
      attached that carries the same partition names, it starts its own and
      the second is not written.
- [x] Told an ID no disk has, it says so and restarts.
- [x] How large the real image is: 255 MB, from 200 packages and with no
      firmware (#404). The slot size (section 3) is still to be set from it.

Tried the same day with the whole stick (`scripts/make-stick`: Alpine's
GRUB 2.14 as a locked build tool, QEMU with UEFI firmware, the stick
attached by USB):

- [x] GRUB passes the ID of the disk it was loaded from and the slot, and
      the system starts from them. With a second stick attached, the same.
- [x] Try once with the real image: the slot to try is started once, and
      switched on again the box starts the good slot.
- [x] Try once with a version made to fail (its init cannot run, the kernel
      panics): the box restarts by itself into the old slot. The kernel is
      started with `panic=10`.
- [x] Told to try a slot with nothing in it: GRUB says so and restarts into
      the good slot.
- [x] Settings file filled with noise: GRUB starts slot a.

Still to be tried in a VM:

- [ ] How much memory the running system takes compared with today's.
- [ ] The second copy of the settings on the data volume, and the repair
      when the two disagree.
- [x] A hang, as opposed to a panic: the watchdog restarts the box, and a
      version that hangs while it is tried is followed by the old one
      (`scripts/check-start`, #529).
- [ ] The whole of an update, steps 1 to 8, with real images (Milestone A).

To be measured on an M920q (#404; needs Sam's hands; the steps are in
`docs/hardware-tries.md`):

- [ ] That the firmware lets GRUB write to the stick at all.
- [ ] Which watchdog it has, and that a hang restarts it.
- [ ] That a hang before the watchdog starts ends in a restart.
- [ ] That a kernel panic restarts the box.
- [ ] What a power cut leaves behind during a slot write and during a write
      of GRUB's settings.
- [ ] How long start-up and an update take from the sticks actually used, and
      the sizes of those sticks.
- [x] That the TPM is switched on in each box, and which kind it is. It is,
      in all four, and it is a chip of its own: TPM 2.0 made by Infineon
      (`IFX`), which seals with AES-128 and not AES-256. (2026-12-24, by
      `pipeos hardware` of 2026.12.8.)
- [x] That a stick-started system can seal a value to the TPM and open it
      after a restart. Shown on one of them (2026-12-24, box-4, two restarts
      apart). What becomes of a stick in another M920q is shown in virtual
      machines only (`scripts/check-start`).
- [ ] The firmware settings to record on each box while it is open: Secure
      Boot on or off, "after power loss" set to power on, whether a "boot
      once" choice exists, and the firmware version.

If the firmware will not let GRUB write to the stick, the fallback is the
firmware's own "start this once" setting, which lives in the machine rather
than on the stick. It is safe against power cuts but does not travel with the
stick.

## 11. From today's code

| Today | Fate |
|---|---|
| `scripts/50-build-image.sh` (one FAT partition from an Alpine ISO's files) | rebuild: the image build and the installer replace it |
| `scripts/40-build-apkovl.sh`, `lbu`, `lbu.list`, `lbu-canonical.sh` | drop: there is no saved-state archive |
| `overlay/etc/local.d/grow.sh` (carves the data volume on first boot) | drop: the installer creates it |
| `pipeos-flash` (overwrites the only boot partition in place) | drop: replaced by the slot write. Its checks on what it may write to are the reference for the installer's |
| `pipeos-selfupdate` (hourly, fetches `releases/latest`) | drop: replaced by the ask-first update and the version list (#376, #382) |
| `scripts/70-flash.sh`, `fleet/flash-box.sh` | drop: the bootable installer replaces them |
| `watchdog` init script | replaced by `image/startup/init` and `crates/pipeosd/src/watchdog.rs` (#529) |
| `pipeos-selfcheck` (always reports success, no time limit) | rebuild as the health verdict (#394) |
| `scripts/60-run-vm.sh`, `61-run-vm-usb.sh` | carry, for the VM tests |

Known defects this design removes rather than fixes: an install that fails
after the write may leave saves unprotected (#415), "rolled back" logged when nothing
was (#406), a box reinstalling daily (#414), a save that saved nothing (#419).
Each still gets a test in the new code, per the plan's rule 5.

## 12. Decided (2026-12-10)

Sam, by answering questions on this draft.

1. **The system is one image** (section 4). Each slot holds one read-only
   image of the whole installed system, built by CI. Installing packages at
   start-up is dropped.
2. **The first stick is made with a bootable installer** (section 8), not a
   workstation script.
3. **"Make a stick" from the dashboard** is in the first release.
4. **One try per update** (section 5).
5. **Shipped sticks are 32 GB.**
6. The in-memory working set stays, rebuilt with #413 fixed (confirmed; see
   `docs/core.md`).

## 13. Decided (2026-12-11)

Sam, by answering questions.

1. **A release is offered to every box at once** (#382). There is one
   version list. Not chosen: listing a release for the lab's boxes first, and
   offering it to a growing share of boxes over days. Testing before
   publishing is #381 and #427.
2. **A box moves to the next version by importing from its old stick**
   (#384). The box starts from the new stick with the old one also plugged
   in (changed the same day: see item 9). The installer reads the old stick
   read-only, converts the saved state and copies the data. The old stick
   is never written, so it is the way back. Not chosen: a backup and
   restore, and converting at the lab before the visit.
3. **Every box gets its own new stick** (#384). At a site with several
   boxes, none is installed over the network during the move.
4. **Add-ons update with the system** (#444, `docs/core.md` section 8). An
   update swaps the add-on bundles with the slot and keeps the previous
   bundles until the next update, so a go-back restores both without a
   download. *Still to design:* where the two sets of bundles sit on the data
   volume and how step 8 of an update puts the old set back.
5. **Updates are built first** of the four parts of the first release.
6. **The M920q is the only supported machine** in the first release (#404).
7. **The installer and the slot switch are Rust**, part of the small
   privileged program (`docs/core.md` section 8). The VM trial in section 10
   used shell and is reference only.
8. **Tool bundles are add-ons** and follow item 4: they update with the
   system and the previous set is kept for a go-back.
9. **During the move the old stick goes in only when the new system asks
   for it** (#455). The box is started from the new stick alone, which
   replaces "with the old one also plugged in" in item 2. With the old stick
   in, the new system still uses only its own partitions (section 3), and
   the old stick is only read.

## 14. Decided (2026-12-30): any disk of its own (#712)

Sam, in an interview. This replaces "the internal drive is not used" in
section 2 and in `docs/core.md` section 8, item 2.

1. **pipeOS is disk agnostic.** It is one image, and it runs from a USB
   stick, an NVMe drive or a virtual machine's disk. A box behaves the same
   on each: the four partitions of section 3, two slots, updates and going
   back, and the encrypted data volume. It computes in memory as before.
2. **A box uses one disk, its own**, found by its ID as before (section 3).
3. **The start-up image loads the driver of the box's own kind of disk and
   no other.** GRUB's menu names the kind, as `pipeos.kind=usb`, `nvme` or
   `virtio`, and `image/startup/modules` says which drivers each kind takes.
   A box that started from a stick therefore has no driver for the drive
   inside its machine: it cannot see it, and so cannot read or write it.
   That is why the NVMe driver was left out until now, and it still holds.
   - A menu that names no kind means `usb`: a stick made before this starts
     as it did.
   - Whatever writes a disk writes its kind into the menu. The word is
     always 18 characters long, so that it can be put in without rewriting
     the partition (`scripts/make-stick --kind`).
   - A disk copied by hand onto another kind has the wrong word. The
     start-up waits for the named kind first (a stick takes seconds to
     appear), then loads the others in turn, starts, and says on the console
     which kind the disk is.
4. **The USB drivers are loaded later on every box**, by the system
   (`pipeos-data`): a backup's drive is on USB whatever the box's own disk
   is. A USB drive is put in by a person, and is never used unless it is
   named.
5. **The installer may write pipeOS onto the drive inside a machine**, and
   says plainly that the drive is erased (section 8 changes with that
   piece). "Make a stick" on a running box stays USB only: offering the
   internal drive there would mean loading its driver on a running box.
6. **A virtual machine is a supported kind**, with the security chip
   required as on a box.
7. **A box with no disk at all** is wanted in a later release, for security
   and to make a cluster easy to set up (#551). Nothing here rules it out:
   the system already runs from memory, with the disk read only for the
   image.

## 15. Proposed: a box with no disk (#715)

Built: the start-up, the box that serves, one at a time in a cluster, and
the blank box before and after it is accepted. Each part says below
whether it is built. What Sam decided is marked; the rest is proposed, and
what is still open is at the end.

A machine with no disk starts pipeOS from a box of the cluster, over the
network, and runs it wholly in memory. It is the same image. One box with a
disk starts the others, so a cluster needs one stick and not four.

### What is decided (Sam, 2026-12-31)

1. **A box with no disk comes up blank at every start, and is a new box
   each time.** It keeps no name, no people, no jobs and no files of its
   own, and the cluster does not know it again. What lasts is on the boxes
   that have a disk, and every cluster has at least one.
2. **An Owner confirms each one.** A machine that started from the
   cluster's box waits, and is in the cluster only after an Owner's yes for
   that machine. This holds at every start: after a power cut or a new
   version, each blank box waits for an Owner again. (This replaces "whatever
   starts from the cluster's box is in the cluster", said the night before.)
3. **The yes is asked after the machine has started and before it joins.**
   The image is public, so handing it out gives nothing away.
4. **A confirmed blank box is given everything a member is**: the member
   list, jobs, a role, and the keys shared with every box. It holds them in
   memory, and they are gone when it stops.
5. **A box hands out the image only while an Owner has that switched on.**
   It is off until then.
6. **One box carries the rest.** While the box that serves is off, no blank
   box can start. The Cluster page says so. A cluster in a cloud will have
   the same shape: one box with a disk, the rest blank.

### How a machine gets it

- The machine's firmware is set to start from the network (PXE). An M920q
  does this by itself when it finds nothing else to start.
- The office's router gives the machine its address, as it gives every
  machine one. **The box gives out no addresses.** It adds one thing to the
  router's answer: where the first program is. (This is what #431 asked:
  "the box never hands out network addresses and does not interfere with
  the office's router".)
- The first program is GRUB, built to start from the network. It fetches
  its menu, the kernel and the start-up image from the box, and starts
  them. The menu names the kind `net` and the box's address.
- On the box, the answering and the first files are `dnsmasq`'s work, from
  Alpine, in its mode that gives no addresses. It runs only while the
  switch is on. Proposed over writing our own: a program that reads what
  any machine on the network sends, as root, is better one that many have
  read.

### What the start-up image does

`net` is a fourth kind beside `usb`, `nvme` and `virtio` (section 14).

1. It loads the drivers of network cards and of no disk. The start-up image
   grows by those drivers: Intel's for the M920q, and a virtual machine's.
2. It asks the router for an address.
3. It fetches the system image, with its signature file, from the box into
   memory. The image is the one the box runs, read from its own slot, so a
   cluster started this way is on one version.
4. **It checks the image against the release keys before starting it**, and
   stops if it does not verify. This needs a small program in the start-up
   image that it does not have today: a slot on a disk was checked when it
   was written.
5. It mounts the image from memory, with the memory layer over it, and goes
   on as every box does.

Built so far: this start-up, and the box that serves it. The boot loader's
words are `pipeos.kind=net pipeos.from=http://ADDRESS/start`, and the two
files fetched are `pipeos.squashfs` and `pipeos.squashfs.sig` under that
address. The program that checks is `pipeos-check`, in the start-up image
with the two release keys; it is about 3 MB that every box's start-up image
now carries. Not more than 1 GB is fetched.

### What the box that serves does

Built, and tried with two virtual machines on a network of their own
(`scripts/check-start`, the group `serving`).

- The switch is an Owner's, on the Cluster page, or on the first page of a
  box that is by itself. `pipeosd` keeps it as one empty file, and the
  service `pipeos-netboot` runs only with it. Off, the box opens nothing
  and answers nobody.
- `dnsmasq` answers a machine that asks the network where to start from,
  with where and nothing else: the address in its answer is 0.0.0.0. It
  hands out, by TFTP, GRUB, GRUB's menu, the kernel and the start-up image.
  The last two are the files the box itself started from.
- GRUB has to be told the box's address. It would otherwise ask the router
  that gave the machine its address, which is where GRUB 2.14 looks. The
  address is written into GRUB's file by the box when it begins to serve,
  over 15 characters kept for it, as the kind of disk is written into a
  stick's menu (section 14). So the box serves again when its address
  changes (`/etc/udhcpc/post-bound/pipeos-netboot`).
- The system image is handed out by the box's own pages, on port 80, as
  `/start/pipeos.squashfs` and `/start/pipeos.squashfs.sig`, to whoever
  asks and to four at once. No new program listens for it. The pages read
  the running slot through a device that cannot be written, and send as
  much of it as the image is long; the signature file is the line that
  follows the image in its slot. A box whose slot has no signature file
  after its image does not serve, and says so.
- The firewall dropped everything from a machine that has no address yet,
  which is every machine that asks where to start. While the switch is on,
  and only then, such a machine is heard on the one port it asks on.
- Not built: that only one box of a cluster serves at a time. Two that both
  serve both answer, and the machine takes the first.

### What is checked and what is not

Said plainly. With Secure Boot off, which is how every pipeOS box starts,
nobody checks the first program the firmware fetches, nor the kernel and
start-up image after it. **A machine that starts from the network trusts
that network.** Somebody on it who answers first can start the machine on
anything.

The check in step 4 is still worth having. It catches a damaged or
half-fetched image, and it is what a machine in a cloud will rely on, where
the first program comes from a small disk of the machine's own and only the
image comes over the network.

### What a blank box is

- No slots and no data volume. `/data` is in memory, and is gone when the
  machine stops. The health check does not count that against it.
- No setup page and no accounts, from its first moment. A new box with a
  disk offers its setup page to whoever opens it first; a blank box never
  does, or anybody on the network could make it theirs. It shows its six
  digits and waits.
- An update is a restart: it fetches whatever the serving box then runs,
  and is confirmed again. Going back is the same.
- It needs about 1 GB of memory more than a box with a disk: the image
  (about 240 MB), and room for what would have been written to the disk.

Built: the first two, and tried in a virtual machine (`scripts/check-start`,
the group `serving`). `/data` is in memory, up to half of the machine's.
`pipeosd` knows by the word `pipeos.kind=net`, makes nobody its Owner, and
says on the screen what the machine is. Its page says the same and has the
six digits, which also come on its screen when a box asks. Once accepted
its page says that it is a machine with no disk and part of a cluster until
it stops, and "Update every box" leaves it out.

### Joining

Nothing new is built for it. A blank box comes in by the second way of
`docs/cluster.md` section 5, as a new box that nobody has claimed does: its
screen and the Cluster page of every member show the same six digits, and
an Owner accepts it. No password crosses. One click is for one machine.

**Its record ends by itself.** Built. Since each start is a new box, the
record of a blank box in the member list carries a time at which it ends,
three minutes after it was made. A member that heard the blank box in the
last half minute moves that time on when less than two minutes are left, so
a box writes its list once a minute for such a machine; the blank box does
the same for its own record. Once the time is past every member drops the
record, within about three minutes of the machine's stopping; also a
member that was started after the machine stopped and never heard it
(2026.12.14 kept such a record for good). The Cluster
page marks such a member "no disk", and a waiting blank box has a button of
its own there: one press accepts one machine. Without this the list,
which holds 64 and clears none, is full after about twenty restarts of
three boxes. A record that has ended cannot be brought back by an old copy
of the list, because the time is in the record.

A role an Owner gave a blank box is lost when it stops. The Owner gives it
again to the box that takes its place.

**Many at once, by a pass** (#746). Built. One press for one machine does
not do for twenty. Under the switch, an Owner makes a pass: how many
machines, and for how many hours. While it holds, a machine that starts
from this box joins without being accepted, as a machine that only works,
and it leaves and switches off at the pass's end (`docs/cluster.md`
section 5). The box hands the pass out in the menu a machine fetches at its
start (`pipeos.pass=`), so whatever starts from the box while the pass
holds comes in by it; what it comes in to is work and nothing else. A
machine past the pass's number waits with its six digits, as every machine
does when there is no pass.

### The switch

- On the Cluster page: "Let machines start from this box". Off by default.
- One box of a cluster serves at a time. Switching it on on a second moves
  it. Built: the switch is written into the member list
  (`Members::set_serving`), the one set last holds on every box, and a box
  whose list names another switches itself off. The other boxes' pages say
  which box starts them.
- It stays on across a restart of the serving box, so that after a power
  cut the blank boxes start again once that box is up. They then wait for
  an Owner (decision 2).
- While it is on, the firewall lets the office network reach what serves,
  and nothing more. While it is off, a machine that asks hears nothing from
  the box.
- Each machine started is written to the box's log: its network card's
  address, the name it was given, when.

### From a computer that is not a box

Built (`scripts/start-machines`). A cluster whose boxes all have no disk
still has one member with a disk (decision 1): a computer that runs the two
programs of a release as ordinary programs, under whatever system it has.
It holds the cluster and starts the machines, and does none of the
cluster's work (Sam, 2027-01-01).

- `sudo scripts/start-machines VERSION` fetches that release's image and
  serves it only if the release keys signed it. The program that checks
  is built from this repository, since a release cannot vouch for itself.
  Everything else that runs is taken out of the checked image: `pipeosd`,
  the pages, and `dnsmasq`. Nothing is installed on the computer.
- The cluster is a folder, `~/.local/share/pipeos/cluster`: its people, its
  settings, its list of members, its keys. While the folder is kept the
  cluster is, and it is as private as a box's disk.
- The switch, the six digits and "Accept this machine" are the ones above,
  on the page the command names. What a machine fetches is set out by the
  same script a box uses (`/usr/libexec/pipeos-start-files`).
- Root is needed for the ports a machine asks on and the pages' two. The
  two programs run as the person who ran `sudo`; what `pipeosd` would do
  to a box (restart it, change its firewall, mount a disk) it is refused
  here, and it is shown no disks of the computer's.
- While the command does not run, the machines that are up go on, none can
  start, and nobody can be accepted. Started again, the cluster is as it
  was, and each machine that starts waits for an Owner as a new one.
- A new version: the command is stopped and started with it, and the
  machines are started again.
- It says in the member list that it is a program and does no work
  (`no_work`, which `pipeosd --no-work` writes for itself and nothing takes
  back). "Make a team" gives its roles to the boxes and never to it, the
  measurement hands it nothing, "Update every box" leaves it out, and its
  Cluster row says what it is. Asked to run a job or to update itself, it
  refuses and says why. A release up to 2026.12.14 does not know the word,
  and run by this command is a member like any other.

### How it is checked

- `scripts/check-start`, the group `here`: the command in a network of its
  own, and a virtual machine with no disk that starts from it twice, the
  command stopped and started between.
- `scripts/check-start`: a virtual machine with no disk, given the kernel
  and start-up image as GRUB would give them, fetches the image, checks it
  and starts; and stops, saying why, when one byte of the image is changed.
- `scripts/check-cluster`: a virtual machine with no disk, set to start
  from the network, beside a virtual box and a stand-in for the office's
  router. With the switch on it starts, shows its digits and waits; once
  accepted it is on the Cluster page; once stopped its record goes by
  itself. With the switch off it gets nothing. The router's own answers
  are unchanged.
- On the team's four boxes, by hand, once: one keeps its stick, the other
  three start from it and are accepted. Written in
  `docs/hardware-tries.md`.

### The pieces, in order

1. The start-up image's kind `net`: network drivers, the fetch, the check.
2. The serving box: `dnsmasq`, GRUB for the network, the image handed out,
   the firewall, the switch.
3. The blank box in the cluster: no setup page, accepted by its digits,
   and a record that ends.
4. What a blank box's own pages and health check say.

### Not in this

- A machine in a cloud. It will use steps 3 to 5 of the start-up, with the
  first program on a small disk of its own.
- UEFI's start over HTTP, IPv6, and PCs other than the M920q.
- Secure Boot.
- A second box that serves, and blank boxes that start each other
  (decision 6).
- Knowing a blank box again after a restart (decision 1).

### To decide

1. **Whether the office's network lets the box answer.** Some switches drop
   such an answer when it does not come from the router's port (#431 left
   this open). To be tried on the lab's switch. If it is dropped, the page
   says so and the way in is a stick.

## 16. Shutting down and restarting from a page

An Owner shuts a box down or restarts it from a page, without going to the
machine: under "Shut down or restart" on the Cluster page, or on the first
page of a box that is by itself. They choose this box, another box of the
cluster, or every box, and press one of three buttons. The page asks once
before it is done.

- **Shut down.** The box stays off until somebody presses its power button.
  pipeOS does not switch a machine on.
- **Restart.** As after an update: the box is back in about a minute.
- **Restart into the firmware's settings.** The machine stops in its own
  settings (what a maker's first screen calls Setup or BIOS), on its own
  screen, and starts when they are left. That is where a machine is told
  to start from the network (section 15). The box asks its firmware through
  the firmware's own variable for this (`OsIndications`), once: the
  firmware clears it. A machine whose firmware says it cannot be asked is
  left running, and the page says to restart it and press the key its
  first screen names.

What holds for all three:

- Only an Owner, and one box asks another only as a member of the same
  cluster (`power` in `docs/cluster.md`). A box of an earlier version does
  not know the question and says so; it is done on that box itself.
- With "Every box" the other boxes are asked first and the box whose page
  it is goes last. A box that does not answer is left as it is and named.
- Work that is running on a box stops, as when its power goes. A box that is
  updating refuses.
- A machine with no disk comes back as a new one and is accepted again, as
  at every start (section 15).
- A member that is a program on a computer is not a box: it is not on the
  list, refuses if asked, and is stopped on its computer.
- The box hands on `pipeos.local` before it goes, as before any planned
  restart (#432).
