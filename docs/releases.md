# Releases

How a release is numbered and what it is built from (issue #380). Signing is
#360, the installer is #426, and the list of versions a box reads is #382.

## Version numbers

- A release is numbered by the year and month it is made: `2027.03`. A fix to
  it adds a third number, from 1: `2027.03.1`.
- Each version has one spelling. `2027.3`, `2027.03.0` and `2027.03.01` are
  not version numbers.
- Versions are compared as numbers, never as text and never by commit:
  `2027.03.10` is later than `2027.03.2`. The one implementation is
  `crates/release`, used by both programs. A box is up to date when no listed
  version compares greater than the one it runs.
- A release may also have a name for people. The first is **W27**. The name
  is shown beside the number and is never compared.
- A build that is not a release has no number and calls itself `unreleased`.
  The `version` in `Cargo.toml` stays at `0.0.0`; nothing reads it.

## What a release is built from

- A release is made from a tag, `v2027.03`, and the tag is where the version
  number comes from.
- The tag must be on a commit that is on the release branch, `next`.
- `scripts/build-release TAG OUT` exports the tagged commit into an empty
  directory and builds there, with no network and only `vendor/` for
  libraries. An uncommitted change, an untracked file, or something left by
  an earlier build cannot be in the result, because none of them is in the
  export.
- The programs are told the version as they are built, and the build fails
  if either does not then report it.
- `scripts/check-release` tries all of this on a scratch repository.

## Alpine packages

- `image/packages` is the list people choose. `image/packages.lock` is every
  package that list resolves to (200 today), each with its SHA-256 and the
  address it is fetched from. Both are in the tagged commit. `image/tools`
  and `image/tools.lock` are the same for what the build itself runs.
- `scripts/lock-packages` writes the lock. It reads Alpine's index, checks
  the index and then every package against Alpine's public keys in
  `image/keys`, and takes each checksum. A person runs it; the change to the
  lock is reviewed with the change to the list.
- A build downloads what the lock names and nothing else
  (`scripts/fetch-packages`). A package whose checksum differs is deleted
  and the build stops before anything is built.
- The package tool used to resolve the list is itself pinned by checksum, in
  `image/apk-tools`.
- Packages are not kept in the repository. The cost: Alpine removes a
  version from its mirrors when it publishes a newer one, so an old lock can
  stop downloading. The fix is to run `scripts/lock-packages` and review what
  changed.
- Firmware: the kernel package would bring all 112 of Alpine's firmware
  packages. The list takes none until the start-up image is tried on an
  M920q (#404).

## The system image

- The image is `pipeos-<version>.squashfs`: the locked packages installed
  into an empty root, the two programs, and a file with the version
  (`/etc/pipeos-release`). 253 MB today, from 200 packages.
- Packages are installed with their real owners and modes, which needs
  root. `scripts/build-release` runs that one step
  (`scripts/assemble-image`) as root in a user namespace when `newuidmap` is
  installed, and through `sudo` otherwise. It reads no network.
- It is packed with xz, because GRUB cannot read zstd or lz4
  (`docs/boot-and-update.md` section 10), by a `mksquashfs` that is itself a
  locked Alpine package (`image/tools.lock`), not the build machine's.
- **Building the same tag twice gives the same file, byte for byte.** Every
  file carries the tagged commit's time, the programs do not record where
  they were built, and two files that differ between runs are left out: the
  package tool's log, and Alpine's own start-up image.
- Every file in the image is accounted for: it belongs to a locked package,
  or is one of ours, or is a link, or is on the short list in
  `image/generated` of files that package scripts write.
- `scripts/check-image` builds the real image and checks all of this. The
  packages are kept in `~/.cache/pipeos/packages` between runs, and on
  GitHub in the workflow's cache; each use compares the checksum again.

## From a tag to a signed file

Decided on 2026-12-11 (#454). The workflow and the signing are not built
yet; this is what they do when they are.

1. A tag, `v2027.03`, is pushed on a commit that is on `next`.
2. The release workflow starts from that tag on one of GitHub's hosted
   builders. Nothing else starts it.
3. It runs `scripts/build-release` on the tag, which gives the system image.
4. It signs the image twice: once with the Ed25519 release key and once with
   the ML-DSA-87 release key. Both keys are repository secrets.
5. It checks both signatures against the public keys the image carries, and
   stops if either fails.
6. It publishes the image and its two signatures as a pre-release that is
   never marked latest (`scripts/check-release-channel`).

- The version list (#382) and add-on bundles are signed the same way, by the
  same workflow. The format of a signature, with its algorithm identifier,
  is #360's to set.
- Who can therefore ship: anyone who can push a workflow to the repository
  or change its secrets can sign a release. Access to the repository is as
  sensitive as the keys (`docs/core.md` section 9).
- A box installs nothing for which either signature fails (#360), and
  nothing its Owner has not asked for (#376).

## Not yet

- The start-up image the box starts from, with the USB disk driver and the
  slot found by its ID, and a trial in a VM. Until then the image has a
  kernel and nothing to start it.
- Firmware for the M920q (#404).
- The release workflow on GitHub's builders. When it exists it publishes a
  pre-release that is never marked latest (`CLAUDE.md`,
  `scripts/check-release-channel`).
- Signing (#360), as "From a tag to a signed file" above describes it, and
  the installer as a release file (#426).
