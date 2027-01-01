//! Download a project from a Git link.

use super::recipe;
use super::ssh::data_dir;
use crate::process::jobs::run_captured;
use crate::util::{err, io, Result};
use sha2::{Digest, Sha256};
use std::time::Duration;

pub(super) fn clone_url_ok(url: &str) -> bool {
    let schemes = ["https://", "http://", "ssh://", "git@"];
    url.len() <= 300 && !url.starts_with('-') && !url.contains(char::is_whitespace) && schemes.iter().any(|s| url.starts_with(s))
}

pub(super) fn repo_name(url: &str) -> String {
    let last = url.trim_end_matches('/').rsplit(['/', ':']).next().unwrap_or("");
    recipe::safe_name(last.strip_suffix(".git").unwrap_or(last))
}

/// Download a project, or update it when it was downloaded before.
pub fn clone(url: &str) -> Result<String> {
    let url = url.trim();
    if !clone_url_ok(url) {
        return err("Invalid Git link. Use an https://... or git@... link");
    }
    let sources = data_dir().ok_or("No data folder")?.join("sources");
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
