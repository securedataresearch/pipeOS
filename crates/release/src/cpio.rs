//! A directory written as a cpio archive, the same bytes every time.
//!
//! The kernel unpacks an archive in this form (`newc`) as the first thing a
//! box runs: the start-up image. A release must be the same file whenever
//! and wherever it is built, and the usual tools record what differs from
//! one build to the next: each file's inode number, its owner, and when it
//! was written. Here the entries are sorted by path and numbered in that
//! order, all are owned by root, all carry one given time, and a mode is
//! one of three: a directory, a program, or a file that is not a program.
//!
//! Only directories, regular files and symbolic links can be written. The
//! start-up image needs no others: the kernel supplies `/dev/console`
//! itself.

use std::fmt;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// One thing in the archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Where it is, from the top of the archive, with no leading `/`.
    pub path: Vec<u8>,
    /// What it is.
    pub kind: Kind,
}

/// What an entry is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// A directory.
    Directory,
    /// A regular file, with its contents.
    File {
        /// Whether it can be run.
        program: bool,
        /// What it holds.
        contents: Vec<u8>,
    },
    /// A symbolic link, with what it points to.
    Link(Vec<u8>),
}

/// The tree could not be written as an archive.
#[derive(Debug)]
pub enum Error {
    /// Reading the tree failed at this path.
    Read(String, io::Error),
    /// The path is something other than a directory, a file or a link.
    Unsupported(String),
    /// A file or a path is too long for the format, or there are too many.
    TooLarge(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(path, e) => write!(f, "{path}: {e}"),
            Self::Unsupported(path) => {
                write!(f, "{path}: not a directory, a regular file or a symbolic link")
            }
            Self::TooLarge(what) => write!(f, "{what}: too large for a cpio archive"),
        }
    }
}

impl std::error::Error for Error {}

/// Everything under `top`, not `top` itself, in no particular order.
///
/// # Errors
///
/// When something cannot be read, or is not a directory, a regular file or
/// a symbolic link.
pub fn read_tree(top: &Path) -> Result<Vec<Entry>, Error> {
    let mut entries = Vec::new();
    read_directory(top, &[], &mut entries)?;
    Ok(entries)
}

fn read_directory(directory: &Path, prefix: &[u8], entries: &mut Vec<Entry>) -> Result<(), Error> {
    let failed = |path: &Path| {
        let shown = path.display().to_string();
        move |e| Error::Read(shown, e)
    };
    for item in fs::read_dir(directory).map_err(failed(directory))? {
        let item = item.map_err(failed(directory))?;
        let on_disk = item.path();
        let mut path = prefix.to_vec();
        if !path.is_empty() {
            path.push(b'/');
        }
        path.extend_from_slice(item.file_name().as_bytes());
        let meta = fs::symlink_metadata(&on_disk).map_err(failed(&on_disk))?;
        let kind = meta.file_type();
        if kind.is_dir() {
            entries.push(Entry {
                path: path.clone(),
                kind: Kind::Directory,
            });
            read_directory(&on_disk, &path, entries)?;
        } else if kind.is_file() {
            let contents = fs::read(&on_disk).map_err(failed(&on_disk))?;
            let program = meta.permissions().mode() & 0o111 != 0;
            entries.push(Entry {
                path,
                kind: Kind::File { program, contents },
            });
        } else if kind.is_symlink() {
            let target = fs::read_link(&on_disk).map_err(failed(&on_disk))?;
            entries.push(Entry {
                path,
                kind: Kind::Link(target.as_os_str().as_bytes().to_vec()),
            });
        } else {
            return Err(Error::Unsupported(on_disk.display().to_string()));
        }
    }
    Ok(())
}

/// The archive holding `entries`, every one of them stamped `time` (seconds
/// since 1970). The order the entries are given in makes no difference.
///
/// # Errors
///
/// When a file, a path or the number of entries does not fit the format's
/// eight-digit fields.
pub fn archive(entries: &[Entry], time: u32) -> Result<Vec<u8>, Error> {
    let mut sorted: Vec<&Entry> = entries.iter().collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));
    let mut out = Vec::new();
    for (index, entry) in sorted.into_iter().enumerate() {
        let shown = || String::from_utf8_lossy(&entry.path).into_owned();
        let number = u32::try_from(index + 1).map_err(|_| Error::TooLarge(shown()))?;
        let (mode, links, contents): (u32, u32, &[u8]) = match &entry.kind {
            Kind::Directory => (0o040_755, 2, &[]),
            Kind::File {
                program: true,
                contents,
            } => (0o100_755, 1, contents),
            Kind::File {
                program: false,
                contents,
            } => (0o100_644, 1, contents),
            Kind::Link(target) => (0o120_777, 1, target),
        };
        write_entry(&mut out, number, mode, links, time, &entry.path, contents)
            .ok_or_else(|| Error::TooLarge(shown()))?;
    }
    write_entry(&mut out, 0, 0, 1, 0, b"TRAILER!!!", &[])
        .ok_or_else(|| Error::TooLarge("the end marker".to_string()))?;
    Ok(out)
}

/// One header, name and contents, each padded to four bytes. `None` when a
/// length does not fit.
fn write_entry(
    out: &mut Vec<u8>,
    number: u32,
    mode: u32,
    links: u32,
    time: u32,
    path: &[u8],
    contents: &[u8],
) -> Option<()> {
    let size = u32::try_from(contents.len()).ok()?;
    let name_size = u32::try_from(path.len().checked_add(1)?).ok()?;
    // inode, mode, owner, group, links, time, size, device (2), device the
    // entry stands for (2), length of the name with its ending zero, check
    let fields = [number, mode, 0, 0, links, time, size, 0, 0, 0, 0, name_size, 0];
    out.extend_from_slice(b"070701");
    for field in fields {
        out.extend_from_slice(format!("{field:08X}").as_bytes());
    }
    out.extend_from_slice(path);
    out.push(0);
    pad(out);
    out.extend_from_slice(contents);
    pad(out);
    Some(())
}

fn pad(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn file(path: &str, program: bool, contents: &[u8]) -> Entry {
        Entry {
            path: path.into(),
            kind: Kind::File {
                program,
                contents: contents.to_vec(),
            },
        }
    }

    fn small() -> Vec<Entry> {
        vec![
            file("init", true, b"#!/bin/sh\n"),
            Entry {
                path: "bin".into(),
                kind: Kind::Directory,
            },
            Entry {
                path: "bin/sh".into(),
                kind: Kind::Link(b"busybox".to_vec()),
            },
            file("modules", false, b"abc"),
        ]
    }

    #[test]
    fn the_bytes_are_the_format_the_kernel_reads() {
        let out = archive(&[file("init", true, b"hello")], 0x6000_0000).unwrap();
        let mut want = Vec::new();
        want.extend_from_slice(b"070701");
        want.extend_from_slice(b"00000001000081ED0000000000000000");
        want.extend_from_slice(b"000000016000000000000005");
        want.extend_from_slice(b"00000000000000000000000000000000");
        want.extend_from_slice(b"0000000500000000");
        want.extend_from_slice(b"init\0\0");
        want.extend_from_slice(b"hello\0\0\0");
        want.extend_from_slice(b"070701");
        want.extend_from_slice(b"00000000000000000000000000000000");
        want.extend_from_slice(b"000000010000000000000000");
        want.extend_from_slice(b"00000000000000000000000000000000");
        want.extend_from_slice(b"0000000B00000000");
        want.extend_from_slice(b"TRAILER!!!\0\0\0\0");
        assert_eq!(String::from_utf8_lossy(&out), String::from_utf8_lossy(&want));
    }

    #[test]
    fn the_order_given_makes_no_difference() {
        let mut backwards = small();
        backwards.reverse();
        assert_eq!(archive(&small(), 7).unwrap(), archive(&backwards, 7).unwrap());
    }

    #[test]
    fn a_directory_comes_before_what_is_in_it() {
        let out = archive(&small(), 7).unwrap();
        let text = String::from_utf8_lossy(&out);
        let at = |name: &str| text.find(name).unwrap();
        assert!(at("bin\0") < at("bin/sh\0"));
        assert!(at("bin/sh\0") < at("init\0"));
    }

    #[test]
    fn modes_are_one_of_three_and_the_owner_is_root() {
        let out = archive(&small(), 7).unwrap();
        let text = String::from_utf8_lossy(&out);
        // number, mode, owner, group
        assert!(text.contains("00000001000041ED0000000000000000"), "directory");
        assert!(text.contains("000000020000A1FF0000000000000000"), "link");
        assert!(text.contains("00000003000081ED0000000000000000"), "program");
        assert!(text.contains("00000004000081A40000000000000000"), "file");
    }

    #[test]
    fn every_entry_carries_the_time_given() {
        let one = archive(&small(), 1).unwrap();
        let two = archive(&small(), 2).unwrap();
        assert_ne!(one, two);
        let differing = one.iter().zip(&two).filter(|(a, b)| a != b).count();
        assert_eq!(
            differing,
            small().len(),
            "one digit in each entry, none in the end marker"
        );
    }

    #[test]
    fn a_tree_on_disk_reads_the_same_whenever_it_was_made() {
        let top = std::env::temp_dir().join(format!("pipeos-cpio-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        let make = |name: &str, order: &[usize]| {
            let dir = top.join(name);
            fs::create_dir_all(dir.join("bin")).unwrap();
            for step in order {
                match step {
                    0 => fs::write(dir.join("modules"), b"abc").unwrap(),
                    1 => {
                        fs::write(dir.join("init"), b"#!/bin/sh\n").unwrap();
                        let mut p = fs::metadata(dir.join("init")).unwrap().permissions();
                        p.set_mode(0o700);
                        fs::set_permissions(dir.join("init"), p).unwrap();
                    }
                    _ => symlink("busybox", dir.join("bin/sh")).unwrap(),
                }
            }
            read_tree(&dir).unwrap()
        };
        let first = make("first", &[0, 1, 2]);
        let second = make("second", &[2, 1, 0]);
        let written = archive(&first, 7).unwrap();
        assert_eq!(written, archive(&second, 7).unwrap());
        assert_eq!(written, archive(&small(), 7).unwrap());
        fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn something_that_is_not_a_file_a_directory_or_a_link_is_refused() {
        let top = std::env::temp_dir().join(format!("pipeos-cpio-socket-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(&top).unwrap();
        let _listener = std::os::unix::net::UnixListener::bind(top.join("socket")).unwrap();
        assert!(matches!(read_tree(&top), Err(Error::Unsupported(_))));
        fs::remove_dir_all(&top).unwrap();
    }
}
