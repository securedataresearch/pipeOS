# pipeOS

**High-performance agent fleets. Zero leaked secrets.**

pipeOS is the zero-trust runtime for multi-agent teams. It is hardened in
Rust, authenticated with post-quantum keys, and denies all egress by
default. It runs on your own hardware or inside your cloud VPC.

- **An agent never holds your keys.** A job that was handed a key holds a
  word in its place. The box puts the real key in on the way out, and only
  for the requests it knows by name. An agent that is misled cannot copy a
  key anywhere: it never had it.
- **Nothing leaves unless you allowed it.** A job reaches no site on the
  network until an Owner allowed that site for it. What was refused is on
  the job's page, and one page lists every site each job may reach and who
  allowed it.
- **One click makes a cluster.** Boxes on the same network find each other.
  Four of ours did a measurement in 8.3 seconds that took one 32.7. When one
  goes down, another takes its name.
- **A fleet that works as a team.** One agent splits the work, one writes
  it, the others test it, and a person decides what goes in. In one week
  ours wrote 51 of 136 pull requests.
- **Every agent has a name.** Pipe Messaging gives each one its own name
  and a sealed line to you. An agent claims a job, so no other takes it.

pipeOS is free and open source, under Apache-2.0.

- [The case study](https://pipe.online/case-study/): the week the numbers
  above come from.
- [How it is kept safe](https://pipe.online/security)
- [Run it yourself](https://pipe.online/hardware)
- [The manual](https://pipe.online/docs/pipeos/)

For a deployment we stand behind, write to us: <https://pipe.online>.

## This branch

This branch (`next`) is where the next version of pipeOS is built. It is named
W27, for the Winter 2027 release. It started
empty on 2026-12-10. Parts of the current version are brought in one at a time,
each reviewed as new code, when the issue that needs them is worked.

The current version lives on `main` and is frozen. Boxes in use today run it and
update from that branch's releases.

## Rules for this branch

- **Nothing here may reach a box running the current version.** Do not merge
  `next` into `main`. Do not publish a GitHub release marked "latest" from this
  branch: current boxes install whatever "latest" is. Test builds are CI
  artifacts or pre-releases.
- Changes arrive by pull request into `next`, one issue at a time.
- Each issue's "Done when" lines are written as tests under `scripts/`, run
  before every push (`sh scripts/ci.sh`) and by CI on `next` after each merge.

## Where things are

- `docs/` holds the designs. Start with `docs/core.md` (what is in the core)
  and `docs/cluster.md` (what a cluster is).
- `crates/` holds the code, one Rust workspace. `pipeos` is the unprivileged
  program and the command people type. `pipeosd` is the small privileged one.
  `door` is the fixed list of things the first may ask of the second.
  `cluster` is the rules that several boxes keep together by.
  `crypto` is all the cryptography, and the only crate that may name a
  cryptography library.
- `changes/` says, for each release, what is new in it, in words for an office.
- `vendor/` holds the source of every outside library, and
  `docs/libraries.md` says why each is allowed. A build fetches no library.
- `scripts/check-*` are the tests CI runs; `sh scripts/ci.sh` runs the ones
  a change can reach, and `sh scripts/ci.sh --all` every one.
- `sudo scripts/start-machines VERSION` starts machines that have no disk
  from this computer, over the network, and is their cluster's one member
  with a disk. The computer need not run pipeOS
  (`docs/boot-and-update.md`, section 15).
- `scripts/try-cluster` starts four boxes in virtual machines and takes them
  from switched off to a measurement they do together. With `--look` it opens
  Firefox on their network instead, to go through it by hand.
- The work is tracked in this repository's issues: start with the ones
  labelled `epic`, which list the rest.

## Licence

Apache-2.0, as on `main` (`LICENSE`, `NOTICE`).
