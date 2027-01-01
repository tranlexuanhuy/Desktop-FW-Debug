//! Production flashing: flash every board that gets plugged in and log it.

use super::chip::{self, Family};
use super::flash::build_commands;
use super::image::{check_files, Firmware};
use super::size::file_hash;
use super::tools::find_tool;
use crate::util::{err, io, now, Result};
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// USB vendors used by ESP boards. Other devices are never flashed automatically.
const ESP_VIDS: [u16; 4] = [0x303A, 0x10C4, 0x1A86, 0x0403];
const FIELDS: &str = "time,device_id,port,chip,firmware,sha256,result,seconds";
const UI_TIMEOUT: f64 = 15.0; // disarm when the page stops polling
const GONE_AFTER: Duration = Duration::from_secs(3); // native USB drops for a moment on reset

/// What the batch needs from the outside world.
pub trait Bench: Send + Sync {
    /// (device, USB vendor id) of every serial port.
    fn ports(&self) -> Vec<(String, u16)>;
    fn release(&self, port: &str);
    fn log(&self, text: &str, kind: &str);
    fn run(&self, argv: &[String]) -> (bool, String);
}

#[derive(Clone)]
struct Config {
    chip: String,
    method: String,
    files: Vec<Firmware>,
    baud: u64,
    firmware: String,
    sha256: String,
}

impl Config {
    /// ESP boards announce themselves over USB; debuggers need a button press.
    fn auto(&self) -> bool {
        self.method == "esptool"
    }
}

#[derive(Clone, Serialize)]
pub struct Row {
    pub time: String,
    pub device_id: String,
    pub port: String,
    pub chip: String,
    pub firmware: String,
    pub sha256: String,
    pub result: String,
    pub seconds: f64,
}

#[derive(Default)]
struct State {
    armed: bool,
    /// Changes on every start so an old watcher thread exits.
    run_id: u64,
    config: Option<Config>,
    rows: Vec<Row>,
    busy: String,
    last_poll: f64,
    manual: bool,
}

pub struct Batch {
    folder: PathBuf,
    bench: Box<dyn Bench>,
    state: Mutex<State>,
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Command that prints the unique ID of the connected chip, if we know one.
fn id_command(chip_key: &str, method: &str, port: &str) -> Option<Vec<String>> {
    let chip = chip::get(chip_key).ok()?;
    match method {
        "esptool" => Some(strings(&[&find_tool("esptool")?, "--chip", chip.key, "--port", port, "read_mac"])),
        "nrfjprog" if chip.nrf_family == "NRF52" => {
            Some(strings(&[&find_tool("nrfjprog")?, "-f", "NRF52", "--memrd", "0x10000060", "--n", "8"]))
        }
        "openocd" if chip.family == Family::Stm32 => {
            let uid = match chip.openocd {
                "stm32f1x" => 0x1FFF_F7E8u32,
                "stm32f4x" => 0x1FFF_7A10,
                _ => 0x1FFF_7590,
            };
            let cfg = format!("target/{}.cfg", chip.openocd);
            let script = format!("init; reset halt; mdw {uid:#x} 3; reset run; exit");
            Some(strings(&[&find_tool("openocd")?, "-f", "interface/stlink.cfg", "-f", &cfg, "-c", &script]))
        }
        _ => None,
    }
}

pub fn parse_id(method: &str, output: &str) -> String {
    let pattern = match method {
        "esptool" => r"MAC:\s*((?:[0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2})",
        "nrfjprog" => r"0x10000060:\s*([0-9A-Fa-f]{8})\s+([0-9A-Fa-f]{8})",
        _ => r"0x1ff[0-9a-f]{5}:\s*([0-9a-f]{8})\s+([0-9a-f]{8})\s+([0-9a-f]{8})",
    };
    let Some(found) = Regex::new(pattern).expect("valid pattern").captures(output) else {
        return String::new();
    };
    let joined: String = found.iter().skip(1).flatten().map(|m| m.as_str()).collect();
    if method == "esptool" {
        joined.to_ascii_lowercase()
    } else {
        joined.to_ascii_uppercase()
    }
}

fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\n']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn timestamp(format: &str) -> String {
    chrono::Local::now().format(format).to_string()
}

impl Batch {
    pub fn new(folder: PathBuf, bench: Box<dyn Bench>) -> Arc<Self> {
        Arc::new(Batch { folder, bench, state: Default::default() })
    }

    pub fn armed(&self) -> bool {
        self.state.lock().unwrap().armed
    }

    fn prepare(&self, chip_key: &str, method: &str, files: &[Firmware], baud: u64) -> Result<Config> {
        let chip = chip::get(chip_key)?;
        let probe_port = if method == "esptool" { "/dev/check" } else { "" };
        // Fails early on a missing tool or a wrong file type.
        build_commands(chip_key, method, "flash", probe_port, files, baud)?;
        let warnings = check_files(chip, files);
        if !warnings.is_empty() {
            return err(format!("Fix the warnings before batch flashing: {}", warnings.join("; ")));
        }
        // Snapshot the firmware so a rebuild cannot change it halfway through.
        let snapshot = self.folder.join("batch").join(timestamp("%Y%m%d-%H%M%S"));
        let mut frozen = Vec::new();
        for (index, item) in files.iter().enumerate() {
            let dir = snapshot.join(index.to_string());
            io(std::fs::create_dir_all(&dir))?;
            let path = dir.join(&item.name);
            io(std::fs::copy(&item.path, &path))?;
            frozen.push(Firmware { path: path.to_string_lossy().into_owned(), ..item.clone() });
        }
        let main = frozen.iter().max_by_key(|f| f.size).ok_or("No firmware file added")?;
        Ok(Config {
            chip: chip_key.into(),
            method: method.into(),
            baud,
            firmware: main.name.clone(),
            sha256: file_hash(Path::new(&main.path))?,
            files: frozen,
        })
    }

    pub fn start(self: &Arc<Self>, chip: &str, method: &str, files: &[Firmware], baud: u64) -> Result<()> {
        {
            let state = self.state.lock().unwrap();
            if state.armed || !state.busy.is_empty() {
                return err("A batch is already running");
            }
        }
        let config = self.prepare(chip, method, files, baud)?;
        let auto = config.auto();
        let ignored: HashSet<String> =
            if auto { self.bench.ports().into_iter().map(|p| p.0).collect() } else { Default::default() };
        let run_id = {
            let mut state = self.state.lock().unwrap();
            state.config = Some(config);
            state.rows.clear();
            state.manual = false;
            state.armed = true;
            state.run_id += 1;
            state.last_poll = now();
            state.run_id
        };
        let hint = if auto {
            "Plug in a board to flash it. Boards already plugged in are skipped."
        } else {
            "Attach the debugger to a board, then press “Flash this board”."
        };
        self.bench.log(&format!("Started. {hint}"), "status");
        let batch = self.clone();
        std::thread::spawn(move || batch.watch(run_id, ignored));
        Ok(())
    }

    pub fn stop(&self, reason: &str) {
        let mut state = self.state.lock().unwrap();
        if state.armed {
            state.armed = false;
            drop(state);
            self.bench.log(reason, "status");
        }
    }

    pub fn next(&self) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        if !state.armed || state.config.as_ref().is_none_or(Config::auto) {
            return err("No debugger batch has been started");
        }
        if !state.busy.is_empty() {
            return err("The previous board is still being flashed");
        }
        state.manual = true;
        Ok(())
    }

    pub fn status(&self) -> Value {
        let mut state = self.state.lock().unwrap();
        state.last_poll = now();
        let passed = state.rows.iter().filter(|r| r.result == "PASS").count();
        let recent = &state.rows[state.rows.len().saturating_sub(100)..];
        json!({
            "armed": state.armed, "busy": state.busy, "rows": recent,
            "passed": passed, "failed": state.rows.len() - passed,
            "auto": state.config.as_ref().is_some_and(Config::auto),
        })
    }

    fn watch(&self, run_id: u64, mut seen: HashSet<String>) {
        let mut missing: HashMap<String, Instant> = HashMap::new();
        loop {
            let (auto, manual) = {
                let mut state = self.state.lock().unwrap();
                if !state.armed || state.run_id != run_id {
                    return;
                }
                if now() - state.last_poll > UI_TIMEOUT {
                    drop(state);
                    self.stop("Stopped automatically because the FW Deck page was closed");
                    return;
                }
                let auto = state.config.as_ref().is_some_and(Config::auto);
                (auto, std::mem::take(&mut state.manual))
            };
            if auto {
                let present = self.bench.ports();
                seen.retain(|device| {
                    if present.iter().any(|p| &p.0 == device) {
                        missing.remove(device);
                        true
                    } else {
                        missing.entry(device.clone()).or_insert_with(Instant::now).elapsed() < GONE_AFTER
                    }
                });
                for (device, vid) in present {
                    if ESP_VIDS.contains(&vid) && self.armed() && seen.insert(device.clone()) {
                        self.flash_one(Some(&device));
                    }
                }
            } else if manual {
                self.flash_one(None);
            }
            std::thread::sleep(Duration::from_millis(if auto { 1000 } else { 200 }));
        }
    }

    fn flash_one(&self, port: Option<&str>) {
        let label = port.unwrap_or("debugger").to_string();
        let config = {
            let mut state = self.state.lock().unwrap();
            let Some(config) = state.config.clone() else { return };
            state.busy = label.clone();
            config
        };
        let started = Instant::now();
        if let Some(port) = port {
            self.bench.release(port);
            std::thread::sleep(Duration::from_secs(1));
        }
        let device_id = id_command(&config.chip, &config.method, port.unwrap_or(""))
            .map(|cmd| self.bench.run(&cmd))
            .filter(|(ok, _)| *ok)
            .map(|(_, out)| parse_id(&config.method, &out))
            .unwrap_or_default();
        let done = !device_id.is_empty()
            && self.state.lock().unwrap().rows.iter().any(|r| r.device_id == device_id && r.result == "PASS");
        if done {
            self.bench.log(&format!("{device_id} was already flashed, skipping"), "status");
        } else {
            self.bench.log(&format!("Flashing {label} {device_id}"), "cmd");
            let ok = match build_commands(&config.chip, &config.method, "flash", port.unwrap_or(""), &config.files, config.baud) {
                Ok(commands) => commands.iter().all(|command| {
                    let (ok, output) = self.bench.run(command);
                    if !ok {
                        let lines: Vec<&str> = output.trim().lines().collect();
                        for line in &lines[lines.len().saturating_sub(8)..] {
                            self.bench.log(line, "line");
                        }
                    }
                    ok
                }),
                Err(e) => {
                    self.bench.log(&e, "fail");
                    false
                }
            };
            self.record(&config, &device_id, port.unwrap_or(""), ok, started.elapsed().as_secs_f64());
        }
        self.state.lock().unwrap().busy.clear();
    }

    fn csv_path(&self) -> PathBuf {
        self.folder.join("production.csv")
    }

    fn record(&self, config: &Config, device_id: &str, port: &str, ok: bool, seconds: f64) {
        let row = Row {
            time: timestamp("%Y-%m-%d %H:%M:%S"),
            device_id: device_id.into(),
            port: port.into(),
            chip: config.chip.clone(),
            firmware: config.firmware.clone(),
            sha256: config.sha256.clone(),
            result: if ok { "PASS" } else { "FAIL" }.into(),
            seconds: (seconds * 10.0).round() / 10.0,
        };
        let fresh = !self.csv_path().exists();
        let line =
            [&row.time, &row.device_id, &row.port, &row.chip, &row.firmware, &row.sha256, &row.result, &row.seconds.to_string()]
                .map(|v| csv_field(v))
                .join(",");
        let written = std::fs::OpenOptions::new().create(true).append(true).open(self.csv_path()).and_then(|mut file| {
            if fresh {
                writeln!(file, "{FIELDS}")?;
            }
            writeln!(file, "{line}")
        });
        if let Err(e) = written {
            self.bench.log(&format!("Could not write the CSV: {e}"), "fail");
        }
        let mark = if ok { "✓ PASS" } else { "✗ FAIL" };
        let who = if device_id.is_empty() { port } else { device_id };
        self.bench.log(
            &format!("{mark} {who} ({}s). Unplug the board and plug in the next one.", row.seconds),
            if ok { "ok" } else { "fail" },
        );
        self.state.lock().unwrap().rows.push(row);
    }

    pub fn csv_text(&self) -> String {
        std::fs::read_to_string(self.csv_path()).unwrap_or_else(|_| format!("{FIELDS}\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::TempDir;

    struct Fake {
        flash_ok: bool,
        commands: Arc<Mutex<Vec<Vec<String>>>>,
    }

    impl Bench for Fake {
        fn ports(&self) -> Vec<(String, u16)> {
            Vec::new()
        }
        fn release(&self, _: &str) {}
        fn log(&self, _: &str, _: &str) {}
        fn run(&self, argv: &[String]) -> (bool, String) {
            self.commands.lock().unwrap().push(argv.to_vec());
            if argv.iter().any(|a| a == "read_mac") {
                (true, "MAC: AA:BB:CC:DD:EE:01\n".into())
            } else {
                (self.flash_ok, "output".into())
            }
        }
    }

    type Commands = Arc<Mutex<Vec<Vec<String>>>>;

    fn setup(flash_ok: bool) -> (TempDir, Arc<Batch>, Commands, Firmware) {
        let t = TempDir::new();
        let path = t.write("app.bin", b"firmware");
        let commands = Arc::new(Mutex::new(Vec::new()));
        let batch = Batch::new(t.0.clone(), Box::new(Fake { flash_ok, commands: commands.clone() }));
        let file = Firmware {
            name: "app.bin".into(),
            path: path.to_string_lossy().into_owned(),
            address: "0x10000".into(),
            size: 8,
            ..Default::default()
        };
        batch.state.lock().unwrap().config = Some(Config {
            chip: "esp32".into(),
            method: "esptool".into(),
            files: vec![file.clone()],
            baud: 460800,
            firmware: "app.bin".into(),
            sha256: "x".into(),
        });
        (t, batch, commands, file)
    }

    #[test]
    fn pass_is_logged_and_same_board_is_not_flashed_twice() {
        if find_tool("esptool").is_none() {
            return;
        }
        let (_t, batch, commands, _) = setup(true);
        batch.flash_one(Some("/dev/cu.a"));
        batch.flash_one(Some("/dev/cu.b"));
        assert_eq!(batch.state.lock().unwrap().rows.len(), 1);
        let writes = commands.lock().unwrap().iter().filter(|c| c.iter().any(|a| a == "write_flash")).count();
        assert_eq!(writes, 1);
        assert!(batch.csv_text().contains("aa:bb:cc:dd:ee:01"));
    }

    #[test]
    fn failed_flash_is_logged() {
        if find_tool("esptool").is_none() {
            return;
        }
        let (_t, batch, _, _) = setup(false);
        batch.flash_one(Some("/dev/cu.a"));
        assert_eq!(batch.state.lock().unwrap().rows[0].result, "FAIL");
    }

    #[test]
    fn start_refuses_wrong_chip_image() {
        let (_t, batch, _, file) = setup(true);
        let wrong = Firmware { chip_id: Some(9), ..file };
        assert!(batch.start("esp32", "esptool", &[wrong], 460800).is_err());
        assert!(!batch.armed());
    }

    #[test]
    fn stm32_uid() {
        assert_eq!(parse_id("openocd", "0x1fff7a10: 00380041 30365114 33353234 "), "003800413036511433353234");
    }
}
