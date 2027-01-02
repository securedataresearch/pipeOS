# Trying it on an M920q

What the virtual machine cannot show is tried by hand on a real box
(#404). Each try is short, uses one box and one or two USB sticks, and
writes nothing to the box's internal drive. Results go into
`docs/boot-and-update.md` section 10.

## The first try: does a box start from the stick, and can GRUB save its file

About 25 minutes. You need one M920q with a monitor and keyboard, a USB
stick of 8 GB or more that may be erased, and for step 5 a second stick.

### Make the sticks' contents (on the workstation, about two minutes)

```sh
cd ~/pipeOS && git checkout next && git pull
export TMPDIR=$PWD/target/tmp
scripts/build-trial target/trial
image=target/trial/pipeos-$(cat target/trial/VERSION).squashfs
scripts/make-broken-image $image target/trial/broken.squashfs
scripts/make-broken-image --frozen $image target/trial/frozen.squashfs
scripts/make-stick --other $image --try b $image target/trial/try-healthy.stick
scripts/make-stick --other target/trial/broken.squashfs --try b $image target/trial/try-broken.stick
scripts/make-stick --other target/trial/frozen.squashfs --try b $image target/trial/try-frozen.stick
```

Each `make-stick` prints the stick's ID. The files are 6 GB long and mostly
empty.

### Write one to the USB stick

Plug the stick in and find its name. **Check the size and model: this
erases it.**

```sh
lsblk -o NAME,SIZE,MODEL,TRAN
sudo dd if=target/trial/try-healthy.stick of=/dev/sdX bs=4M conv=sparse status=progress && sync
```

### What to do, and what to write down

1. **Does it start.** Stick in the M920q, power on (F12 for the boot menu
   if it starts its own drive). Expect on the screen, in order:
   `pipeos-grub: disk <ID> slot b`, kernel messages,
   `pipeos-startup: disk <ID> slot b (/dev/sdX3) version ...`, then
   `OpenRC ... is starting up`, then a login prompt. There is no login yet.
   Write down: did it start; which lines appeared; anything in red.
2. **Can GRUB save its file.** That start was slot b, tried once. Hold the
   power button to switch off, then power on. Expect `slot a` this time. If
   it says `slot b` again, the firmware did not let GRUB write to the
   stick: that is the finding (section 10's fallback applies).
3. **Does a panic restart the box.** Write `try-broken.stick` to the stick
   (same `dd` line) and start the box. Expect `slot b`, then
   `Kernel panic`, then about ten seconds, then the box restarts by itself
   and comes up on `slot a`. Write down: did it restart by itself, and how
   long it took.
   **Does a freeze restart the box.** The same with `try-frozen.stick`.
   Expect `slot b`, a line `pipeos-startup: watchdog: <name>, active, 40
   seconds`, and then nothing more to happen until, about 40 seconds later,
   the box restarts by itself and comes up on `slot a`. Write down the
   watchdog's name, and whether it restarted. If the line says `this machine
   has none`, that is the finding (#529).
4. **Firmware settings**, while you are there (F1 at power on): Secure Boot
   on or off; "After Power Loss"; whether a "boot once" choice exists; the
   firmware version; Security Chip (TPM) on, and which kind.
5. **Two sticks.** With the stick from step 3 still in, plug a stick of
   today's version (or any second bootable stick) into another port and
   power on. Write down which one the firmware starts, then swap the two
   ports and try again.

### If nothing appears on the screen

GRUB and the kernel use the firmware's own display. A black screen after
the Lenovo logo means GRUB did not start: check that the stick is first in
the F12 menu and that "UEFI" boot is enabled, and write down what the F12
menu calls the stick.

## No disk, started from the workstation: the first try (2027-01-01)

One of the team's four M920q, its stick out and its firmware set to start
from the network; on the workstation (Debian, on Wi-Fi, a VPN connected),
`sudo scripts/start-machines 2026.12.15` with "Let machines start from this
box" on (#715, `docs/boot-and-update.md` section 15).

What was seen:

- **The box never asked.** Its screen showed "Checking media presence" over
  and over, then "No OS found". The workstation's record of who asked
  (`/run/pipeos/heard`) had no line from it through several restarts.
- **Why.** The team's boxes are cabled through a Mellanox ConnectX-3 card
  alone. The M920q's firmware starts from the network by its built-in
  Intel port, which has no cable. Its list of what to start from (F12) has
  "IPv4" and "IPv6" network entries and none for the Mellanox card: the
  card carries no start-up driver this firmware (UEFI) uses.
- **The workstation did hear the network.** An ordinary request for an
  address, from some other device, reached it at 10:34, through the Wi-Fi
  and with the VPN connected. Whether that device was cabled is not known,
  so the step from cable to Wi-Fi is likely and not shown.
- **pipeOS had a gap of its own.** The start-up image of 2026.12.15 had no
  driver for the Mellanox card, so a box that did ask through it could not
  have fetched the system. The driver is in `image/startup/modules` since.
- **The command had three faults a real computer showed** and the check,
  which ran it as root with a `/run` that runs programs, did not: started
  through `sudo` the program could not own its folders; its stand-in
  programs were in `/run`, where Debian runs nothing; and a second Ctrl-C
  left `/run/pipeos` behind. All three are put right, and the check's
  `/run` is Debian's now.

So these four boxes, as they are, do not start with no disk. Not yet
tried: a Mellanox card with a UEFI start-up driver.

## No disk, started from the workstation: a box on its built-in port (2027-01-01)

The same workstation and the same command, still running from the first
try (2026.12.15; on Wi-Fi, the VPN connected). Another Lenovo box, cabled
by its built-in network port and set to start from the network.

What was seen, from the workstation:

- **It asked and was answered.** The record of who asked began to grow at
  11:01. The box took the address 192.168.254.63.
- **It started in about a minute.** At 11:02:22 its own `/ready` said
  version 2026.12.15, health pass. The system came to it over the
  workstation's Wi-Fi, so a question from a cabled machine does cross to
  Wi-Fi on this network, with the VPN connected.
- **It waited to be accepted.** Its first page said "This machine has no
  disk" and showed six digits (105 818). The cluster still had one member.
- **An Owner accepted it on the workstation's page**, and it joined: its
  page says "This is box-2. It is a machine with no disk, and part of a
  cluster until it stops", and lists the workstation's member as the other
  box.

So a cluster whose only box has no disk was started from a computer that
does not run pipeOS. Not yet tried: a job on that box; several such boxes
at once; everything switched off and on again.

## No disk, started from a box of the team (2027-01-01)

The team's four boxes, sticks in, and the fifth box of the try above on
its built-in port. All on the office's one network.

- **The four were updated first.** "Update every box" on box-1, from
  2026.12.13 to 2026.12.15: one box at a time, all four back and healthy
  in 3 minutes 30 seconds.
- **box-1 was switched to start machines**, and the command on the
  workstation was stopped, so that one box alone answered.
- **The fifth box was switched off and on.** It asked the network, was
  answered by box-1 (which is on the network by its Mellanox card), and
  came up with no disk on 2026.12.15. So the office's switch lets a box
  answer a machine that asks.
- **It waited on box-1's Cluster page**: "ThinkCentre M920q, serial ends
  RV4V. No disk", with six digits. The box's own page showed the same
  digits beside three others, one for each box of the cluster.
- **Accepted, it is box-5**: "Working, no disk, version 2026.12.15" in the
  list of all four boxes, and its own page names the four.

The clicks were made over ssh as the user `manage` (`pipeos press`), and
the digits read from the box's page and not its screen.

Not yet tried: a job on box-5; box-1 switched off and on again while box-5
runs; several machines with no disk at once.

## A cloud machine, taken over: the one try (2027-01-01)

Stopped the same day: taking over a machine that runs another system is
not wanted, and the cloud is outside the scope for now (#551). What the
try showed, for whoever takes a cloud up again.

One DigitalOcean machine, 2 GB, stock Debian 13, for under an hour. The
aim was to restart it from Debian straight into pipeOS's kernel (`kexec`),
with the system image of 2026.12.15 handed over in memory.

- **DigitalOcean gives a machine no address by asking.** A request on its
  network card got no answer. The address, the way out and the name server
  are written into the machine when it is made, so pipeOS would have to be
  handed them.
- **The release fetches there in 7 seconds**, with the right checksum.
- **In a virtual machine here both halves work.** pipeOS's kernel, with
  the system image inside its start-up image, checked against the release
  keys, reached "this box is ready" in about 4 seconds. Debian 13's own
  kernel and its `kexec`, in a second virtual machine, jumped into that
  and it went on.
- **On the DigitalOcean machine the same jump left it answering nothing**,
  twice: no page, no answer to a ping, and no return to Debian. Its screen
  was not read, and the cause is not found. Its two network cards were as
  Debian had them (the public one first).
- The machine was deleted after.

## Twenty machines with no disk, by one pass (2027-01-01)

`scripts/try-cluster --blank 20`, on the workstation (16 cores, 125 GB of
memory): one box on a stick and 20 machines with no disk, each a virtual
machine with 2 GB, on a network of their own. The script does what an
Owner does: it names the box, presses "Let machines start from this
box", and makes a pass for 20. Then the 20 are switched on together.

- **All 20 were in the cluster 64 seconds after they were switched on**,
  with no yes for any of them, each listed as "no disk, work only". The
  first came in after 40 seconds, and 17 were in 9 seconds after it. Each
  had asked the network where to start, fetched the system from the box
  (227 MB), checked it against the release keys and started it from
  memory.
- From the command to that moment: 77 seconds, the box's own start and
  setting up included.
- Then the box and the 20 did the short sum together, and the answer was
  right: 1.2 seconds, against 12.7 for the box alone. There are 21
  machines on 16 cores here, so that number says that the work was
  shared out, and nothing about what 20 real machines would do.
- With 3 machines: 15 seconds from switching them on.
- What the first try found: of three machines that came in at the same
  moment, only one did, since each had picked the same name. A machine
  that finds its name taken now takes the next (`accept_one`,
  `crates/pipeos/src/boxes/mod.rs`), and `scripts/check-cluster` starts
  two at once.

Not tried: real machines by the tens. The box hands the system to each
over the office's network, so 20 real machines fetch 4.5 GB from one box.

## A real machine by a pass, on the team's cluster (2027-01-01)

The four boxes on 2026.12.16, and the fifth, a ThinkCentre M920q with no
stick, on its built-in port. box-1 starts machines.

- An Owner made a pass on box-1 for one machine and one hour
  (`pipeos press /cluster/pass machines=1 hours=1`). The fifth box was
  switched off and on. **It was in the list with no click**, as "box-5
  Working, no disk, work only, until 2027-01-02 01:31 UTC, version
  2026.12.16", and the pass said "1 came in by it".
- **At the pass's end it left and switched itself off**: at 01:31 UTC
  box-1's page listed four boxes and no pass, and the machine no longer
  answered on the network.
- It could not be restarted from box-1 before that start: it still ran
  2026.12.15 from memory, which cannot be asked to restart, and box-1's
  page said so. From 2026.12.16 a machine with no disk can be.
- The four boxes went from 2026.12.15 to 2026.12.16 by "Update every
  box" on box-1 in 3 minutes 20 seconds.
- **Not understood:** during that update the fifth box, a member by a
  click since the morning, was lost: afterwards it was on box-1's page as
  a new machine waiting, under another identity and still on 2026.12.15,
  so it had started again at some moment. In virtual machines the same
  does not happen: a machine with no disk that was accepted by a click
  stayed a member, without starting again, while the box it started from
  lost its power and came back, for the four minutes watched
  (2027-01-01).
