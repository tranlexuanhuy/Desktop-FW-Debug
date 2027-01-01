# Developer guide

For what the app does, see the [main README](../README.md).

## How it fits together

FW Deck is one Rust binary. It starts a small HTTP server on `127.0.0.1` and opens a Tauri window that shows the page from that server. The page calls a JSON API (`/api/...`) and receives log lines as server-sent events (`/api/events`). Every request needs a random token that is created at start-up.

## Run

```bash
cargo run --release --manifest-path src-tauri/Cargo.toml
```

To use a browser instead of the app window:

```bash
cargo run --release --manifest-path src-tauri/Cargo.toml -- --serve
```

Then open http://127.0.0.1:8766. Use `--port` to change the port. The files in `ui/` and `templates/` are compiled into the binary, so rebuild after you change them.

## Check before you commit

Run these in `src-tauri/`. CI runs the same three.

```bash
cargo fmt --check
```

```bash
cargo clippy --all-targets -- -D warnings
```

```bash
cargo test
```

Some tests are skipped when `esptool` is not installed.

## Backend: `src-tauri/src/`

| Module | Contents |
|---|---|
| `firmware/chip.rs` | Chip catalog. Add a new chip here. |
| `firmware/tools.rs` | Flashing and toolchain programs, and where to find them |
| `firmware/flash.rs` | Command lines for flash, erase, info and recover |
| `firmware/image.rs` | Firmware files and the checks before flashing |
| `firmware/partition.rs` | Partition templates, alignment rules, export |
| `firmware/catalog.rs` | Chip and method list sent to the page |
| `firmware/project.rs` | Project and build output detection |
| `firmware/production.rs` | Batch flashing |
| `firmware/ota.rs` | Over-the-air update commands |
| `firmware/crash.rs`, `firmware/size.rs` | Crash decoding, Flash and RAM use |
| `serial/` | Ports, monitor, demo device, auto-reply |
| `linux/` | Linux boards: settings, SSH, build and deploy plan, board probe, Git download |
| `assist/` | Tool check, error explainer, chip guide, board detection, starter projects |
| `process/` | Runs external programs, plain or on a pseudo terminal |
| `server/` | HTTP server, JSON API, events, system dialogs |
| `update.rs`, `util.rs` | In-app update, small shared helpers |

## Interface: `ui/`

| Folder | Contents |
|---|---|
| `js/core/` | DOM helpers, API calls, dialogs, log rendering, resizing |
| `js/terminal/` | Serial panes, device list, plot, power chart, full terminal |
| `js/views/` | One file for each tab |
| `js/linux/` | The Linux tab |
| `js/app/` | Events, command palette, theme, update window, start-up |
| `css/` | Styles. The order of the `<link>` tags in `index.html` matters. |
| `vendor/` | xterm.js, unchanged, with its licences |

The scripts are plain `<script>` files that share one global scope. `js/app/main.js` is loaded last. A new file needs a line in `index.html` and in `ASSETS` in `server/http.rs`. A test fails when a linked file is not served.

## Package and release

Build a Mac app into `dist/FW Deck.app`:

```bash
./scripts/make-app.sh
```

To release, set the same version in `src-tauri/Cargo.toml` and in a tag, for example `v1.1.3`, and push both. The workflow in `.github/workflows/release.yml` builds the Mac and Windows downloads, signs the update and creates the Release.

## Data

Saved commands, auto-reply rules and the production CSV are in `~/Library/Application Support/FWDeck` on Mac and `%APPDATA%\FWDeck` on Windows. Set `FWDECK_DATA` to use another folder. Downloaded files are saved to `~/Downloads`.
