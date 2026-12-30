//! Chip catalog, flash command builders, and flash layout (partition) rules.

use crate::util::{self, err, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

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

    fn family_name(&self) -> &'static str {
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

const OPENOCD_HINT: &str = if cfg!(windows) { "Download xPack OpenOCD and add its bin folder to PATH" } else { "brew install open-ocd" };
const STLINK_HINT: &str = if cfg!(windows) { "Download stlink from github.com/stlink-org and add it to PATH" } else { "brew install stlink" };
const DFU_UTIL_HINT: &str = if cfg!(windows) { "Download dfu-util from dfu-util.sourceforge.net and add it to PATH" } else { "brew install dfu-util" };
const PICOTOOL_HINT: &str = if cfg!(windows) { "Download picotool from github.com/raspberrypi and add it to PATH" } else { "brew install picotool" };

/// (key, label, executable, install hint)
pub const METHODS: &[(&str, &str, &str, &str)] = &[
    ("esptool", "esptool (UART/USB)", "esptool", "pip install esptool"),
    ("nrfjprog", "nrfjprog (J-Link)", "nrfjprog", "Install the nRF Command Line Tools from nordicsemi.com"),
    ("nrfutil", "nrfutil device (J-Link)", "nrfutil", "Install nrfutil from nordicsemi.com, then run: nrfutil install device"),
    ("pyocd", "pyOCD (CMSIS-DAP / ST-Link / J-Link)", "pyocd", "pip install pyocd"),
    ("openocd", "OpenOCD (ST-Link)", "openocd", OPENOCD_HINT),
    ("cubeprog", "STM32CubeProgrammer (ST-Link)", "STM32_Programmer_CLI", "Install STM32CubeProgrammer from st.com"),
    ("stflash", "st-flash (ST-Link)", "st-flash", STLINK_HINT),
    ("dfu", "dfu-util (USB DFU, hold BOOT0)", "dfu-util", DFU_UTIL_HINT),
    ("picotool", "picotool (BOOTSEL)", "picotool", PICOTOOL_HINT),
];

/// File names a tool can have on this system.
fn executable_names(name: &str) -> Vec<String> {
    if !cfg!(windows) {
        return vec![name.to_string()];
    }
    let stem = name.strip_suffix(".py").unwrap_or(name);
    ["exe", "cmd", "bat"].iter().map(|ext| format!("{stem}.{ext}")).collect()
}

fn tool_folders(home: &str) -> Vec<String> {
    if !cfg!(windows) {
        return vec![
            format!("{home}/.platformio/penv/bin"),
            format!("{home}/.platformio/packages/*/bin"),
            format!("{home}/.espressif/tools/*/*/*/bin"),
            format!("{home}/Library/Python/*/bin"),
            "/Applications/STMicroelectronics/STM32Cube/STM32CubeProgrammer/STM32CubeProgrammer.app/Contents/MacOs/bin".into(),
        ];
    }
    let env = |key: &str| std::env::var(key).unwrap_or_default();
    let (local, roaming, programs) = (env("LOCALAPPDATA"), env("APPDATA"), env("ProgramFiles"));
    vec![
        format!("{home}/.platformio/penv/Scripts"),
        format!("{home}/.platformio/packages/*/bin"),
        format!("{home}/.espressif/tools/*/*/*/bin"),
        format!("{home}/.espressif/python_env/*/Scripts"),
        format!("{local}/Programs/Python/*/Scripts"),
        format!("{roaming}/Python/*/Scripts"),
        format!("{programs}/STMicroelectronics/STM32Cube/STM32CubeProgrammer/bin"),
        format!("{programs}/Nordic Semiconductor/nrf-command-line-tools/bin"),
    ]
}

/// Look in PATH first, then in the usual PlatformIO / Espressif folders.
pub fn find_tool(name: &str) -> Option<String> {
    let names = executable_names(name);
    let path = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path).filter(|d| !d.as_os_str().is_empty()) {
        if let Some(found) = names.iter().map(|n| dir.join(n)).find(|p| runnable(p)) {
            return Some(found.to_string_lossy().into_owned());
        }
    }
    tool_folders(&util::home())
        .iter()
        .flat_map(|folder| names.iter().map(move |n| format!("{folder}/{n}")))
        .find_map(|pattern| util::glob(&pattern).into_iter().rev().find(|p| runnable(p)))
        .map(|p| p.to_string_lossy().into_owned())
}

/// A file that can be started. A script whose interpreter was removed (a Python
/// tool left behind by a Homebrew upgrade) only fails with "os error 2".
fn runnable(path: &std::path::Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 256];
    let Ok(read) = std::fs::File::open(path).and_then(|mut f| f.read(&mut head)) else { return false };
    let Some(shebang) = head[..read].strip_prefix(b"#!") else { return true };
    let line = String::from_utf8_lossy(shebang);
    match line.lines().next().and_then(|l| l.split_whitespace().next()) {
        Some(interpreter) if cfg!(unix) => std::path::Path::new(interpreter).exists(),
        _ => true,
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
    fn has_ext(&self, ext: &str) -> bool {
        self.name.to_ascii_lowercase().ends_with(ext)
    }

    /// Raw binaries need an address; HEX and ELF carry their own.
    fn bin_address(&self) -> Result<Option<u64>> {
        if self.has_ext(".bin") {
            parse_address(&self.address).map(Some)
        } else {
            Ok(None)
        }
    }
}

fn argv(head: &[String], rest: &[&str]) -> Vec<String> {
    head.iter().cloned().chain(rest.iter().map(|s| s.to_string())).collect()
}

fn hex(value: u64) -> String {
    format!("{value:#x}")
}

pub fn build_commands(
    chip_key: &str,
    method: &str,
    action: &str,
    port: &str,
    files: &[Firmware],
    baud: u64,
) -> Result<Vec<Vec<String>>> {
    let chip = get(chip_key)?;
    if !chip.methods().contains(&method) {
        return err(format!("{} does not support this flashing method", chip.label));
    }
    if !["flash", "erase", "info", "recover"].contains(&action) {
        return err("Invalid action");
    }
    let (_, label, exe, hint) = METHODS.iter().find(|m| m.0 == method).copied().ok_or("Unknown flashing method")?;
    let tool = find_tool(exe).ok_or_else(|| format!("{exe} is not installed. {hint}"))?;
    if action == "flash" && files.is_empty() {
        return err("No firmware file added");
    }
    let t = vec![tool.clone()];
    let mut cmds: Vec<Vec<String>> = Vec::new();

    match method {
        "esptool" => {
            if port.is_empty() || port == "demo" {
                return err("Select a real serial port to flash an ESP");
            }
            let head = argv(&t, &["--chip", chip.key, "--port", port, "--baud", &baud.to_string()]);
            match action {
                "erase" => cmds.push(argv(&head, &["erase_flash"])),
                "info" => cmds.push(argv(&head, &["flash_id"])),
                "flash" => {
                    let mut cmd = argv(&head, &["write_flash", "-z"]);
                    for f in files {
                        if !f.has_ext(".bin") {
                            return err("esptool only flashes .bin files");
                        }
                        cmd.push(hex(parse_address(&f.address)?));
                        cmd.push(f.path.clone());
                    }
                    cmds.push(cmd);
                }
                _ => {}
            }
        }
        "nrfjprog" => {
            let head = argv(&t, &["-f", chip.nrf_family]);
            match action {
                "erase" => cmds.push(argv(&head, &["--eraseall"])),
                "info" => cmds.push(argv(&head, &["--deviceversion"])),
                "recover" => cmds.push(argv(&head, &["--recover"])),
                _ => {
                    for f in files {
                        if !f.has_ext(".hex") {
                            return err("nrfjprog needs a .hex file");
                        }
                        cmds.push(argv(&head, &["--program", &f.path, "--sectorerase", "--verify"]));
                    }
                    cmds.push(argv(&head, &["--reset"]));
                }
            }
        }
        "nrfutil" => {
            let head = argv(&t, &["device"]);
            match action {
                "erase" => cmds.push(argv(&head, &["erase"])),
                "info" => cmds.push(argv(&head, &["device-info"])),
                "recover" => cmds.push(argv(&head, &["recover"])),
                _ => {
                    for f in files {
                        if !f.has_ext(".hex") {
                            return err("nrfutil needs a .hex file");
                        }
                        let options = "chip_erase_mode=ERASE_RANGES_TOUCHED_BY_FIRMWARE,verify=VERIFY_READ,reset=RESET_SYSTEM";
                        cmds.push(argv(&head, &["program", "--firmware", &f.path, "--options", options]));
                    }
                }
            }
        }
        "pyocd" => match action {
            "erase" => cmds.push(argv(&t, &["erase", "--chip", "-t", chip.target])),
            "info" => cmds.push(argv(&t, &["list"])),
            "flash" => {
                for f in files {
                    let mut cmd = argv(&t, &["flash", "-t", chip.target]);
                    if let Some(a) = f.bin_address()? {
                        cmd.extend(["--base-address".to_string(), hex(a)]);
                    }
                    cmd.push(f.path.clone());
                    cmds.push(cmd);
                }
            }
            _ => {}
        },
        "openocd" => {
            let cfg = format!("target/{}.cfg", chip.openocd);
            let head = argv(&t, &["-f", "interface/stlink.cfg", "-f", &cfg]);
            match action {
                "erase" => cmds.push(argv(&head, &["-c", &format!("init; reset halt; {} mass_erase 0; exit", chip.openocd)])),
                "info" => cmds.push(argv(&head, &["-c", "init; reset halt; flash probe 0; exit"])),
                "flash" => {
                    for f in files {
                        let suffix = f.bin_address()?.map(|a| format!(" {}", hex(a))).unwrap_or_default();
                        // Braces keep Tcl from splitting paths that contain spaces.
                        cmds.push(argv(&head, &["-c", &format!("program {{{}}}{suffix} verify reset exit", f.path)]));
                    }
                }
                _ => {}
            }
        }
        "cubeprog" => {
            let head = argv(&t, &["-c", "port=SWD"]);
            match action {
                "erase" => cmds.push(argv(&head, &["-e", "all"])),
                "info" => cmds.push(head),
                "flash" => {
                    for f in files {
                        let mut cmd = argv(&head, &["-w", &f.path]);
                        if let Some(a) = f.bin_address()? {
                            cmd.push(hex(a));
                        }
                        cmds.push(argv(&cmd, &["-v", "-rst"]));
                    }
                }
                _ => {}
            }
        }
        "stflash" => match action {
            "erase" => cmds.push(argv(&t, &["erase"])),
            "info" => cmds.push(vec![find_tool("st-info").unwrap_or_else(|| "st-info".into()), "--probe".into()]),
            "flash" => {
                for f in files {
                    if f.has_ext(".elf") {
                        return err("st-flash needs a .hex or .bin file");
                    }
                    if f.has_ext(".hex") {
                        cmds.push(argv(&t, &["--reset", "--format", "ihex", "write", &f.path]));
                    } else {
                        cmds.push(argv(&t, &["--reset", "write", &f.path, &hex(parse_address(&f.address)?)]));
                    }
                }
            }
            _ => {}
        },
        "dfu" => match action {
            "info" => cmds.push(argv(&t, &["-l"])),
            "flash" => {
                for f in files {
                    if !f.has_ext(".bin") {
                        return err("DFU needs a .bin file");
                    }
                    let at = format!("{}:leave", hex(parse_address(&f.address)?));
                    cmds.push(argv(&t, &["-a", "0", "-s", &at, "-D", &f.path]));
                }
            }
            _ => {}
        },
        "picotool" => match action {
            "erase" => cmds.push(argv(&t, &["erase"])),
            "info" => cmds.push(argv(&t, &["info", "-a"])),
            "flash" => {
                for f in files {
                    let mut cmd = argv(&t, &["load", "-v", "-x", &f.path]);
                    if let Some(a) = f.bin_address()? {
                        cmd.extend(["-o".to_string(), hex(a)]);
                    }
                    cmds.push(cmd);
                }
            }
            _ => {}
        },
        _ => {}
    }

    if cmds.is_empty() {
        return err(format!("{label} does not support this action"));
    }
    Ok(cmds)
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
                f.name, hex(addr), hex(end), chip.flash / KB, hex(chip.base)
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

// ---------------------------------------------------------------- partitions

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
                ("Single app (factory)", vec![
                    p("nvs", "data", "nvs", 0x9000, 0x6000),
                    p("phy_init", "data", "phy", 0xF000, 0x1000),
                    p("factory", "app", "factory", 0x10000, flash / 2),
                    p("storage", "data", "spiffs", 0x10000 + flash / 2, flash - 0x10000 - flash / 2),
                ]),
                ("OTA 2 slot", ota),
            ]
        }
        Family::Nrf => {
            let sd = if chip.key == "nrf52832" { 0x26000 } else { 0x27000 };
            let (boot, data) = (0x8000, 0x6000);
            let slot = (flash - 0xC000 - data) / 2 / 0x1000 * 0x1000;
            let mut list = vec![
                ("Plain app (no SoftDevice)", vec![
                    p("app", "app", "", 0, flash - data),
                    p("storage", "data", "", flash - data, data),
                ]),
                ("MCUboot + 2 slot", vec![
                    p("mcuboot", "boot", "", 0, 0xC000),
                    p("slot0", "app", "", 0xC000, slot),
                    p("slot1", "app", "", 0xC000 + slot, slot),
                    p("storage", "data", "", flash - data, data),
                ]),
            ];
            if matches!(chip.key, "nrf52832" | "nrf52833" | "nrf52840") {
                list.push(("SoftDevice + app + bootloader", vec![
                    p("softdevice", "boot", "", 0, sd),
                    p("app", "app", "", sd, flash - sd - boot - data),
                    p("storage", "data", "", flash - boot - data, data),
                    p("bootloader", "boot", "", flash - boot, boot),
                ]));
            }
            list
        }
        Family::Stm32 => {
            let only = ("App only", vec![p("app", "app", "", base, flash)]);
            let page = chip.sectors()[0];
            if page == 16 * KB {
                vec![only, ("Bootloader + config + app", vec![
                    p("bootloader", "boot", "", base, 32 * KB),
                    p("config", "data", "", base + 32 * KB, 32 * KB),
                    p("app", "app", "", base + 64 * KB, flash - 64 * KB),
                ])]
            } else {
                let (boot, cfg) = (16 * KB, 2 * page);
                vec![only, ("Bootloader + app + config", vec![
                    p("bootloader", "boot", "", base, boot),
                    p("app", "app", "", base + boot, flash - boot - cfg),
                    p("config", "data", "", base + flash - cfg, cfg),
                ])]
            }
        }
        Family::Rp2 => vec![("boot2 + app + data", vec![
            p("boot2", "boot", "", base, 0x100),
            p("app", "app", "", base + 0x100, flash / 2 - 0x100),
            p("storage", "data", "", base + flash / 2, flash / 2),
        ])],
    }
}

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
                    errors.push(format!("{name}: offset must be 0x9000 or higher (the space before is for the bootloader and partition table)"));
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
                    errors.push(format!("{name}: start and end must sit on sector boundaries, or erasing will wipe the neighbouring region"));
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

/// The catalog in the shape the UI reads.
pub fn catalog() -> Value {
    let mut all = Map::new();
    for chip in CHIPS {
        let mut templates = Map::new();
        for (name, parts) in layout_templates(chip) {
            templates.insert(name.into(), json!(parts));
        }
        all.insert(chip.key.into(), json!({
            "label": chip.label, "family": chip.family_name(), "flash": chip.flash,
            "base": chip.base, "boot": chip.boot, "chip_id": chip.chip_id, "methods": chip.methods(), "templates": templates,
        }));
    }
    let mut methods = Map::new();
    for (key, label, exe, hint) in METHODS {
        methods.insert((*key).into(), json!({"label": label, "installed": find_tool(exe).is_some(), "hint": hint}));
    }
    json!({"chips": all, "methods": methods})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, address: &str, size: u64, chip_id: Option<u16>) -> Firmware {
        Firmware { name: name.into(), path: format!("/x/{name}"), address: address.into(), size, chip_id, ..Default::default() }
    }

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

    #[test]
    fn nrf54l_is_not_offered_to_nrfjprog() {
        assert!(!get("nrf54l15").unwrap().methods().contains(&"nrfjprog"));
        assert!(get("nrf52840").unwrap().methods().contains(&"nrfutil"));
    }

    #[cfg(unix)]
    #[test]
    fn skips_scripts_with_a_missing_interpreter() {
        let dir = std::env::temp_dir().join(format!("fwdeck-runnable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("tool");
        std::fs::write(&script, "#!/nowhere/python3\n").unwrap();
        assert!(!runnable(&script));
        std::fs::write(&script, "#!/bin/sh\n").unwrap();
        assert!(runnable(&script));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn esptool_command() {
        if find_tool("esptool").is_none() {
            return;
        }
        let cmds = build_commands("esp32c3", "esptool", "flash", "/dev/cu.x", &[file("app.bin", "0x10000", 1, None)], 460800).unwrap();
        assert_eq!(cmds[0][cmds[0].len() - 3..], ["-z", "0x10000", "/x/app.bin"]);
    }
}
