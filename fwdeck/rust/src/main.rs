//! FW Deck: serial monitor and firmware flashing for embedded developers.
//!
//! `fwdeck` opens the desktop window. `fwdeck --serve` only runs the local
//! server so the page can be used from a browser.

// No console window behind the app on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod analyze;
mod api;
mod autoreply;
mod chips;
mod events;
mod examples;
mod guide;
mod jobs;
mod linux;
mod ota;
mod ports;
mod production;
mod project;
mod pty;
mod recipe;
mod server;
mod sizes;
mod update;
mod util;

use std::net::TcpListener;
use std::path::PathBuf;

/// Fixed so the page keeps its saved settings between runs.
const PORT: u16 = 8766;

fn data_dir() -> PathBuf {
    std::env::var_os("FWDECK_DATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            if cfg!(windows) {
                PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("FWDeck")
            } else {
                PathBuf::from(util::home()).join("Library/Application Support/FWDeck")
            }
        })
}

fn main() {
    util::extend_path();
    let args: Vec<String> = std::env::args().collect();
    let serve_only = args.iter().any(|a| a == "--serve") || !cfg!(feature = "app");
    let wanted = args
        .iter()
        .position(|a| a == "--port")
        .and_then(|i| args.get(i + 1))
        .and_then(|p| p.parse().ok())
        .unwrap_or(PORT);

    let app = match api::App::new(data_dir()) {
        Ok(app) => app,
        Err(e) => {
            eprintln!("Could not start: {e}");
            std::process::exit(1);
        }
    };
    // After an update the old process may still hold the port for a moment.
    if !serve_only {
        for _ in 0..10 {
            match TcpListener::bind(("127.0.0.1", wanted)) {
                Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => std::thread::sleep(std::time::Duration::from_millis(100)),
                _ => break,
            }
        }
    }
    let listener = TcpListener::bind(("127.0.0.1", wanted))
        // The window can use any free port if the usual one is taken.
        .or_else(|e| if serve_only { Err(e) } else { TcpListener::bind(("127.0.0.1", 0)) });
    let listener = match listener {
        Ok(l) => l,
        Err(e) => {
            eprintln!("Could not open port {wanted}: {e}");
            std::process::exit(1);
        }
    };
    let url = format!("http://127.0.0.1:{}", listener.local_addr().expect("bound socket").port());

    if serve_only {
        println!("FW Deck is running at {url}  (press Ctrl+C to quit)");
        server::serve(app, listener);
        return;
    }

    #[cfg(feature = "app")]
    {
        let background = app.clone();
        std::thread::spawn(move || server::serve(background, listener));
        window(app, &url);
    }
}

#[cfg(feature = "app")]
fn window(app: std::sync::Arc<api::App>, url: &str) {
    let url: tauri::Url = url.parse().expect("local url");
    let setup_app = app.clone();
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |handle| {
            tauri::WebviewWindowBuilder::new(handle, "main", tauri::WebviewUrl::External(url.clone()))
                .title("FW Deck")
                .inner_size(1360.0, 860.0)
                .min_inner_size(860.0, 540.0)
                // Lets the page receive dropped firmware files itself.
                .disable_drag_drop_handler()
                .build()?;
            let closing = setup_app.clone();
            setup_app.updates.check(handle.handle().clone(), move || closing.shutdown());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("cannot start the window")
        .run(move |_, event| {
            if let tauri::RunEvent::Exit = event {
                app.shutdown();
            }
        });
}
