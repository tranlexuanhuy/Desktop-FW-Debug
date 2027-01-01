//! A very small HTTP server for the local page. One request per connection.

use super::api::App;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::Arc;
use std::time::Duration;

const MAX_BODY: usize = 64 * 1024 * 1024;

/// Every file of the page, compiled into the binary.
macro_rules! assets {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_str!(concat!("../../../ui/", $path)))),*]
    };
}

const ASSETS: &[(&str, &str)] = assets![
    "index.html",
    "vendor/xterm.css",
    "css/base.css",
    "css/shell.css",
    "css/terminal.css",
    "css/views.css",
    "css/overlays.css",
    "css/debug-view.css",
    "css/flat.css",
    "css/partitions.css",
    "css/update.css",
    "css/linux.css",
    "vendor/xterm.js",
    "vendor/addon-fit.js",
    "js/core/dom.js",
    "js/core/api.js",
    "js/core/state.js",
    "js/core/dialogs.js",
    "js/core/log.js",
    "js/core/resize.js",
    "js/terminal/term.js",
    "js/terminal/power-readings.js",
    "js/terminal/power-chart.js",
    "js/terminal/plot.js",
    "js/terminal/macros.js",
    "js/terminal/devices.js",
    "js/terminal/split-view.js",
    "js/terminal/panes.js",
    "js/views/project.js",
    "js/views/flash.js",
    "js/views/production.js",
    "js/views/ota.js",
    "js/views/partitions.js",
    "js/views/debug.js",
    "js/views/autoreply.js",
    "js/linux/board.js",
    "js/linux/logs.js",
    "js/linux/start.js",
    "js/app/events.js",
    "js/app/palette.js",
    "js/app/theme.js",
    "js/app/update.js",
    "js/app/main.js",
];

/// The body and content type of a page file.
fn asset(path: &str) -> Option<(&'static str, &'static str)> {
    let name = match path.strip_prefix('/')? {
        "" => "index.html",
        name => name,
    };
    let kind = match name.rsplit_once('.')?.1 {
        "html" => "text/html",
        "css" => "text/css",
        "js" => "text/javascript",
        _ => return None,
    };
    ASSETS.iter().find(|(file, _)| *file == name).map(|(_, body)| (*body, kind))
}

struct Request {
    method: String,
    path: String,
    query: String,
    host: String,
    token: String,
    length: usize,
}

fn read_request(reader: &mut impl BufRead) -> Option<Request> {
    // Headers are capped so a bad client cannot make us buffer forever.
    let mut head = reader.take(16 * 1024);
    let mut line = String::new();
    head.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut request =
        Request { method, path: path.into(), query: query.into(), host: String::new(), token: String::new(), length: 0 };
    loop {
        let mut header = String::new();
        if head.read_line(&mut header).ok()? == 0 {
            return None;
        }
        let header = header.trim_end();
        if header.is_empty() {
            return Some(request);
        }
        let (name, value) = header.split_once(':')?;
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "host" => request.host = value.into(),
            "x-token" => request.token = value.into(),
            "content-length" => request.length = value.parse().ok()?,
            _ => {}
        }
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(value) = text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(value);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_value(query: &str, key: &str) -> String {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| percent_decode(v))
        .unwrap_or_default()
}

fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn respond(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)
}

fn respond_json(stream: &mut TcpStream, status: &str, value: &Value) -> std::io::Result<()> {
    respond(stream, status, "application/json", value.to_string().as_bytes())
}

fn stream_events(app: &App, stream: &mut TcpStream) -> std::io::Result<()> {
    let (backlog, feed) = app.events.subscribe();
    stream.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
    )?;
    write!(stream, "data: {{\"kind\":\"hello\"}}\n\n")?;
    for event in backlog {
        write!(stream, "data: {event}\n\n")?;
    }
    loop {
        match feed.recv_timeout(Duration::from_secs(15)) {
            Ok(event) => write!(stream, "data: {event}\n\n")?,
            Err(RecvTimeoutError::Timeout) => stream.write_all(b": ping\n\n")?,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

fn handle(app: &App, port: u16, mut stream: TcpStream) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let Some(request) = read_request(&mut reader) else { return Ok(()) };

    // Blocks DNS rebinding: a web page cannot reach us under its own name.
    if request.host != format!("127.0.0.1:{port}") && request.host != format!("localhost:{port}") {
        return respond_json(&mut stream, "403 Forbidden", &json!({"error": "forbidden"}));
    }
    let is_api = request.path.starts_with("/api/");
    if is_api {
        let given = if request.token.is_empty() && request.method == "GET" {
            query_value(&request.query, "token")
        } else {
            request.token.clone()
        };
        if !same_secret(&given, &app.token) {
            return respond_json(&mut stream, "403 Forbidden", &json!({"error": "Reload the page"}));
        }
    }

    let result = match request.method.as_str() {
        "GET" if request.path == "/api/events" => return stream_events(app, &mut stream),
        "GET" if is_api => app.get(&request.path),
        "GET" => {
            return match asset(&request.path) {
                Some((body, kind)) => respond(&mut stream, "200 OK", kind, body.replace("__TOKEN__", &app.token).as_bytes()),
                None => respond_json(&mut stream, "404 Not Found", &json!({"error": "not found"})),
            }
        }
        "POST" if is_api => {
            if request.length > MAX_BODY {
                return respond_json(&mut stream, "413 Payload Too Large", &json!({"error": "File too large (64 MB maximum)"}));
            }
            let mut body = vec![0; request.length];
            reader.read_exact(&mut body)?;
            if request.path == "/api/upload" {
                Some(app.upload(&query_value(&request.query, "name"), &body))
            } else {
                let parsed = if body.is_empty() { Ok(json!({})) } else { serde_json::from_slice::<Value>(&body) };
                match parsed {
                    Ok(value) => app.post(&request.path, &value),
                    Err(e) => Some(Err(e.to_string())),
                }
            }
        }
        _ => None,
    };
    match result {
        Some(Ok(value)) => respond_json(&mut stream, "200 OK", &value),
        Some(Err(message)) => respond_json(&mut stream, "400 Bad Request", &json!({"error": message})),
        None => respond_json(&mut stream, "404 Not Found", &json!({"error": "not found"})),
    }
}

pub fn serve(app: Arc<App>, listener: TcpListener) {
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    for stream in listener.incoming().flatten() {
        let app = app.clone();
        std::thread::spawn(move || {
            let _ = handle(&app, port, stream);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_the_page_links_is_served() {
        let (page, _) = asset("/").unwrap();
        let links: Vec<&str> = page
            .split(['\n', '>'])
            .filter(|tag| tag.starts_with("<script src=") || tag.starts_with("<link rel=\"stylesheet\""))
            .filter_map(|tag| tag.rsplit('"').nth(1))
            .collect();
        assert!(links.len() > 20, "{links:?}");
        for link in links {
            assert!(asset(link).is_some(), "{link} is not in ASSETS");
        }
    }
}
