# pipeOS W27 — the `next` branch

This branch is the next version of pipeOS. It shares no history with `main`,
which holds the frozen version that boxes in use run. `README.md` has the
layout; `docs/core.md`, `docs/cluster.md` and `docs/boot-and-update.md` are
the designs. Work is tracked in the `next` milestone.

## Nothing here may reach a box running the current version

Those boxes ask GitHub for this repository's "latest" release, and "latest"
belongs to the whole repository, not to a branch.

- Never publish a release marked latest. A release from this branch is a
  pre-release created with `--prerelease --latest=false`, and never carries a
  file named `SHA256SUMS`, `pipeos-repo.tar.gz` or `pipeos-usb.img.xz`.
  `scripts/check-release-channel` enforces both.
- Never push to `main`, merge `next` into it, or merge it into `next`.
- Never delete or edit an existing release or a `repo-*` tag: the newest one
  is what today's boxes compare themselves against.

## Working here

- Changes arrive by pull request into `next`, one issue at a time.
- Each "Done when" line of an issue becomes a test in an executable
  `scripts/check-*`; a check proves itself by breaking the thing it guards.
- **Before every push: `sh scripts/ci.sh`, and then
  `PIPEOS_NO_KVM=1 taskset -c 0 sh scripts/ci.sh`.** It runs every
  `scripts/check-*`, which is all CI runs. The second run is on one CPU
  because GitHub's builder is a small machine: on 2026-12-11 a test that
  passed here every time failed there, on a race only a slow machine loses.
  It is without KVM because GitHub's run is: virtual machines there are
  emulated, after KVM inside GitHub's own virtual machine twice left a
  machine's firmware stopped before GRUB (2026-12-12). The two runs may go
  side by side, each with its own `TMPDIR`. A failed run on GitHub costs
  money and power; a push goes up only when both runs pass here.
- `scripts/check-image` builds the real system image and `scripts/check-start`
  starts it in a virtual machine; a run of `scripts/ci.sh` builds it once
  for both. They need `newuidmap` (Debian package `uidmap`) or root,
  `qemu-system-x86_64` (Debian package `qemu-system-x86`), room under `TMPDIR` for about 1.5 GB (`/tmp` here is too small:
  `TMPDIR=$PWD/target/tmp`), and the Alpine packages, which are downloaded
  once into `~/.cache/pipeos/packages`. Without `/dev/kvm`, or with
  `PIPEOS_NO_KVM=1`, the machine is emulated, which is slower.
- A build of the programs fetches nothing; the image fetches only what
  `image/*.lock` names, each checked. A new outside library needs its source in
  `vendor/` and a row with a reason in `docs/libraries.md`
  (`scripts/check-libraries`).
- The toolchain is the one in `rust-toolchain.toml`; changing it is its own
  pull request.

## The frozen version

Fleet work on today's boxes (deploys, drills, `pipeos` verbs) is done from a
checkout of `main`, with that branch's `CLAUDE.md` and its `pipeos-fleet`
skill. None of it applies to this branch.
