use super::config::*;
use super::plan::*;
use super::probe::*;
use super::source::*;
use super::ssh::*;
use crate::util::read_text;
use crate::util::TempDir;
use std::time::Duration;

fn board() -> Config {
    Config { target: Target { host: "10.0.0.2".into(), user: "root".into(), port: 0, key: String::new() }, ..Default::default() }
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
    let mut deploy =
        Deploy { build: "cmake -B build && cmake --build build".into(), build_on: "board".into(), ..Default::default() };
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
