//! Embedded Linux targets: the project's deploy settings and the commands
//! built from them. Everything goes through the system `ssh` with key login.

use crate::jobs::Step;
use crate::util::{err, expand_home, find_files, io, quote, read_text, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Deploy settings, shared through the project's repository.
const SHARED: &str = "fwdeck.toml";
/// The board's address differs per desk, so it lives in its own file.
const LOCAL: &str = "fwdeck.local.toml";

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Target {
    pub host: String,
    pub user: String,
    pub port: u16,
    pub key: String,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Deploy {
    pub build: String,
    pub files: Vec<String>,
    pub dest: String,
    pub restart: String,
    pub log: String,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Config {
    pub target: Target,
    pub deploy: Deploy,
}

fn read(path: &Path) -> Result<Option<toml::Table>> {
    if !path.is_file() {
        return Ok(None);
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    read_text(path).parse().map(Some).map_err(|e| format!("{name} sai cú pháp: {e}"))
}

fn section<T: serde::de::DeserializeOwned + Default>(table: &toml::Table, key: &str) -> Result<Option<T>> {
    table.get(key).map(|v| v.clone().try_into().map_err(|e| format!("[{key}] không hợp lệ: {e}"))).transpose()
}

fn project_dir(dir: &str) -> Result<PathBuf> {
    let path = PathBuf::from(expand_home(dir.trim()));
    if dir.trim().is_empty() || !path.is_dir() {
        return err("Chọn thư mục dự án trước");
    }
    Ok(path)
}

/// Settings saved in the project, with guesses for whatever is still empty.
pub fn load(dir: &str) -> Result<(Config, bool)> {
    let root = project_dir(dir)?;
    let shared = read(&root.join(SHARED))?;
    let local = read(&root.join(LOCAL))?;
    let saved = shared.is_some() || local.is_some();
    let mut config = Config::default();
    if let Some(table) = &shared {
        config.deploy = section(table, "deploy")?.unwrap_or_default();
        config.target = section(table, "target")?.unwrap_or_default();
    }
    if let Some(table) = &local {
        if let Some(target) = section(table, "target")? {
            config.target = target;
        }
    }
    if !saved {
        config.deploy = detect(&root);
    }
    Ok((config, saved))
}

fn detect(root: &Path) -> Deploy {
    let mut deploy = Deploy::default();
    let has = |name: &str| root.join(name).is_file();
    deploy.build = if has("Makefile") {
        "make".into()
    } else if has("CMakeLists.txt") {
        "cmake -B build && cmake --build build".into()
    } else if has("Cargo.toml") {
        "cargo build --release".into()
    } else {
        String::new()
    };
    let service = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .chain(std::fs::read_dir(root.join("systemd")).into_iter().flatten())
        .flatten()
        .filter_map(|e| e.file_name().to_string_lossy().strip_suffix(".service").map(String::from))
        .next();
    if let Some(name) = service {
        deploy.restart = format!("systemctl restart {}", quote(&name));
        deploy.log = format!("journalctl -u {} -f -n 100", quote(&name));
    }
    // Keeps the search helper in use for the one case it fits: a Cargo binary.
    if has("Cargo.toml") {
        if let Some(line) = read_text(root.join("Cargo.toml")).lines().find(|l| l.starts_with("name")) {
            if let Some(name) = line.split('"').nth(1) {
                if find_files(&root.join("target"), name, 3).len() == 1 {
                    deploy.files = find_files(&root.join("target"), name, 3)
                        .iter()
                        .filter_map(|p| p.strip_prefix(root).ok())
                        .map(|p| p.to_string_lossy().into_owned())
                        .collect();
                }
            }
        }
    }
    deploy
}

/// Write the settings back, leaving unrelated tables in the files alone.
pub fn save(dir: &str, config: &Config) -> Result<()> {
    let root = project_dir(dir)?;
    for (file, key, value) in [
        (SHARED, "deploy", toml::Value::try_from(&config.deploy)),
        (LOCAL, "target", toml::Value::try_from(&config.target)),
    ] {
        let path = root.join(file);
        let mut table = read(&path)?.unwrap_or_default();
        table.insert(key.into(), value.map_err(|e| e.to_string())?);
        let text = toml::to_string_pretty(&table).map_err(|e| e.to_string())?;
        io(std::fs::write(path, text))?;
    }
    Ok(())
}

/// A name that ssh cannot mistake for an option.
fn plain<'a>(value: &'a str, what: &str) -> Result<&'a str> {
    let value = value.trim();
    if value.is_empty() {
        return err(format!("Nhập {what} của board"));
    }
    if value.starts_with('-') || value.contains(|c: char| c.is_whitespace() || c == '@') {
        return err(format!("{what} không hợp lệ: {value}"));
    }
    Ok(value)
}

/// `ssh [options] user@host`. `batch` fails instead of asking for a password.
pub fn ssh_argv(target: &Target, batch: bool) -> Result<Vec<String>> {
    let host = plain(&target.host, "IP")?;
    let user = plain(&target.user, "user")?;
    let port = if target.port == 0 { 22 } else { target.port };
    let mut argv: Vec<String> = ["ssh", "-p", &port.to_string(), "-o", "ConnectTimeout=8", "-o", "ServerAliveInterval=5"]
        .map(String::from)
        .to_vec();
    if batch {
        argv.extend(["-o".into(), "BatchMode=yes".into()]);
    }
    if !target.key.trim().is_empty() {
        argv.extend(["-i".into(), expand_home(target.key.trim())]);
    }
    argv.push(format!("{user}@{host}"));
    Ok(argv)
}

fn remote(target: &Target, command: &str) -> Result<Vec<String>> {
    let mut argv = ssh_argv(target, true)?;
    argv.push(command.into());
    Ok(argv)
}

/// The local shell line for `ssh user@host <command>`.
fn remote_line(target: &Target, command: &str) -> Result<String> {
    Ok(remote(target, command)?.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" "))
}

/// Pack the files and unpack them on the board. Needs only `tar` there, and
/// replaces a running program where a plain copy fails with "Text file busy".
fn copy_step(root: &Path, config: &Config) -> Result<Step> {
    let dest = config.deploy.dest.trim();
    if dest.is_empty() {
        return err("Nhập thư mục đích trên board");
    }
    // cmd.exe has neither `VAR=value` prefixes nor pipefail.
    let mut pack = String::from(if cfg!(windows) { "tar -cf -" } else { "COPYFILE_DISABLE=1 tar --no-xattrs -cf -" });
    for file in config.deploy.files.iter().map(|f| f.trim()).filter(|f| !f.is_empty()) {
        // join keeps an absolute path as it is.
        let path = root.join(expand_home(file));
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return err(format!("File không hợp lệ: {file}"));
        };
        let name = format!("./{}", name.to_string_lossy());
        pack += &format!(" -C {} {}", quote(&parent.to_string_lossy()), quote(&name));
    }
    let unpack = format!("mkdir -p {0} && tar -C {0} -xof -", quote(dest));
    let strict = if cfg!(windows) { "" } else { "set -o pipefail; " };
    Ok(Step::Shell(format!("{strict}{pack} | {}", remote_line(&config.target, &unpack)?)))
}

/// Commands for one of the deploy buttons.
pub fn plan(dir: &str, config: &Config, action: &str) -> Result<Vec<Step>> {
    let deploy = &config.deploy;
    let need = |value: &str, what: &str| {
        let value = value.trim();
        if value.is_empty() {
            err(format!("Chưa nhập {what}"))
        } else {
            Ok(value.to_string())
        }
    };
    match action {
        "deploy" => {
            let mut steps = Vec::new();
            let has_files = deploy.files.iter().any(|f| !f.trim().is_empty());
            if !deploy.build.trim().is_empty() {
                let root = project_dir(dir)?;
                steps.push(Step::Shell(format!("cd {} && {}", quote(&root.to_string_lossy()), deploy.build.trim())));
            }
            if has_files {
                steps.push(copy_step(&project_dir(dir)?, config)?);
            }
            if !deploy.restart.trim().is_empty() {
                steps.push(Step::Argv(remote(&config.target, deploy.restart.trim())?));
            }
            if steps.is_empty() {
                return err("Chưa có gì để làm: nhập lệnh build, file hoặc lệnh restart");
            }
            Ok(steps)
        }
        "restart" => Ok(vec![Step::Argv(remote(&config.target, &need(&deploy.restart, "lệnh restart")?)?)]),
        "log" => Ok(vec![Step::Argv(remote(&config.target, &need(&deploy.log, "lệnh xem log")?)?)]),
        "journal" => Ok(vec![Step::Argv(remote(&config.target, "journalctl -f -n 200")?)]),
        "dmesg" => Ok(vec![Step::Argv(remote(&config.target, "dmesg -w")?)]),
        _ => err("Lệnh không hỗ trợ"),
    }
}

/// Send one local file into a folder on the board.
pub fn push(config: &Config, local: &Path, dest: &str) -> Result<Vec<Step>> {
    let dest = dest.trim().trim_end_matches('/');
    let name = local.file_name().ok_or("File không hợp lệ")?.to_string_lossy();
    let command = format!("mkdir -p {} && cat > {}", quote(&format!("{dest}/")), quote(&format!("{dest}/{name}")));
    let line = format!("{} < {}", remote_line(&config.target, &command)?, quote(&local.to_string_lossy()));
    Ok(vec![Step::Shell(line)])
}

/// Fetch a file from the board into `folder` without replacing anything there.
pub fn pull(config: &Config, path: &str, folder: &Path) -> Result<Vec<Step>> {
    let path = path.trim();
    let name = path.rsplit('/').next().unwrap_or("");
    if name.is_empty() || name == "." || name == ".." {
        return err("Nhập đường dẫn file trên board");
    }
    let out = (0..1000)
        .map(|n| folder.join(if n == 0 { name.to_string() } else { format!("{n}-{name}") }))
        .find(|p| !p.exists())
        .ok_or("Không tạo được file trong Downloads")?;
    let command = format!("cat {}", quote(path));
    let line = format!("{} > {}", remote_line(&config.target, &command)?, quote(&out.to_string_lossy()));
    Ok(vec![Step::Shell(line)])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board() -> Config {
        let mut c = Config::default();
        c.target = Target { host: "10.0.0.2".into(), user: "root".into(), port: 0, key: String::new() };
        c
    }

    #[test]
    fn host_cannot_become_an_ssh_option() {
        let mut target = board().target;
        target.host = "-oProxyCommand=x".into();
        assert!(ssh_argv(&target, true).is_err());
        target.host = "a b".into();
        assert!(ssh_argv(&target, true).is_err());
    }

    #[test]
    fn settings_round_trip_keeps_address_out_of_the_shared_file() {
        let dir = std::env::temp_dir().join(format!("fwdeck-linux-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Makefile"), "all:\n").unwrap();
        std::fs::write(dir.join("app.service"), "").unwrap();
        let path = dir.to_string_lossy().into_owned();

        let (guess, saved) = load(&path).unwrap();
        assert!(!saved);
        assert_eq!(guess.deploy.build, "make");
        assert_eq!(guess.deploy.restart, "systemctl restart app");

        let mut config = board();
        config.deploy.files = vec!["app".into()];
        config.deploy.dest = "/opt".into();
        save(&path, &config).unwrap();
        assert!(!read_text(dir.join(SHARED)).contains("10.0.0.2"));
        let (back, saved) = load(&path).unwrap();
        assert!(saved);
        assert_eq!(back.target.host, "10.0.0.2");
        assert_eq!(back.deploy.files, ["app"]);
        assert_eq!(plan(&path, &back, "deploy").unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
