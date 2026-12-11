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

## Not yet

- The system image (the squashfs a slot holds) and the pinned list of Alpine
  packages it is made from.
- The release workflow on GitHub's builders. When it exists it publishes a
  pre-release that is never marked latest (`CLAUDE.md`,
  `scripts/check-release-channel`).
- Signing (#360) and the installer as a release file (#426).
