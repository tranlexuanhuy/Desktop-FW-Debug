//! Detect firmware projects, their build commands and their build outputs.

use super::chip::{self, Family};
use super::tools::find_tool;
use crate::util::{self, err, quote, read_text, Result, CD};
use regex::Regex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Project {
    pub dir: String,
    pub name: String,
    pub kind: String,
    pub envs: Vec<String>,
    pub env: Option<String>,
    pub chip: Option<String>,
    pub framework: String,
    pub build: String,
    pub clean: String,
    /// (path, flash address or empty)
    pub files: Vec<(PathBuf, String)>,
    pub elf: Option<PathBuf>,
}

/// Map a board / MCU name to a chip key. Returns None rather than guessing.
pub fn guess_chip(text: &str) -> Option<String> {
    let name: String = text.to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    for variant in ["s3", "s2", "c2", "c3", "c5", "c61", "c6", "h2", "p4"] {
        if name.contains(&format!("esp32{variant}")) || (name.starts_with("esp32") && name.contains(variant)) {
            return Some(format!("esp32{variant}"));
        }
    }
    for key in [
        "esp8266", "nrf51822", "nrf52805", "nrf52810", "nrf52811", "nrf52820", "nrf52832", "nrf52833", "nrf52840", "nrf5340",
        "nrf54l05", "nrf54l10", "nrf54l15", "nrf9151", "nrf9160", "nrf9161", "rp2040", "esp32",
    ] {
        if name.contains(key) {
            return Some(key.into());
        }
    }
    chip::CHIPS.iter().find(|c| c.family == Family::Stm32 && name.contains(&c.key[5..9])).map(|c| c.key.into())
}

type Options = HashMap<String, String>;

/// The environments of a platformio.ini, each merged with the shared [env].
fn platformio_envs(text: &str) -> Vec<(String, Options)> {
    let mut common = Options::new();
    let mut envs: Vec<(String, Options)> = Vec::new();
    let mut section = String::new();
    let comment = Regex::new(r"(^|\s)[;#].*$").expect("valid pattern");
    for raw in text.lines() {
        let line = comment.replace(raw, "");
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            section = trimmed[1..trimmed.len() - 1].to_string();
            if let Some(name) = section.strip_prefix("env:") {
                envs.push((name.to_string(), Options::new()));
            }
        } else if !raw.starts_with([' ', '\t']) {
            if let Some((key, value)) = trimmed.split_once('=') {
                let (key, value) = (key.trim().to_string(), value.trim().to_string());
                if section == "env" {
                    common.insert(key, value);
                } else if section.starts_with("env:") {
                    if let Some((_, options)) = envs.last_mut() {
                        options.insert(key, value);
                    }
                }
            }
        }
    }
    for (_, options) in &mut envs {
        for (key, value) in &common {
            options.entry(key.clone()).or_insert_with(|| value.clone());
        }
    }
    envs
}

fn env_chip(options: &Options) -> Option<String> {
    let board = options.get("board").map(String::as_str).unwrap_or("");
    let platform = options.get("platform").map(String::as_str).unwrap_or("");
    if let Some(chip) = guess_chip(board) {
        Some(chip)
    } else if platform.contains("espressif8266") {
        Some("esp8266".into())
    } else if platform.contains("espressif32") {
        // Most boards without a variant in their name are the classic ESP32.
        Some("esp32".into())
    } else if board == "nrf52_dk" {
        Some("nrf52832".into())
    } else {
        None
    }
}

fn first_capture(pattern: &str, text: &str) -> Option<String> {
    Regex::new(pattern).expect("valid pattern").captures(text).map(|c| c[1].to_string())
}

fn ioc_text(root: &Path) -> String {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "ioc"))
        .map(|e| read_text(e.path()))
        .collect()
}

pub fn detect(directory: &str, env: Option<&str>) -> Result<Project> {
    let expanded = util::expand_home(directory.trim());
    let root = PathBuf::from(&expanded);
    if directory.trim().is_empty() || !root.is_dir() {
        return err(format!("Folder not found: {}", if directory.is_empty() { "(empty)" } else { directory }));
    }
    let root = util::io(root.canonicalize())?;
    let dir = root.to_string_lossy().into_owned();
    let q = quote(&dir);
    let mut info = Project {
        name: root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        dir,
        ..Default::default()
    };
    let cmake = read_text(root.join("CMakeLists.txt"));
    let ioc = ioc_text(&root);
    let has_make = root.join("Makefile").is_file();

    if root.join("platformio.ini").is_file() {
        let envs = platformio_envs(&read_text(root.join("platformio.ini")));
        let Some(first) = envs.first() else {
            return err("platformio.ini has no [env:...] section");
        };
        let (chosen, options) = envs.iter().find(|(n, _)| Some(n.as_str()) == env).unwrap_or(first);
        let pio = quote(&find_tool("pio").unwrap_or_else(|| "pio".into()));
        info.build = format!("{CD} {q} && {pio} run -e {}", quote(chosen));
        info.clean = format!("{} -t clean", info.build);
        info.kind = "PlatformIO".into();
        info.chip = env_chip(options);
        info.framework = options.get("framework").cloned().unwrap_or_default();
        info.env = Some(chosen.clone());
        info.envs = envs.iter().map(|(n, _)| n.clone()).collect();
    } else if cmake.contains("tools/cmake/project.cmake") {
        let setup = if cfg!(windows) {
            format!("{CD} {q} && (where idf.py >nul 2>nul || call \"%USERPROFILE%\\esp\\esp-idf\\export.bat\")")
        } else {
            format!("{CD} {q} && {{ command -v idf.py >/dev/null || . \"$HOME/esp/esp-idf/export.sh\"; }}")
        };
        info.kind = "ESP-IDF".into();
        info.chip =
            first_capture(r#"CONFIG_IDF_TARGET="(\w+)""#, &read_text(root.join("sdkconfig"))).and_then(|t| guess_chip(&t));
        info.build = format!("{setup} && idf.py build");
        info.clean = format!("{setup} && idf.py fullclean");
    } else if cmake.contains("find_package(Zephyr") {
        let config: String = util::find_files(&root.join("build"), ".config", 3).iter().map(read_text).collect();
        let west = quote(&find_tool("west").unwrap_or_else(|| "west".into()));
        info.kind = "Zephyr / NCS".into();
        info.chip = first_capture(r#"CONFIG_SOC="([^"]+)""#, &config).and_then(|s| guess_chip(&s));
        info.build = format!("{CD} {q} && {west} build");
        info.clean = format!("{CD} {q} && {west} build -t clean");
    } else if has_make || !ioc.is_empty() {
        info.kind = if ioc.is_empty() { "Makefile" } else { "STM32CubeMX" }.into();
        info.chip = first_capture(r"Mcu\.(?:CPN|UserName|Name)=(\S+)", &ioc).and_then(|m| guess_chip(&m));
        if has_make {
            info.build = format!("{CD} {q} && make -j8");
            info.clean = format!("{CD} {q} && make clean");
        }
    } else {
        return err("Project not recognised. Supported: PlatformIO, ESP-IDF, Zephyr, Makefile, CubeMX.");
    }

    find_artifacts(&mut info, &root);
    Ok(info)
}

/// Read a compiled ESP partition table. Returns (app offset, otadata offset).
fn partition_offsets(path: &Path) -> (u32, Option<u32>) {
    let data = util::read_head(path, 0xC00).unwrap_or_default();
    let (mut app, mut otadata) = (None::<u32>, None);
    for entry in data.chunks_exact(32) {
        if entry[0..2] != [0xAA, 0x50] {
            break;
        }
        let offset = u32::from_le_bytes([entry[4], entry[5], entry[6], entry[7]]);
        if entry[2] == 0 {
            app = Some(app.map_or(offset, |a| a.min(offset)));
        } else if entry[2] == 1 && entry[3] == 0 {
            otadata = Some(offset);
        }
    }
    (app.unwrap_or(0x10000), otadata)
}

fn existing(path: PathBuf) -> Option<PathBuf> {
    path.is_file().then_some(path)
}

fn newest(files: Vec<PathBuf>) -> Option<PathBuf> {
    files.into_iter().max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
}

fn find_artifacts(info: &mut Project, root: &Path) {
    let chip = info.chip.as_deref().and_then(|k| chip::get(k).ok());
    let family = chip.map(|c| c.family);
    let stem: PathBuf;

    if info.kind == "ESP-IDF" {
        let build = root.join("build");
        let Ok(args) = serde_json::from_str::<serde_json::Value>(&read_text(build.join("flasher_args.json"))) else {
            return;
        };
        let Some(entries) = args["flash_files"].as_object() else { return };
        let mut files: Vec<(u64, PathBuf, String)> = entries
            .iter()
            .filter_map(|(address, rel)| {
                let path = existing(build.join(rel.as_str()?))?;
                Some((super::image::parse_address(address).ok()?, path, address.clone()))
            })
            .collect();
        files.sort_by_key(|f| f.0);
        info.files = files.into_iter().map(|(_, p, a)| (p, a)).collect();
        if info.chip.is_none() {
            info.chip = guess_chip(args["extra_esptool_args"]["chip"].as_str().unwrap_or(""));
        }
        let app = args["app"]["file"].as_str().and_then(|f| existing(build.join(f).with_extension("elf")));
        info.elf = app.or_else(|| {
            newest(
                std::fs::read_dir(&build)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x == "elf"))
                    .collect(),
            )
        });
        return;
    }

    if info.kind == "PlatformIO" {
        let build = root.join(".pio").join("build").join(info.env.as_deref().unwrap_or(""));
        info.elf = existing(build.join("firmware.elf"));
        if let Some(chip) = chip.filter(|c| c.family == Family::Esp) {
            let Some(app) = existing(build.join("firmware.bin")) else { return };
            if chip.key == "esp8266" {
                info.files = vec![(app, "0x0".into())];
                return;
            }
            let table = existing(build.join("partitions.bin"));
            let (app_offset, otadata) = table.as_deref().map(partition_offsets).unwrap_or((0x10000, None));
            if let Some(boot) = existing(build.join("bootloader.bin")) {
                info.files.push((boot, format!("{:#x}", chip.boot)));
            }
            if let Some(table) = table {
                info.files.push((table, "0x8000".into()));
            }
            if let Some(offset) = otadata.filter(|_| info.framework.contains("arduino")) {
                let boot_app0 = PathBuf::from(util::home())
                    .join(".platformio/packages/framework-arduinoespressif32/tools/partitions/boot_app0.bin");
                if let Some(path) = existing(boot_app0) {
                    info.files.push((path, format!("{offset:#x}")));
                }
            }
            info.files.push((app, format!("{app_offset:#x}")));
            return;
        }
        stem = build.join("firmware");
    } else if info.kind.starts_with("Zephyr") {
        let found = util::find_files(&root.join("build"), "zephyr.elf", 3);
        let Some(elf) = newest(found) else { return };
        info.elf = Some(elf.clone());
        if let Some(merged) = existing(root.join("build/merged.hex")) {
            info.files = vec![(merged, String::new())];
            return;
        }
        stem = elf.with_extension("");
    } else {
        let found: Vec<PathBuf> = ["build", "Debug", "Release"]
            .iter()
            .flat_map(|d| std::fs::read_dir(root.join(d)).into_iter().flatten().flatten())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "elf"))
            .collect();
        let Some(elf) = newest(found) else { return };
        info.elf = Some(elf.clone());
        stem = elf.with_extension("");
    }

    // HEX and ELF carry their own addresses, so prefer them over a raw BIN.
    let preferred = if family == Some(Family::Rp2) { ["uf2", "elf"] } else { ["hex", "elf"] };
    if let Some(output) = preferred.iter().find_map(|ext| existing(stem.with_extension(ext))) {
        info.files = vec![(output, String::new())];
    }
    if info.elf.is_none() {
        info.elf = existing(stem.with_extension("elf"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::TempDir;

    fn addresses(p: &Project) -> Vec<&str> {
        p.files.iter().map(|f| f.1.as_str()).collect()
    }

    #[test]
    fn platformio_esp32s3_reads_offsets_from_partition_table() {
        let t = TempDir::new();
        t.write("platformio.ini", b"[env]\nplatform = espressif32 ; shared\n\n[env:s3]\nboard = esp32-s3-devkitc-1\n");
        let mut entry = vec![0xAA, 0x50, 0, 0x10];
        entry.extend(0x20000u32.to_le_bytes());
        entry.resize(32, 0);
        t.write(".pio/build/s3/partitions.bin", &entry);
        t.write(".pio/build/s3/bootloader.bin", b"x");
        t.write(".pio/build/s3/firmware.bin", b"x");
        let info = detect(t.0.to_str().unwrap(), None).unwrap();
        assert_eq!(info.chip.as_deref(), Some("esp32s3"));
        assert_eq!(addresses(&info), ["0x0", "0x8000", "0x20000"]);
    }

    #[test]
    fn esp_idf_uses_flasher_args() {
        let t = TempDir::new();
        t.write("CMakeLists.txt", b"include($ENV{IDF_PATH}/tools/cmake/project.cmake)");
        t.write("sdkconfig", b"CONFIG_IDF_TARGET=\"esp32c3\"\n");
        t.write("build/app.bin", b"x");
        t.write("build/flasher_args.json", br#"{"flash_files":{"0x10000":"app.bin"}}"#);
        let info = detect(t.0.to_str().unwrap(), None).unwrap();
        assert_eq!((info.kind.as_str(), info.chip.as_deref()), ("ESP-IDF", Some("esp32c3")));
        assert_eq!(addresses(&info), ["0x10000"]);
    }

    #[test]
    fn platformio_stm32_prefers_elf_over_bin() {
        let t = TempDir::new();
        t.write("platformio.ini", b"[env:bp]\nplatform = ststm32\nboard = blackpill_f411ce\n");
        t.write(".pio/build/bp/firmware.elf", b"x");
        t.write(".pio/build/bp/firmware.bin", b"x");
        let info = detect(t.0.to_str().unwrap(), None).unwrap();
        assert_eq!(info.chip.as_deref(), Some("stm32f411ce"));
        assert!(info.files[0].0.ends_with("firmware.elf"));
    }

    #[test]
    fn unknown_board_and_folder() {
        assert_eq!(guess_chip("nucleo_h743zi"), None);
        let t = TempDir::new();
        assert!(detect(t.0.to_str().unwrap(), None).is_err());
    }
}
