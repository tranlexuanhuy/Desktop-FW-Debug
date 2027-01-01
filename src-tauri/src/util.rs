//! Small helpers shared by the other modules.

use std::fs;
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, String>;

pub fn err<T>(message: impl Into<String>) -> Result<T> {
    Err(message.into())
}

pub fn io<T>(result: std::io::Result<T>) -> Result<T> {
    result.map_err(|e| e.to_string())
}

pub fn home() -> String {
    std::env::var(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).unwrap_or_default()
}

/// `cd` for a shell line. cmd.exe needs /d to change drive.
pub const CD: &str = if cfg!(windows) { "cd /d" } else { "cd" };

pub fn hex(value: u64) -> String {
    format!("{value:#x}")
}

/// A Command that never flashes a console window on Windows.
pub fn command(program: &str) -> std::process::Command {
    #[allow(unused_mut)]
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

pub fn expand_home(path: &str) -> String {
    match path.strip_prefix('~') {
        Some(rest) => format!("{}{}", home(), rest),
        None => path.to_string(),
    }
}

/// Quote one argument for the shell (/bin/sh, or cmd.exe on Windows).
pub fn quote(arg: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || "@%+=:,./-_".contains(c) || (cfg!(windows) && c == '\\');
    if !arg.is_empty() && arg.chars().all(safe) {
        arg.to_string()
    } else if cfg!(windows) {
        format!("\"{}\"", arg.replace('"', "\"\""))
    } else {
        format!("'{}'", arg.replace('\'', "'\"'\"'"))
    }
}

pub fn join_command(argv: &[String]) -> String {
    argv.iter().map(|a| quote(a)).collect::<Vec<_>>().join(" ")
}

fn wildcard(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((head, tail)) => name.len() >= head.len() + tail.len() && name.starts_with(head) && name.ends_with(tail),
    }
}

/// Expand an absolute path where each component may hold one `*`.
pub fn glob(pattern: &str) -> Vec<PathBuf> {
    use std::path::Component;
    let mut found = vec![PathBuf::new()];
    for component in Path::new(pattern).components() {
        // Drive letter and root are taken as they are.
        let Component::Normal(part) = component else {
            found.iter_mut().for_each(|base| base.push(component.as_os_str()));
            continue;
        };
        let part = part.to_string_lossy();
        let mut next = Vec::new();
        for base in &found {
            if part.contains('*') {
                for entry in fs::read_dir(base).into_iter().flatten().flatten() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if !name.starts_with('.') && wildcard(&part, &name) {
                        next.push(entry.path());
                    }
                }
            } else if base.join(&*part).exists() {
                next.push(base.join(&*part));
            }
        }
        found = next;
    }
    found.sort();
    found
}

/// All files below `root` (a few levels deep) with exactly this name.
pub fn find_files(root: &Path, name: &str, depth: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() && depth > 0 {
            found.extend(find_files(&path, name, depth - 1));
        } else if entry.file_name() == name {
            found.push(path);
        }
    }
    found
}

pub fn read_text(path: impl AsRef<Path>) -> String {
    fs::read(path).map(|b| String::from_utf8_lossy(&b[..b.len().min(1_000_000)]).into_owned()).unwrap_or_default()
}

pub fn read_head(path: &Path, count: usize) -> Result<Vec<u8>> {
    use std::io::Read;
    let mut data = Vec::new();
    io(io(fs::File::open(path))?.take(count as u64).read_to_end(&mut data))?;
    Ok(data)
}

/// Terminal bytes are sent to the page as base64 so nothing is re-encoded.
pub fn base64(data: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | (b as u32) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() { TABLE[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
pub fn unbase64(text: &str) -> Vec<u8> {
    let (mut out, mut bits, mut count) = (Vec::new(), 0u32, 0);
    for c in text.bytes().filter(|&c| c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            _ => 63,
        };
        bits = bits << 6 | v as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    out
}

pub fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

pub fn random_hex(bytes: usize) -> String {
    let mut data = vec![0u8; bytes];
    // Without randomness the access token would be guessable, so give up.
    getrandom::fill(&mut data).expect("cannot get random bytes");
    data.iter().map(|b| format!("{b:02x}")).collect()
}

/// Apps started from Finder get a bare PATH, so add the usual tool folders.
pub fn extend_path() {
    let home = PathBuf::from(home());
    let mut parts: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    let extras: &[&str] = if cfg!(windows) {
        &[".cargo/bin", ".local/bin", ".platformio/penv/Scripts"]
    } else {
        &["/opt/homebrew/bin", "/usr/local/bin", ".cargo/bin", ".local/bin", ".platformio/penv/bin"]
    };
    for extra in extras {
        // join keeps an absolute path as it is.
        let path = home.join(extra);
        if !parts.contains(&path) {
            parts.push(path);
        }
    }
    if let Ok(joined) = std::env::join_paths(parts) {
        std::env::set_var("PATH", joined);
    }
}

#[cfg(test)]
pub struct TempDir(pub PathBuf);

#[cfg(test)]
impl TempDir {
    pub fn new() -> Self {
        let path = std::env::temp_dir().join(format!("fwdeck-test-{}", random_hex(6)));
        fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    pub fn write(&self, name: &str, data: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, data).unwrap();
        path
    }
}

#[cfg(test)]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod base64_tests {
    #[test]
    fn matches_the_standard_alphabet() {
        for (plain, coded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("hello", "aGVsbG8=")] {
            assert_eq!(super::base64(plain.as_bytes()), coded);
            assert_eq!(super::unbase64(coded), plain.as_bytes());
        }
    }
}
