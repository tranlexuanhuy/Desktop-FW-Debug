//! Run external commands and stream their output to the page.

use crate::serial::ports::Ports;
use crate::server::events::Events;
use crate::util::{command as new_command, err, io, join_command, quote, Result};
use std::collections::HashMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub enum Step {
    Argv(Vec<String>),
    Shell(String),
}

impl Step {
    pub fn shown(&self) -> String {
        match self {
            Step::Argv(a) => join_command(a),
            Step::Shell(s) => s.clone(),
        }
    }
}

#[derive(Default)]
struct Job {
    cancelled: AtomicBool,
    /// Process group (Windows: process id) of the running command, 0 when idle.
    group: AtomicI32,
}

type Table = Arc<Mutex<HashMap<String, Arc<Job>>>>;

pub struct Jobs {
    events: Arc<Events>,
    ports: Arc<Ports>,
    running: Table,
}

#[cfg(unix)]
fn shell(line: &str) -> Command {
    let mut c = new_command("/bin/sh");
    c.args(["-c", line]);
    c
}

#[cfg(windows)]
fn shell(line: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let mut c = new_command("cmd.exe");
    // cmd.exe has its own quoting rules, so pass the line through untouched.
    c.raw_arg(format!("/S /C \"{line}\""));
    c
}

/// Stop a command and everything it started.
#[cfg(unix)]
fn kill_tree(id: i32, force: bool) {
    let signal = if force { libc::SIGKILL } else { libc::SIGTERM };
    // SAFETY: killpg only sends a signal to the group we created.
    unsafe { libc::killpg(id, signal) };
}

#[cfg(windows)]
fn kill_tree(id: i32, _force: bool) {
    let _ = new_command("taskkill").args(["/T", "/F", "/PID", &id.to_string()]).output();
}

/// Start a command with stdout and stderr on one pipe, in its own process group.
fn spawn(step: &Step) -> Result<(std::process::Child, std::io::PipeReader)> {
    let mut command = match step {
        Step::Argv(argv) => {
            let mut c = new_command(&argv[0]);
            c.args(&argv[1..]);
            c
        }
        Step::Shell(line) => shell(line),
    };
    let (reader, writer) = io(std::io::pipe())?;
    command
        .stdin(Stdio::null())
        .stdout(io(writer.try_clone())?)
        .stderr(writer)
        .env("PYTHONUNBUFFERED", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .current_dir(crate::util::home());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let child = io(command.spawn())?;
    // `command` still owns the write end; drop it so the reader can see EOF.
    drop(command);
    Ok((child, reader))
}

/// Run to completion and capture output, giving up after `limit`.
pub fn run_captured(argv: &[String], limit: Duration) -> (bool, String) {
    let (mut child, mut reader) = match spawn(&Step::Argv(argv.to_vec())) {
        Ok(pair) => pair,
        Err(e) => return (false, e),
    };
    let output = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = reader.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let start = Instant::now();
    let ok = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(100)),
            _ => {
                kill_tree(child.id() as i32, true);
                let _ = child.wait();
                break false;
            }
        }
    };
    (ok, output.join().unwrap_or_default())
}

impl Jobs {
    pub fn new(events: Arc<Events>, ports: Arc<Ports>) -> Self {
        Jobs { events, ports, running: Default::default() }
    }

    pub fn busy(&self, channel: &str) -> bool {
        self.running.lock().unwrap().contains_key(channel)
    }

    pub fn any(&self) -> bool {
        !self.running.lock().unwrap().is_empty()
    }

    /// Run steps in order. Frees `port` while running and reopens it after.
    pub fn run(&self, channel: &str, steps: Vec<Step>, port: Option<String>, hide: String) -> Result<()> {
        self.run_stages(channel, steps.into_iter().map(|s| (String::new(), s)).collect(), port, hide)
    }

    /// Like `run`, but steps carry a stage name. The page gets a `step` event
    /// `name:run`, then `name:ok` or `name:fail`, as the stage starts and ends.
    pub fn run_stages(&self, channel: &str, steps: Vec<(String, Step)>, port: Option<String>, hide: String) -> Result<()> {
        let job = Arc::new(Job::default());
        {
            let mut running = self.running.lock().unwrap();
            if running.contains_key(channel) {
                return err("A command is already running in this pane");
            }
            running.insert(channel.to_string(), job.clone());
        }
        let (events, ports, running) = (self.events.clone(), self.ports.clone(), self.running.clone());
        let channel = channel.to_string();
        std::thread::spawn(move || {
            let started = Instant::now();
            let released = port.as_deref().and_then(|p| ports.close(p).map(|baud| (p.to_string(), baud)));
            if let Some((name, _)) = &released {
                events.publish(&channel, &format!("Closing monitor {name} while flashing"), "status");
            }
            let mut ok = true;
            let mut stage = String::new();
            for (label, step) in &steps {
                if job.cancelled.load(Ordering::SeqCst) {
                    ok = false;
                    break;
                }
                if *label != stage {
                    if !stage.is_empty() {
                        events.publish(&channel, &format!("{stage}:ok"), "step");
                    }
                    stage = label.clone();
                    if !stage.is_empty() {
                        events.publish(&channel, &format!("{stage}:run"), "step");
                    }
                }
                let mut shown = step.shown();
                if !hide.is_empty() {
                    shown = shown.replace(&quote(&hide), "****").replace(&hide, "****");
                }
                events.publish(&channel, &format!("$ {shown}"), "cmd");
                match stream(&events, &channel, step, &job) {
                    Ok(0) => {}
                    Ok(code) => {
                        let seconds = started.elapsed().as_secs_f64();
                        events.publish(&channel, &format!("✗ Failed (exit {code}) after {seconds:.1}s"), "fail");
                        ok = false;
                        break;
                    }
                    Err(e) => {
                        events.publish(&channel, &format!("✗ {e}"), "fail");
                        ok = false;
                        break;
                    }
                }
            }
            if !stage.is_empty() {
                events.publish(&channel, &format!("{stage}:{}", if ok { "ok" } else { "fail" }), "step");
            }
            if ok {
                events.publish(&channel, &format!("✓ Done in {:.1}s", started.elapsed().as_secs_f64()), "ok");
            }
            running.lock().unwrap().remove(&channel);
            events.publish(&channel, if ok { "ok" } else { "fail" }, "done");
            if let Some((name, baud)) = released {
                std::thread::sleep(Duration::from_secs(1)); // Native USB ports need a moment to come back.
                if let Err(e) = ports.open(&name, baud) {
                    events.publish(&name, &format!("Could not reopen the monitor: {e}"), "status");
                }
            }
        });
        Ok(())
    }

    pub fn stop(&self, channel: &str) {
        if let Some(job) = self.running.lock().unwrap().get(channel) {
            job.cancelled.store(true, Ordering::SeqCst);
            let group = job.group.load(Ordering::SeqCst);
            if group > 0 {
                kill_tree(group, false);
            }
        }
    }

    pub fn stop_all(&self) {
        let channels: Vec<String> = self.running.lock().unwrap().keys().cloned().collect();
        for channel in channels {
            self.stop(&channel);
        }
    }
}

/// Run one step, publishing each output line. Returns the exit code.
fn stream(events: &Events, channel: &str, step: &Step, job: &Job) -> Result<i32> {
    let (mut child, mut reader) = spawn(step)?;
    job.group.store(child.id() as i32, Ordering::SeqCst);
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    let emit = |bytes: &[u8]| {
        if !bytes.is_empty() {
            events.publish(channel, &String::from_utf8_lossy(bytes), "line");
        }
    };
    loop {
        let n = io(reader.read(&mut chunk))?;
        if n == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..n]);
        // Progress bars redraw with \r, so treat it as a line break too.
        while let Some(end) = buffer.iter().position(|&b| b == b'\n' || b == b'\r') {
            let line: Vec<u8> = buffer.drain(..=end).collect();
            emit(&line[..line.len() - 1]);
        }
    }
    emit(&buffer);
    let status = io(child.wait())?;
    job.group.store(0, Ordering::SeqCst);
    Ok(status.code().unwrap_or(-1))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn captures_output_and_exit_status() {
        let argv: Vec<String> = ["/bin/sh", "-c", "echo out; echo err >&2; exit 3"].map(String::from).to_vec();
        let (ok, output) = run_captured(&argv, Duration::from_secs(5));
        assert!(!ok && output.contains("out") && output.contains("err"));
    }
}
