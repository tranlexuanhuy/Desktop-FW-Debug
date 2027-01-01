//! Firmware files: what they are, and the mistakes to catch before flashing.

use super::chip::{Chip, Family, CHIPS, KB};
use crate::util::{self, err, hex, io, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Firmware {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub path: String,
    pub size: u64,
    #[serde(default)]
    pub kind: String,
    pub chip_id: Option<u16>,
    #[serde(default)]
    pub address: String,
}

impl Firmware {
    pub(super) fn has_ext(&self, ext: &str) -> bool {
        self.name.to_ascii_lowercase().ends_with(ext)
    }

    /// Raw binaries need an address; HEX and ELF carry their own.
    pub(super) fn bin_address(&self) -> Result<Option<u64>> {
        if self.has_ext(".bin") {
            parse_address(&self.address).map(Some)
        } else {
            Ok(None)
        }
    }
}

pub fn parse_address(text: &str) -> Result<u64> {
    let text = text.trim();
    if text.is_empty() {
        return err("Missing flash address");
    }
    let lower = text.to_ascii_lowercase();
    let parsed = match lower.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16),
        None => lower.parse(),
    };
    parsed.map_err(|_| format!("Invalid address: {text}"))
}

/// Describe a firmware file on disk.
pub fn inspect(path: &Path) -> Result<Firmware> {
    let size = io(std::fs::metadata(path))?.len();
    let head = util::read_head(path, 32)?;
    let mut kind = "bin";
    let mut chip_id = None;
    if head.starts_with(b"\x7fELF") && head.len() >= 20 {
        kind = "elf";
    } else if head.starts_with(b":") {
        kind = "hex";
    } else if head.starts_with(b"UF2\n") {
        kind = "uf2";
    } else if head.first() == Some(&0xE9) && head.len() >= 24 {
        kind = "esp-image";
        let id = u16::from_le_bytes([head[12], head[13]]);
        if CHIPS.iter().any(|c| c.chip_id == Some(id)) {
            chip_id = Some(id);
        }
    }
    Ok(Firmware {
        name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        path: path.to_string_lossy().into_owned(),
        size,
        kind: kind.into(),
        chip_id,
        ..Default::default()
    })
}

/// Warnings that catch the usual mistakes before the chip is touched.
pub fn check_files(chip: &Chip, files: &[Firmware]) -> Vec<String> {
    let mut warnings = Vec::new();
    let mut spans = Vec::new();
    for f in files.iter().filter(|f| f.has_ext(".bin")) {
        let addr = match parse_address(&f.address) {
            Ok(a) => a,
            Err(e) => {
                warnings.push(format!("{}: {e}", f.name));
                continue;
            }
        };
        let end = addr.saturating_add(f.size);
        if addr < chip.base || end > chip.base + chip.flash {
            warnings.push(format!(
                "{}: region {}–{} is outside the {} KB flash (starts at {})",
                f.name,
                hex(addr),
                hex(end),
                chip.flash / KB,
                hex(chip.base)
            ));
        }
        spans.push((addr, end, f.name.clone()));
        if chip.family != Family::Esp {
            continue;
        }
        if let (Some(want), Some(found)) = (chip.chip_id, f.chip_id) {
            if want != found {
                let other = CHIPS
                    .iter()
                    .find(|c| c.chip_id == Some(found))
                    .map(|c| c.label.to_string())
                    .unwrap_or_else(|| format!("chip id {found}"));
                warnings.push(format!("{}: image was built for {other}, but {} is selected", f.name, chip.label));
            }
        }
        if f.name.to_ascii_lowercase().contains("bootloader") && addr != chip.boot {
            warnings.push(format!("{}: the bootloader of {} must be at {}", f.name, chip.label, hex(chip.boot)));
        }
    }
    spans.sort();
    for pair in spans.windows(2) {
        if pair[1].0 < pair[0].1 {
            warnings.push(format!("{} overlaps {} at {}", pair[0].2, pair[1].2, hex(pair[1].0)));
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::firmware::chip::get;

    fn file(name: &str, address: &str, size: u64, chip_id: Option<u16>) -> Firmware {
        Firmware { name: name.into(), path: format!("/x/{name}"), address: address.into(), size, chip_id, ..Default::default() }
    }

    #[test]
    fn wrong_chip_and_overlap_are_reported() {
        let files = [file("bootloader.bin", "0x0", 0x9000, Some(9)), file("app.bin", "0x8000", 100, None)];
        let text = check_files(get("esp32").unwrap(), &files).join(" ");
        assert!(text.contains("ESP32-S3") && text.contains("0x1000") && text.contains("overlaps"));
    }

    #[test]
    fn esp32c5_bootloader_sits_at_0x2000() {
        let chip = get("esp32c5").unwrap();
        assert!(check_files(chip, &[file("bootloader.bin", "0x2000", 100, Some(23))]).is_empty());
        let wrong = check_files(get("esp32").unwrap(), &[file("app.bin", "0x10000", 100, Some(23))]).join(" ");
        assert!(wrong.contains("ESP32-C5"));
    }
}
