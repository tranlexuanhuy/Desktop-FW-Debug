//! Self update from GitHub Releases. Only the desktop window can update;
//! `--serve` mode always reports that there is nothing new.

use crate::util::{err, Result};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Status {
    /// "none", "checking", "available", "downloading", "ready" or "installing".
    state: &'static str,
    version: String,
    percent: u64,
    error: String,
}

#[derive(Default)]
pub struct Updates {
    status: Mutex<Status>,
    #[cfg(feature = "app")]
    found: Mutex<Option<tauri_plugin_updater::Update>>,
    #[cfg(feature = "app")]
    package: Mutex<Vec<u8>>,
    #[cfg(feature = "app")]
    window: std::sync::OnceLock<tauri::AppHandle>,
}

impl Updates {
    fn set(&self, state: &'static str, error: String) {
        let mut status = self.status.lock().unwrap();
        status.state = state;
        status.error = error;
    }

    pub fn status(&self) -> Value {
        let s = self.status.lock().unwrap();
        let state = if s.state.is_empty() { "none" } else { s.state };
        json!({"state": state, "version": s.version, "current": env!("CARGO_PKG_VERSION"), "percent": s.percent, "error": s.error})
    }
}

#[cfg(feature = "app")]
impl Updates {
    /// Ask GitHub once for a newer version. Being offline is not an error.
    pub fn check(self: &Arc<Self>, window: tauri::AppHandle, before_exit: impl Fn() + Send + Sync + 'static) {
        use tauri_plugin_updater::UpdaterExt;
        let _ = self.window.set(window.clone());
        self.set("checking", String::new());
        let updates = self.clone();
        tauri::async_runtime::spawn(async move {
            let found = match window.updater_builder().on_before_exit(before_exit).build() {
                Ok(updater) => updater.check().await,
                Err(e) => Err(e),
            };
            match found {
                Ok(Some(update)) => {
                    updates.status.lock().unwrap().version = update.version.clone();
                    *updates.found.lock().unwrap() = Some(update);
                    updates.set("available", String::new());
                }
                Ok(None) => updates.set("none", String::new()),
                Err(e) => {
                    eprintln!("Could not check for updates: {e}");
                    updates.set("none", String::new());
                }
            }
        });
    }

    pub fn download(self: &Arc<Self>) -> Result<()> {
        let Some(update) = self.found.lock().unwrap().clone() else { return err("No update available") };
        {
            let mut status = self.status.lock().unwrap();
            if status.state != "available" {
                return Ok(());
            }
            status.state = "downloading";
            status.percent = 0;
            status.error.clear();
        }
        let updates = self.clone();
        tauri::async_runtime::spawn(async move {
            let mut done = 0u64;
            let progress = updates.clone();
            let result = update
                .download(
                    move |chunk, total| {
                        done += chunk as u64;
                        if let Some(total) = total.filter(|t| *t > 0) {
                            progress.status.lock().unwrap().percent = (done * 100 / total).min(100);
                        }
                    },
                    || {},
                )
                .await;
            match result {
                Ok(bytes) => {
                    *updates.package.lock().unwrap() = bytes;
                    updates.set("ready", String::new());
                }
                Err(e) => updates.set("available", format!("Download failed: {e}")),
            }
        });
        Ok(())
    }

    /// Replace the app with the downloaded version and start it again.
    pub fn install(self: &Arc<Self>) -> Result<()> {
        let (Some(update), Some(window)) = (self.found.lock().unwrap().clone(), self.window.get().cloned()) else {
            return err("The update has not been downloaded");
        };
        {
            let mut status = self.status.lock().unwrap();
            if status.state != "ready" {
                return err("The update has not been downloaded");
            }
            status.state = "installing";
        }
        let updates = self.clone();
        std::thread::spawn(move || {
            // Let the reply reach the page first. On Windows `install` ends this process.
            std::thread::sleep(std::time::Duration::from_millis(300));
            let package = updates.package.lock().unwrap().clone();
            match update.install(package) {
                Ok(()) => window.request_restart(),
                Err(e) => updates.set("ready", format!("Install failed: {e}")),
            }
        });
        Ok(())
    }
}

#[cfg(not(feature = "app"))]
impl Updates {
    pub fn download(self: &Arc<Self>) -> Result<()> {
        err("This build cannot update itself")
    }
    pub fn install(self: &Arc<Self>) -> Result<()> {
        err("This build cannot update itself")
    }
}
