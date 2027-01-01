//! What the page cannot do itself: folder dialog and writing to Downloads.

use crate::util::{self, err, io, Result};
use serde_json::{json, Value};
use std::path::PathBuf;

/// Reduce a name from the page to one safe file name.
pub fn safe_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let clean: String = base.chars().map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' }).collect();
    if clean.trim_matches('.').is_empty() {
        "file.bin".into()
    } else {
        clean
    }
}

pub fn pick_folder() -> Result<Value> {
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
    let dir = if out.status.success() {
        String::from_utf8_lossy(&out.stdout).trim().trim_end_matches('/').to_string()
    } else {
        String::new()
    };
    Ok(json!({"dir": dir}))
}

/// The app window cannot download files itself, so write them to ~/Downloads.
pub fn save_to_downloads(name: &str, content: &str) -> Result<Value> {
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
    fn upload_names_cannot_leave_the_folder() {
        assert_eq!(safe_name("../../etc/pass wd"), "pass_wd");
        assert_eq!(safe_name(".."), "file.bin");
    }
}
