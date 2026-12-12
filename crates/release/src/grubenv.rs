//! GRUB's settings file, read and written without GRUB's own tool.
//!
//! The file is on the stick's first partition and holds the two words GRUB
//! starts a box by: `good`, the slot it starts from, and `try`, a slot to
//! start once (`image/grub/grub.cfg`, `docs/boot-and-update.md` section 5).
//! It is always exactly [`SIZE`] bytes: a first line that says what it is,
//! then `name=value` lines, then `#` to the end. GRUB writes it in place,
//! over the same bytes on the disk, and cannot make it longer or shorter;
//! so [`write_in_place`] never does either.
//!
//! Everything in the file that is not a setting being changed is kept as it
//! was, byte for byte.

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

/// The size of the file, always.
pub const SIZE: usize = 1024;

/// The first line. GRUB refuses a file that does not begin with it.
const SIGNATURE: &[u8] = b"# GRUB Environment Block\n";

/// One of the two system slots on a stick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// Partition 2.
    A,
    /// Partition 3.
    B,
}

impl Slot {
    /// The slot's letter, as GRUB and the kernel command line spell it.
    #[must_use]
    pub fn letter(self) -> &'static str {
        match self {
            Slot::A => "a",
            Slot::B => "b",
        }
    }

    /// The slot that is not this one.
    #[must_use]
    pub fn other(self) -> Slot {
        match self {
            Slot::A => Slot::B,
            Slot::B => Slot::A,
        }
    }
}

/// Why a file could not be read as settings, or a setting not be set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// The file is not [`SIZE`] bytes long.
    WrongSize(usize),
    /// The file is the right size and is not a settings file: a power cut
    /// during a write, or something else's bytes.
    Damaged(&'static str),
    /// The name or the value has a character this code does not write.
    NotWritable(String),
    /// The settings would not fit in the file.
    Full,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::WrongSize(size) => write!(f, "GRUB's settings file is {size} bytes, not {SIZE}"),
            Refused::Damaged(how) => write!(f, "GRUB's settings file is damaged: {how}"),
            Refused::NotWritable(what) => write!(f, "'{what}' cannot be written to GRUB's settings file"),
            Refused::Full => write!(f, "GRUB's settings file has no room for that"),
        }
    }
}

impl std::error::Error for Refused {}

/// The settings in one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Every line after the first, without its newline: a comment, or
    /// `name=value` exactly as it was in the file.
    lines: Vec<Vec<u8>>,
}

impl Settings {
    /// Reads the bytes of a settings file.
    ///
    /// # Errors
    ///
    /// When they are not [`SIZE`] bytes, do not begin with GRUB's first
    /// line, or hold a line that is neither a comment nor `name=value`.
    pub fn parse(file: &[u8]) -> Result<Self, Refused> {
        if file.len() != SIZE {
            return Err(Refused::WrongSize(file.len()));
        }
        let rest = file
            .strip_prefix(SIGNATURE)
            .ok_or(Refused::Damaged("it does not begin as one"))?;
        let used = rest.iter().rposition(|byte| *byte != b'#').map_or(0, |last| last + 1);
        let (body, _padding) = rest.split_at(used);
        let mut lines = Vec::new();
        if !body.is_empty() {
            let body = body
                .strip_suffix(b"\n")
                .ok_or(Refused::Damaged("its last line is cut short"))?;
            for line in body.split(|byte| *byte == b'\n') {
                let named = line.iter().position(|byte| *byte == b'=').is_some_and(|at| at > 0);
                if !(line.starts_with(b"#") || named) {
                    return Err(Refused::Damaged("a line is not a setting"));
                }
                lines.push(line.to_vec());
            }
        }
        Ok(Settings { lines })
    }

    /// The value of `name`, or `None` if the file does not set it. A value
    /// that is not plain text is `None` too.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.lines.iter().find_map(|line| {
            let value = line.strip_prefix(name.as_bytes())?.strip_prefix(b"=")?;
            std::str::from_utf8(value).ok()
        })
    }

    /// The slot `name` holds: `None` when it is not set, empty, or anything
    /// but `a` or `b`. That is how GRUB's menu reads it.
    #[must_use]
    pub fn slot(&self, name: &str) -> Option<Slot> {
        match self.get(name) {
            Some("a") => Some(Slot::A),
            Some("b") => Some(Slot::B),
            _ => None,
        }
    }

    /// Sets `name` to `value`, in the place it already has or after the
    /// last line. An empty value is written as `name=`, which is what GRUB
    /// leaves when it clears `try`.
    ///
    /// # Errors
    ///
    /// When the name or value holds anything but letters, digits, `.`, `_`
    /// and `-` (nothing here needs GRUB's escaping, so none is written), or
    /// when the file would be more than [`SIZE`] bytes.
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), Refused> {
        let plain = |text: &str| {
            text.bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        };
        if name.is_empty() || !plain(name) {
            return Err(Refused::NotWritable(name.into()));
        }
        if !plain(value) {
            return Err(Refused::NotWritable(value.into()));
        }
        let line = format!("{name}={value}").into_bytes();
        let prefix = format!("{name}=").into_bytes();
        let mut changed = self.clone();
        match changed.lines.iter_mut().find(|old| old.starts_with(&prefix)) {
            Some(old) => *old = line,
            None => changed.lines.push(line),
        }
        if changed.used() > SIZE {
            return Err(Refused::Full);
        }
        *self = changed;
        Ok(())
    }

    /// Sets `name` to a slot's letter, or to nothing.
    ///
    /// # Errors
    ///
    /// As [`Settings::set`].
    pub fn set_slot(&mut self, name: &str, slot: Option<Slot>) -> Result<(), Refused> {
        self.set(name, slot.map_or("", Slot::letter))
    }

    /// How many bytes the first line and the settings take.
    fn used(&self) -> usize {
        SIGNATURE.len() + self.lines.iter().map(|line| line.len() + 1).sum::<usize>()
    }

    /// The file's bytes: always [`SIZE`] of them.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; SIZE] {
        let mut file = [b'#'; SIZE];
        let mut at = SIGNATURE.len();
        file[..at].copy_from_slice(SIGNATURE);
        for line in &self.lines {
            file[at..at + line.len()].copy_from_slice(line);
            file[at + line.len()] = b'\n';
            at += line.len() + 1;
        }
        file
    }
}

/// A new file with no settings, as `grub-editenv create` writes it.
impl Default for Settings {
    fn default() -> Self {
        Settings {
            lines: vec![b"# WARNING: Do not edit this file by tools other than grub-editenv!!!".to_vec()],
        }
    }
}

fn refused(why: Refused) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

/// Reads the settings file at `path`.
///
/// # Errors
///
/// When the file cannot be read, or is not a settings file; the second is
/// [`io::ErrorKind::InvalidData`] and carries a [`Refused`].
pub fn read(path: &Path) -> io::Result<Settings> {
    let mut file = Vec::new();
    // one byte more than a settings file has, so that a longer file is seen
    // to be longer without being read whole
    File::open(path)?.take(SIZE as u64 + 1).read_to_end(&mut file)?;
    Settings::parse(&file).map_err(refused)
}

/// Writes `settings` over the file at `path`, which must already be there
/// and be [`SIZE`] bytes: the same bytes on the disk are written again, and
/// the file is never made, cut or grown, because GRUB reads it by where it
/// lies. Returns when the bytes are on the disk.
///
/// A power cut during this can leave a file GRUB cannot read; GRUB then
/// starts slot a, and the copy of the two words on the data volume is what
/// puts the file right (`docs/boot-and-update.md` section 5).
///
/// # Errors
///
/// When the file is not there, is not [`SIZE`] bytes, or cannot be written.
pub fn write_in_place(path: &Path, settings: &Settings) -> io::Result<()> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let size = file.metadata()?.len();
    if size != SIZE as u64 {
        return Err(refused(Refused::WrongSize(usize::try_from(size).unwrap_or(usize::MAX))));
    }
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&settings.to_bytes())?;
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file the locked `grub-editenv` made (crates/release/tests/grubenv).
    fn made_by_grub(name: &str) -> Vec<u8> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/grubenv").join(name);
        std::fs::read(path).unwrap()
    }

    fn parsed(name: &str) -> Settings {
        Settings::parse(&made_by_grub(name)).unwrap()
    }

    #[test]
    fn files_grub_made_are_read() {
        assert_eq!(parsed("new").slot("good"), None);
        assert_eq!(parsed("good-a").slot("good"), Some(Slot::A));
        assert_eq!(parsed("good-a").slot("try"), None);
        assert_eq!(parsed("good-a-try-b").slot("good"), Some(Slot::A));
        assert_eq!(parsed("good-a-try-b").slot("try"), Some(Slot::B));
        assert_eq!(parsed("good-a-try-cleared").get("try"), Some(""));
        assert_eq!(parsed("good-a-try-cleared").slot("try"), None);
        assert_eq!(parsed("good-a-try-unset").get("try"), None);
    }

    #[test]
    fn a_file_read_and_written_back_is_the_same_bytes() {
        for name in [
            "new",
            "good-a",
            "good-a-try-b",
            "good-a-try-cleared",
            "good-a-try-unset",
            "escaped",
        ] {
            assert_eq!(parsed(name).to_bytes()[..], made_by_grub(name)[..], "{name}");
        }
    }

    #[test]
    fn what_is_written_is_what_grub_would_have_written() {
        let mut settings = Settings::default();
        assert_eq!(settings.to_bytes()[..], made_by_grub("new")[..]);
        settings.set_slot("good", Some(Slot::A)).unwrap();
        assert_eq!(settings.to_bytes()[..], made_by_grub("good-a")[..]);
        settings.set_slot("try", Some(Slot::B)).unwrap();
        assert_eq!(settings.to_bytes()[..], made_by_grub("good-a-try-b")[..]);
        settings.set_slot("try", None).unwrap();
        assert_eq!(settings.to_bytes()[..], made_by_grub("good-a-try-cleared")[..]);
    }

    #[test]
    fn a_setting_is_changed_where_it_stands_and_the_rest_is_kept() {
        let mut settings = parsed("escaped");
        settings.set_slot("good", Some(Slot::B)).unwrap();
        let file = settings.to_bytes();
        let text = std::str::from_utf8(&file).unwrap();
        assert!(text.contains("!!!\ngood=b\nnote=a\\\\b\n###"), "{text}");
        assert_eq!(settings.slot("good"), Some(Slot::B));
    }

    #[test]
    fn a_name_that_begins_like_another_is_not_it() {
        let mut settings = Settings::default();
        settings.set("trying", "b").unwrap();
        assert_eq!(settings.get("try"), None);
        settings.set("try", "a").unwrap();
        assert_eq!(settings.get("trying"), Some("b"));
        assert_eq!(settings.get("try"), Some("a"));
    }

    #[test]
    fn a_slot_is_a_or_b_and_nothing_else() {
        let mut settings = Settings::default();
        for other in ["c", "A", "ab", ""] {
            settings.set("good", other).unwrap();
            assert_eq!(settings.slot("good"), None, "{other}");
        }
    }

    #[test]
    fn noise_is_not_settings() {
        assert_eq!(
            Settings::parse(&[b'7'; SIZE]),
            Err(Refused::Damaged("it does not begin as one"))
        );
        assert_eq!(
            Settings::parse(&[0; SIZE]),
            Err(Refused::Damaged("it does not begin as one"))
        );
        assert_eq!(Settings::parse(b"good=a\n"), Err(Refused::WrongSize(7)));
        assert_eq!(Settings::parse(&[b'#'; SIZE + 1]), Err(Refused::WrongSize(SIZE + 1)));
    }

    #[test]
    fn a_file_cut_off_in_the_middle_of_a_write_is_damaged() {
        // the first half of one file, the second half of zeros: a write
        // that stopped at a sector's edge
        let mut file = made_by_grub("good-a-try-b");
        file[512..].fill(0);
        assert!(matches!(Settings::parse(&file), Err(Refused::Damaged(_))));
        // a line without its end
        let mut file = made_by_grub("new");
        let padding = file.iter().position(|byte| *byte == b'!').unwrap() + 4;
        file[padding..padding + 4].copy_from_slice(b"good");
        assert_eq!(
            Settings::parse(&file),
            Err(Refused::Damaged("its last line is cut short"))
        );
    }

    #[test]
    fn what_needs_escaping_is_not_written() {
        let mut settings = parsed("good-a");
        for bad in ["a b", "a\nb=c", "a\\b", "a#", "é"] {
            assert_eq!(settings.set("try", bad), Err(Refused::NotWritable(bad.into())));
        }
        assert!(settings.set("", "a").is_err());
        assert!(settings.set("a=b", "a").is_err());
        assert_eq!(settings, parsed("good-a"));
    }

    #[test]
    fn the_file_never_grows() {
        let mut settings = Settings::default();
        let long = "x".repeat(400);
        settings.set("one", &long).unwrap();
        settings.set("two", &long).unwrap();
        assert_eq!(settings.set("three", &long), Err(Refused::Full));
        assert_eq!(settings.get("three"), None);
        assert_eq!(settings.to_bytes().len(), SIZE);
        // exactly full is allowed
        let room = SIZE - settings.used() - "three=".len() - 1;
        settings.set("three", &"y".repeat(room)).unwrap();
        assert_eq!(Settings::parse(&settings.to_bytes()).unwrap(), settings);
        assert_eq!(settings.set("four", ""), Err(Refused::Full));
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("grubenv-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("grubenv")
    }

    #[test]
    fn a_file_is_written_over_itself() {
        use std::os::unix::fs::MetadataExt;

        let path = scratch("in-place");
        std::fs::write(&path, made_by_grub("good-a")).unwrap();
        let before = std::fs::metadata(&path).unwrap().ino();
        let mut settings = read(&path).unwrap();
        settings.set_slot("try", Some(Slot::B)).unwrap();
        write_in_place(&path, &settings).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), made_by_grub("good-a-try-b"));
        assert_eq!(
            std::fs::metadata(&path).unwrap().ino(),
            before,
            "the file was replaced, not written over"
        );
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_file_that_is_missing_or_the_wrong_size_is_not_written() {
        let path = scratch("refused");
        assert!(write_in_place(&path, &Settings::default()).is_err());
        assert!(!path.exists(), "the file was made");
        std::fs::write(&path, b"short").unwrap();
        assert!(write_in_place(&path, &Settings::default()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"short");
        assert!(read(&path).is_err());
        std::fs::write(&path, vec![b'#'; SIZE * 3]).unwrap();
        assert!(read(&path).is_err());
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }
}
