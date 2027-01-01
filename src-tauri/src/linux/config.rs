//! Deploy settings of a Linux project, shared through `fwdeck.toml`.

use super::recipe::{self, Detected};
use crate::util::{err, expand_home, io, read_text, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Deploy settings, shared through the project's repository.
pub(super) const SHARED: &str = "fwdeck.toml";

/// The board's address differs per desk, so it lives in its own file.
pub(super) const LOCAL: &str = "fwdeck.local.toml";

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

pub(super) fn project_dir(dir: &str) -> Result<PathBuf> {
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
    for (file, key, value) in
        [(SHARED, "deploy", toml::Value::try_from(&config.deploy)), (LOCAL, "target", toml::Value::try_from(&config.target))]
    {
        let path = root.join(file);
        let mut table = read(&path)?.unwrap_or_default();
        table.insert(key.into(), value.map_err(|e| e.to_string())?);
        let text = toml::to_string_pretty(&table).map_err(|e| e.to_string())?;
        io(std::fs::write(path, text))?;
    }
    Ok(())
}
