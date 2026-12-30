# FW Deck (Rust + Tauri)

The Rust version of FW Deck. It ships as a Mac and Windows app. For what the app does, see the [main README](../../README.md).

## Build the app

```bash
./make-app.sh
```

The result is `dist/FW Deck.app`. You need Rust 1.90 or newer and the Xcode Command Line Tools.

## Run in a browser (no app window)

```bash
cargo run --release -- --serve
```

Open http://127.0.0.1:8766. Use `--port` to change the port. The UI files are embedded into the binary at build time, so rebuild after you change anything in `ui/`.

## Test

```bash
cargo test
```

## Layout

| File | Contents |
|---|---|
| `src/chips.rs` | Chip list, flash commands, partitions. Add a new chip here. |
| `src/ports.rs` | Serial ports, monitor, demo device |
| `src/jobs.rs` | Runs external commands and streams their output |
| `src/project.rs` | Project and build-file detection |
| `src/production.rs` | Batch flashing |
| `src/ota.rs` | OTA |
| `src/analyze.rs` | Crash decoding, size report |
| `src/linux.rs`, `src/recipe.rs` | Linux boards: detect build / deploy / run commands, run them over SSH |
| `src/guide.rs`, `src/examples.rs` | Tool check, error explainer, chip guide, board detection, starter projects |
| `src/update.rs` | In-app updates |
| `src/api.rs`, `src/server.rs` | API and local HTTP server |
| `ui/` | The interface (embedded into the binary at build time) |

## Notes

- Data (saved commands, auto-reply rules, production CSV) lives in `~/Library/Application Support/FWDeck` on Mac. Set the `FWDECK_DATA` environment variable to use another folder.
- Downloaded files (logs, `partitions.csv`, CSV) are saved to `~/Downloads`.
- The app still needs the flashing tools installed on your computer: `esptool`, `openocd`, `nrfjprog` and so on.
- To release, set the same version in `Cargo.toml` and in a tag, for example `v1.1.2`, and push both. The workflow in `.github/workflows/release.yml` does the rest.
