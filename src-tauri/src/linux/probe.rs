//! Ask the board what it is and which build tools it lacks.

use super::config::{Config, Deploy};
use super::plan::builds_on_board;
use super::ssh::remote;
use crate::process::jobs::run_captured;
use serde_json::{json, Value};
use std::time::Duration;

/// Tools a project needs on the board, judged from its commands.
pub(super) fn needed_tools(deploy: &Deploy) -> Vec<&'static str> {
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

const PROBE_TOOLS: &[&str] =
    &["cmake", "make", "gcc", "g++", "cargo", "go", "python3", "pip3", "node", "npm", "git", "ninja", "meson", "docker"];

fn probe_script() -> String {
    format!(
        "uname -m; ( . /etc/os-release 2>/dev/null && echo \"$PRETTY_NAME\" ) || echo Linux; \
         for t in {}; do command -v $t >/dev/null 2>&1 && echo \"T:$t\"; done",
        PROBE_TOOLS.join(" ")
    )
}

/// Parse what `probe_script` printed.
pub(super) fn parse_probe(output: &str) -> (String, String, Vec<String>) {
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
    let (arch, os) =
        if count >= 2 { (plain_lines[count - 2].clone(), plain_lines[count - 1].clone()) } else { Default::default() };
    (arch, os, tools)
}

pub(super) fn failure_state(output: &str) -> (&'static str, &'static str) {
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
