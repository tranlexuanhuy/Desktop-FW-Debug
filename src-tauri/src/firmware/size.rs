//! Flash/RAM usage of an ELF file, and its history so changes are visible.

use super::tools::binutil;
use crate::util::{err, io, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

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
        return err("Could not read the output of the size command");
    };
    let detail = io(crate::util::command(&tool).arg("-A").arg(path).output())?;
    Ok((code + data, data + bss, String::from_utf8_lossy(&detail.stdout).into_owned()))
}

pub fn size_json(path: &Path) -> Result<Value> {
    let (flash, ram, sections) = size_report(path)?;
    Ok(json!({"flash": flash, "ram": ram, "sections": sections}))
}

const KEEP: usize = 30;

static LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Serialize, Deserialize)]
pub struct Build {
    pub time: f64,
    pub hash: String,
    pub flash: u64,
    pub ram: u64,
}

pub fn file_hash(path: &Path) -> Result<String> {
    let mut hasher = Sha256::new();
    io(std::io::copy(&mut io(std::fs::File::open(path))?, &mut hasher))?;
    Ok(hasher.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect())
}

/// Add this build if it differs from the last one. Returns the history.
pub fn record(store: &Path, project: &str, elf: &Path, measure: impl Fn(&Path) -> Result<(u64, u64)>) -> Result<Vec<Build>> {
    let _guard = LOCK.lock().unwrap();
    let mut data: BTreeMap<String, Vec<Build>> =
        std::fs::read(store).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let history = data.entry(project.to_string()).or_default();
    let hash = file_hash(elf)?;
    if history.last().is_none_or(|b| b.hash != hash) {
        let (flash, ram) = measure(elf)?;
        let modified = elf.metadata().and_then(|m| m.modified()).ok();
        let time = modified
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs_f64())
            .unwrap_or_else(crate::util::now);
        history.push(Build { time, hash, flash, ram });
        let extra = history.len().saturating_sub(KEEP);
        history.drain(..extra);
        let result = history.clone();
        io(std::fs::write(store, serde_json::to_vec(&data).map_err(|e| e.to_string())?))?;
        return Ok(result);
    }
    Ok(history.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::TempDir;

    #[test]
    fn same_build_is_recorded_once() {
        let t = TempDir::new();
        let elf = t.write("a.elf", b"one");
        let store = t.0.join("s.json");
        let measure = |_: &Path| Ok((100, 10));
        record(&store, "/p", &elf, measure).unwrap();
        assert_eq!(record(&store, "/p", &elf, measure).unwrap().len(), 1);
        t.write("a.elf", b"two");
        assert_eq!(record(&store, "/p", &elf, measure).unwrap().len(), 2);
    }
}
