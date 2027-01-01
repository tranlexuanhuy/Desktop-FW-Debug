//! The commands behind the Build, Deploy, Run, Stop and Log buttons.

use super::config::{project_dir, Config, Deploy};
use super::recipe;
use super::ssh::{privileged, remote, remote_line, remote_step};
use crate::process::jobs::{run_captured, Step};
use crate::util::{err, expand_home, quote, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// One step of a deploy and the stage (`build`, `copy`, `run`) it belongs to.
pub type Stage = (String, Step);

fn stage(name: &str, step: Step) -> Stage {
    (name.to_string(), step)
}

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

pub(super) fn builds_on_board(deploy: &Deploy) -> bool {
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
pub(super) fn go_arch(machine: &str) -> Option<(&'static str, &'static str)> {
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
        let removals: Vec<String> =
            files.iter().map(|f| format!("rm -f \"$D\"/{}", quote(f.rsplit('/').next().unwrap_or(f)))).collect();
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

pub(super) fn log_path(dir: &str) -> String {
    format!("/tmp/fwdeck-{}.log", app_name(dir))
}

pub(super) fn pid_path(dir: &str) -> String {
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
    if dest.trim().is_empty() {
        "true".into()
    } else {
        format!("cd {} 2>/dev/null", quote(dest.trim()))
    }
}

pub(super) fn run_script(config: &Config, dir: &str) -> String {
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

pub(super) fn stop_script(config: &Config, dir: &str) -> Result<String> {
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

pub(super) fn install_stages(config: &Config, tools: &[String]) -> Result<Vec<Stage>> {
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
    let script =
        format!("{sudo}apt-get update -qq && {sudo}env DEBIAN_FRONTEND=noninteractive apt-get install -y {}", packages.join(" "));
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
            if steps.is_empty() {
                err("This project needs no build")
            } else {
                Ok(steps)
            }
        }
        "deploy" => {
            let steps = copy_stages(dir, config)?;
            if steps.is_empty() {
                err("No files to copy to the board")
            } else {
                Ok(steps)
            }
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
