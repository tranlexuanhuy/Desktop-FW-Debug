//! Guess how to build, copy and run a project from the files in its folder.
//!
//! Nothing here touches the network or the board: it only reads the project.

use crate::util::{glob, quote, read_text};
use regex::Regex;
use serde::Serialize;
use std::path::Path;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Kind {
    pub id: &'static str,
    pub label: String,
}

/// What was recognised. Empty strings mean "nothing to do" or "use the default".
#[derive(Default, Debug)]
pub struct Detected {
    pub name: String,
    pub kinds: Vec<Kind>,
    pub services: Vec<String>,
    pub build: String,
    pub files: Vec<String>,
    pub dest: String,
    pub run: String,
    pub stop: String,
    pub log: String,
    /// `board` builds on the target, `local` builds here.
    pub build_on: String,
}

/// A name that is safe in a path and in a shell line.
pub fn safe_name(raw: &str) -> String {
    let name: String = raw
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '-' })
        .collect();
    let name = name.trim_matches(|c| c == '-' || c == '.').to_string();
    if name.is_empty() { "app".into() } else { name }
}

fn first_capture(text: &str, pattern: &str) -> Option<String> {
    Regex::new(pattern).ok()?.captures(text)?.get(1).map(|m| m.as_str().to_string())
}

fn has(root: &Path, name: &str) -> bool {
    root.join(name).is_file()
}

fn any_source(root: &Path, extensions: &[&str]) -> bool {
    let base = root.to_string_lossy();
    extensions.iter().any(|ext| !glob(&format!("{base}/*.{ext}")).is_empty() || !glob(&format!("{base}/src/*.{ext}")).is_empty())
}

fn services(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for folder in [root.to_path_buf(), root.join("systemd"), root.join("deploy"), root.join("service")] {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if let Some(name) = file.strip_suffix(".service") {
                if !found.contains(&name.to_string()) {
                    found.push(name.to_string());
                }
            }
        }
    }
    found.sort();
    found
}

fn kind(id: &'static str, label: &str) -> Kind {
    Kind { id, label: label.to_string() }
}

pub fn detect(root: &Path) -> Detected {
    let folder = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut d = Detected { name: safe_name(&folder), services: services(root), build_on: "board".into(), ..Default::default() };

    let compose = ["docker-compose.yml", "docker-compose.yaml", "compose.yml", "compose.yaml"].iter().any(|f| has(root, f));
    let cargo = has(root, "Cargo.toml");
    let go = has(root, "go.mod");
    let cmake = has(root, "CMakeLists.txt");
    let meson = has(root, "meson.build");
    let makefile = has(root, "Makefile") || has(root, "makefile");
    let node = has(root, "package.json");
    let python = has(root, "pyproject.toml") || has(root, "requirements.txt") || has(root, "main.py") || has(root, "app.py");
    let script = ["run.sh", "start.sh"].iter().find(|f| has(root, f)).map(|f| f.to_string());

    if cargo {
        d.kinds.push(kind("rust", "Rust · Cargo"));
    }
    if go {
        d.kinds.push(kind("go", "Go"));
    }
    if cmake {
        d.kinds.push(kind("cmake", if any_source(root, &["cpp", "cc", "cxx"]) { "C++ · CMake" } else { "C · CMake" }));
    }
    if meson {
        d.kinds.push(kind("meson", "Meson"));
    }
    if makefile && !cmake {
        d.kinds.push(kind("make", if any_source(root, &["cpp", "cc", "cxx"]) { "C++ · Make" } else { "C · Make" }));
    }
    if node {
        d.kinds.push(kind("node", "Node.js"));
    }
    if python {
        d.kinds.push(kind("python", "Python"));
    }
    if compose {
        d.kinds.push(kind("compose", "Docker Compose"));
    }
    if script.is_some() && d.kinds.is_empty() {
        d.kinds.push(kind("shell", "Shell"));
    }
    if !d.services.is_empty() {
        d.kinds.push(kind("systemd", "systemd"));
    }

    // The first match wins for the actual commands.
    if compose {
        d.build_on = "local".into();
        d.files = vec![".".into()];
        d.run = "docker compose up -d --build".into();
        d.stop = "docker compose down".into();
        d.log = "docker compose logs -f --tail 100".into();
    } else if cargo {
        let text = read_text(root.join("Cargo.toml"));
        let table: Option<toml::Table> = text.parse().ok();
        let bin = table
            .as_ref()
            .and_then(|t| t.get("bin")?.as_array()?.first()?.get("name")?.as_str().map(String::from))
            .or_else(|| table.as_ref().and_then(|t| t.get("package")?.get("name")?.as_str().map(String::from)));
        d.build = "cargo build --release".into();
        if let Some(bin) = bin {
            d.name = safe_name(&bin);
            d.files = vec![format!("target/release/{}", safe_name(&bin))];
            d.run = format!("./{}", safe_name(&bin));
        }
    } else if go {
        let module = first_capture(&read_text(root.join("go.mod")), r"(?m)^module\s+(\S+)").unwrap_or_default();
        let last = module.rsplit('/').find(|p| !p.is_empty() && !Regex::new(r"^v\d+$").unwrap().is_match(p)).unwrap_or("");
        let name = if last.is_empty() { d.name.clone() } else { safe_name(last) };
        let commands: Vec<String> = std::fs::read_dir(root.join("cmd"))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        let package = if commands.len() == 1 { format!("./cmd/{}", commands[0]) } else { ".".to_string() };
        let name = if commands.len() == 1 { safe_name(&commands[0]) } else { name };
        d.name = name.clone();
        d.build = format!("go build -o bin/{name} {package}");
        d.files = vec![format!("bin/{name}")];
        d.run = format!("./{name}");
        // Go cross-compiles in seconds, so the board needs no toolchain.
        d.build_on = if cfg!(windows) { "board" } else { "local" }.into();
    } else if cmake {
        let text = read_text(root.join("CMakeLists.txt"));
        let project = first_capture(&text, r"(?i)project\s*\(\s*([A-Za-z0-9_.\-]+)");
        let exe = first_capture(&text, r"(?i)add_executable\s*\(\s*([^\s)]+)")
            .filter(|n| !n.contains('$'))
            .or(project);
        d.build = "cmake -B build -DCMAKE_BUILD_TYPE=Release && cmake --build build -j".into();
        if let Some(exe) = exe {
            d.name = safe_name(&exe);
            d.files = vec![format!("build/{}", safe_name(&exe))];
            d.run = format!("./{}", safe_name(&exe));
        }
    } else if meson {
        let text = read_text(root.join("meson.build"));
        let exe = first_capture(&text, r"executable\s*\(\s*'([^']+)'");
        d.build = "meson setup build --reconfigure && ninja -C build".into();
        if let Some(exe) = exe {
            d.name = safe_name(&exe);
            d.files = vec![format!("build/{}", safe_name(&exe))];
            d.run = format!("./{}", safe_name(&exe));
        }
    } else if makefile {
        let text = read_text(root.join(if has(root, "Makefile") { "Makefile" } else { "makefile" }));
        let target = first_capture(&text, r"(?m)^(?:TARGET|PROG|BIN|NAME|EXEC)\s*[:?]?=\s*([A-Za-z0-9_.\-]+)\s*$");
        d.build = "make".into();
        let exe = target.map(|t| safe_name(&t)).unwrap_or_else(|| d.name.clone());
        d.files = vec![exe.clone()];
        d.run = format!("./{exe}");
    } else if node {
        d.build_on = "local".into();
        d.files = vec![".".into()];
        d.run = "npm install --omit=dev && npm start".into();
    } else if python {
        d.build_on = "local".into();
        d.files = vec![".".into()];
        let entry = ["main.py", "app.py", "run.py", "server.py"].iter().find(|f| has(root, f)).copied().unwrap_or("main.py");
        d.run = if has(root, "requirements.txt") {
            format!("pip3 install -q -r requirements.txt && python3 {entry}")
        } else {
            format!("python3 {entry}")
        };
    } else if let Some(script) = script {
        d.build_on = "local".into();
        d.files = vec![".".into()];
        d.run = format!("sh {script}");
    }

    d.dest = if d.services.is_empty() { format!("apps/{}", d.name) } else { format!("/opt/{}", d.name) };
    if let Some(service) = d.services.first() {
        d.run = format!("systemctl restart {}", quote(service));
        d.stop = format!("systemctl stop {}", quote(service));
        d.log = format!("journalctl -u {} -f -n 100", quote(service));
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::TempDir;

    fn project(files: &[(&str, &str)]) -> (TempDir, Detected) {
        let temp = TempDir::new();
        let root = temp.0.join("my app");
        for (name, text) in files {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        std::fs::create_dir_all(&root).unwrap();
        let found = detect(&root);
        (temp, found)
    }

    #[test]
    fn cmake_finds_the_executable() {
        let (_t, d) = project(&[("CMakeLists.txt", "project(gw)\nadd_executable(sensor-gateway src/main.cpp)\n"), ("src/main.cpp", "")]);
        assert_eq!(d.kinds[0], Kind { id: "cmake", label: "C++ · CMake".into() });
        assert_eq!(d.files, ["build/sensor-gateway"]);
        assert_eq!(d.run, "./sensor-gateway");
        assert_eq!(d.build_on, "board");
        assert_eq!(d.dest, "apps/sensor-gateway");
    }

    #[test]
    fn cmake_variable_target_falls_back_to_project_name() {
        let (_t, d) = project(&[("CMakeLists.txt", "project(demo)\nadd_executable(${PROJECT_NAME} main.c)\n")]);
        assert_eq!(d.files, ["build/demo"]);
        assert_eq!(d.kinds[0].label, "C · CMake");
    }

    #[test]
    fn cargo_reads_the_package_name() {
        let (_t, d) = project(&[("Cargo.toml", "[package]\nname = \"probe\"\nversion = \"0.1.0\"\n")]);
        assert_eq!(d.build, "cargo build --release");
        assert_eq!(d.files, ["target/release/probe"]);
    }

    #[test]
    fn go_builds_here_with_a_cross_compile() {
        let (_t, d) = project(&[("go.mod", "module github.com/acme/edge/v2\n\ngo 1.22\n"), ("cmd/edged/main.go", "")]);
        assert_eq!(d.build, "go build -o bin/edged ./cmd/edged");
        assert_eq!(d.build_on, if cfg!(windows) { "board" } else { "local" });
    }

    #[test]
    fn python_ships_the_folder_and_installs_requirements() {
        let (_t, d) = project(&[("requirements.txt", "flask\n"), ("app.py", "")]);
        assert_eq!(d.files, ["."]);
        assert_eq!(d.run, "pip3 install -q -r requirements.txt && python3 app.py");
        assert!(d.build.is_empty());
    }

    #[test]
    fn compose_uses_docker_for_everything() {
        let (_t, d) = project(&[("compose.yaml", "services: {}\n")]);
        assert_eq!(d.run, "docker compose up -d --build");
        assert_eq!(d.stop, "docker compose down");
    }

    #[test]
    fn a_service_file_wins_for_run_stop_and_log() {
        let (_t, d) = project(&[("Makefile", "TARGET = gw\n"), ("systemd/gw.service", "")]);
        assert_eq!(d.build, "make");
        assert_eq!(d.files, ["gw"]);
        assert_eq!(d.run, "systemctl restart gw");
        assert_eq!(d.log, "journalctl -u gw -f -n 100");
        assert_eq!(d.dest, "/opt/my-app");
        assert!(d.kinds.iter().any(|k| k.id == "systemd"));
    }

    #[test]
    fn unknown_folder_has_nothing_to_run() {
        let (_t, d) = project(&[("notes.txt", "")]);
        assert!(d.kinds.is_empty() && d.build.is_empty() && d.run.is_empty());
    }

    #[test]
    fn names_are_made_safe() {
        assert_eq!(safe_name("my app; rm -rf /"), "my-app--rm--rf");
        assert_eq!(safe_name("..."), "app");
    }
}
