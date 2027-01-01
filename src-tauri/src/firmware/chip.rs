//! The chip catalog. Add a new chip here.

use crate::util::Result;

pub const KB: u64 = 1024;

pub const MB: u64 = 1024 * KB;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Family {
    Esp,
    Nrf,
    Stm32,
    Rp2,
}

pub struct Chip {
    pub key: &'static str,
    pub label: &'static str,
    pub family: Family,
    pub flash: u64,
    pub base: u64,
    /// ESP bootloader offset.
    pub boot: u64,
    /// ESP image header chip id.
    pub chip_id: Option<u16>,
    /// nrfjprog family name.
    pub nrf_family: &'static str,
    /// pyOCD target name.
    pub target: &'static str,
    /// OpenOCD target config name.
    pub openocd: &'static str,
}

const fn base_chip(key: &'static str, label: &'static str, family: Family, flash: u64) -> Chip {
    Chip { key, label, family, flash, base: 0, boot: 0, chip_id: None, nrf_family: "", target: "", openocd: "" }
}

const fn esp(key: &'static str, label: &'static str, boot: u64, flash: u64, chip_id: Option<u16>) -> Chip {
    Chip { boot, chip_id, ..base_chip(key, label, Family::Esp, flash) }
}

const fn nrf(key: &'static str, label: &'static str, flash: u64, nrf_family: &'static str, target: &'static str) -> Chip {
    Chip { nrf_family, target, ..base_chip(key, label, Family::Nrf, flash) }
}

const fn stm(key: &'static str, label: &'static str, flash: u64, openocd: &'static str) -> Chip {
    Chip { base: 0x0800_0000, openocd, target: key, ..base_chip(key, label, Family::Stm32, flash) }
}

pub static CHIPS: &[Chip] = &[
    esp("esp32", "ESP32", 0x1000, 4 * MB, Some(0)),
    esp("esp32s2", "ESP32-S2", 0x1000, 4 * MB, Some(2)),
    esp("esp32s3", "ESP32-S3", 0, 8 * MB, Some(9)),
    esp("esp32c2", "ESP32-C2 (ESP8684)", 0, 4 * MB, Some(12)),
    esp("esp32c3", "ESP32-C3", 0, 4 * MB, Some(5)),
    esp("esp32c5", "ESP32-C5", 0x2000, 4 * MB, Some(23)),
    esp("esp32c6", "ESP32-C6", 0, 4 * MB, Some(13)),
    esp("esp32c61", "ESP32-C61", 0, 4 * MB, Some(20)),
    esp("esp32h2", "ESP32-H2", 0, 4 * MB, Some(16)),
    esp("esp32p4", "ESP32-P4", 0x2000, 16 * MB, Some(18)),
    esp("esp8266", "ESP8266", 0, 4 * MB, None),
    nrf("nrf51822", "nRF51822", 256 * KB, "NRF51", "nrf51"),
    nrf("nrf52805", "nRF52805", 192 * KB, "NRF52", "nrf52"),
    nrf("nrf52810", "nRF52810", 192 * KB, "NRF52", "nrf52"),
    nrf("nrf52811", "nRF52811", 192 * KB, "NRF52", "nrf52"),
    nrf("nrf52820", "nRF52820", 256 * KB, "NRF52", "nrf52"),
    nrf("nrf52832", "nRF52832", 512 * KB, "NRF52", "nrf52832"),
    nrf("nrf52833", "nRF52833", 512 * KB, "NRF52", "nrf52833"),
    nrf("nrf52840", "nRF52840", MB, "NRF52", "nrf52840"),
    nrf("nrf5340", "nRF5340 (app core)", MB, "NRF53", "nrf5340_xxaa"),
    nrf("nrf54l05", "nRF54L05", 500 * KB, "NRF54L", "nrf54l"),
    nrf("nrf54l10", "nRF54L10", 1012 * KB, "NRF54L", "nrf54l"),
    nrf("nrf54l15", "nRF54L15", 1524 * KB, "NRF54L", "nrf54l"),
    nrf("nrf9151", "nRF9151", MB, "NRF91", "nrf91"),
    nrf("nrf9160", "nRF9160", MB, "NRF91", "nrf91"),
    nrf("nrf9161", "nRF9161", MB, "NRF91", "nrf91"),
    stm("stm32f103c8", "STM32F103C8", 64 * KB, "stm32f1x"),
    stm("stm32f411ce", "STM32F411CE", 512 * KB, "stm32f4x"),
    stm("stm32f407vg", "STM32F407VG", MB, "stm32f4x"),
    stm("stm32g071rb", "STM32G071RB", 128 * KB, "stm32g0x"),
    stm("stm32l476rg", "STM32L476RG", MB, "stm32l4x"),
    Chip { base: 0x1000_0000, ..base_chip("rp2040", "RP2040", Family::Rp2, 2 * MB) },
];

pub fn get(key: &str) -> Result<&'static Chip> {
    CHIPS.iter().find(|c| c.key == key).ok_or_else(|| "No chip selected".to_string())
}

impl Family {
    pub fn label(self) -> &'static str {
        match self {
            Family::Esp => "ESP32",
            Family::Nrf => "nRF",
            Family::Stm32 => "STM32",
            Family::Rp2 => "RP2040",
        }
    }
}

impl Chip {
    pub fn methods(&self) -> &'static [&'static str] {
        match self.family {
            Family::Esp => &["esptool"],
            // nrfjprog stops at nRF91; nRF54L needs nrfutil.
            Family::Nrf if self.nrf_family == "NRF54L" => &["nrfutil", "pyocd"],
            Family::Nrf => &["nrfjprog", "nrfutil", "pyocd"],
            Family::Stm32 => &["openocd", "pyocd", "cubeprog", "stflash", "dfu"],
            Family::Rp2 => &["picotool"],
        }
    }

    pub(super) fn family_name(&self) -> &'static str {
        match self.family {
            Family::Esp => "esp",
            Family::Nrf => "nrf",
            Family::Stm32 => "stm32",
            Family::Rp2 => "rp2",
        }
    }

    /// Flash sector sizes, STM32 only.
    pub fn sectors(&self) -> Vec<u64> {
        if self.family != Family::Stm32 {
            return Vec::new();
        }
        match self.openocd {
            // F4: four 16 KB, one 64 KB, then 128 KB sectors.
            "stm32f4x" => {
                let mut s = vec![16 * KB; 4];
                s.push(64 * KB);
                s.extend(vec![128 * KB; ((self.flash - 128 * KB) / (128 * KB)) as usize]);
                s
            }
            "stm32f1x" => vec![KB; (self.flash / KB) as usize],
            _ => vec![2 * KB; (self.flash / (2 * KB)) as usize],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nrf54l_is_not_offered_to_nrfjprog() {
        assert!(!get("nrf54l15").unwrap().methods().contains(&"nrfjprog"));
        assert!(get("nrf52840").unwrap().methods().contains(&"nrfutil"));
    }
}
