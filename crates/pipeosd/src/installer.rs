//! Makes a new stick from the running box (#426): the same four partitions
//! on every stick, with the version that is running in slot a
//! (`docs/boot-and-update.md` sections 3 and 8).
//!
//! On a running box it writes to a USB stick that was named, and never to an
//! internal drive. A box started as the installer (`softlevel=installer`) may
//! also write an internal drive (#712), once the drive's own name is given.
//! Neither writes the disk the box started from. A disk is named by what the
//! kernel calls it and a number that is new each time one is plugged in, so
//! that a stick put in the place of another is not the one that was named.
//!
//! The partition table is written last. Until then the stick has none, so
//! one that was cut off half way starts nothing and is simply made again.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;

use release::grubenv::Slot;
use release::signature::{self, Keys, Purpose, SignatureFile};

use crate::slots::{self, Stick};

/// The first partition of every stick, whole: GRUB, its menu, and its
/// settings with slot a as the good one. The build puts it in the image.
pub const BOOT_PARTITION: &str = "/usr/share/pipeos/boot-partition";

const MB: u64 = 1024 * 1024;
/// Where each partition begins, and the first one's and a slot's size.
const BOOT: u64 = MB;
const BOOT_SIZE: u64 = 64 * MB;
const SLOT_SIZE: u64 = 3072 * MB;
const SLOT_A: u64 = BOOT + BOOT_SIZE;
const SLOT_B: u64 = SLOT_A + SLOT_SIZE;
const DATA: u64 = SLOT_B + SLOT_SIZE;
/// Left free at the end, where the table's second copy goes.
const END: u64 = MB;
/// The smallest stick: an "8 GB" one, which leaves a little for data.
const SMALLEST: u64 = DATA + 1024 * MB + END;

/// The running box's side of it.
#[derive(Debug)]
pub struct Installer<'a> {
    /// The stick the box started from.
    pub own: Stick,
    /// The list of what is mounted.
    pub mounts: &'a Path,
    /// The keys the image must be signed by.
    pub keys: Keys,
    /// [`BOOT_PARTITION`].
    pub boot_partition: &'a Path,
    /// The box was started as the installer: see [`is_installer`].
    pub installer: bool,
}

/// Whether the box was started as the installer, by its kernel command line:
/// the word `pipeos-data` reads too.
pub fn is_installer(command_line: &str) -> bool {
    command_line
        .split_whitespace()
        .any(|word| word == "softlevel=installer")
}

/// Every USB stick that could be written.
pub fn sticks(own: &Stick, mounts: &Path) -> Result<Vec<door::BlankStick>, String> {
    offered(own, mounts, false)
}

/// Every disk that could be written: the USB sticks and, on a box started as
/// the installer, after them the internal drives.
pub fn offered(own: &Stick, mounts: &Path, installer: bool) -> Result<Vec<door::BlankStick>, String> {
    let own_disk = own.disk()?;
    let mounted = fs::read_to_string(mounts).map_err(|e| format!("what is mounted could not be read: {e}"))?;
    let blocks = own.sys_root.join("block");
    let entries = fs::read_dir(&blocks).map_err(|e| format!("{} cannot be read: {e}", blocks.display()))?;
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let Ok(disk) = fs::canonicalize(entry.path()) else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let read = |file: &str| {
            fs::read_to_string(disk.join(file))
                .map(|text| text.trim().to_owned())
                .unwrap_or_default()
        };
        // on USB, by where the kernel says it is attached
        let on_usb = disk
            .components()
            .any(|part| part.as_os_str().to_string_lossy().starts_with("usb"));
        let device = own.dev_root.join(&name).display().to_string();
        let in_use = mounted.lines().any(|line| line.starts_with(&device));
        let size = read("size").parse::<u64>().unwrap_or(0) * 512;
        // inside the machine: not on USB, and with a device of its own, which
        // a loop device, a RAM disk and a mapped volume have not. A hidden
        // one (a path to an NVMe drive) cannot be opened
        // and of a kind the start-up image has a driver for, or what is
        // written could not start
        let internal = !on_usb && disk.join("device").exists() && read("hidden") != "1" && kind_of(&name).is_some();
        let offer = on_usb || (installer && internal);
        if !offer || disk == own_disk || in_use || size < SMALLEST || read("ro") == "1" {
            continue;
        }
        let partitioned = fs::read_dir(&disk).is_ok_and(|mut inside| {
            inside.any(|inside| inside.is_ok_and(|inside| inside.path().join("partition").exists()))
        });
        // a filesystem or an encrypted volume can be on a disk that has no
        // partitions, so its start is looked at too
        let empty = !partitioned && blank_at_the_start(Path::new(&device));
        let mut what = format!("{} {}", read("device/vendor"), read("device/model"))
            .trim()
            .to_owned();
        // an internal drive is erased by typing its name, so it has one
        if internal && what.is_empty() {
            what.clone_from(&name);
        }
        found.push(door::BlankStick {
            id: format!("{name}-{}", read("diskseq")),
            what,
            size,
            empty,
            internal,
        });
    }
    found.sort_by(|a, b| (a.internal, &a.id).cmp(&(b.internal, &b.id)));
    tell_apart(&mut found);
    Ok(found)
}

/// The kind of disk a drive inside the machine is to the start-up image
/// (`image/startup/modules`), by what the kernel calls it: an NVMe drive, or
/// a virtual machine's disk. Of any other kind the start-up image has no
/// driver.
fn kind_of(name: &str) -> Option<&'static str> {
    if name.starts_with("nvme") {
        Some("nvme")
    } else if name.starts_with("vd") {
        Some("virtio")
    } else {
        None
    }
}

/// What GRUB's menu says of a stick, in the 18 characters it keeps for the
/// kind of disk (`image/grub/grub.cfg`).
const KIND_OF_A_STICK: &[u8; 18] = b"pipeos.kind=usb   ";

/// Writes the kind of disk into the menu of a first partition, where it
/// says the disk is a stick. The menu is found by those words, which are
/// there once.
fn name_kind(first_partition: &mut [u8], kind: &str) -> Result<(), String> {
    let places: Vec<usize> = first_partition
        .windows(KIND_OF_A_STICK.len())
        .enumerate()
        .filter_map(|(at, window)| (window == KIND_OF_A_STICK).then_some(at))
        .collect();
    let [at] = places.as_slice() else {
        return Err("this version's menu does not name the kind of disk where it is looked for".into());
    };
    let word = format!("pipeos.kind={kind:<6}");
    first_partition[*at..*at + KIND_OF_A_STICK.len()].copy_from_slice(word.as_bytes());
    Ok(())
}

/// Whether the first MB of a disk, where a filesystem or an encrypted volume
/// says what it is, is all zeros. One that cannot be read is not.
fn blank_at_the_start(device: &Path) -> bool {
    let mut start = vec![0; MB as usize];
    File::open(device)
        .and_then(|mut disk| disk.read_exact(&mut start))
        .is_ok_and(|()| start.iter().all(|byte| *byte == 0))
}

/// Internal drives of one name and size get what the kernel calls each added
/// to the name, so that the name typed says which one is meant.
fn tell_apart(found: &mut [door::BlankStick]) {
    let alike: Vec<bool> = found
        .iter()
        .map(|one| {
            let same = |other: &&door::BlankStick| other.internal && other.what == one.what && other.size == one.size;
            one.internal && found.iter().filter(same).count() > 1
        })
        .collect();
    for (one, alike) in found.iter_mut().zip(alike) {
        if alike {
            let name = one.id.rsplit_once('-').map_or(one.id.as_str(), |(name, _)| name);
            one.what = format!("{} ({name})", one.what);
        }
    }
}

impl Installer<'_> {
    /// Makes the disk `id`, one of those [`offered`] gave. An internal drive
    /// is written only if `typed` is its name as that list gave it.
    pub fn make(&self, id: &str, typed: Option<&str>) -> Result<(), String> {
        static ONE: Mutex<()> = Mutex::new(());
        let Ok(_one) = ONE.try_lock() else {
            return Err("a stick is being made already".into());
        };
        // what will be written is checked before anything is
        let running = self.own.partition(match self.own.started.slot {
            Slot::A => 2,
            Slot::B => 3,
        })?;
        let (size, signature) = signed_image(&running, &self.keys)?;
        let mut boot = File::open(self.boot_partition)
            .map_err(|e| format!("this version carries no first partition for a stick: {e}"))?;

        let Some(chosen) = offered(&self.own, self.mounts, self.installer)?
            .into_iter()
            .find(|disk| disk.id == id)
        else {
            return Err(format!(
                "{id} is not a stick that can be written: look at the list again"
            ));
        };
        if chosen.internal && typed != Some(chosen.what.as_str()) {
            return Err(format!(
                "{id} is a drive inside this machine: it is erased only when its name is typed as shown"
            ));
        }
        let name = id.rsplit_once('-').map_or(id, |(name, _)| name);
        let device = self.own.dev_root.join(name);
        let failed = |what: &str| format!("the stick {id} is not finished, and starts nothing: {what}");
        let at = |e: io::Error| failed(&e.to_string());

        eprintln!("pipeosd: making a stick: erasing {id}");
        let mut stick = OpenOptions::new().write(true).open(&device).map_err(at)?;
        let whole = stick.seek(SeekFrom::End(0)).map_err(at)?;
        // no table, in either place it is kept, and nothing in slot b
        for place in [0, whole - END, SLOT_B] {
            stick.seek(SeekFrom::Start(place)).map_err(at)?;
            stick.write_all(&vec![0; MB as usize]).map_err(at)?;
        }
        stick.sync_all().map_err(at)?;
        eprintln!("pipeosd: making a stick: writing {id}");
        stick.seek(SeekFrom::Start(SLOT_A)).map_err(at)?;
        let image = File::open(&running).map_err(at)?;
        io::copy(&mut image.take(size), &mut stick).map_err(at)?;
        stick.write_all(&signature).map_err(at)?;
        // the first partition, its menu naming the kind of disk this is
        let mut first = Vec::new();
        Read::by_ref(&mut boot)
            .take(BOOT_SIZE)
            .read_to_end(&mut first)
            .map_err(at)?;
        if let Some(kind) = kind_of(name).filter(|_| chosen.internal) {
            name_kind(&mut first, kind).map_err(|e| failed(&e))?;
        }
        stick.seek(SeekFrom::Start(BOOT)).map_err(at)?;
        stick.write_all(&first).map_err(at)?;
        stick.sync_all().map_err(at)?;
        drop(stick);

        let data = (whole - END - DATA) / 1024;
        let options = format!("root_owner=0:0,offset={DATA}");
        let device_name = device.display().to_string();
        run(
            "mke2fs",
            &[
                "-q",
                "-F",
                "-t",
                "ext4",
                "-L",
                "PIPEOS-DATA",
                "-E",
                &options,
                &device_name,
                &format!("{data}k"),
            ],
            "",
        )
        .map_err(|e| failed(&e))?;

        // the slot, read back from the stick, is the signed release
        match slots::read_back(&device, SLOT_A, size, signature.len()).map_err(at)? {
            Some((sha512, after)) if after == signature => read_signature(&signature)
                .and_then(|read| read.check(&self.keys, size, &sha512).map_err(|e| e.to_string()))
                .map_err(|e| failed(&format!("read back, it is not what was written: {e}")))?,
            _ => return Err(failed("read back, it is not what was written")),
        }

        let table = table(data * 1024);
        run("sfdisk", &["-q", "--wipe", "never", &device_name], &table).map_err(|e| failed(&e))?;
        eprintln!("pipeosd: making a stick: {id} is ready");
        Ok(())
    }
}

/// The table, as sfdisk reads it: in sectors of 512 bytes.
fn table(data: u64) -> String {
    let line = |start: u64, size: u64, rest: &str| format!("start={}, size={}, {rest}\n", start / 512, size / 512);
    [
        "label: gpt\n".into(),
        line(BOOT, BOOT_SIZE, "type=U, name=PIPEOS-BOOT"),
        line(SLOT_A, SLOT_SIZE, "name=PIPEOS-A"),
        line(SLOT_B, SLOT_SIZE, "name=PIPEOS-B"),
        line(DATA, data, "name=PIPEOS-DATA"),
    ]
    .concat()
}

/// How long the image in a slot is, and the signature file that follows it.
/// Both are checked: what runs is not copied unless it is a release.
fn signed_image(slot: &Path, keys: &Keys) -> Result<(u64, Vec<u8>), String> {
    let no = |why: &str| format!("the running version cannot be copied to a stick: {why}");
    let at = |e: io::Error| no(&e.to_string());
    let mut file = File::open(slot).map_err(at)?;
    let mut begins = [0; 48];
    file.read_exact(&mut begins).map_err(at)?;
    // a squashfs says how many bytes it uses, and is filled up to 4096
    let used = u64::from_le_bytes(begins[40..48].try_into().unwrap_or_default());
    if !begins.starts_with(slots::IMAGE_BEGINS) || used > SLOT_SIZE {
        return Err(no("its slot holds no system image"));
    }
    let size = used.next_multiple_of(4096);
    file.seek(SeekFrom::Start(size)).map_err(at)?;
    let mut after = Vec::new();
    file.take(signature::LARGEST as u64)
        .read_to_end(&mut after)
        .map_err(at)?;
    let end = after
        .iter()
        .position(|byte| *byte == b'\n')
        .ok_or(no("no signature follows it"))?;
    after.truncate(end + 1);
    let read = read_signature(&after).map_err(|e| no(&e))?;
    let (measured, sha512) = signature::measure(File::open(slot).map_err(at)?.take(size)).map_err(at)?;
    read.check(keys, measured, &sha512).map_err(|e| no(&e.to_string()))?;
    Ok((size, after))
}

fn read_signature(bytes: &[u8]) -> Result<SignatureFile, String> {
    SignatureFile::parse(bytes, Purpose::Image).map_err(|e| e.to_string())
}

fn run(program: &str, arguments: &[&str], input: &str) -> Result<(), String> {
    let at = |e: io::Error| format!("{program}: {e}");
    let mut child = Command::new(program)
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(at)?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input.as_bytes()).map_err(at)?;
    }
    let said = child.wait_with_output().map_err(at)?;
    if said.status.success() {
        return Ok(());
    }
    Err(format!("{program}: {}", String::from_utf8_lossy(&said.stderr).trim()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crypto::{Algorithm, SigningKey};

    /// One image in a slot, as `scripts/make-stick` leaves it: filled up to
    /// 4096, with its signature file after it.
    #[test]
    fn an_image_that_the_release_keys_did_not_sign_is_not_put_on_a_stick() {
        let signing = [
            SigningKey::from_seed(Algorithm::Ed25519, &[1; 32]).unwrap(),
            SigningKey::from_seed(Algorithm::MlDsa87, &[2; 32]).unwrap(),
        ];
        let keys = Keys {
            ed25519: signing[0].public_key(),
            ml_dsa_87: signing[1].public_key(),
            before: None,
        };
        let mut image = vec![7; 8192];
        image[..slots::IMAGE_BEGINS.len()].copy_from_slice(slots::IMAGE_BEGINS);
        image[40..48].copy_from_slice(&8192_u64.to_le_bytes());
        let (size, sha512) = signature::measure(&image[..]).unwrap();
        let signed = signature::write(Purpose::Image, size, &sha512, &signing).unwrap();

        let slot = std::env::temp_dir().join(format!("installer-{}", std::process::id()));
        let read = |image: &[u8], after: &str| {
            fs::write(&slot, [image, after.as_bytes()].concat()).unwrap();
            signed_image(&slot, &keys)
        };
        assert_eq!(read(&image, &signed), Ok((8192, signed.clone().into_bytes())));
        // one byte is another, and no signature at all
        let mut other = image.clone();
        other[5000] ^= 1;
        assert!(
            read(&other, &signed)
                .unwrap_err()
                .contains("cannot be copied to a stick")
        );
        assert!(read(&image, "\n").is_err());
        fs::remove_file(&slot).unwrap();
    }

    /// A made-up box, started from the USB stick `sda`, with an internal
    /// drive and the kernel's devices that are not drives.
    fn made_up(name: &str) -> (std::path::PathBuf, Stick) {
        let root = std::env::temp_dir().join(format!("installer-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (sys, dev) = (root.join("sys"), root.join("dev"));
        fs::create_dir_all(sys.join("block")).unwrap();
        fs::create_dir_all(sys.join("class/block")).unwrap();
        fs::create_dir_all(&dev).unwrap();
        fs::write(root.join("mounts"), "tmpfs /data tmpfs rw 0 0\n").unwrap();
        let disk = |at: &str, name: &str, model: Option<&str>| {
            let dir = sys.join("devices").join(at).join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("size"), (SMALLEST / 512).to_string()).unwrap();
            fs::write(dir.join("diskseq"), "7\n").unwrap();
            if let Some(model) = model {
                fs::create_dir_all(dir.join("device")).unwrap();
                fs::write(dir.join("device/model"), model).unwrap();
            }
            std::os::unix::fs::symlink(&dir, sys.join("block").join(name)).unwrap();
            dir
        };
        let own = disk("pci0/usb1/1-1", "sda", Some("Installer's"));
        let first = own.join("sda1");
        fs::create_dir_all(&first).unwrap();
        fs::write(first.join("partition"), "1\n").unwrap();
        fs::write(first.join("uevent"), "PARTUUID=abcd-01\n").unwrap();
        std::os::unix::fs::symlink(&first, sys.join("class/block/sda1")).unwrap();
        disk("pci0/usb2/2-1", "sdb", Some("Blank"));
        disk("pci0/nvme/nvme0", "nvme0n1", Some("Maker Fast 1TB  "));
        for name in ["loop0", "ram0", "dm-0"] {
            disk("virtual/block", name, None);
        }
        let started = slots::started("pipeos.disk=ABCD-01 pipeos.slot=a").unwrap();
        let own = Stick {
            sys_root: sys,
            dev_root: dev,
            started,
        };
        (root, own)
    }

    #[test]
    fn an_internal_drive_is_listed_only_for_the_installer_and_the_own_disk_never() {
        let (root, mut own) = made_up("list");
        let mounts = root.join("mounts");
        let names = |own: &Stick, installer| {
            offered(own, &mounts, installer)
                .unwrap()
                .into_iter()
                .map(|disk| (disk.id, disk.what, disk.internal))
                .collect::<Vec<_>>()
        };
        let stick = ("sdb-7".to_owned(), "Blank".to_owned(), false);
        let drive = ("nvme0n1-7".to_owned(), "Maker Fast 1TB".to_owned(), true);
        assert_eq!(names(&own, false), std::slice::from_ref(&stick));
        assert_eq!(names(&own, true), [stick.clone(), drive]);
        // started from the internal drive, that one is the box's own
        let first = own.sys_root.join("devices/pci0/nvme/nvme0/nvme0n1/nvme0n1p1");
        fs::create_dir_all(&first).unwrap();
        fs::write(first.join("uevent"), "PARTUUID=ef-01\n").unwrap();
        std::os::unix::fs::symlink(&first, own.sys_root.join("class/block/nvme0n1p1")).unwrap();
        own.started.disk = "ef-01".into();
        let listed = names(&own, true);
        assert_eq!(listed.len(), 2);
        assert!(listed.iter().all(|(_, _, internal)| !internal), "{listed:?}");
        assert!(is_installer("quiet softlevel=installer"));
        assert!(!is_installer("softlevel=installers"));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_drive_with_data_and_no_partitions_is_not_empty() {
        let (root, own) = made_up("empty");
        let mounts = root.join("mounts");
        let drive = own.dev_root.join("nvme0n1");
        let empty = || offered(&own, &mounts, true).unwrap()[1].empty;
        // one that cannot be read is not said to be empty
        assert!(!empty());
        let mut start = vec![0; MB as usize];
        fs::write(&drive, &start).unwrap();
        assert!(empty());
        // where ext4 says what it is
        start[1080] = 0x53;
        fs::write(&drive, &start).unwrap();
        assert!(!empty());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_menu_is_given_the_kind_in_the_same_18_characters_and_only_where_it_is_once() {
        let mut first = b"menu\nlinux /vmlinuz pipeos.kind=usb    panic=10\n".to_vec();
        name_kind(&mut first, "nvme").unwrap();
        assert_eq!(first, b"menu\nlinux /vmlinuz pipeos.kind=nvme   panic=10\n");
        assert!(name_kind(&mut first, "virtio").is_err(), "it no longer says usb");
        let mut twice = b"pipeos.kind=usb   pipeos.kind=usb   ".to_vec();
        assert!(name_kind(&mut twice, "nvme").is_err());
        assert_eq!(kind_of("nvme0n1"), Some("nvme"));
        assert_eq!(kind_of("vda"), Some("virtio"));
        assert_eq!(kind_of("sda"), None);
    }

    #[test]
    fn internal_drives_of_one_name_and_size_are_told_apart() {
        let (root, own) = made_up("alike");
        let twin = own.sys_root.join("devices/pci0/nvme/nvme1/nvme1n1");
        fs::create_dir_all(twin.join("device")).unwrap();
        fs::write(twin.join("device/model"), "Maker Fast 1TB").unwrap();
        fs::write(twin.join("size"), (SMALLEST / 512).to_string()).unwrap();
        fs::write(twin.join("diskseq"), "8\n").unwrap();
        std::os::unix::fs::symlink(&twin, own.sys_root.join("block/nvme1n1")).unwrap();
        let listed = offered(&own, &root.join("mounts"), true).unwrap();
        let names: Vec<_> = listed.iter().map(|disk| disk.what.as_str()).collect();
        assert_eq!(names, ["Blank", "Maker Fast 1TB (nvme0n1)", "Maker Fast 1TB (nvme1n1)"]);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_internal_drive_is_not_written_without_its_name() {
        let (root, own) = made_up("name");
        let signing = [
            SigningKey::from_seed(Algorithm::Ed25519, &[1; 32]).unwrap(),
            SigningKey::from_seed(Algorithm::MlDsa87, &[2; 32]).unwrap(),
        ];
        let mut image = vec![7; 8192];
        image[..slots::IMAGE_BEGINS.len()].copy_from_slice(slots::IMAGE_BEGINS);
        image[40..48].copy_from_slice(&8192_u64.to_le_bytes());
        let (size, sha512) = signature::measure(&image[..]).unwrap();
        let signed = signature::write(Purpose::Image, size, &sha512, &signing).unwrap();
        // the running slot, the first partition and the drive
        let slot = own.sys_root.join("devices/pci0/usb1/1-1/sda/sda2");
        fs::create_dir_all(&slot).unwrap();
        fs::write(slot.join("partition"), "2\n").unwrap();
        fs::write(own.dev_root.join("sda2"), [&image[..], signed.as_bytes()].concat()).unwrap();
        fs::write(own.dev_root.join("nvme0n1"), "another system").unwrap();
        fs::write(root.join("boot"), "boot").unwrap();
        let mounts = root.join("mounts");
        let boot = root.join("boot");
        let mut installer = Installer {
            own: own.clone(),
            mounts: &mounts,
            keys: Keys {
                ed25519: signing[0].public_key(),
                ml_dsa_87: signing[1].public_key(),
                before: None,
            },
            boot_partition: &boot,
            installer: true,
        };
        for typed in [None, Some("yes")] {
            let refused = installer.make("nvme0n1-7", typed).unwrap_err();
            assert!(refused.contains("name is typed"), "{refused}");
        }
        // on a running box its name does not help
        installer.installer = false;
        let refused = installer.make("nvme0n1-7", Some("Maker Fast 1TB")).unwrap_err();
        assert!(refused.contains("is not a stick that can be written"), "{refused}");
        assert_eq!(fs::read(own.dev_root.join("nvme0n1")).unwrap(), b"another system");
        fs::remove_dir_all(&root).unwrap();
    }
}
