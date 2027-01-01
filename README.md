# FW Deck

A desktop tool for firmware engineers. It brings a multi-pane serial monitor, flashing, batch production flashing, OTA updates, partition planning, crash decoding and Linux board deployment over SSH into one app. It supports ESP32, nRF, STM32, RP2040 and Linux boards.

Everything runs on your computer. The app's own server listens on `127.0.0.1` only. The only network traffic is what you start yourself (SSH to a board, a Git download, OTA) plus the check for a new version.

![FW Deck power chart: current and voltage over one minute, with boot, WiFi, MQTT, sleep and error markers above the serial log](docs/screenshots/1-power-chart.jpg)

*Terminal tab with the power chart, shown with simulated data. For real values, the board has to print them in its log, for example `V=5.02 I=38.5mA`, from a sensor such as an INA219 or INA226.*

## Features

| Tab | What it does |
|---|---|
| Project | Pick a PlatformIO, ESP-IDF, Zephyr, Makefile or CubeMX project. FW Deck finds the firmware files and flash addresses, then builds and flashes them. It also tracks Flash and RAM size across builds. |
| Terminal | Serial monitor with several panes, colour by log level, regex filter, auto-reconnect and hints for common errors. It can chart values such as `temp=27.4`, plot a power profile, and send saved commands. Auto-reply sends a text when it sees another in the log. A full terminal (vi, top, Ctrl+C) is built in. |
| Linux | Choose a project folder or paste a Git link. FW Deck detects how to build, deploy, run and log it. Enter the board's IP, user and SSH port, then press Build, Deploy, Run or Log. It shows the Output, the board log (`journalctl`, `dmesg`) and an SSH terminal side by side, and it can install an SSH key for you. |
| Flash | Drop `.bin`, `.hex`, `.elf` or `.uf2` files. FW Deck fills in addresses and warns about the wrong chip, wrong offset or overlapping files. |
| Production | Batch flashing. ESP boards flash as soon as you plug them in. For nRF and STM32, press one button per board. It logs the MAC or UID and PASS or FAIL to a CSV file and skips boards that already passed. |
| OTA | ArduinoOTA, HTTP upload, and MCUboot SMP over BLE or UDP. |
| Partitions | Design an ESP `partitions.csv`, or a linker `MEMORY` block for nRF, STM32 and RP2040. FW Deck checks alignment and sector boundaries. |
| Debug | Turn an ESP Backtrace or a Cortex-M PC, LR and CFSR into function names and line numbers. Show Flash and RAM use from an `.elf` file. Includes a hex calculator. |

Press `⌘K` (`Ctrl+K` on Windows) to search ports, projects and commands.

## Download

Open the [Releases](https://github.com/tranlexuanhuy/Desktop-FW-Debug/releases/latest) page and download the file for your computer:

| Computer | File |
|---|---|
| Mac with Apple silicon (M1, M2, M3, M4) | [FW-Deck-Mac-arm64.zip](https://github.com/tranlexuanhuy/Desktop-FW-Debug/releases/latest/download/FW-Deck-Mac-arm64.zip) |
| Mac with an Intel chip | [FW-Deck-Mac-x64.zip](https://github.com/tranlexuanhuy/Desktop-FW-Debug/releases/latest/download/FW-Deck-Mac-x64.zip) |
| Windows 10/11 (64-bit) | [FW-Deck-Windows-x64-setup.exe](https://github.com/tranlexuanhuy/Desktop-FW-Debug/releases/latest/download/FW-Deck-Windows-x64-setup.exe) |

Not sure which chip your Mac has? Open the Apple menu, choose **About This Mac** and read the "Chip" line.

### Install on Mac

1. Unzip the file and drag `FW Deck.app` into the `Applications` folder.
2. The app is not code-signed yet, so macOS blocks the first launch. Open Terminal and run:
   ```bash
   xattr -cr "/Applications/FW Deck.app"
   ```
3. Open `FW Deck` as usual.

### Install on Windows

1. Run the downloaded `setup.exe`. If Windows shows "Windows protected your PC", click **More info**, then **Run anyway**.
2. Open `FW Deck` from the Start menu.

### Updates

From version 1.0.1, FW Deck checks for a new version when it starts. When one is available, a window opens in the middle of the screen. Click **Update now** to download and install it, or **Later** to keep working with the current version. Versions older than 1.1.1 show the offer as a bar at the top of the window instead.

### Flashing tools you install yourself

FW Deck runs the flashing tools that are already on your computer, so install the ones you need: `esptool` (ESP32), `openocd` or `st-flash` (STM32), `nrfjprog` or `nrfutil` (nRF), `picotool` (RP2040), `dfu-util` (USB DFU). When a tool is missing, the app tells you its name and how to install it.

The Linux tab needs `ssh`, `scp` and `tar` on your computer. Windows 10/11 includes them. The interactive terminals (the full terminal pane and the SSH terminal) are not available on Windows yet.

## Build from source

You need Rust 1.90 or newer. On a Mac, also install the Xcode Command Line Tools.

```bash
cargo run --release --manifest-path src-tauri/Cargo.toml
```

## Repository layout

| Folder | Contents |
|---|---|
| `src-tauri/` | The Rust backend: firmware, serial, Linux board and local server code |
| `ui/` | The interface in plain HTML, CSS and JavaScript, without a build step |
| `templates/` | Source code of the starter firmware projects |
| `scripts/` | Packaging and icon scripts |
| `docs/` | Developer guide and screenshots |

See the [developer guide](docs/development.md) for the module map, tests and releases, and [CONTRIBUTING.md](CONTRIBUTING.md) before you send a change.
