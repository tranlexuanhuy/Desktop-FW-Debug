//! Serial ports: discovery, monitor sessions and the demo device.

use crate::serial::autoreply::AutoReply;
use crate::server::events::Events;
use crate::util::{err, now, Result};
use serde_json::{json, Value};
use serialport::{SerialPort, SerialPortType};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const DEMO_LINES: &[&str] = &[
    "rst:0x1 (POWERON_RESET),boot:0x13 (SPI_FAST_FLASH_BOOT)",
    "I (312) boot: ESP-IDF v5.3 2nd stage bootloader",
    "I (528) wifi: connecting to AP...",
    "D (601) wifi: scan done, 7 networks found",
    "W (1840) wifi: weak signal, rssi=-83",
    "I (2210) wifi: got ip 192.168.1.42",
    "\x1b[0;32mI (2500) sensor: temp=27.4C hum=61%\x1b[0m",
    "<inf> bt_hci_core: HW Platform: Nordic Semiconductor",
    "<wrn> bt_att: Unhandled ATT code 0x1d",
    "E (4021) i2c: transaction timeout on addr 0x44",
    "Guru Meditation Error: Core  0 panic'ed (LoadProhibited). Exception was unhandled.",
    "Backtrace: 0x400d1a2c:0x3ffb4f10 0x400d1b77:0x3ffb4f30",
];

type Handle = Arc<Mutex<Option<Box<dyn SerialPort>>>>;

/// What a reader thread needs to deliver lines.
#[derive(Clone)]
struct Sink {
    events: Arc<Events>,
    replies: Arc<AutoReply>,
    port: String,
    /// None for the demo device.
    handle: Option<Handle>,
}

impl Sink {
    fn status(&self, text: &str) {
        self.events.publish(&self.port, text, "status");
    }

    fn raw(&self, data: &[u8]) {
        self.events.publish(&self.port, &crate::util::base64(data), "raw");
    }

    fn write(&self, data: &str) -> Result<()> {
        let Some(handle) = &self.handle else {
            let shown = data.replace('\r', "\\r").replace('\n', "\\n");
            self.events.publish(&self.port, &format!("I (0) demo: received '{shown}'"), "line");
            return Ok(());
        };
        match handle.lock().unwrap().as_mut() {
            Some(port) => port.write_all(data.as_bytes()).map_err(|e| e.to_string()),
            None => err("The port is disconnected"),
        }
    }

    /// Show one line from a device, then answer it if a rule matches.
    fn received(&self, line: &str) {
        self.events.publish(&self.port, line, "line");
        let (replies, notices) = self.replies.check(&self.port, line, now());
        for reply in replies {
            self.status(&format!("🤖 Auto-sent: {reply}"));
            if let Err(e) = self.write(&format!("{reply}\r\n")) {
                self.status(&format!("Could not send: {e}"));
            }
        }
        for notice in notices {
            self.status(&format!("🤖 {notice}"));
        }
    }
}

struct Session {
    baud: u32,
    stop: Arc<AtomicBool>,
    sink: Sink,
    thread: Option<JoinHandle<()>>,
}

impl Session {
    fn close(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        if let Some(handle) = &self.sink.handle {
            handle.lock().unwrap().take();
        }
    }
}

/// Open a port and return (reader, writer).
fn open_port(port: &str, baud: u32) -> Result<(Box<dyn SerialPort>, Box<dyn SerialPort>)> {
    let mut writer = serialport::new(port, baud)
        .timeout(Duration::from_millis(100))
        .open()
        .map_err(|e| format!("Could not open {port}: {e}"))?;
    // Keep DTR/RTS low so opening the monitor does not reset the board.
    let _ = writer.write_data_terminal_ready(false);
    let _ = writer.write_request_to_send(false);
    let reader = writer.try_clone().map_err(|e| e.to_string())?;
    Ok((reader, writer))
}

fn read_loop(sink: Sink, baud: u32, mut reader: Box<dyn SerialPort>, stop: Arc<AtomicBool>) {
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 2048];
    let mut last = Instant::now();
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end_matches(['\r', '\n']).to_string();
    while !stop.load(Ordering::SeqCst) {
        match reader.read(&mut chunk) {
            Ok(n) if n > 0 => {
                sink.raw(&chunk[..n]);
                buffer.extend_from_slice(&chunk[..n]);
                last = Instant::now();
                while let Some(end) = buffer.iter().position(|&b| b == b'\n') {
                    let line: Vec<u8> = buffer.drain(..=end).collect();
                    sink.received(&text(&line));
                }
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => {}
            _ => {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                sink.status("Disconnected, waiting for the device to be plugged in again…");
                let handle = sink.handle.as_ref().expect("real port");
                handle.lock().unwrap().take();
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                    if stop.load(Ordering::SeqCst) {
                        return;
                    }
                    if let Ok((new_reader, writer)) = open_port(&sink.port, baud) {
                        reader = new_reader;
                        *handle.lock().unwrap() = Some(writer);
                        sink.status("Reconnected");
                        break;
                    }
                }
            }
        }
        // Prompts such as "login:" arrive without a newline.
        if !buffer.is_empty() && (last.elapsed() > Duration::from_millis(300) || buffer.len() > 4096) {
            sink.received(&text(&buffer));
            buffer.clear();
        }
    }
}

fn demo_loop(sink: Sink, stop: Arc<AtomicBool>) {
    let mut index = 0usize;
    loop {
        for _ in 0..7 {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        sink.raw(format!("{}\r\n", DEMO_LINES[index % DEMO_LINES.len()]).as_bytes());
        sink.received(DEMO_LINES[index % DEMO_LINES.len()]);
        // A slowly changing reading, so the plot has something to draw.
        let i = index as f64;
        sink.received(&format!(
            "I ({}) sensor: temp={:.1} hum={:.1}",
            index * 700,
            27.0 + 4.0 * (i / 5.0).sin(),
            60.0 + 8.0 * (i / 7.0).cos()
        ));
        index += 1;
    }
}

pub struct Ports {
    events: Arc<Events>,
    replies: Arc<AutoReply>,
    sessions: Mutex<HashMap<String, Session>>,
}

impl Ports {
    pub fn new(events: Arc<Events>, replies: Arc<AutoReply>) -> Self {
        Ports { events, replies, sessions: Default::default() }
    }

    pub fn open(&self, port: &str, baud: u32) -> Result<()> {
        let mut sessions = self.sessions.lock().unwrap();
        if sessions.get(port).is_some_and(|s| s.baud == baud) {
            return Ok(());
        }
        if let Some(old) = sessions.remove(port) {
            old.close();
        }
        let stop = Arc::new(AtomicBool::new(false));
        let mut sink = Sink { events: self.events.clone(), replies: self.replies.clone(), port: port.into(), handle: None };
        let thread = if port == "demo" {
            let (sink, stop) = (sink.clone(), stop.clone());
            std::thread::spawn(move || demo_loop(sink, stop))
        } else {
            let (reader, writer) = open_port(port, baud)?;
            sink.handle = Some(Arc::new(Mutex::new(Some(writer))));
            let (sink, stop) = (sink.clone(), stop.clone());
            std::thread::spawn(move || read_loop(sink, baud, reader, stop))
        };
        sink.status(&format!("Opened {port} @ {baud}"));
        sessions.insert(port.into(), Session { baud, stop, sink, thread: Some(thread) });
        Ok(())
    }

    /// Close a monitor. Returns its baud rate if it was open.
    pub fn close(&self, port: &str) -> Option<u32> {
        let session = self.sessions.lock().unwrap().remove(port)?;
        let baud = session.baud;
        session.close();
        self.events.publish(port, &format!("Closed {port}"), "status");
        Some(baud)
    }

    pub fn close_all(&self) {
        let names: Vec<String> = self.sessions.lock().unwrap().keys().cloned().collect();
        for name in names {
            self.close(&name);
        }
    }

    fn sink(&self, port: &str) -> Result<Sink> {
        self.sessions.lock().unwrap().get(port).map(|s| s.sink.clone()).ok_or_else(|| "The port is not open".into())
    }

    pub fn send(&self, port: &str, data: &str) -> Result<()> {
        self.sink(port)?.write(data)
    }

    pub fn reset(&self, port: &str) -> Result<()> {
        let sink = self.sink(port)?;
        let Some(handle) = &sink.handle else {
            sink.events.publish(port, DEMO_LINES[0], "line");
            return Ok(());
        };
        let mut guard = handle.lock().unwrap();
        let serial = guard.as_mut().ok_or("The port is disconnected")?;
        let fail = |e: serialport::Error| e.to_string();
        serial.write_data_terminal_ready(false).map_err(fail)?;
        serial.write_request_to_send(true).map_err(fail)?;
        std::thread::sleep(Duration::from_millis(100));
        serial.write_request_to_send(false).map_err(fail)
    }

    pub fn scan(&self) -> Vec<Value> {
        let open: Vec<String> = self.sessions.lock().unwrap().keys().cloned().collect();
        let mut found: Vec<Value> = usb_ports()
            .into_iter()
            .map(|p| {
                json!({
                    "port": p.port, "label": p.label, "usb": true,
                    "id": format!("{:04x}:{:04x}", p.vid, p.pid),
                    "open": open.contains(&p.port), "owner": port_owner(&p.port),
                })
            })
            .collect();
        found.push(json!({"port": "demo", "label": "Simulated device (try the interface)", "usb": false,
                          "id": "", "open": open.iter().any(|p| p == "demo"), "owner": null}));
        found
    }
}

pub struct UsbPort {
    pub port: String,
    pub label: String,
    pub vid: u16,
    pub pid: u16,
}

pub fn usb_ports() -> Vec<UsbPort> {
    let mut found: Vec<UsbPort> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        // macOS lists every device twice; /dev/tty.* blocks on open.
        .filter(|p| !p.port_name.starts_with("/dev/tty."))
        .filter_map(|p| match p.port_type {
            SerialPortType::UsbPort(usb) => {
                let known = match usb.vid {
                    0x303A => Some("Espressif (USB native)"),
                    0x10C4 => Some("CP210x (usually an ESP board)"),
                    0x1A86 => Some("CH340 (usually an ESP or Arduino board)"),
                    0x0403 => Some("FTDI"),
                    0x1366 => Some("SEGGER J-Link (nRF DK)"),
                    0x0483 => Some("STMicroelectronics (ST-Link)"),
                    0x1915 => Some("Nordic Semiconductor"),
                    0x2E8A => Some("Raspberry Pi RP2040"),
                    0x239A => Some("Adafruit"),
                    _ => None,
                };
                let label = known.map(String::from).or(usb.product).unwrap_or_else(|| "USB serial".into());
                Some(UsbPort { port: p.port_name, label, vid: usb.vid, pid: usb.pid })
            }
            _ => None,
        })
        .collect();
    found.sort_by(|a, b| a.port.cmp(&b.port));
    found
}

/// Name the other process that holds the port, if any.
pub fn port_owner(port: &str) -> Option<String> {
    let out = crate::util::command("lsof").args(["-F", "pc", port]).output().ok()?;
    let mut pid = 0u32;
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(rest) = line.strip_prefix('p') {
            pid = rest.parse().unwrap_or(0);
        } else if let Some(name) = line.strip_prefix('c') {
            if pid != std::process::id() {
                return Some(format!("{name} (PID {pid})"));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::TempDir;
    use serialport::TTYPort;

    #[test]
    fn reads_lines_from_a_virtual_port() {
        let t = TempDir::new();
        let events = Arc::new(Events::default());
        let replies = Arc::new(AutoReply::load(t.0.join("r.json")));
        let ports = Ports::new(events.clone(), replies);
        let (mut device, slave) = TTYPort::pair().unwrap();
        let name = slave.name().unwrap();
        drop(slave);
        // Baud 0 skips the speed ioctl, which pseudo terminals reject on macOS.
        ports.open(&name, 0).unwrap();
        device.write_all(b"I (1) test: hello\r\n").unwrap();
        let start = Instant::now();
        while events.lines(&name).is_empty() && start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(events.lines(&name)[0].contains("I (1) test: hello"));
        ports.send(&name, "ping\n").unwrap();
        device.set_timeout(Duration::from_secs(2)).unwrap();
        let mut got = [0u8; 16];
        let n = device.read(&mut got).unwrap();
        assert!(got[..n].starts_with(b"ping"));
        ports.close(&name);
    }
}
