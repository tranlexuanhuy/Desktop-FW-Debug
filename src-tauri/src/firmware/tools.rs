//! External programs: flashers and toolchain binaries, and where they are installed.

use crate::util::{self, err, Result};
use std::path::Path;

const OPENOCD_HINT: &str =
    if cfg!(windows) { "Download xPack OpenOCD and add its bin folder to PATH" } else { "brew install open-ocd" };

const STLINK_HINT: &str =
    if cfg!(windows) { "Download stlink from github.com/stlink-org and add it to PATH" } else { "brew install stlink" };

const DFU_UTIL_HINT: &str =
    if cfg!(windows) { "Download dfu-util from dfu-util.sourceforge.net and add it to PATH" } else { "brew install dfu-util" };

const PICOTOOL_HINT: &str =
    if cfg!(windows) { "Download picotool from github.com/raspberrypi and add it to PATH" } else { "brew install picotool" };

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

/// Find the toolchain program that matches the ELF architecture.
pub(super) fn binutil(path: &Path, name: &str) -> Result<(&'static str, String)> {
    let head = util::read_head(path, 20)?;
    if !head.starts_with(b"\x7fELF") || head.len() < 20 {
        return err("An .elf file is required (it is in the build folder)");
    }
    let machine = u16::from_le_bytes([head[18], head[19]]);
    let (arch, prefixes): (&str, &[&str]) = match machine {
        0x28 => ("ARM", &["arm-none-eabi-"]),
        0x5E => ("Xtensa", &["xtensa-esp32-elf-", "xtensa-esp32s3-elf-", "xtensa-esp-elf-"]),
        0xF3 => ("RISC-V", &["riscv32-esp-elf-"]),
        _ => return err(format!("Unsupported ELF architecture: {machine:#x}")),
    };
    prefixes
        .iter()
        .find_map(|p| find_tool(&format!("{p}{name}")))
        .map(|tool| (arch, tool))
        .ok_or_else(|| format!("Could not find {}{name} for {arch}", prefixes[0]))
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
