# Outside libraries

Every library the core is built from that we did not write. The rule
(`docs/core.md` section 8, issue #436): a short reviewed list, each with a
reason, its source kept in `vendor/` and pinned by `Cargo.lock`, so a build
needs no network.

`scripts/check-libraries` fails if a library is in `Cargo.lock` or `vendor/`
and not in this table, or in this table and not used. Adding a row is a pull
request, and the reason is what gets reviewed.

| Library | Used by | Runs on the box | Why it is allowed |
|---|---|---|---|
| `libc` | `pipeosd` | yes | To ask the kernel which user opened a connection to the door. The standard library's own call for this is not yet stable. One `unsafe` block, in `crates/pipeosd/src/caller.rs`. |
| `serde` | `door` | yes | Turns the door's requests and answers into text and back, refusing any field or request that is not on the list. The most widely used library for this in Rust. |
| `serde_core` | `serde` | yes | Part of `serde`, split out by its authors. |
| `serde_derive` | `serde` | no, build only | Writes the conversion code for `serde` at build time. |
| `serde_json` | `door` | yes | The JSON format for `serde`, by the same authors. |
| `itoa` | `serde_json` | yes | Writes whole numbers as text. Required by `serde_json`. |
| `zmij` | `serde_json` | yes | Writes decimal numbers as text. Required by `serde_json`. |
| `memchr` | `serde_json` | yes | Finds a byte in a buffer. Required by `serde_json`. |
| `proc-macro2` | `serde_derive` | no, build only | Required by `serde_derive`. |
| `quote` | `serde_derive` | no, build only | Required by `serde_derive`. |
| `syn` | `serde_derive` | no, build only | Reads Rust source for `serde_derive`. |
| `unicode-ident` | `proc-macro2` | no, build only | Required by `proc-macro2`. |

Not here yet, and expected: the TLS library and aws-lc (issue #446), which
will be the one C exception.
