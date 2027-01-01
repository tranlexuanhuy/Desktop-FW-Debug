//! Flash layouts: templates, alignment rules and export.

use super::chip::{Chip, Family, KB};
use crate::util::hex;
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub subtype: String,
    pub offset: u64,
    pub size: u64,
}

fn p(name: &str, kind: &str, subtype: &str, offset: u64, size: u64) -> Part {
    Part { name: name.into(), kind: kind.into(), subtype: subtype.into(), offset, size }
}

pub fn layout_templates(chip: &Chip) -> Vec<(&'static str, Vec<Part>)> {
    let flash = chip.flash;
    let base = chip.base;
    match chip.family {
        Family::Esp => {
            let slot = (flash / 2 - 0x20000) / 0x10000 * 0x10000;
            let ota_end = 0x20000 + 2 * slot;
            let mut ota = vec![
                p("nvs", "data", "nvs", 0x9000, 0x5000),
                p("otadata", "data", "ota", 0xE000, 0x2000),
                p("ota_0", "app", "ota_0", 0x20000, slot),
                p("ota_1", "app", "ota_1", 0x20000 + slot, slot),
            ];
            if flash > ota_end {
                ota.push(p("storage", "data", "spiffs", ota_end, flash - ota_end));
            }
            vec![
                (
                    "Single app (factory)",
                    vec![
                        p("nvs", "data", "nvs", 0x9000, 0x6000),
                        p("phy_init", "data", "phy", 0xF000, 0x1000),
                        p("factory", "app", "factory", 0x10000, flash / 2),
                        p("storage", "data", "spiffs", 0x10000 + flash / 2, flash - 0x10000 - flash / 2),
                    ],
                ),
                ("OTA 2 slot", ota),
            ]
        }
        Family::Nrf => {
            let sd = if chip.key == "nrf52832" { 0x26000 } else { 0x27000 };
            let (boot, data) = (0x8000, 0x6000);
            let slot = (flash - 0xC000 - data) / 2 / 0x1000 * 0x1000;
            let mut list = vec![
                (
                    "Plain app (no SoftDevice)",
                    vec![p("app", "app", "", 0, flash - data), p("storage", "data", "", flash - data, data)],
                ),
                (
                    "MCUboot + 2 slot",
                    vec![
                        p("mcuboot", "boot", "", 0, 0xC000),
                        p("slot0", "app", "", 0xC000, slot),
                        p("slot1", "app", "", 0xC000 + slot, slot),
                        p("storage", "data", "", flash - data, data),
                    ],
                ),
            ];
            if matches!(chip.key, "nrf52832" | "nrf52833" | "nrf52840") {
                list.push((
                    "SoftDevice + app + bootloader",
                    vec![
                        p("softdevice", "boot", "", 0, sd),
                        p("app", "app", "", sd, flash - sd - boot - data),
                        p("storage", "data", "", flash - boot - data, data),
                        p("bootloader", "boot", "", flash - boot, boot),
                    ],
                ));
            }
            list
        }
        Family::Stm32 => {
            let only = ("App only", vec![p("app", "app", "", base, flash)]);
            let page = chip.sectors()[0];
            if page == 16 * KB {
                vec![
                    only,
                    (
                        "Bootloader + config + app",
                        vec![
                            p("bootloader", "boot", "", base, 32 * KB),
                            p("config", "data", "", base + 32 * KB, 32 * KB),
                            p("app", "app", "", base + 64 * KB, flash - 64 * KB),
                        ],
                    ),
                ]
            } else {
                let (boot, cfg) = (16 * KB, 2 * page);
                vec![
                    only,
                    (
                        "Bootloader + app + config",
                        vec![
                            p("bootloader", "boot", "", base, boot),
                            p("app", "app", "", base + boot, flash - boot - cfg),
                            p("config", "data", "", base + flash - cfg, cfg),
                        ],
                    ),
                ]
            }
        }
        Family::Rp2 => vec![(
            "boot2 + app + data",
            vec![
                p("boot2", "boot", "", base, 0x100),
                p("app", "app", "", base + 0x100, flash / 2 - 0x100),
                p("storage", "data", "", base + flash / 2, flash / 2),
            ],
        )],
    }
}

#[cfg(test)]
pub fn validate_layout(chip: &Chip, parts: &[Part]) -> Vec<String> {
    validate_layout_sized(chip, chip.flash, parts)
}

/// Same rules for a board whose flash differs from the catalog default.
pub fn validate_layout_sized(chip: &Chip, flash: u64, parts: &[Part]) -> Vec<String> {
    let mut errors = Vec::new();
    let base = chip.base;
    let mut names = std::collections::HashSet::new();
    let mut edges = vec![0u64];
    for s in chip.sectors() {
        edges.push(edges.last().unwrap() + s);
    }
    for part in parts {
        let (name, off, size) = (&part.name, part.offset, part.size);
        if name.is_empty() {
            errors.push("A partition has no name".into());
        }
        if !names.insert(name.clone()) {
            errors.push(format!("Duplicate name: {name}"));
        }
        if size == 0 {
            errors.push(format!("{name}: size must be greater than 0"));
            continue;
        }
        if off < base || off.saturating_add(size) > base + flash {
            errors.push(format!("{name}: extends past the {} KB flash", flash / KB));
            continue;
        }
        match chip.family {
            Family::Esp => {
                if off < 0x9000 {
                    errors.push(format!(
                        "{name}: offset must be 0x9000 or higher (the space before is for the bootloader and partition table)"
                    ));
                }
                let align = if part.kind == "app" { 0x10000 } else { 0x1000 };
                if off % align != 0 {
                    errors.push(format!("{name}: offset must be a multiple of {}", hex(align)));
                }
                if size % 0x1000 != 0 {
                    errors.push(format!("{name}: size must be a multiple of 0x1000"));
                }
                if name.chars().count() > 16 {
                    errors.push(format!("{name}: name can be at most 16 characters"));
                }
            }
            Family::Nrf => {
                if off % 0x1000 != 0 || size % 0x1000 != 0 {
                    errors.push(format!("{name}: must be aligned to a 4 KB page"));
                }
            }
            Family::Stm32 => {
                if !edges.contains(&(off - base)) || !edges.contains(&(off - base + size)) {
                    errors.push(format!(
                        "{name}: start and end must sit on sector boundaries, or erasing will wipe the neighbouring region"
                    ));
                }
            }
            Family::Rp2 => {}
        }
    }
    let mut ordered: Vec<&Part> = parts.iter().collect();
    ordered.sort_by_key(|p| p.offset);
    for pair in ordered.windows(2) {
        if pair[1].offset < pair[0].offset.saturating_add(pair[0].size) {
            errors.push(format!("{} overlaps {}", pair[0].name, pair[1].name));
        }
    }
    if chip.family == Family::Esp {
        if !parts.iter().any(|p| p.kind == "app") {
            errors.push("At least one app partition is required".into());
        }
        if parts.iter().any(|p| p.subtype.starts_with("ota_")) && !parts.iter().any(|p| p.subtype == "ota") {
            errors.push("OTA slots need an otadata partition (data/ota)".into());
        }
    }
    errors
}

/// Returns (file name, file text).
pub fn export_layout(chip: &Chip, parts: &[Part]) -> (&'static str, String) {
    let mut ordered: Vec<&Part> = parts.iter().collect();
    ordered.sort_by_key(|p| p.offset);
    if chip.family == Family::Esp {
        let mut text = "# Name, Type, SubType, Offset, Size\n".to_string();
        for p in ordered {
            text += &format!("{}, {}, {}, {}, {}\n", p.name, p.kind, p.subtype, hex(p.offset), hex(p.size));
        }
        return ("partitions.csv", text);
    }
    let mut text = format!("/* {} flash layout. Paste into your linker script. */\nMEMORY\n{{\n", chip.label);
    for p in ordered {
        let label: String = p.name.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect();
        text += &format!("  FLASH_{label} (rx) : ORIGIN = 0x{:08X}, LENGTH = 0x{:X}\n", p.offset, p.size);
    }
    text += "}\n";
    ("flash_layout.ld", text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::firmware::chip::{get, CHIPS};

    #[test]
    fn every_template_is_valid() {
        for chip in CHIPS {
            for (name, parts) in layout_templates(chip) {
                assert_eq!(validate_layout(chip, &parts), Vec::<String>::new(), "{} {name}", chip.key);
            }
        }
    }

    #[test]
    fn a_larger_flash_fits_a_larger_layout() {
        let chip = get("esp32").unwrap();
        let parts = [p("a", "app", "factory", 0x10000, chip.flash)];
        assert!(!validate_layout(chip, &parts).is_empty());
        assert!(validate_layout_sized(chip, 2 * chip.flash, &parts).is_empty());
    }

    #[test]
    fn stm32_f4_rejects_mid_sector_boundary() {
        let parts = [p("a", "app", "", 0x0800_0000, 0x5000)];
        assert!(!validate_layout(get("stm32f411ce").unwrap(), &parts).is_empty());
    }

    #[test]
    fn esp_overlap_and_alignment() {
        let parts = [p("a", "app", "factory", 0x11000, 0x10000), p("b", "data", "nvs", 0x12000, 0x1000)];
        let errors = validate_layout(get("esp32").unwrap(), &parts).join(" ");
        assert!(errors.contains("0x10000") && errors.contains("overlaps"));
    }
}
