//! Firmware file inspection, crash decoding and memory size reports.

use crate::chips::{find_tool, Firmware};
use crate::util::{self, err, io, Result};
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;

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
        if crate::chips::CHIPS.iter().any(|c| c.chip_id == Some(id)) {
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

/// Find the toolchain program that matches the ELF architecture.
fn binutil(path: &Path, name: &str) -> Result<(&'static str, String)> {
    let head = util::read_head(path, 20)?;
    if !head.starts_with(b"\x7fELF") || head.len() < 20 {
        return err("Cần file .elf (nằm trong thư mục build)");
    }
    let machine = u16::from_le_bytes([head[18], head[19]]);
    let (arch, prefixes): (&str, &[&str]) = match machine {
        0x28 => ("ARM", &["arm-none-eabi-"]),
        0x5E => ("Xtensa", &["xtensa-esp32-elf-", "xtensa-esp32s3-elf-", "xtensa-esp-elf-"]),
        0xF3 => ("RISC-V", &["riscv32-esp-elf-"]),
        _ => return err(format!("Kiến trúc ELF chưa hỗ trợ: {machine:#x}")),
    };
    prefixes
        .iter()
        .find_map(|p| find_tool(&format!("{p}{name}")))
        .map(|tool| (arch, tool))
        .ok_or_else(|| format!("Không tìm thấy {}{name} cho {arch}", prefixes[0]))
}

fn captures(pattern: &str, text: &str) -> Vec<String> {
    Regex::new(pattern)
        .expect("valid pattern")
        .captures_iter(text)
        .map(|c| c.get(1).unwrap_or_else(|| c.get(0).unwrap()).as_str().to_string())
        .collect()
}

fn unique(items: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    items.into_iter().filter(|i| seen.insert(i.clone())).collect()
}

/// Pick code addresses out of a crash dump.
pub fn extract_addresses(text: &str) -> Vec<String> {
    let backtrace: Vec<String> = captures(r"Backtrace:(.*)", text)
        .iter()
        .flat_map(|line| captures(r"(0x[0-9a-fA-F]{8}):0x[0-9a-fA-F]{8}", line))
        .collect();
    if !backtrace.is_empty() {
        return backtrace;
    }
    let named = captures(r"(?i)\b(?:PC|LR|MEPC|RA)\b\s*[:=]?\s*(0x[0-9a-f]{8})", text);
    if !named.is_empty() {
        return unique(named);
    }
    unique(captures(r"0x(?:40|42|08|00)[0-9a-fA-F]{6}", text))
}

const CFSR_BITS: &[(u32, &str)] = &[
    (0, "IACCVIOL: nhảy vào vùng cấm thực thi (con trỏ hàm hỏng)"),
    (1, "DACCVIOL: truy cập dữ liệu vi phạm MPU"),
    (3, "MUNSTKERR: lỗi unstacking khi thoát ngắt"),
    (4, "MSTKERR: lỗi stacking khi vào ngắt (thường do tràn stack)"),
    (7, "MMARVALID: địa chỉ lỗi nằm trong MMFAR"),
    (8, "IBUSERR: lỗi bus khi nạp lệnh"),
    (9, "PRECISERR: lỗi bus chính xác, xem địa chỉ trong BFAR"),
    (10, "IMPRECISERR: lỗi bus trễ (ghi vào địa chỉ sai, PC không chính xác)"),
    (11, "UNSTKERR: lỗi bus khi unstacking"),
    (12, "STKERR: lỗi bus khi stacking (kiểm tra tràn stack)"),
    (15, "BFARVALID: BFAR hợp lệ"),
    (16, "UNDEFINSTR: lệnh không xác định (flash hỏng hoặc nhảy sai)"),
    (17, "INVSTATE: sai trạng thái Thumb (con trỏ hàm thiếu bit 0)"),
    (18, "INVPC: EXC_RETURN không hợp lệ (stack bị ghi đè)"),
    (19, "NOCP: dùng FPU khi chưa bật"),
    (24, "UNALIGNED: truy cập không căn lề"),
    (25, "DIVBYZERO: chia cho 0"),
];

pub fn decode_crash(text: &str, elf: Option<&Path>) -> Result<String> {
    let mut report: Vec<String> = Vec::new();
    if let Some(raw) = captures(r"(?i)CFSR\s*[:=]?\s*(0x[0-9a-f]+)", text).first() {
        report.push(format!("CFSR {raw}:"));
        let value = u32::from_str_radix(&raw[2..], 16).unwrap_or(0);
        let flags: Vec<String> = CFSR_BITS.iter().filter(|(b, _)| value >> b & 1 == 1).map(|(_, t)| format!("  {t}")).collect();
        if flags.is_empty() {
            report.push("  không có cờ lỗi".into());
        }
        report.extend(flags);
    }
    let mut addresses = extract_addresses(text);
    addresses.truncate(64);
    if !addresses.is_empty() {
        match elf {
            None => {
                report.push(format!("Tìm thấy địa chỉ: {}", addresses.join(" ")));
                report.push("Thêm file .elf để đổi sang tên hàm và số dòng.".into());
            }
            Some(path) => {
                let (arch, tool) = binutil(path, "addr2line")?;
                let out = io(crate::util::command(&tool).args(["-pfiaC", "-e"]).arg(path).args(&addresses).output())?;
                let bytes = if out.stdout.is_empty() { out.stderr } else { out.stdout };
                report.push(format!("Backtrace ({arch}):"));
                report.push(String::from_utf8_lossy(&bytes).trim().to_string());
            }
        }
    }
    if report.is_empty() {
        report.push("Không thấy backtrace, PC/LR hay CFSR trong đoạn log này.".into());
    }
    Ok(report.join("\n"))
}

/// Returns (flash bytes, ram bytes, section table).
pub fn size_report(path: &Path) -> Result<(u64, u64, String)> {
    let (_, tool) = binutil(path, "size")?;
    let out = io(crate::util::command(&tool).arg("-B").arg(path).output())?;
    if !out.status.success() {
        return err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let numbers: Vec<u64> = text.lines().nth(1).unwrap_or("").split_whitespace().take(3).filter_map(|v| v.parse().ok()).collect();
    let [code, data, bss] = numbers[..] else {
        return err("Không đọc được kết quả của lệnh size");
    };
    let detail = io(crate::util::command(&tool).arg("-A").arg(path).output())?;
    Ok((code + data, data + bss, String::from_utf8_lossy(&detail.stdout).into_owned()))
}

pub fn size_json(path: &Path) -> Result<Value> {
    let (flash, ram, sections) = size_report(path)?;
    Ok(json!({"flash": flash, "ram": ram, "sections": sections}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backtrace_takes_pc_not_stack() {
        let text = "Backtrace: 0x400d1a2c:0x3ffb4f10 0x400d1b77:0x3ffb4f30";
        assert_eq!(extract_addresses(text), ["0x400d1a2c", "0x400d1b77"]);
    }

    #[test]
    fn cfsr() {
        assert!(decode_crash("CFSR=0x02000000", None).unwrap().contains("DIVBYZERO"));
    }
}
