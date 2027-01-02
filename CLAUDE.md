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

- Changes arrive by pull request into `next`: one for a piece of work, and
  nothing smaller. A fix to a check or a doc goes with the change that
  needed it. Its description is three lines: what changed, what it costs,
  what the run said.
- Each "Done when" line of an issue becomes a row in an executable
  `scripts/check-*`: one row for the line. Edge cases are unit tests in the
  Rust code.
- Tests are kept few. A refusal gets a row only when it protects something
  that cannot be put back (data, a secret, a box that must still start),
  and then one row for the rule, not one for each way of breaking it.
- **Before every push: `sh scripts/ci.sh`**, about two minutes here. It
  runs the checks the change can reach (a check says what it depends on in
  an `# inputs:` line), but for the ones that say `# long`, which it names.
  A check that passed is not run again while it and its inputs are the
  same. A push goes up only when that run passes, read from its last line.
- **Merges go through `scripts/pieces merge NUMBER...`**, which runs the
  same on the joined files, and pieces for the team of boxes through
  `scripts/pieces post`.
- **After a merge the long checks run on `next`, and nobody waits for
  them:** `sh scripts/ci.sh --long` here. Nothing is run at GitHub (since
  2027-01-01: every check runs on this workstation). A failed run on
  `next` is put right before anything else is merged; `scripts/pieces
  merge` refuses while the last such run here failed.
- A check is long when it takes more than about three minutes here. One
  that is made shorter loses its `# long` line. A row that must start a
  virtual machine, or wait for a real timer, says what it costs in its
  pull request.
- No check is run several times over to look for chance failures. A row
  that fails by chance is fixed when it fails, and prints enough when it
  does to show why.
- An issue is edited once, at the merge: the lines ticked, and the number.
- **A release:** `changes/VERSION` merged, `sh scripts/ci.sh --all` on
  `next` here, and `scripts/rehearse-release VERSION`, which runs every
  step with the trial's keys and publishes nothing. Then Sam runs
  `scripts/release VERSION` and types the passphrase of the release keys:
  it tags, builds, signs, publishes and puts the version on the list.
  Running it is the yes (since 2027-01-01). Nothing at GitHub builds or
  signs, and nobody else holds the keys.
- `scripts/check-image` builds the real system image and
  `scripts/check-start` starts it in virtual machines. They need
  `newuidmap` (Debian package `uidmap`) or root, `qemu-system-x86_64`
  (`qemu-system-x86`), room under `TMPDIR` for about 1.5 GB (`/tmp` here is
  too small: `TMPDIR=$PWD/target/tmp`), and the Alpine packages, fetched
  once into `~/.cache/pipeos/packages`. Without `/dev/kvm`, or with
  `PIPEOS_NO_KVM=1`, the machines are emulated, which is slower.
- A build fetches only what `image/*.lock` names, each checked. Libraries
  come from `vendor/` alone: a new one needs its source there and a row
  with a reason in `docs/libraries.md` (`scripts/check-libraries`).
- The toolchain is the one in `rust-toolchain.toml`; changing it is its own
  pull request.
- Inside a job on a box the `scripts/check-*` cannot run. The unit tests
  can, in a network of their own:
  `unshare -r --net sh -c '/sbin/ip link set lo up && cargo test --locked'`,
  with `cargo fmt --check` and `cargo clippy`.

## The frozen version

Fleet work on today's boxes (deploys, drills, `pipeos` verbs) is done from a
checkout of `main`, with that branch's `CLAUDE.md` and its `pipeos-fleet`
skill. None of it applies to this branch.
