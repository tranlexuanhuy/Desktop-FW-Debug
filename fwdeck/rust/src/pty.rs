//! Interactive programs (the SSH terminal) on a pseudo terminal.

use crate::events::Events;
use crate::util::{base64, err, Result};
use std::sync::Arc;

#[cfg(unix)]
mod unix {
    use super::*;
    use crate::util::io;
    use std::collections::HashMap;
    use std::fs::File;
    use std::io::{Read, Write};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    use std::sync::Mutex;

    struct Session {
        master: File,
        pid: i32,
    }

    pub struct Terminals {
        events: Arc<Events>,
        sessions: Arc<Mutex<HashMap<String, Session>>>,
    }

    fn size(cols: u16, rows: u16) -> libc::winsize {
        libc::winsize { ws_col: cols.max(20), ws_row: rows.max(5), ws_xpixel: 0, ws_ypixel: 0 }
    }

    impl Terminals {
        pub fn new(events: Arc<Events>) -> Self {
            Terminals { events, sessions: Default::default() }
        }

        pub fn open(&self, channel: &str, argv: &[String], cols: u16, rows: u16) -> Result<()> {
            self.close(channel);
            let (mut master, mut slave) = (0, 0);
            let mut window = size(cols, rows);
            // SAFETY: openpty fills the two descriptors; both are owned below.
            let made = unsafe {
                libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &mut window)
            };
            if made != 0 {
                return err(std::io::Error::last_os_error().to_string());
            }
            // SAFETY: fresh descriptors nobody else holds.
            let (master, slave) = unsafe { (File::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
            // The program must not inherit our end, or it never sees a hang-up.
            unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };

            let mut command = crate::util::command(&argv[0]);
            command
                .args(&argv[1..])
                .env("TERM", "xterm-256color")
                .stdin(Stdio::from(io(slave.try_clone())?))
                .stdout(Stdio::from(io(slave.try_clone())?))
                .stderr(Stdio::from(slave));
            // SAFETY: only async-signal-safe calls between fork and exec.
            unsafe {
                command.pre_exec(|| {
                    libc::setsid();
                    libc::ioctl(0, libc::TIOCSCTTY as _, 0);
                    Ok(())
                });
            }
            let mut child = io(command.spawn())?;
            drop(command);
            let pid = child.id() as i32;
            let mut reader = io(master.try_clone())?;
            self.sessions.lock().unwrap().insert(channel.into(), Session { master, pid });

            let (events, sessions, channel) = (self.events.clone(), self.sessions.clone(), channel.to_string());
            std::thread::spawn(move || {
                let mut chunk = [0u8; 4096];
                loop {
                    match reader.read(&mut chunk) {
                        Ok(n) if n > 0 => events.publish(&channel, &base64(&chunk[..n]), "raw"),
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                        _ => break,
                    }
                }
                let _ = child.wait();
                let mut sessions = sessions.lock().unwrap();
                // A newer session on this channel stays.
                if sessions.get(&channel).is_some_and(|s| s.pid == pid) {
                    sessions.remove(&channel);
                    events.publish(&channel, "closed", "closed");
                }
            });
            Ok(())
        }

        pub fn send(&self, channel: &str, data: &[u8]) -> Result<()> {
            let mut master = {
                let sessions = self.sessions.lock().unwrap();
                io(sessions.get(channel).ok_or("Session closed")?.master.try_clone())?
            };
            io(master.write_all(data))
        }

        pub fn resize(&self, channel: &str, cols: u16, rows: u16) {
            if let Some(session) = self.sessions.lock().unwrap().get(channel) {
                let window = size(cols, rows);
                // SAFETY: the descriptor is open while the session is in the map.
                unsafe { libc::ioctl(session.master.as_raw_fd(), libc::TIOCSWINSZ as _, &window) };
            }
        }

        pub fn close(&self, channel: &str) {
            if let Some(session) = self.sessions.lock().unwrap().remove(channel) {
                // SAFETY: signals the session we created with setsid.
                unsafe { libc::killpg(session.pid, libc::SIGHUP) };
                self.events.publish(channel, "closed", "closed");
            }
        }

        pub fn close_all(&self) {
            let names: Vec<String> = self.sessions.lock().unwrap().keys().cloned().collect();
            for name in names {
                self.close(&name);
            }
        }
    }
}

#[cfg(unix)]
pub use unix::Terminals;

#[cfg(not(unix))]
pub struct Terminals;

#[cfg(not(unix))]
impl Terminals {
    pub fn new(_events: Arc<Events>) -> Self {
        let _ = base64;
        Terminals
    }
    pub fn open(&self, _channel: &str, _argv: &[String], _cols: u16, _rows: u16) -> Result<()> {
        err("The SSH terminal is not supported on Windows yet")
    }
    pub fn send(&self, _channel: &str, _data: &[u8]) -> Result<()> {
        err("Session closed")
    }
    pub fn resize(&self, _channel: &str, _cols: u16, _rows: u16) {}
    pub fn close(&self, _channel: &str) {}
    pub fn close_all(&self) {}
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn program_sees_a_terminal_and_receives_input() {
        let events = Arc::new(Events::default());
        let (_, feed) = events.subscribe();
        let terminals = Terminals::new(events);
        let script = "test -t 0 && stty size && read x && echo got-$x";
        terminals.open("t", &["/bin/sh".into(), "-c".into(), script.into()], 100, 30).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        terminals.send("t", b"hi\n").unwrap();
        let want = [base64(b"30 100"), base64(b"got-hi")];
        let (mut seen, start) = (Vec::new(), Instant::now());
        while start.elapsed() < Duration::from_secs(5) {
            let Ok(event) = feed.recv_timeout(Duration::from_secs(1)) else { continue };
            let event: serde_json::Value = serde_json::from_str(&event).unwrap();
            if event["kind"] == "closed" {
                break;
            }
            seen.extend(crate::util::unbase64(event["text"].as_str().unwrap()));
        }
        let text = String::from_utf8_lossy(&seen);
        assert!(text.contains("30 100") && text.contains("got-hi"), "{text:?} {want:?}");
    }
}
