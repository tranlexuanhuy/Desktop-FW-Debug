//! Application state and the JSON API the page calls.

use crate::autoreply::{AutoReply, Rule};
use crate::chips::{self, Firmware, Part};
use crate::events::Events;
use crate::jobs::{run_captured, Jobs, Step};
use crate::ports::{self, Ports};
use crate::production::{Batch, Bench};
use crate::update::Updates;
use crate::util::{self, err, io, quote, Result};
use crate::pty::Terminals;
use crate::{analyze, examples, guide, linux, ota, project, sizes};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub struct App {
    pub token: String,
    pub data: PathBuf,
    pub events: Arc<Events>,
    pub ports: Arc<Ports>,
    pub jobs: Jobs,
    pub terminals: Terminals,
    pub replies: Arc<AutoReply>,
    pub batch: Arc<Batch>,
    pub updates: Arc<Updates>,
    uploads: Mutex<HashMap<String, Firmware>>,
}

struct RealBench {
    events: Arc<Events>,
    ports: Arc<Ports>,
}

impl Bench for RealBench {
    fn ports(&self) -> Vec<(String, u16)> {
        ports::usb_ports().into_iter().map(|p| (p.port, p.vid)).collect()
    }
    fn release(&self, port: &str) {
        self.ports.close(port);
    }
    fn log(&self, text: &str, kind: &str) {
        self.events.publish("production", text, kind);
    }
    fn run(&self, argv: &[String]) -> (bool, String) {
        run_captured(argv, Duration::from_secs(180))
    }
}

#[cfg(windows)]
const DEFAULT_PRESETS: &[(&str, &str)] = &[
    ("List serial ports", "mode"),
    ("ESP: read chip + flash", "esptool --port {port} flash_id"),
    ("PlatformIO: build", "cd /d {dir} && pio run"),
    ("PlatformIO: build + upload", "cd /d {dir} && pio run -t upload --upload-port {port}"),
    ("ESP-IDF: build", "cd /d {dir} && call %USERPROFILE%\\esp\\esp-idf\\export.bat && idf.py build"),
    ("Zephyr: build nRF52840 DK", "cd /d {dir} && west build -b nrf52840dk/nrf52840"),
    ("Find connected debuggers", "pyocd list"),
];

#[cfg(not(windows))]
const DEFAULT_PRESETS: &[(&str, &str)] = &[
    ("List serial ports", "ls -l /dev/cu.*"),
    ("Who holds the port", "lsof {port}"),
    ("ESP: read chip + flash", "esptool.py --port {port} flash_id"),
    ("PlatformIO: build", "cd {dir} && pio run"),
    ("PlatformIO: build + upload", "cd {dir} && pio run -t upload --upload-port {port}"),
    ("ESP-IDF: build", "cd {dir} && . $HOME/esp/esp-idf/export.sh && idf.py build"),
    ("Zephyr: build nRF52840 DK", "cd {dir} && west build -b nrf52840dk/nrf52840"),
    ("Find connected debuggers", "pyocd list"),
];

fn text<'a>(body: &'a Value, key: &str) -> &'a str {
    body[key].as_str().unwrap_or("")
}

fn required<'a>(body: &'a Value, key: &str) -> Result<&'a str> {
    body[key].as_str().filter(|s| !s.is_empty()).ok_or_else(|| format!("Missing {key}"))
}

fn parse<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T> {
    serde_json::from_value(value.clone()).map_err(|e| format!("Invalid data: {e}"))
}

/// Package names for the "install" action.
fn packages(body: &Value) -> Vec<String> {
    body["packages"].as_array().map(|list| list.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default()
}

fn unlabeled(steps: Vec<Step>) -> Vec<linux::Stage> {
    steps.into_iter().map(|s| (String::new(), s)).collect()
}

fn fill_preset(command: &str, port: &str, dir: &str) -> Result<String> {
    let mut command = command.to_string();
    let dir = util::expand_home(dir);
    for (key, value, need) in [("{port}", port, "select a port"), ("{dir}", dir.as_str(), "enter the project folder")] {
        if command.contains(key) {
            if value.is_empty() {
                return err(format!("This command needs you to {need}"));
            }
            command = command.replace(key, &quote(value));
        }
    }
    Ok(command)
}

fn safe_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = base.chars().map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' }).collect();
    if clean.trim_matches('.').is_empty() {
        "file.bin".into()
    } else {
        clean
    }
}

impl App {
    pub fn new(data: PathBuf) -> Result<Arc<Self>> {
        io(std::fs::create_dir_all(data.join("uploads")))?;
        linux::init(&data);
        let events = Arc::new(Events::default());
        let replies = Arc::new(AutoReply::load(data.join("autoreply.json")));
        let ports = Arc::new(Ports::new(events.clone(), replies.clone()));
        let batch = Batch::new(data.clone(), Box::new(RealBench { events: events.clone(), ports: ports.clone() }));
        Ok(Arc::new(App {
            token: util::random_hex(24),
            jobs: Jobs::new(events.clone(), ports.clone()),
            terminals: Terminals::new(events.clone()),
            data,
            events,
            ports,
            replies,
            batch,
            updates: Default::default(),
            uploads: Default::default(),
        }))
    }

    pub fn shutdown(&self) {
        self.batch.stop("Stopped");
        self.jobs.stop_all();
        self.terminals.close_all();
        self.ports.close_all();
    }

    fn remember(&self, mut file: Firmware) -> Firmware {
        file.id = util::random_hex(5);
        self.uploads.lock().unwrap().insert(file.id.clone(), file.clone());
        file
    }

    pub fn upload(&self, name: &str, data: &[u8]) -> Result<Value> {
        let dir = self.data.join("uploads").join(util::random_hex(5));
        io(std::fs::create_dir_all(&dir))?;
        let path = dir.join(safe_name(name));
        io(std::fs::write(&path, data))?;
        Ok(json!(self.remember(analyze::inspect(&path)?)))
    }

    fn file(&self, id: &str) -> Result<Firmware> {
        self.uploads.lock().unwrap().get(id).cloned().ok_or_else(|| "The file is no longer on the server, add it again".into())
    }

    fn file_path(&self, value: &Value) -> Result<Option<PathBuf>> {
        match value.as_str().filter(|s| !s.is_empty()) {
            Some(id) => Ok(Some(PathBuf::from(self.file(id)?.path))),
            None => Ok(None),
        }
    }

    fn flash_files(&self, body: &Value) -> Result<Vec<Firmware>> {
        body["files"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|item| Ok(Firmware { address: text(item, "address").into(), ..self.file(text(item, "id"))? }))
            .collect()
    }

    fn flash_commands(&self, body: &Value, files: &[Firmware]) -> Result<Vec<Vec<String>>> {
        chips::build_commands(
            text(body, "chip"),
            text(body, "method"),
            text(body, "action"),
            text(body, "port"),
            files,
            body["baud"].as_u64().unwrap_or(460800),
        )
    }

    fn presets(&self) -> Value {
        std::fs::read(self.data.join("presets.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_else(|| DEFAULT_PRESETS.iter().map(|(n, c)| json!({"name": n, "command": c})).collect())
    }

    pub fn get(&self, path: &str) -> Option<Result<Value>> {
        Some(Ok(match path {
            "/api/ports" => json!({"ports": self.ports.scan()}),
            "/api/chips" => chips::catalog(),
            "/api/presets" => json!({"presets": self.presets()}),
            "/api/autoreply" => json!({"rules": self.replies.rules()}),
            "/api/production" => self.batch.status(),
            "/api/production/csv" => json!({"text": self.batch.csv_text()}),
            "/api/ota" => ota::info(),
            "/api/update" => self.updates.status(),
            "/api/doctor" => guide::doctor(),
            "/api/examples" => examples::list(),
            "/api/detect-board" => guide::detect_board(),
            _ => return None,
        }))
    }

    pub fn post(&self, path: &str, body: &Value) -> Option<Result<Value>> {
        let handler: fn(&App, &Value) -> Result<Value> = match path {
            "/api/serial/open" => App::serial_open,
            "/api/examples/create" => |_, b| examples::create(required(b, "id")?, required(b, "chip")?, required(b, "dir")?, text(b, "name")),
            "/api/explain" => |_, b| Ok(guide::explain(text(b, "text"), text(b, "chip"))),
            "/api/chip-guide" => |_, b| guide::chip_guide(required(b, "chip")?),
            "/api/serial/close" => |a, b| {
                a.ports.close(text(b, "port"));
                Ok(json!({}))
            },
            "/api/serial/send" => |a, b| a.ports.send(text(b, "port"), text(b, "data")).map(|_| json!({})),
            "/api/serial/reset" => |a, b| a.ports.reset(text(b, "port")).map(|_| json!({})),
            "/api/flash/preview" => App::flash_preview,
            "/api/flash/run" => App::flash_run,
            "/api/command" => App::command,
            "/api/stop" => |a, b| {
                a.jobs.stop(text(b, "channel"));
                Ok(json!({}))
            },
            "/api/presets" => App::save_presets,
            "/api/layout" => App::layout,
            "/api/decode" => |a, b| {
                let elf = a.file_path(&b["elf"])?;
                Ok(json!({"report": analyze::decode_crash(text(b, "text"), elf.as_deref())?}))
            },
            "/api/size" => |a, b| analyze::size_json(&a.file_path(&b["elf"])?.ok_or("Add an .elf file first")?),
            "/api/size/history" => |a, b| {
                let elf = a.file_path(&b["elf"])?.ok_or("An .elf file is required")?;
                let measure = |p: &Path| analyze::size_report(p).map(|r| (r.0, r.1));
                Ok(json!({"history": sizes::record(&a.data.join("sizes.json"), required(b, "dir")?, &elf, measure)?}))
            },
            "/api/project" => App::open_project,
            "/api/pick-folder" => |_, _| pick_folder(),
            "/api/save" => |_, b| save_to_downloads(text(b, "name"), text(b, "text")),
            "/api/autoreply" => |a, b| {
                a.replies.save(parse::<Vec<Rule>>(&b["rules"])?)?;
                Ok(json!({"rules": a.replies.rules()}))
            },
            "/api/production/start" => |a, b| {
                if a.jobs.busy("flash") {
                    return err("Flashing is running in the Flash tab");
                }
                let files = a.flash_files(b)?;
                a.batch.start(text(b, "chip"), text(b, "method"), &files, b["baud"].as_u64().unwrap_or(460800))?;
                Ok(a.batch.status())
            },
            "/api/production/stop" => |a, _| {
                a.batch.stop("Stopped");
                Ok(a.batch.status())
            },
            "/api/production/next" => |a, _| a.batch.next().map(|_| a.batch.status()),
            "/api/linux/load" => |_, b| {
                let (config, saved, detected) = linux::load(text(b, "dir"))?;
                Ok(json!({"config": config, "saved": saved, "info": linux::info(text(b, "dir"), &detected)}))
            },
            "/api/linux/clone" => |_, b| linux::clone(text(b, "url")).map(|dir| json!({"dir": dir})),
            "/api/linux/probe" => |_, b| Ok(linux::probe(&parse(&b["config"])?)),
            "/api/linux/install-key" => App::install_key,
            "/api/linux/save" => |_, b| linux::save(text(b, "dir"), &parse(&b["config"])?).map(|_| json!({})),
            "/api/linux/plan" => |_, b| {
                let steps = linux::plan(text(b, "dir"), &parse(&b["config"])?, text(b, "action"), &packages(b))?;
                Ok(json!({"commands": steps.iter().map(|(_, s)| s.shown()).collect::<Vec<_>>()}))
            },
            "/api/linux/run" => App::linux_run,
            "/api/pty/open" => App::pty_open,
            "/api/pty/send" => |a, b| a.terminals.send("ssh", text(b, "data").as_bytes()).map(|_| json!({})),
            "/api/pty/resize" => |a, b| {
                let size = |key: &str| b[key].as_u64().unwrap_or(0).min(1000) as u16;
                a.terminals.resize("ssh", size("cols"), size("rows"));
                Ok(json!({}))
            },
            "/api/pty/close" => |a, _| {
                a.terminals.close("ssh");
                Ok(json!({}))
            },
            "/api/ota" => App::ota,
            "/api/update/download" => |a, _| a.updates.download().map(|_| json!({})),
            "/api/update/restart" => |a, _| {
                if a.jobs.any() || a.batch.armed() {
                    return err("Flashing or a command is running. Wait for it to finish, then restart.");
                }
                a.updates.install().map(|_| json!({}))
            },
            "/api/ota/discover" => |_, _| Ok(json!({"hosts": ota::discover()?})),
            _ => return None,
        };
        Some(handler(self, body))
    }

    fn serial_open(&self, body: &Value) -> Result<Value> {
        let port = required(body, "port")?;
        if port != "demo" {
            if !ports::usb_ports().iter().any(|p| p.port == port) {
                return err(format!("Port {port} not found"));
            }
            if let Some(owner) = ports::port_owner(port) {
                return err(format!("The port is held by {owner}. Close that program and try again."));
            }
        }
        let baud = body["baud"].as_u64().and_then(|b| u32::try_from(b).ok()).ok_or("Invalid baud rate")?;
        self.ports.open(port, baud)?;
        Ok(json!({}))
    }

    fn flash_preview(&self, body: &Value) -> Result<Value> {
        let files = self.flash_files(body)?;
        // File warnings are useful even before a port or tool is ready.
        let warnings = chips::check_files(chips::get(text(body, "chip"))?, &files);
        let (commands, problem) = match self.flash_commands(body, &files) {
            Ok(c) => (c.iter().map(|a| util::join_command(a)).collect(), String::new()),
            Err(e) => (Vec::new(), e),
        };
        Ok(json!({"commands": commands, "warnings": warnings, "problem": problem}))
    }

    fn flash_run(&self, body: &Value) -> Result<Value> {
        if self.batch.armed() {
            return err("Batch flashing is running, stop it first");
        }
        let files = self.flash_files(body)?;
        let steps = self.flash_commands(body, &files)?.into_iter().map(Step::Argv).collect();
        let port = Some(text(body, "port").to_string()).filter(|p| !p.is_empty());
        self.jobs.run("flash", steps, port, String::new())?;
        Ok(json!({}))
    }

    fn command(&self, body: &Value) -> Result<Value> {
        let command = fill_preset(required(body, "command")?, text(body, "port"), text(body, "dir"))?;
        self.jobs.run(required(body, "channel")?, vec![Step::Shell(command)], None, String::new())?;
        Ok(json!({}))
    }

    fn save_presets(&self, body: &Value) -> Result<Value> {
        let items = body["presets"].as_array().ok_or("Missing presets")?;
        let clean: Vec<Value> = items.iter().map(|i| json!({"name": text(i, "name"), "command": text(i, "command")})).collect();
        let data = serde_json::to_vec_pretty(&clean).map_err(|e| e.to_string())?;
        io(std::fs::write(self.data.join("presets.json"), data))?;
        Ok(json!({}))
    }

    fn layout(&self, body: &Value) -> Result<Value> {
        let chip = chips::get(text(body, "chip"))?;
        let parts: Vec<Part> = parse(&body["parts"])?;
        let (filename, output) = chips::export_layout(chip, &parts);
        let flash = body["flash"].as_u64().unwrap_or(chip.flash);
        Ok(json!({"errors": chips::validate_layout_sized(chip, flash, &parts), "filename": filename, "text": output}))
    }

    fn open_project(&self, body: &Value) -> Result<Value> {
        let info = project::detect(text(body, "dir"), body["env"].as_str())?;
        let mut files = Vec::new();
        for (path, address) in &info.files {
            files.push(self.remember(Firmware { address: address.clone(), ..analyze::inspect(path)? }));
        }
        let elf = match &info.elf {
            Some(path) => Some(self.remember(analyze::inspect(path)?)),
            None => None,
        };
        Ok(json!({
            "dir": info.dir, "name": info.name, "type": info.kind, "envs": info.envs, "env": info.env,
            "chip": info.chip, "build": info.build, "clean": info.clean, "files": files, "elf": elf,
        }))
    }

    fn linux_run(&self, body: &Value) -> Result<Value> {
        let config: linux::Config = parse(&body["config"])?;
        let action = text(body, "action");
        let channel = if matches!(action, "log" | "journal" | "dmesg") { "linux-log" } else { "linux" };
        let steps = match action {
            "push" => {
                let file = self.file(required(body, "file")?)?;
                unlabeled(linux::push(&config, Path::new(&file.path), required(body, "dest")?)?)
            }
            "pull" => unlabeled(linux::pull(&config, text(body, "path"), &PathBuf::from(util::home()).join("Downloads"))?),
            _ => linux::plan(text(body, "dir"), &config, action, &packages(body))?,
        };
        // A new log view replaces the one that is following.
        if channel == "linux-log" {
            self.jobs.stop(channel);
            for _ in 0..30 {
                if !self.jobs.busy(channel) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        self.jobs.run_stages(channel, steps, None, String::new())?;
        Ok(json!({}))
    }

    fn install_key(&self, body: &Value) -> Result<Value> {
        let config: linux::Config = parse(&body["config"])?;
        let argv = linux::install_key_argv(&config.target)?;
        let size = |key: &str| body[key].as_u64().unwrap_or(0).min(1000) as u16;
        self.terminals.open("ssh", &argv, size("cols"), size("rows"))?;
        Ok(json!({}))
    }

    fn pty_open(&self, body: &Value) -> Result<Value> {
        let config: linux::Config = parse(&body["config"])?;
        let argv = linux::ssh_argv(&config.target, false)?;
        let size = |key: &str| body[key].as_u64().unwrap_or(0).min(1000) as u16;
        self.terminals.open("ssh", &argv, size("cols"), size("rows"))?;
        Ok(json!({}))
    }

    fn ota(&self, body: &Value) -> Result<Value> {
        let action = body["action"].as_str().unwrap_or("upload");
        let file = if action == "upload" { self.file_path(&body["file"])? } else { None };
        let path = file.as_ref().map(|p| p.to_string_lossy().into_owned());
        let password = text(body, "password");
        let command = ota::build_command(&ota::Request {
            method: text(body, "method"),
            action,
            target: text(body, "target"),
            path: path.as_deref(),
            password,
            field: body["field"].as_str().filter(|f| !f.is_empty()).unwrap_or("firmware"),
            port: 3232,
        })?;
        self.jobs.run("ota", vec![Step::Argv(command)], None, password.to_string())?;
        Ok(json!({}))
    }
}

fn pick_folder() -> Result<Value> {
    #[cfg(windows)]
    let mut dialog = {
        let mut c = util::command("powershell.exe");
        c.args([
            "-NoProfile",
            "-STA",
            "-Command",
            "[Console]::OutputEncoding = [Text.Encoding]::UTF8; Add-Type -AssemblyName System.Windows.Forms; \
             $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = 'Choose the firmware project folder'; \
             if ($d.ShowDialog() -eq 'OK') { $d.SelectedPath } else { exit 1 }",
        ]);
        c
    };
    #[cfg(not(windows))]
    let mut dialog = {
        let mut c = util::command("osascript");
        c.args(["-e", "POSIX path of (choose folder with prompt \"Choose the firmware project folder\")"]);
        c
    };
    let out = io(dialog.output())?;
    let dir = if out.status.success() { String::from_utf8_lossy(&out.stdout).trim().trim_end_matches('/').to_string() } else { String::new() };
    Ok(json!({"dir": dir}))
}

/// The app window cannot download files itself, so write them to ~/Downloads.
fn save_to_downloads(name: &str, content: &str) -> Result<Value> {
    use std::io::Write;
    let folder = PathBuf::from(util::home()).join("Downloads");
    let name = safe_name(name);
    let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, "txt"));
    for n in 0..1000 {
        let path = folder.join(if n == 0 { format!("{stem}.{ext}") } else { format!("{stem}-{n}.{ext}") });
        // create_new never overwrites a file that is already there.
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                io(file.write_all(content.as_bytes()))?;
                return Ok(json!({"path": path}));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return err(e.to_string()),
        }
    }
    err("Could not create the file in Downloads")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_placeholders_are_quoted() {
        assert_eq!(fill_preset("cd {dir}", "", "/tmp/a b;rm").unwrap(), "cd '/tmp/a b;rm'");
        assert!(fill_preset("lsof {port}", "", "").is_err());
    }

    #[test]
    fn upload_names_cannot_leave_the_folder() {
        assert_eq!(safe_name("../../etc/pass wd"), "pass_wd");
        assert_eq!(safe_name(".."), "file.bin");
    }
}
