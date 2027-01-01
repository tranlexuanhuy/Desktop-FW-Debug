//! Tool check: which programs are installed, and how to get the missing ones.

use crate::firmware::chip::CHIPS;
use crate::firmware::tools::{find_tool, METHODS};
use serde_json::{json, Value};
use std::io::Read;
use std::process::Stdio;
use std::time::{Duration, Instant};

/// Tools every beginner needs besides the flashers: (key, label, executable, install hint, used for).
const BASICS: &[(&str, &str, &str, &str, &str)] = &[
    (
        "python3",
        "Python 3",
        if cfg!(windows) { "python" } else { "python3" },
        if cfg!(windows) {
            "Download Python from python.org and tick 'Add to PATH' during install"
        } else {
            "brew install python"
        },
        "Needed to install esptool, pyocd and PlatformIO",
    ),
    ("pio", "PlatformIO", "pio", "pip install platformio", "Builds the starter projects and PlatformIO projects"),
    (
        "git",
        "Git",
        "git",
        if cfg!(windows) { "Download Git from git-scm.com" } else { "xcode-select --install" },
        "Downloads source code and examples",
    ),
];

/// Run `exe args` and return the first output line, giving up after `limit`.
fn first_line(exe: &str, args: &[&str], limit: Duration) -> Option<String> {
    let mut child =
        crate::util::command(exe).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    if out.trim().is_empty() {
        child.stderr.take()?.read_to_string(&mut out).ok()?;
    }
    out.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string)
}

fn families_for(key: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for chip in CHIPS {
        if chip.methods().contains(&key) {
            let name = chip.family.label();
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

pub fn doctor() -> Value {
    let mut tools = Vec::new();
    for (key, label, exe, hint, used) in BASICS {
        tools.push(tool_row(key, label, exe, hint, json!([used]), "basic"));
    }
    for (key, label, exe, hint) in METHODS {
        tools.push(tool_row(key, label, exe, hint, json!(families_for(key)), "flasher"));
    }
    let ready: Vec<Value> = CHIPS
        .iter()
        .filter(|chip| chip.methods().iter().any(|m| METHODS.iter().any(|(k, _, exe, _)| k == m && find_tool(exe).is_some())))
        .map(|chip| json!(chip.key))
        .collect();
    json!({"tools": tools, "ready_chips": ready})
}

fn tool_row(key: &str, label: &str, exe: &str, hint: &str, needed_for: Value, group: &str) -> Value {
    let path = find_tool(exe);
    let version = path.as_deref().and_then(|p| first_line(p, &["--version"], Duration::from_secs(3)));
    json!({
        "id": key, "name": label, "group": group, "found": path.is_some(),
        "path": path, "version": version, "needed_for": needed_for, "install": hint,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doctor_lists_every_flasher() {
        let out = doctor();
        let tools = out["tools"].as_array().unwrap();
        assert!(tools.len() >= METHODS.len());
        assert!(tools.iter().any(|t| t["id"] == "esptool"));
    }
}
