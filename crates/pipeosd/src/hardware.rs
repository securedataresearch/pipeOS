//! What the hardware says it is.

use std::fs;
use std::path::Path;

use door::Response;

/// The longest fact passed on. Firmware strings are short; anything longer
/// is cut, not trusted.
const MAX_FACT: usize = 128;

/// Reads the model, serial number and firmware version from the firmware's
/// tables under `sys_root` (normally `/sys`).
pub fn facts(sys_root: &Path) -> Response {
    let dmi = sys_root.join("class/dmi/id");
    // Lenovo writes its order code ("10RRS0B400") where others write the
    // name, and the name ("ThinkCentre M920q") where others write a version
    let lenovo = fact(&dmi.join("sys_vendor")).is_some_and(|maker| maker.eq_ignore_ascii_case("LENOVO"));
    let name = if lenovo {
        fact(&dmi.join("product_version"))
    } else {
        None
    };
    Response::HardwareFacts {
        model: name.or_else(|| fact(&dmi.join("product_name"))),
        serial: fact(&dmi.join("product_serial")),
        firmware: fact(&dmi.join("bios_version")),
        chip: crate::chip::found(),
    }
}

/// One fact: printable characters only, trimmed, and `None` if the file is
/// missing, unreadable, empty, or a placeholder the maker never filled in.
fn fact(path: &Path) -> Option<String> {
    let raw = fs::read(path).ok()?;
    let text: String = String::from_utf8_lossy(&raw)
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(MAX_FACT)
        .collect();
    let text = text.trim();
    let placeholder = [
        "",
        "To Be Filled By O.E.M.",
        "Default string",
        "None",
        "Not Specified",
        "System Serial Number",
    ];
    if placeholder.iter().any(|p| text.eq_ignore_ascii_case(p)) {
        None
    } else {
        Some(text.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(files: &[(&str, &[u8])]) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "pipeosd-hw-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let dmi = root.join("class/dmi/id");
        fs::create_dir_all(&dmi).unwrap();
        for (name, contents) in files {
            fs::write(dmi.join(name), contents).unwrap();
        }
        root
    }

    #[test]
    fn facts_are_read_and_trimmed() {
        let root = tree(&[
            ("product_name", b"ThinkCentre M920q\n"),
            ("product_serial", b"  MJ0ABCDE \n"),
            ("bios_version", b"M1UKT77A\n"),
        ]);
        assert_eq!(
            facts(&root),
            Response::HardwareFacts {
                model: Some("ThinkCentre M920q".into()),
                serial: Some("MJ0ABCDE".into()),
                firmware: Some("M1UKT77A".into()),
                chip: None,
            }
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_missing_or_unfilled_fact_is_none() {
        let root = tree(&[("product_name", b"To Be Filled By O.E.M.\n"), ("product_serial", b"\n")]);
        assert_eq!(
            facts(&root),
            Response::HardwareFacts {
                model: None,
                serial: None,
                firmware: None,
                chip: None,
            }
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn control_characters_and_length_are_cut() {
        let mut long = b"A\x1b[31m\x00B".to_vec();
        long.extend(std::iter::repeat_n(b'x', 500));
        let root = tree(&[("product_name", &long)]);
        let Response::HardwareFacts { model: Some(model), .. } = facts(&root) else {
            panic!("no model")
        };
        assert!(model.starts_with("A[31mB"));
        assert_eq!(model.len(), MAX_FACT);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_lenovo_is_called_by_its_name_and_not_by_its_order_code() {
        let root = tree(&[
            ("sys_vendor", b"LENOVO\n"),
            ("product_name", b"10RRS0B400\n"),
            ("product_version", b"ThinkCentre M920q\n"),
        ]);
        let Response::HardwareFacts { model, .. } = facts(&root) else {
            panic!("not the facts");
        };
        assert_eq!(model.as_deref(), Some("ThinkCentre M920q"));
        fs::remove_dir_all(root).unwrap();
    }
}
