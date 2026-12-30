//! Embedded Linux targets: the project's deploy settings and the commands
//! built from them. Everything goes through the system `ssh` with key login.

use crate::jobs::{run_captured, Step};
use crate::recipe::{self, Detected};
use crate::util::{err, expand_home, io, quote, read_text, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// Deploy settings, shared through the project's repository.
const SHARED: &str = "fwdeck.toml";
/// The board's address differs per desk, so it lives in its own file.
const LOCAL: &str = "fwdeck.local.toml";

/// Where the program keeps its own SSH key and cloned projects.
static DATA: OnceLock<PathBuf> = OnceLock::new();

pub fn init(data: &Path) {
    let _ = DATA.set(data.to_path_buf());
}

fn own_key() -> Option<PathBuf> {
    DATA.get().map(|d| d.join("ssh").join("id_ed25519")).filter(|p| p.is_file())
}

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
    /// The command that starts the program.
    pub restart: String,
    pub stop: String,
    pub log: String,
    /// `board` compiles on the target, anything else compiles here.
    pub build_on: String,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct Config {
    pub target: Target,
    pub deploy: Deploy,
}

/// One step of a deploy and the stage (`build`, `copy`, `run`) it belongs to.
pub type Stage = (String, Step);

fn stage(name: &str, step: Step) -> Stage {
    (name.to_string(), step)
}

fn read(path: &Path) -> Result<Option<toml::Table>> {
    if !path.is_file() {
        return Ok(None);
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    read_text(path).parse().map(Some).map_err(|e| format!("{name} has a syntax error: {e}"))
}

fn section<T: serde::de::DeserializeOwned + Default>(table: &toml::Table, key: &str) -> Result<Option<T>> {
    table.get(key).map(|v| v.clone().try_into().map_err(|e| format!("[{key}] is invalid: {e}"))).transpose()
}

fn project_dir(dir: &str) -> Result<PathBuf> {
    let path = PathBuf::from(expand_home(dir.trim()));
    if dir.trim().is_empty() || !path.is_dir() {
        return err("Choose a project folder first");
    }
    Ok(path)
}

/// Settings saved in the project, with guesses for whatever is still empty.
pub fn load(dir: &str) -> Result<(Config, bool, Detected)> {
    let root = project_dir(dir)?;
    let detected = recipe::detect(&root);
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
        config.deploy = Deploy {
            build: detected.build.clone(),
            files: detected.files.clone(),
            dest: detected.dest.clone(),
            restart: detected.run.clone(),
            stop: detected.stop.clone(),
            log: detected.log.clone(),
            build_on: detected.build_on.clone(),
        };
    }
    Ok((config, saved, detected))
}

/// What the page shows about the project.
pub fn info(dir: &str, detected: &Detected) -> Value {
    let branch = project_dir(dir).ok().and_then(|root| {
        let head = read_text(root.join(".git/HEAD"));
        head.trim().strip_prefix("ref: refs/heads/").map(String::from)
    });
    json!({
        "name": detected.name, "kinds": detected.kinds, "services": detected.services,
        "git": branch.map(|b| json!({"branch": b})),
    })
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
        "ssh", "-p", &port.to_string(), "-o", "ConnectTimeout=8", "-o", "ServerAliveInterval=5",
        // A board seen for the first time is trusted; a changed key is still refused.
        "-o", "StrictHostKeyChecking=accept-new",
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

fn remote(target: &Target, command: &str) -> Result<Vec<String>> {
    let mut argv = ssh_argv(target, true)?;
    argv.push(command.into());
    Ok(argv)
}

fn remote_step(target: &Target, command: &str) -> Result<Step> {
    Ok(Step::Argv(remote(target, command)?))
}

/// The local shell line for `ssh user@host <command>`.
fn remote_line(target: &Target, command: &str) -> Result<String> {
    Ok(remote(target, command)?.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" "))
}

/// Commands that need root get `sudo -n` when the user is not root.
fn privileged(target: &Target, command: &str) -> String {
    let first = command.split_whitespace().next().unwrap_or("");
    if target.user.trim() != "root" && matches!(first, "systemctl" | "service" | "apt-get" | "apt") {
        format!("sudo -n {command}")
    } else {
        command.to_string()
    }
}

// ----------------------------------------------------------------- build

const SKIP: &[&str] = &[".git", "build", "target", "node_modules", ".pio", "__pycache__"];

fn tar_pack(root: &Path, files: &[String]) -> Result<String> {
    // cmd.exe has neither `VAR=value` prefixes nor pipefail.
    let mut pack = String::from(if cfg!(windows) { "tar -cf -" } else { "COPYFILE_DISABLE=1 tar --no-xattrs -cf -" });
    for file in files.iter().map(|f| f.trim()).filter(|f| !f.is_empty()) {
        if file == "." {
            for skip in SKIP {
                pack += &format!(" --exclude={skip}");
            }
            pack += &format!(" -C {} .", quote(&root.to_string_lossy()));
            continue;
        }
        // join keeps an absolute path as it is.
        let path = root.join(expand_home(file));
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return err(format!("Invalid file: {file}"));
        };
        let name = format!("./{}", name.to_string_lossy());
        pack += &format!(" -C {} {}", quote(&parent.to_string_lossy()), quote(&name));
    }
    Ok(pack)
}

/// Pack the files and unpack them on the board. Needs only `tar` there, and
/// replaces a running program where a plain copy fails with "Text file busy".
fn copy_step(root: &Path, config: &Config) -> Result<Step> {
    let dest = config.deploy.dest.trim();
    if dest.is_empty() {
        return err("Enter the destination folder on the board");
    }
    let pack = tar_pack(root, &config.deploy.files)?;
    let unpack = format!("mkdir -p {0} && tar -C {0} -xof -", quote(dest));
    let strict = if cfg!(windows) { "" } else { "set -o pipefail; " };
    Ok(Step::Shell(format!("{strict}{pack} | {}", remote_line(&config.target, &unpack)?)))
}

fn builds_on_board(deploy: &Deploy) -> bool {
    deploy.build_on == "board" && !deploy.build.trim().is_empty()
}

fn app_name(dir: &str) -> String {
    let path = PathBuf::from(expand_home(dir.trim()));
    recipe::safe_name(&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
}

fn board_source(dir: &str) -> String {
    format!(".fwdeck/src/{}", app_name(dir))
}

/// The architecture name Go uses for what `uname -m` prints.
fn go_arch(machine: &str) -> Option<(&'static str, &'static str)> {
    Some(match machine.trim() {
        "x86_64" | "amd64" => ("amd64", ""),
        "aarch64" | "arm64" => ("arm64", ""),
        "armv7l" | "armv7" => ("arm", "7"),
        "armv6l" => ("arm", "6"),
        "riscv64" => ("riscv64", ""),
        "i686" | "i386" => ("386", ""),
        _ => return None,
    })
}

/// `go build` on this machine for the board's CPU.
fn cross_prefix(config: &Config) -> Result<String> {
    let (ok, out) = run_captured(&remote(&config.target, "uname -m")?, Duration::from_secs(12));
    let machine = out.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("");
    if !ok {
        return err("Could not read the board's CPU architecture. Check the IP address and the SSH key.");
    }
    let Some((arch, arm)) = go_arch(machine) else { return err(format!("Unsupported architecture {machine}")) };
    let arm = if arm.is_empty() { String::new() } else { format!("GOARM={arm} ") };
    Ok(format!("GOOS=linux GOARCH={arch} {arm}CGO_ENABLED=0 "))
}

fn build_stages(dir: &str, config: &Config) -> Result<Vec<Stage>> {
    let deploy = &config.deploy;
    let build = deploy.build.trim();
    if build.is_empty() {
        return Ok(Vec::new());
    }
    let root = project_dir(dir)?;
    if builds_on_board(deploy) {
        let src = board_source(dir);
        let pack = tar_pack(&root, &[".".into()])?;
        let unpack = format!("mkdir -p {0} && tar -C {0} -xof -", quote(&src));
        let strict = if cfg!(windows) { "" } else { "set -o pipefail; " };
        return Ok(vec![
            stage("build", Step::Shell(format!("{strict}{pack} | {}", remote_line(&config.target, &unpack)?))),
            stage("build", remote_step(&config.target, &format!("cd {} && {build}", quote(&src)))?),
        ]);
    }
    let prefix = if build.starts_with("go ") && !cfg!(windows) { cross_prefix(config)? } else { String::new() };
    Ok(vec![stage("build", Step::Shell(format!("cd {} && {prefix}{build}", quote(&root.to_string_lossy()))))])
}

fn copy_stages(dir: &str, config: &Config) -> Result<Vec<Stage>> {
    let deploy = &config.deploy;
    let files: Vec<&str> = deploy.files.iter().map(|f| f.trim()).filter(|f| !f.is_empty()).collect();
    if files.is_empty() {
        return Ok(Vec::new());
    }
    let dest = deploy.dest.trim();
    if dest.is_empty() {
        return err("Enter the destination folder on the board");
    }
    if builds_on_board(deploy) {
        // The files are already on the board, inside the build folder.
        let names: Vec<String> = files.iter().map(|f| quote(f)).collect();
        let removals: Vec<String> = files
            .iter()
            .map(|f| format!("rm -f \"$D\"/{}", quote(f.rsplit('/').next().unwrap_or(f))))
            .collect();
        let script = format!(
            "mkdir -p {dest} && D=$(cd {dest} && pwd) && cd {src} && {rm} && cp {files} \"$D\"/",
            dest = quote(dest),
            src = quote(&board_source(dir)),
            rm = removals.join(" && "),
            files = names.join(" ")
        );
        return Ok(vec![stage("copy", remote_step(&config.target, &script)?)]);
    }
    Ok(vec![stage("copy", copy_step(&project_dir(dir)?, config)?)])
}

// ------------------------------------------------------------------- run

fn log_path(dir: &str) -> String {
    format!("/tmp/fwdeck-{}.log", app_name(dir))
}

fn pid_path(dir: &str) -> String {
    format!("/tmp/fwdeck-{}.pid", app_name(dir))
}

/// Services and containers manage themselves; anything else is started in the
/// background by us.
fn is_managed(command: &str) -> bool {
    matches!(command.split_whitespace().next(), Some("systemctl" | "service" | "docker" | "podman" | "sudo"))
}

fn kill_own(dir: &str) -> String {
    let pid = pid_path(dir);
    format!("{{ [ -f {pid} ] && kill -- -$(cat {pid}) 2>/dev/null; rm -f {pid}; }}")
}

fn enter(dest: &str) -> String {
    if dest.trim().is_empty() { "true".into() } else { format!("cd {} 2>/dev/null", quote(dest.trim())) }
}

fn run_script(config: &Config, dir: &str) -> String {
    let deploy = &config.deploy;
    let command = deploy.restart.trim();
    if is_managed(command) {
        return format!("{}; {}", enter(&deploy.dest), privileged(&config.target, command));
    }
    let (log, pid) = (quote(&log_path(dir)), quote(&pid_path(dir)));
    format!(
        "{enter}; {kill}; (setsid sh -c {cmd} >{log} 2>&1 </dev/null & echo $! >{pid}); sleep 1; \
         if kill -0 $(cat {pid}) 2>/dev/null; then echo \"● Running, PID $(cat {pid})\"; \
         else echo \"✗ The program exited immediately. Log:\"; tail -n 20 {log}; exit 1; fi",
        enter = enter(&deploy.dest),
        kill = kill_own(dir),
        cmd = quote(command)
    )
}

fn stop_script(config: &Config, dir: &str) -> Result<String> {
    let deploy = &config.deploy;
    let stop = deploy.stop.trim();
    if !stop.is_empty() {
        return Ok(format!("{}; {}", enter(&deploy.dest), privileged(&config.target, stop)));
    }
    let run = deploy.restart.trim();
    if let Some(rest) = run.strip_prefix("systemctl restart ") {
        return Ok(privileged(&config.target, &format!("systemctl stop {rest}")));
    }
    if is_managed(run) {
        return err("No stop command. Add one under Commands.");
    }
    Ok(format!("{}; echo \"■ Stopped\"", kill_own(dir)))
}

fn log_script(config: &Config, dir: &str) -> Result<String> {
    let log = config.deploy.log.trim();
    if !log.is_empty() {
        return Ok(format!("{}; {}", enter(&config.deploy.dest), privileged(&config.target, log)));
    }
    if config.deploy.restart.trim().is_empty() {
        return err("No run command, so there is no log");
    }
    Ok(format!("touch {0} && tail -n 200 -F {0}", quote(&log_path(dir))))
}

/// Packages `apt` can install for the tools a build may miss.
fn apt_package(tool: &str) -> Option<&'static str> {
    Some(match tool {
        "cmake" => "cmake",
        "make" => "make",
        "gcc" => "gcc",
        "g++" => "g++",
        "cargo" => "cargo",
        "go" => "golang",
        "python3" => "python3",
        "pip3" => "python3-pip",
        "node" => "nodejs",
        "npm" => "npm",
        "git" => "git",
        "ninja" => "ninja-build",
        "meson" => "meson",
        "docker" => "docker.io",
        _ => return None,
    })
}

fn install_stages(config: &Config, tools: &[String]) -> Result<Vec<Stage>> {
    let mut packages: Vec<&str> = Vec::new();
    for tool in tools {
        let package = apt_package(tool).ok_or_else(|| format!("No package for {tool}"))?;
        if !packages.contains(&package) {
            packages.push(package);
        }
    }
    if packages.is_empty() {
        return err("No package selected to install");
    }
    let sudo = if config.target.user.trim() == "root" { "" } else { "sudo -n " };
    let script = format!(
        "{sudo}apt-get update -qq && {sudo}env DEBIAN_FRONTEND=noninteractive apt-get install -y {}",
        packages.join(" ")
    );
    Ok(vec![stage("", remote_step(&config.target, &script)?)])
}

/// Commands for one of the deploy buttons.
pub fn plan(dir: &str, config: &Config, action: &str, packages: &[String]) -> Result<Vec<Stage>> {
    let deploy = &config.deploy;
    let one = |script: Result<String>| Ok(vec![stage("", remote_step(&config.target, &script?)?)]);
    match action {
        "all" => {
            let mut steps = build_stages(dir, config)?;
            steps.extend(copy_stages(dir, config)?);
            if !deploy.restart.trim().is_empty() {
                steps.push(stage("run", remote_step(&config.target, &run_script(config, dir))?));
            }
            if steps.is_empty() {
                return err("Nothing to do: the build and run commands for this project were not recognised");
            }
            Ok(steps)
        }
        "build" => {
            let steps = build_stages(dir, config)?;
            if steps.is_empty() { err("This project needs no build") } else { Ok(steps) }
        }
        "deploy" => {
            let steps = copy_stages(dir, config)?;
            if steps.is_empty() { err("No files to copy to the board") } else { Ok(steps) }
        }
        "run" | "restart" => {
            if deploy.restart.trim().is_empty() {
                return err("No run command");
            }
            Ok(vec![stage("run", remote_step(&config.target, &run_script(config, dir))?)])
        }
        "stop" => one(stop_script(config, dir)),
        "log" => one(log_script(config, dir)),
        "journal" => one(Ok("journalctl -f -n 200".into())),
        "dmesg" => one(Ok("dmesg -w".into())),
        "install" => install_stages(config, packages),
        _ => err("Unsupported command"),
    }
}

// ----------------------------------------------------------------- probe

/// Tools a project needs on the board, judged from its commands.
fn needed_tools(deploy: &Deploy) -> Vec<&'static str> {
    let mut tools: Vec<&'static str> = Vec::new();
    let mut need = |names: &[&'static str]| {
        for name in names {
            if !tools.contains(name) {
                tools.push(name);
            }
        }
    };
    let build = deploy.build.as_str();
    if builds_on_board(deploy) {
        if build.contains("cmake") {
            need(&["cmake", "make", "gcc"]);
        }
        if build.split_whitespace().next() == Some("make") {
            need(&["make", "gcc"]);
        }
        if build.contains("cargo") {
            need(&["cargo", "gcc"]);
        }
        if build.contains("go build") {
            need(&["go"]);
        }
        if build.contains("meson") || build.contains("ninja") {
            need(&["meson", "ninja", "gcc"]);
        }
    }
    let run = deploy.restart.as_str();
    for (word, tool) in [("python3", "python3"), ("pip3", "pip3"), ("npm", "npm"), ("docker", "docker")] {
        if run.split(|c: char| c.is_whitespace() || c == '&' || c == ';').any(|w| w == word) {
            need(&[tool]);
        }
    }
    tools
}

const PROBE_TOOLS: &[&str] = &["cmake", "make", "gcc", "g++", "cargo", "go", "python3", "pip3", "node", "npm", "git", "ninja", "meson", "docker"];

fn probe_script() -> String {
    format!(
        "uname -m; ( . /etc/os-release 2>/dev/null && echo \"$PRETTY_NAME\" ) || echo Linux; \
         for t in {}; do command -v $t >/dev/null 2>&1 && echo \"T:$t\"; done",
        PROBE_TOOLS.join(" ")
    )
}

/// Parse what `probe_script` printed.
fn parse_probe(output: &str) -> (String, String, Vec<String>) {
    let mut plain_lines = Vec::new();
    let mut tools = Vec::new();
    for line in output.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match line.strip_prefix("T:") {
            Some(tool) => tools.push(tool.to_string()),
            None => plain_lines.push(line.to_string()),
        }
    }
    // Banners and warnings may come first: the two lines before the tools are ours.
    let count = plain_lines.len();
    let (arch, os) = if count >= 2 { (plain_lines[count - 2].clone(), plain_lines[count - 1].clone()) } else { Default::default() };
    (arch, os, tools)
}

fn failure_state(output: &str) -> (&'static str, &'static str) {
    let text = output.to_lowercase();
    if text.contains("permission denied") || text.contains("no more authentication methods") {
        ("need_key", "The board does not have the SSH key yet")
    } else if text.contains("remote host identification has changed") {
        ("unreachable", "The board's key has changed. Remove the old entry from ~/.ssh/known_hosts")
    } else {
        ("unreachable", "Cannot connect to the board")
    }
}

pub fn probe(config: &Config) -> Value {
    let argv = match remote(&config.target, &probe_script()) {
        Ok(argv) => argv,
        Err(message) => return json!({"state": "bad_target", "message": message, "missing": [], "arch": "", "os": ""}),
    };
    let (ok, output) = run_captured(&argv, Duration::from_secs(15));
    if !ok {
        let (state, message) = failure_state(&output);
        return json!({"state": state, "message": message, "missing": [], "arch": "", "os": ""});
    }
    let (arch, os, tools) = parse_probe(&output);
    let missing: Vec<&str> = needed_tools(&config.deploy).into_iter().filter(|t| !tools.iter().any(|f| f == t)).collect();
    json!({"state": "ok", "arch": arch, "os": os, "missing": missing, "tools": tools, "message": ""})
}

// ------------------------------------------------------ key and sources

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
    if crate::chips::find_tool("ssh-copy-id").is_some() {
        return Ok(["ssh-copy-id", "-i", &public, "-o", "StrictHostKeyChecking=accept-new", "-p", &port.to_string(), &destination]
            .map(String::from)
            .to_vec());
    }
    let remote_command = "mkdir -p ~/.ssh && chmod 700 ~/.ssh && cat >> ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys";
    let line = format!(
        "cat {} | ssh -p {port} -o StrictHostKeyChecking=accept-new {} {}",
        quote(&public),
        quote(&destination),
        quote(remote_command)
    );
    Ok(if cfg!(windows) { vec!["cmd".into(), "/C".into(), line] } else { vec!["sh".into(), "-c".into(), line] })
}

fn clone_url_ok(url: &str) -> bool {
    let schemes = ["https://", "http://", "ssh://", "git@"];
    url.len() <= 300
        && !url.starts_with('-')
        && !url.contains(char::is_whitespace)
        && schemes.iter().any(|s| url.starts_with(s))
}

fn repo_name(url: &str) -> String {
    let last = url.trim_end_matches('/').rsplit(|c| c == '/' || c == ':').next().unwrap_or("");
    recipe::safe_name(last.strip_suffix(".git").unwrap_or(last))
}

/// Download a project, or update it when it was downloaded before.
pub fn clone(url: &str) -> Result<String> {
    let url = url.trim();
    if !clone_url_ok(url) {
        return err("Invalid Git link. Use an https://... or git@... link");
    }
    let sources = DATA.get().ok_or("No data folder")?.join("sources");
    io(std::fs::create_dir_all(&sources))?;
    let hash: String = Sha256::digest(url.as_bytes()).iter().take(3).map(|b| format!("{b:02x}")).collect();
    let dest = sources.join(format!("{}-{hash}", repo_name(url)));
    let path = dest.to_string_lossy().into_owned();
    // No question may reach a terminal that does not exist.
    let mut argv: Vec<String> = if cfg!(windows) {
        Vec::new()
    } else {
        ["env", "GIT_TERMINAL_PROMPT=0", "GIT_SSH_COMMAND=ssh -o BatchMode=yes -o StrictHostKeyChecking=accept-new"]
            .map(String::from)
            .to_vec()
    };
    if dest.join(".git").exists() {
        argv.extend(["git", "-C", &path, "pull", "--ff-only"].map(String::from));
        // An update that fails still leaves a usable copy.
        let _ = run_captured(&argv, Duration::from_secs(120));
        return Ok(path);
    }
    argv.extend(["git", "clone", "--depth", "1", "--", url, &path].map(String::from));
    let (ok, output) = run_captured(&argv, Duration::from_secs(180));
    if !ok {
        let tail: Vec<&str> = output.lines().rev().take(3).collect();
        return err(format!("Could not download the project: {}", tail.into_iter().rev().collect::<Vec<_>>().join(" ").trim()));
    }
    Ok(path)
}

// ------------------------------------------------------------ file copy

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::TempDir;

    fn board() -> Config {
        let mut c = Config::default();
        c.target = Target { host: "10.0.0.2".into(), user: "root".into(), port: 0, key: String::new() };
        c
    }

    fn labels(steps: &[Stage]) -> Vec<&str> {
        steps.iter().map(|(l, _)| l.as_str()).collect()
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
        let temp = TempDir::new();
        let dir = temp.0.join("proj");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Makefile"), "all:\n").unwrap();
        std::fs::write(dir.join("app.service"), "").unwrap();
        let path = dir.to_string_lossy().into_owned();

        let (guess, saved, _) = load(&path).unwrap();
        assert!(!saved);
        assert_eq!(guess.deploy.build, "make");
        assert_eq!(guess.deploy.restart, "systemctl restart app");

        let mut config = board();
        config.deploy.files = vec!["app".into()];
        config.deploy.dest = "/opt".into();
        config.deploy.restart = "systemctl restart app".into();
        save(&path, &config).unwrap();
        assert!(!read_text(dir.join(SHARED)).contains("10.0.0.2"));
        let (back, saved, _) = load(&path).unwrap();
        assert!(saved);
        assert_eq!(back.target.host, "10.0.0.2");
        assert_eq!(back.deploy.files, ["app"]);
        // Copy, then restart: no build command was saved.
        assert_eq!(labels(&plan(&path, &back, "all", &[]).unwrap()), ["copy", "run"]);
    }

    #[test]
    fn cmake_project_builds_on_the_board_in_three_stages() {
        let temp = TempDir::new();
        let dir = temp.0.join("gw");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("CMakeLists.txt"), "project(gw)\nadd_executable(gw main.c)\n").unwrap();
        let path = dir.to_string_lossy().into_owned();
        let (mut config, _, _) = load(&path).unwrap();
        config.target = board().target;
        let steps = plan(&path, &config, "all", &[]).unwrap();
        assert_eq!(labels(&steps), ["build", "build", "copy", "run"]);
        let shown: Vec<String> = steps.iter().map(|(_, s)| s.shown()).collect();
        assert!(shown[1].contains("cmake -B build"), "{}", shown[1]);
        assert!(shown[2].contains("cp build/gw"), "{}", shown[2]);
        assert!(shown[3].contains("setsid"), "{}", shown[3]);
    }

    #[test]
    fn managed_commands_run_directly_and_others_in_the_background() {
        let mut config = board();
        config.deploy.dest = "/opt/gw".into();
        config.deploy.restart = "systemctl restart gw".into();
        assert!(!run_script(&config, "/x/gw").contains("setsid"));
        config.deploy.restart = "./gw --port 80".into();
        let script = run_script(&config, "/x/gw");
        assert!(script.contains("setsid") && script.contains("/tmp/fwdeck-gw.pid"));
        assert!(stop_script(&config, "/x/gw").unwrap().contains("kill --"));
    }

    #[test]
    fn non_root_users_get_sudo_for_services_only() {
        let mut config = board();
        config.target.user = "pi".into();
        assert_eq!(privileged(&config.target, "systemctl restart gw"), "sudo -n systemctl restart gw");
        assert_eq!(privileged(&config.target, "./gw"), "./gw");
    }

    #[test]
    fn stop_without_a_command_is_refused_for_containers() {
        let mut config = board();
        config.deploy.restart = "docker compose up -d".into();
        assert!(stop_script(&config, "/x/gw").is_err());
        config.deploy.stop = "docker compose down".into();
        assert!(stop_script(&config, "/x/gw").is_ok());
    }

    #[test]
    fn probe_output_is_parsed_after_a_login_banner() {
        let (arch, os, tools) = parse_probe("Welcome to Debian!\naarch64\nDebian GNU/Linux 12 (bookworm)\nT:git\nT:make\n");
        assert_eq!((arch.as_str(), os.as_str()), ("aarch64", "Debian GNU/Linux 12 (bookworm)"));
        assert_eq!(tools, ["git", "make"]);
    }

    #[test]
    fn missing_tools_follow_the_build_command() {
        let mut deploy = Deploy { build: "cmake -B build && cmake --build build".into(), build_on: "board".into(), ..Default::default() };
        assert_eq!(needed_tools(&deploy), ["cmake", "make", "gcc"]);
        deploy.build_on = "local".into();
        assert!(needed_tools(&deploy).is_empty());
        deploy.restart = "pip3 install -r r.txt && python3 app.py".into();
        assert_eq!(needed_tools(&deploy), ["python3", "pip3"]);
    }

    #[test]
    fn failures_are_classified() {
        assert_eq!(failure_state("root@x: Permission denied (publickey,password).").0, "need_key");
        assert_eq!(failure_state("ssh: connect to host x port 22: Connection refused").0, "unreachable");
    }

    #[test]
    fn git_links_are_checked() {
        assert!(clone_url_ok("https://github.com/acme/app.git"));
        assert!(clone_url_ok("git@github.com:acme/app.git"));
        for bad in ["--upload-pack=x", "file:///etc", "https://a b", "ext::sh -c x", ""] {
            assert!(!clone_url_ok(bad), "{bad}");
        }
        assert_eq!(repo_name("git@github.com:acme/app.git"), "app");
        assert_eq!(repo_name("https://github.com/acme/edge-gw/"), "edge-gw");
    }

    #[test]
    fn go_arch_names() {
        assert_eq!(go_arch("aarch64"), Some(("arm64", "")));
        assert_eq!(go_arch("armv7l"), Some(("arm", "7")));
        assert_eq!(go_arch("sparc"), None);
    }

    #[test]
    fn install_only_known_tools() {
        let config = board();
        assert!(install_stages(&config, &["cmake".into(), "go".into()]).is_ok());
        assert!(install_stages(&config, &["cmake; rm -rf /".into()]).is_err());
        assert!(install_stages(&config, &[]).is_err());
    }
    /// The scripts normally run on the board; a local shell checks their logic.
    #[cfg(unix)]
    #[test]
    fn run_and_stop_scripts_work_in_a_real_shell() {
        let temp = TempDir::new();
        temp.write("bin/setsid", b"#!/usr/bin/perl\nuse POSIX qw(setsid);\nsetsid();\nexec @ARGV;\n");
        std::process::Command::new("chmod").arg("+x").arg(temp.0.join("bin/setsid")).status().unwrap();
        let app = temp.0.join(format!("fwtest{}", std::process::id()));
        let dir = app.to_string_lossy().into_owned();
        let mut config = board();
        config.deploy.dest = temp.0.to_string_lossy().into_owned();
        config.deploy.restart = "echo hello-from-app; sleep 30".into();
        let sh = |script: &str| {
            let path = format!("{}:{}", temp.0.join("bin").display(), std::env::var("PATH").unwrap());
            let out = std::process::Command::new("sh").arg("-c").arg(script).env("PATH", path).output().unwrap();
            (out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned())
        };
        let (ok, out) = sh(&run_script(&config, &dir));
        assert!(ok && out.contains("Running, PID"), "{out}");
        assert!(read_text(log_path(&dir)).contains("hello-from-app"));
        let pid = read_text(pid_path(&dir)).trim().to_string();
        assert!(sh(&format!("kill -0 {pid}")).0);
        let (ok, out) = sh(&stop_script(&config, &dir).unwrap());
        assert!(ok && out.contains("Stopped"), "{out}");
        std::thread::sleep(Duration::from_millis(300));
        assert!(!sh(&format!("kill -0 {pid} 2>/dev/null")).0, "process still alive");
        // A program that dies at once is reported with its log.
        config.deploy.restart = "echo boom; exit 3".into();
        let (ok, out) = sh(&run_script(&config, &dir));
        assert!(!ok && out.contains("boom"), "{out}");
        let _ = std::fs::remove_file(log_path(&dir));
        let _ = std::fs::remove_file(pid_path(&dir));
    }
}
