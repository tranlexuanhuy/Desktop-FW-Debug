//! SSH access to the board: command lines, FW Deck's own key and file copies.

use super::config::{Config, Target};
use crate::firmware::tools::find_tool;
use crate::process::jobs::{run_captured, Step};
use crate::util::{err, expand_home, io, quote, Result};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// Where the program keeps its own SSH key and cloned projects.
static DATA: OnceLock<PathBuf> = OnceLock::new();

pub fn init(data: &Path) {
    let _ = DATA.set(data.to_path_buf());
}

/// FW Deck's data folder, set once at start.
pub(super) fn data_dir() -> Option<&'static PathBuf> {
    DATA.get()
}

fn own_key() -> Option<PathBuf> {
    DATA.get().map(|d| d.join("ssh").join("id_ed25519")).filter(|p| p.is_file())
}

/// A name that ssh cannot mistake for an option.
fn plain<'a>(value: &'a str, what: &str) -> Result<&'a str> {
    let value = value.trim();
    if value.is_empty() {
        return err(format!("Enter the board's {what}"));
    }
    if value.starts_with('-') || value.contains(|c: char| c.is_whitespace() || c == '@') {
        return err(format!("Invalid {what}: {value}"));
    }
    Ok(value)
}

/// `ssh [options] user@host`. `batch` fails instead of asking for a password.
pub fn ssh_argv(target: &Target, batch: bool) -> Result<Vec<String>> {
    let host = plain(&target.host, "IP")?;
    let user = plain(&target.user, "user")?;
    let port = if target.port == 0 { 22 } else { target.port };
    let mut argv: Vec<String> = [
        "ssh",
        "-p",
        &port.to_string(),
        "-o",
        "ConnectTimeout=8",
        "-o",
        "ServerAliveInterval=5",
        // A board seen for the first time is trusted; a changed key is still refused.
        "-o",
        "StrictHostKeyChecking=accept-new",
    ]
    .map(String::from)
    .to_vec();
    if batch {
        argv.extend(["-o".into(), "BatchMode=yes".into()]);
    }
    if !target.key.trim().is_empty() {
        argv.extend(["-i".into(), expand_home(target.key.trim())]);
    } else if let Some(key) = own_key() {
        argv.extend(["-i".into(), key.to_string_lossy().into_owned()]);
    }
    argv.push(format!("{user}@{host}"));
    Ok(argv)
}

pub(super) fn remote(target: &Target, command: &str) -> Result<Vec<String>> {
    let mut argv = ssh_argv(target, true)?;
    argv.push(command.into());
    Ok(argv)
}

pub(super) fn remote_step(target: &Target, command: &str) -> Result<Step> {
    Ok(Step::Argv(remote(target, command)?))
}

/// The local shell line for `ssh user@host <command>`.
pub(super) fn remote_line(target: &Target, command: &str) -> Result<String> {
    Ok(remote(target, command)?.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" "))
}

/// Commands that need root get `sudo -n` when the user is not root.
pub(super) fn privileged(target: &Target, command: &str) -> String {
    let first = command.split_whitespace().next().unwrap_or("");
    if target.user.trim() != "root" && matches!(first, "systemctl" | "service" | "apt-get" | "apt") {
        format!("sudo -n {command}")
    } else {
        command.to_string()
    }
}

fn ensure_key() -> Result<PathBuf> {
    let data = DATA.get().ok_or("No data folder")?;
    let dir = data.join("ssh");
    io(std::fs::create_dir_all(&dir))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        io(std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)))?;
    }
    let key = dir.join("id_ed25519");
    if !key.is_file() {
        let argv: Vec<String> = ["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-C", "fwdeck", "-f", &key.to_string_lossy()]
            .map(String::from)
            .to_vec();
        let (ok, out) = run_captured(&argv, Duration::from_secs(20));
        if !ok {
            return err(format!("Could not create the SSH key: {}", out.trim()));
        }
    }
    Ok(key)
}

/// The command that copies our public key to the board. It asks for the
/// password once, in the SSH terminal.
pub fn install_key_argv(target: &Target) -> Result<Vec<String>> {
    let key = ensure_key()?;
    let public = format!("{}.pub", key.to_string_lossy());
    let host = plain(&target.host, "IP")?;
    let user = plain(&target.user, "user")?;
    let port = if target.port == 0 { 22 } else { target.port };
    let destination = format!("{user}@{host}");
    if find_tool("ssh-copy-id").is_some() {
        return Ok([
            "ssh-copy-id",
            "-i",
            &public,
            "-o",
            "StrictHostKeyChecking=accept-new",
            "-p",
            &port.to_string(),
            &destination,
        ]
        .map(String::from)
        .to_vec());
    }
    let remote_command =
        "mkdir -p ~/.ssh && chmod 700 ~/.ssh && cat >> ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys";
    let line = format!(
        "cat {} | ssh -p {port} -o StrictHostKeyChecking=accept-new {} {}",
        quote(&public),
        quote(&destination),
        quote(remote_command)
    );
    Ok(if cfg!(windows) { vec!["cmd".into(), "/C".into(), line] } else { vec!["sh".into(), "-c".into(), line] })
}

/// Send one local file into a folder on the board.
pub fn push(config: &Config, local: &Path, dest: &str) -> Result<Vec<Step>> {
    let dest = dest.trim().trim_end_matches('/');
    let name = local.file_name().ok_or("Invalid file")?.to_string_lossy();
    let command = format!("mkdir -p {} && cat > {}", quote(&format!("{dest}/")), quote(&format!("{dest}/{name}")));
    let line = format!("{} < {}", remote_line(&config.target, &command)?, quote(&local.to_string_lossy()));
    Ok(vec![Step::Shell(line)])
}

/// Fetch a file from the board into `folder` without replacing anything there.
pub fn pull(config: &Config, path: &str, folder: &Path) -> Result<Vec<Step>> {
    let path = path.trim();
    let name = path.rsplit('/').next().unwrap_or("");
    if name.is_empty() || name == "." || name == ".." {
        return err("Enter the file path on the board");
    }
    let out = (0..1000)
        .map(|n| folder.join(if n == 0 { name.to_string() } else { format!("{n}-{name}") }))
        .find(|p| !p.exists())
        .ok_or("Could not create the file in Downloads")?;
    let command = format!("cat {}", quote(path));
    let line = format!("{} > {}", remote_line(&config.target, &command)?, quote(&out.to_string_lossy()));
    Ok(vec![Step::Shell(line)])
}
