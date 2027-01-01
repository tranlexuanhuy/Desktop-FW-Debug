//! Over-the-air update commands: ArduinoOTA, HTTP upload, and MCUboot SMP.

use super::tools::find_tool;
use crate::util::{self, err, io, Result};
use regex::Regex;
use serde_json::{json, Value};
use std::io::Read;
use std::process::Stdio;

pub fn find_espota() -> Option<String> {
    let home = util::home();
    [
        format!("{home}/.platformio/packages/framework-arduinoespressif*/tools/espota.py"),
        format!("{home}/Library/Arduino15/packages/esp32/hardware/esp32/*/tools/espota.py"),
        format!("{home}/AppData/Local/Arduino15/packages/esp32/hardware/esp32/*/tools/espota.py"),
    ]
    .iter()
    .find_map(|p| util::glob(p).pop())
    .map(|p| p.to_string_lossy().into_owned())
}

pub fn info() -> Value {
    let smp = find_tool("smpmgr").is_some();
    json!({
        "methods": {
            "arduino": "WiFi: ArduinoOTA (ESP32 / ESP8266)",
            "http": "WiFi: HTTP upload (the /update page on the device)",
            "ble": "BLE: MCUboot SMP (nRF / Zephyr)",
            "udp": "WiFi/Ethernet: MCUboot SMP over UDP",
        },
        "available": {
            "arduino": {"installed": find_espota().is_some(), "hint": "Install Arduino-ESP32 through PlatformIO or the Arduino IDE"},
            "http": {"installed": find_tool("curl").is_some(), "hint": "curl is required"},
            "ble": {"installed": smp, "hint": "pipx install smpmgr"},
            "udp": {"installed": smp, "hint": "pipx install smpmgr"},
        }
    })
}

fn target(value: &str, label: &str) -> Result<String> {
    let value = value.trim();
    let allowed = Regex::new(r"^[\w.:\- ]+$").expect("valid pattern");
    if value.starts_with('-') || !allowed.is_match(value) {
        return err(format!("Enter a valid {label}"));
    }
    Ok(value.to_string())
}

pub struct Request<'a> {
    pub method: &'a str,
    pub action: &'a str,
    pub target: &'a str,
    pub path: Option<&'a str>,
    pub password: &'a str,
    pub field: &'a str,
    pub port: u16,
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Return the argv for one OTA operation.
pub fn build_command(r: &Request) -> Result<Vec<String>> {
    if !["arduino", "http", "ble", "udp"].contains(&r.method) {
        return err("Choose an OTA method");
    }
    let path = match (r.action, r.path) {
        ("upload", None) => return err("Choose a firmware file"),
        (_, path) => path.unwrap_or(""),
    };
    match r.method {
        "arduino" => {
            let espota = find_espota().ok_or("espota.py not found")?;
            if r.action != "upload" {
                return err("ArduinoOTA only supports upload");
            }
            // On Windows "python3" is usually the Microsoft Store stub.
            let name = if cfg!(windows) { "python" } else { "python3" };
            let python = find_tool(name).unwrap_or_else(|| name.into());
            let ip = target(r.target, "IP address")?;
            let mut cmd = strings(&[&python, &espota, "-i", &ip, "-p", &r.port.to_string(), "-f", path, "-r"]);
            if !r.password.is_empty() {
                cmd.extend(strings(&["-a", r.password]));
            }
            Ok(cmd)
        }
        "http" => {
            let url = r.target.trim();
            if !Regex::new(r"^https?://\S+$").expect("valid pattern").is_match(url) {
                return err("Enter a URL such as http://192.168.1.42/update");
            }
            if r.action != "upload" {
                return err("HTTP only supports upload");
            }
            if r.field.is_empty() || !r.field.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return err("The field name may only contain letters and digits");
            }
            if path.contains('"') {
                return err("The file path must not contain double quotes");
            }
            let curl = find_tool("curl").unwrap_or_else(|| "curl".into());
            let mut cmd = strings(&[&curl, "--fail", "--show-error", "--progress-bar", "--connect-timeout", "10"]);
            if !r.password.is_empty() {
                cmd.extend(strings(&["-u", r.password]));
            }
            cmd.extend(strings(&["-F", &format!("{}=@\"{path}\"", r.field), url]));
            Ok(cmd)
        }
        _ => {
            let smpmgr = find_tool("smpmgr").ok_or("smpmgr is not installed. Run: pipx install smpmgr")?;
            let (flag, label) = if r.method == "ble" { ("--ble", "BLE name or address") } else { ("--ip", "IP address") };
            let mut cmd = strings(&[&smpmgr, flag, &target(r.target, label)?, "--timeout", "10"]);
            cmd.extend(match r.action {
                // No --confirm: MCUboot reverts if the new image does not boot well.
                "upload" => strings(&["upgrade", path]),
                "state" => strings(&["image", "state-read"]),
                "confirm" => strings(&["image", "state-write", "--confirm"]),
                _ => return err("Invalid action"),
            });
            Ok(cmd)
        }
    }
}

/// Device names from `dns-sd -B` output.
pub fn parse_browse(output: &str) -> Vec<String> {
    let line = Regex::new(r"^\S+\s+Add\s+\S+\s+\S+\s+\S+\s+\S+\s+(.+)$").expect("valid pattern");
    let mut names: Vec<String> = output.lines().filter_map(|l| line.captures(l).map(|c| c[1].trim().to_string())).collect();
    names.sort();
    names.dedup();
    names
}

/// Find ArduinoOTA devices announced on the local network.
pub fn discover() -> Result<Vec<String>> {
    let tool =
        find_tool("dns-sd").ok_or("Discovery needs dns-sd (built into macOS; Windows needs Bonjour). Enter the IP instead.")?;
    // dns-sd never exits by itself, so collect output for a moment and stop it.
    let mut child = io(util::command(&tool)
        .args(["-B", "_arduino._tcp", "local"])
        .env("NSUnbufferedIO", "YES")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn())?;
    let mut stdout = child.stdout.take().ok_or("Could not read from dns-sd")?;
    let reader = std::thread::spawn(move || {
        let mut out = String::new();
        let _ = stdout.read_to_string(&mut out);
        out
    });
    std::thread::sleep(std::time::Duration::from_secs(3));
    let _ = child.kill();
    let _ = child.wait();
    let out = reader.join().unwrap_or_default();
    Ok(parse_browse(&out).into_iter().map(|n| format!("{n}.local")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request<'a>(method: &'a str, target: &'a str) -> Request<'a> {
        Request { method, action: "upload", target, path: Some("/x/a.bin"), password: "", field: "firmware", port: 3232 }
    }

    #[test]
    fn http_command() {
        let cmd = build_command(&request("http", "http://10.0.0.2/update")).unwrap();
        assert_eq!(cmd[cmd.len() - 2..], ["firmware=@\"/x/a.bin\"", "http://10.0.0.2/update"]);
    }

    #[test]
    fn target_cannot_be_an_option() {
        assert!(build_command(&request("arduino", "--help")).is_err());
    }

    #[test]
    fn dns_sd_output() {
        let text = "Timestamp     A/R    Flags  if Domain               Service Type         Instance Name\n\
                    12:00:00.000  Add        2  14 local.               _arduino._tcp.       esp32-a1b2\n";
        assert_eq!(parse_browse(text), ["esp32-a1b2"]);
    }
}
