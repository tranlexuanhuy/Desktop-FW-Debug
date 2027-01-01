//! Crash decoding: fault registers and backtrace addresses to source lines.

use super::tools::binutil;
use crate::util::{io, Result};
use regex::Regex;
use std::path::Path;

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
    (0, "IACCVIOL: jump into a no-execute region (corrupt function pointer)"),
    (1, "DACCVIOL: data access violated the MPU"),
    (3, "MUNSTKERR: unstacking error on exception return"),
    (4, "MSTKERR: stacking error on exception entry (often a stack overflow)"),
    (7, "MMARVALID: the fault address is in MMFAR"),
    (8, "IBUSERR: bus error on instruction fetch"),
    (9, "PRECISERR: precise bus error, see the address in BFAR"),
    (10, "IMPRECISERR: imprecise bus error (write to a bad address, PC is not exact)"),
    (11, "UNSTKERR: bus error on unstacking"),
    (12, "STKERR: bus error on stacking (check for stack overflow)"),
    (15, "BFARVALID: BFAR is valid"),
    (16, "UNDEFINSTR: undefined instruction (corrupt flash or a bad jump)"),
    (17, "INVSTATE: invalid Thumb state (function pointer missing bit 0)"),
    (18, "INVPC: invalid EXC_RETURN (stack was overwritten)"),
    (19, "NOCP: FPU used while not enabled"),
    (24, "UNALIGNED: unaligned access"),
    (25, "DIVBYZERO: divide by zero"),
];

pub fn decode_crash(text: &str, elf: Option<&Path>) -> Result<String> {
    let mut report: Vec<String> = Vec::new();
    if let Some(raw) = captures(r"(?i)CFSR\s*[:=]?\s*(0x[0-9a-f]+)", text).first() {
        report.push(format!("CFSR {raw}:"));
        let value = u32::from_str_radix(&raw[2..], 16).unwrap_or(0);
        let flags: Vec<String> = CFSR_BITS.iter().filter(|(b, _)| value >> b & 1 == 1).map(|(_, t)| format!("  {t}")).collect();
        if flags.is_empty() {
            report.push("  no fault flags set".into());
        }
        report.extend(flags);
    }
    let mut addresses = extract_addresses(text);
    addresses.truncate(64);
    if !addresses.is_empty() {
        match elf {
            None => {
                report.push(format!("Addresses found: {}", addresses.join(" ")));
                report.push("Add an .elf file to turn them into function names and line numbers.".into());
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
        report.push("No backtrace, PC/LR or CFSR found in this log.".into());
    }
    Ok(report.join("\n"))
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
