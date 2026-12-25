# pipeOS W27 — the `next` branch

This branch is the next version of pipeOS. It shares no history with `main`,
which holds the frozen version that boxes in use run. `README.md` has the
layout; `docs/core.md`, `docs/cluster.md` and `docs/boot-and-update.md` are
the designs. How the work is tracked is under "Issues" below.

## Issues

Three levels and no more: a day (label `epic`), the pieces under it
(sub-issues), and the "Done when" lines in a piece. A piece has the form in
`.github/ISSUE_TEMPLATE/work.md`.

- A new idea or bug becomes a line in the piece it belongs to. A new issue is
  made only when no piece fits.
- What is not for W27 goes on the one list, #551.
- A decision goes under "Decided" in the piece, not in a comment.
- A line that needs a person and not code goes on #551, so that it does not
  hold a finished piece open (#159 held these until it closed, 2026-12-25;
  the licence is #706).
- A piece closes when its last line is ticked.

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

- Changes arrive by pull request into `next`: one pull request for each
  piece of a milestone, of several commits if that is what the piece is.
- Each "Done when" line of an issue becomes a row in an executable
  `scripts/check-*`: one row for the line. Edge cases are unit tests in the
  Rust code.
- Tests are kept few. A refusal gets a row only when it protects something
  that cannot be put back (data, a secret, a box that must still start),
  and then one row for the rule, not one for each way of breaking it. A
  row that starts a virtual machine says what it costs in its pull request.
- **Before every push: `sh scripts/ci.sh`.** It runs the checks the change
  can reach: a check says what it depends on in an `# inputs:` line, and is
  skipped when neither it nor anything there differs from `next`. A check
  without that line runs on every change, and `sh scripts/ci.sh --all` runs
  every one (`scripts/check-ci` holds the rules). A push goes up only when that run
  passes here.
- **Merges go through `scripts/pieces merge NUMBER...`**, and pieces for the
  team of boxes through `scripts/pieces post` (since 2026-12-24). It joins
  the pull requests, runs the checks on the joined files and merges them. It
  refuses when the last run of GitHub's on `next` that ran to its end
  failed, and a team's piece that has not passed as it is now. It does not
  wait for a run that goes on: the joined files passed here, and the merge
  starts a run that does what the one before had left. A release is tagged
  only on a commit whose own run at GitHub passed.
- GitHub runs nothing on a pull request (since 2026-12-21: it was most of
  what the runs cost). The run here before the push is the pull request's
  check, and it is merged on that.
- GitHub runs the same script on `next` after each merge, without
  `scripts/check-start` (`--not check-start`; since 2026-12-21): the run of
  it here before the push, with KVM, is the one that counts. Started by
  hand, GitHub runs it too (`--only check-start`, on a second builder), with
  virtual machines emulated (`PIPEOS_NO_KVM=1`): KVM inside GitHub's own
  virtual machine twice left a machine's firmware stopped before GRUB
  (2026-12-12). Its builder is a small machine, about a third as fast as
  this one, and a limit of a few seconds that only a slow machine reaches
  has failed there after passing here (2026-12-11, 2026-12-21).
- `scripts/check-image` and `scripts/check-start` are the slow ones, and a
  change to the programs alone (`crates/`) does not reach them. After a
  change to how `pipeosd` updates, goes back or meets its slots, run
  `TMPDIR=$PWD/target/tmp sh scripts/check-start` here before the push.
- A check that passed is not run again while it and its inputs are the
  same, here or on GitHub: `scripts/ci.sh` remembers it by their content.
- On a machine with eight processors or more `scripts/ci.sh` runs the
  checks side by side and shows what each said when all are done: every
  check but `check-start` in about 5 minutes here. One at a
  time: `PIPEOS_CI_ONE_AT_A_TIME=1`.
- A merge into `next` runs what has not passed yet on the files as they are,
  and stops the run of the merge before it (since 2026-12-24): only the
  newest state of `next` is told of, and nothing goes unchecked. Every
  check is run on `next` by hand before a release (`gh workflow run ci-next`,
  or `sh scripts/ci.sh --all` here), not every night. A failed
  run on `next` is put right before anything else is merged.
- A branch that passed and is then rebased onto `next`, or merged with it,
  without a conflict needs no second run here.
- **Before a release's tag: `scripts/rehearse-release VERSION`.** It runs
  every step GitHub's release workflow runs (`scripts/release-steps`), here,
  with the trial's keys, and publishes nothing. A few minutes; no part of
  `scripts/ci.sh`.
- `scripts/check-image` builds the real system image and `scripts/check-start`
  starts it in a virtual machine; a run of `scripts/ci.sh` builds it once
  for both. They need `newuidmap` (Debian package `uidmap`) or root,
  `qemu-system-x86_64` (Debian package `qemu-system-x86`), room under `TMPDIR` for about 1.5 GB (`/tmp` here is too small:
  `TMPDIR=$PWD/target/tmp`), and the Alpine packages, which are downloaded
  once into `~/.cache/pipeos/packages`. Without `/dev/kvm`, or with
  `PIPEOS_NO_KVM=1`, the machine is emulated, which is slower.
- A build fetches only what `image/*.lock` names, each checked: for the
  programs the C compiler (`scripts/c-compiler`; aws-lc, behind
  `crates/crypto`, is C), for the image the rest. Libraries come from
  `vendor/` alone. A new outside library needs its source in
  `vendor/` and a row with a reason in `docs/libraries.md`
  (`scripts/check-libraries`).
- The toolchain is the one in `rust-toolchain.toml`; changing it is its own
  pull request.
- Inside a job on a box (a team's builder or tester), the unit tests are
  run in a network of their own, with its loopback switched on:
  `unshare -r --net sh -c '/sbin/ip link set lo up && cargo test --locked'`
  (20 seconds on a box, once built). A job may not connect to itself, so
  without that the tests that open a port fail, and take minutes to. `cargo fmt --check` and `cargo clippy`
  are there too. The `scripts/check-*` cannot run in a job: they are run
  here, before the merge.

## The frozen version

Fleet work on today's boxes (deploys, drills, `pipeos` verbs) is done from a
checkout of `main`, with that branch's `CLAUDE.md` and its `pipeos-fleet`
skill. None of it applies to this branch.
