//! Help for beginners: tool check, plain-language error explanations,
//! per-chip cheat sheets and board detection from USB ids.

use crate::chips::{self, Chip, Family};
use crate::ports;
use serde_json::{json, Value};
use std::io::Read;
use std::process::Stdio;
use std::time::{Duration, Instant};

// ---------------------------------------------------------------- doctor

/// Tools every beginner needs besides the flashers: (key, label, executable, install hint, used for).
const BASICS: &[(&str, &str, &str, &str, &str)] = &[
    ("python3", "Python 3", if cfg!(windows) { "python" } else { "python3" }, if cfg!(windows) { "Download Python from python.org and tick 'Add to PATH' during install" } else { "brew install python" }, "Needed to install esptool, pyocd and PlatformIO"),
    ("pio", "PlatformIO", "pio", "pip install platformio", "Builds the starter projects and PlatformIO projects"),
    ("git", "Git", "git", if cfg!(windows) { "Download Git from git-scm.com" } else { "xcode-select --install" }, "Downloads source code and examples"),
];

/// Run `exe args` and return the first output line, giving up after `limit`.
fn first_line(exe: &str, args: &[&str], limit: Duration) -> Option<String> {
    let mut child = crate::util::command(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    if out.trim().is_empty() {
        child.stderr.take()?.read_to_string(&mut out).ok()?;
    }
    out.lines().map(str::trim).find(|l| !l.is_empty()).map(str::to_string)
}

fn families_for(key: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for chip in chips::CHIPS {
        if chip.methods().contains(&key) {
            let name = family_label(chip.family);
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

fn family_label(family: Family) -> &'static str {
    match family {
        Family::Esp => "ESP32",
        Family::Nrf => "nRF",
        Family::Stm32 => "STM32",
        Family::Rp2 => "RP2040",
    }
}

pub fn doctor() -> Value {
    let mut tools = Vec::new();
    for (key, label, exe, hint, used) in BASICS {
        tools.push(tool_row(key, label, exe, hint, json!([used]), "basic"));
    }
    for (key, label, exe, hint) in chips::METHODS {
        tools.push(tool_row(key, label, exe, hint, json!(families_for(key)), "flasher"));
    }
    let ready: Vec<Value> = chips::CHIPS
        .iter()
        .filter(|chip| chip.methods().iter().any(|m| chips::METHODS.iter().any(|(k, _, exe, _)| k == m && chips::find_tool(exe).is_some())))
        .map(|chip| json!(chip.key))
        .collect();
    json!({"tools": tools, "ready_chips": ready})
}

fn tool_row(key: &str, label: &str, exe: &str, hint: &str, needed_for: Value, group: &str) -> Value {
    let path = chips::find_tool(exe);
    let version = path.as_deref().and_then(|p| first_line(p, &["--version"], Duration::from_secs(3)));
    json!({
        "id": key, "name": label, "group": group, "found": path.is_some(),
        "path": path, "version": version, "needed_for": needed_for, "install": hint,
    })
}

// --------------------------------------------------------------- explain

struct Rule {
    /// Lower-case fragments. The rule matches when any one appears in the text.
    needles: &'static [&'static str],
    /// Only for these families. Empty means every chip.
    families: &'static [Family],
    title: &'static str,
    meaning: &'static str,
    fix: &'static [&'static str],
    severity: &'static str,
}

const ESP: &[Family] = &[Family::Esp];
const NRF: &[Family] = &[Family::Nrf];
const STM: &[Family] = &[Family::Stm32];
const RP2: &[Family] = &[Family::Rp2];
const ANY: &[Family] = &[];

static RULES: &[Rule] = &[
    Rule {
        needles: &["wrong boot mode detected", "waiting for download"],
        families: ESP,
        title: "Chip is not in flashing mode",
        meaning: "The chip booted its old program instead of waiting for new firmware.",
        fix: &[
            "Hold the BOOT button (or connect GPIO0 to GND).",
            "Press and release EN/RESET, then release BOOT.",
            "Flash again. If the board enters flashing mode automatically, try another USB cable.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["failed to connect to esp", "no serial data received", "timed out waiting for packet header", "chip stopped responding"],
        families: ESP,
        title: "Cannot connect to the ESP chip",
        meaning: "The computer opened the port but the chip did not answer. Usually a bad cable, wrong boot mode or wrong port.",
        fix: &[
            "Use a USB cable that carries data. Charge-only cables do not work.",
            "Hold BOOT, press RESET, release BOOT, then flash again.",
            "Unplug anything connected to GPIO0, GPIO2, TX and RX while flashing.",
            "Try another USB port on the computer and avoid unpowered USB hubs.",
            "Check that the right serial port is selected in the device list.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["could not open port", "could not configure port", "resource busy", "device or resource busy", "access is denied", "permissionerror", "denied: '/dev/"],
        families: ANY,
        title: "Serial port is busy or access is denied",
        meaning: "Another program (serial monitor, Arduino IDE, terminal) holds the port, or the operating system has not allowed access.",
        fix: &[
            "Close the serial monitor in every other program, including a Terminal pane in FW Deck that uses the same port.",
            "Unplug the cable and plug it in again.",
            "Linux: run `sudo usermod -aG dialout $USER`, then log out and log in again.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["brownout detector was triggered"],
        families: ESP,
        title: "Chip lost power (brownout)",
        meaning: "The voltage dropped below the safe level, so the chip restarted. This often happens when Wi-Fi or Bluetooth turns on.",
        fix: &[
            "Use a short, good-quality USB cable and plug it straight into the computer, not through a hub.",
            "Use a separate 5 V supply with enough current (500 mA or more).",
            "On a custom board, add a 100 µF capacitor near the 3V3 pin.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["guru meditation error", "loadprohibited", "storeprohibited", "instrfetchprohibited"],
        families: ESP,
        title: "Program crashed (Guru Meditation)",
        meaning: "The CPU accessed invalid memory. Common causes are a NULL pointer, an array overflow or use of freed memory.",
        fix: &[
            "Copy the 'Backtrace:' lines into the Debug tab and press Decode to find the faulty line of code.",
            "Check pointers for NULL before using them.",
            "Check array indexes and buffer sizes.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["stack canary watchpoint triggered", "stack overflow"],
        families: ANY,
        title: "Stack overflow",
        meaning: "A task or function used more stack memory than it was given.",
        fix: &[
            "Increase the task stack size (for example from 2048 to 4096).",
            "Do not declare large arrays as local variables. Use static variables or malloc.",
            "Avoid deep recursion.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["task watchdog got triggered", "task_wdt", "rtcwdt_rtc_reset", "wdt reset"],
        families: ANY,
        title: "Watchdog reset the chip",
        meaning: "The program got stuck in a loop or waited too long, so the watchdog reset the chip.",
        fix: &[
            "Look for a while loop that never exits or a wait with no timeout.",
            "Add a delay or yield the CPU (vTaskDelay, yield) inside long loops.",
            "Split heavy work into several small steps.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["invalid header: 0xffffffff", "flash read err", "invalid image header", "image requires chip revision"],
        families: ESP,
        title: "Flash is empty or firmware is at the wrong address",
        meaning: "The bootloader found no valid program at the address it reads.",
        fix: &[
            "Flash all three files (bootloader, partition table and app), each at its correct address.",
            "Select the right chip. ESP32 firmware does not run on an ESP32-S3.",
            "Try 'Erase all flash' and flash again.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["a fatal error occurred: the chip stopped responding", "invalid head of packet"],
        families: ESP,
        title: "Flashing link failed midway",
        meaning: "The connection dropped, or the speed is too high for the cable.",
        fix: &["Lower the flashing speed to 115200.", "Change the USB cable or port.", "Flash again from the start."],
        severity: "error",
    },
    Rule {
        needles: &["no accessible rp2040", "no accessible rp2", "no accessible rp"],
        families: RP2,
        title: "RP2040 board not found in BOOTSEL mode",
        meaning: "picotool can only flash when the board appears as a USB drive (RPI-RP2).",
        fix: &["Unplug the cable.", "Hold the BOOTSEL button on the board.", "Plug the USB cable into the computer, then release the button.", "Flash again."],
        severity: "error",
    },
    Rule {
        needles: &["no debuggers connected", "cannot connect to j-link", "no j-link", "no segger"],
        families: NRF,
        title: "J-Link probe not found",
        meaning: "The computer cannot find the probe (on a DK kit or a standalone J-Link).",
        fix: &[
            "DK kit: plug the cable into the probe's USB port (labelled nRF USB or DEBUG), not the chip's own USB port.",
            "Turn on the kit's power switch.",
            "Install the SEGGER J-Link driver if it is missing.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["approtect", "ap protection", "the device is protected", "readback protection", "cannot read memory"],
        families: NRF,
        title: "Chip is locked (APPROTECT)",
        meaning: "Earlier firmware enabled read and write protection over debug. Erase the whole chip to unlock it.",
        fix: &["Press 'Recover nRF' (erases the flash and the lock).", "Flash the firmware again after the recover finishes."],
        severity: "error",
    },
    Rule {
        needles: &["unable to connect to the target", "init mode failed", "no st-link detected", "stlink_usb_open", "error: open failed", "could not find stm32"],
        families: STM,
        title: "Cannot connect to the STM32 through ST-Link",
        meaning: "The programmer cannot see the chip, or cannot see the ST-Link at all.",
        fix: &[
            "Check the SWD wires: SWDIO, SWCLK, GND and 3V3.",
            "The board must be powered while flashing.",
            "Hold RESET on the board, start flashing, and release RESET when 'Connecting' appears.",
            "If PA13/PA14 were used as GPIO, the chip lost SWD: set BOOT0 = 1 and erase the flash.",
            "Unplug the ST-Link cable and plug it in again.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["command not found", "is not recognized as an internal or external command", "no such file or directory: 'esptool", "os error 2"],
        families: ANY,
        title: "A required tool is not installed",
        meaning: "FW Deck called an external program but could not find it.",
        fix: &["Open the system check page to see which tools are missing and how to install them.", "Restart FW Deck after installing."],
        severity: "error",
    },
    Rule {
        needles: &["region `flash' overflowed", "region `rom' overflowed", "will not fit in region", "section `.text' will not fit"],
        families: ANY,
        title: "Firmware is larger than the flash",
        meaning: "The built program no longer fits in the chip's flash.",
        fix: &["Enable size optimisation (-Os).", "Remove libraries or features you do not use.", "Choose a chip or partition table with more flash."],
        severity: "error",
    },
    Rule {
        needles: &["region `ram' overflowed", "region `dram0_0_seg' overflowed", "dram0_0_seg' overflowed"],
        families: ANY,
        title: "Out of RAM at build time",
        meaning: "Global variables and fixed buffers use more than the chip's RAM.",
        fix: &["Reduce the size of global arrays.", "Mark fixed data as const so it is stored in flash.", "Use the heap for buffers needed only at run time."],
        severity: "error",
    },
    Rule {
        needles: &["undefined reference to"],
        families: ANY,
        title: "Linker cannot find a function or variable",
        meaning: "The code calls a function that is declared but has no definition in the build.",
        fix: &["Check that the .c/.cpp file with that function is part of the project.", "Add the missing library to platformio.ini or CMakeLists.txt.", "Check the function name is spelled correctly, especially when mixing C and C++ (extern \"C\")."],
        severity: "error",
    },
    Rule {
        needles: &["fatal error:", "no such file or directory"],
        families: ANY,
        title: "#include file not found",
        meaning: "The compiler cannot find the header file named in the code.",
        fix: &["Check the file name uses the right upper and lower case.", "Install the library that provides it (lib_deps in platformio.ini, or a component in ESP-IDF).", "Add the folder with the header to the include path."],
        severity: "error",
    },
    Rule {
        needles: &["a fatal error occurred: this chip is", "chip is esp", "this esp32 board"],
        families: ESP,
        title: "Wrong chip selected",
        meaning: "The real chip differs from the chip selected in FW Deck or in the project.",
        fix: &["Read the chip name in the original message and select the right chip.", "Rebuild the project for the right board."],
        severity: "error",
    },
    Rule {
        needles: &["warning: "],
        families: ANY,
        title: "Compiler warning",
        meaning: "The build ran, but part of the code looks suspicious. Warnings often point to real bugs later.",
        fix: &["Read the warning line to find the file and line.", "Fix warnings about uninitialised variables or data types."],
        severity: "warning",
    },
];

/// Match raw log text against the rules. `chip` is a chip key and may be empty.
pub fn explain(text: &str, chip: &str) -> Value {
    let lower = text.to_lowercase();
    let family = chips::get(chip).ok().map(|c| c.family);
    let mut matches = Vec::new();
    for rule in RULES {
        if !rule.families.is_empty() && family.is_some_and(|f| !rule.families.contains(&f)) {
            continue;
        }
        if let Some(needle) = rule.needles.iter().find(|n| lower.contains(*n)) {
            // The generic warning rule only shows when nothing else matched.
            if rule.severity == "warning" && !matches.is_empty() {
                continue;
            }
            matches.push(json!({
                "title": rule.title, "meaning": rule.meaning, "fix": rule.fix,
                "severity": rule.severity, "matched": needle,
            }));
        }
    }
    json!({"matches": matches})
}

// ------------------------------------------------------------ chip guide

fn pins(list: &[(&str, &str)]) -> Value {
    json!(list.iter().map(|(pin, why)| json!({"pin": pin, "why": why})).collect::<Vec<_>>())
}

/// Facts that depend on the exact chip. Only what is certain is listed: an
/// empty `uart` means "read the datasheet", never a guess.
fn chip_facts(key: &str) -> Option<Value> {
    let esp_boot = "Hold BOOT (GPIO0 to GND), press and release RESET/EN, then release BOOT.";
    Some(match key {
        "esp32" => json!({
            "boot_mode": esp_boot,
            "uart": {"tx": "GPIO1", "rx": "GPIO3"},
            "avoid_pins": pins(&[
                ("GPIO0", "Strapping pin: low at reset enters flashing mode."),
                ("GPIO2", "Strapping pin: must float or be low while flashing."),
                ("GPIO12", "Strapping pin: high at reset selects the wrong flash voltage and the chip will not boot."),
                ("GPIO15", "Strapping pin: affects the boot log."),
                ("GPIO6-GPIO11", "Connected to the internal SPI flash. Do not use."),
                ("GPIO34-GPIO39", "Input only, with no internal pull resistor."),
            ]),
            "notes": ["ADC2 cannot be read while Wi-Fi is on. Use ADC1 pins (GPIO32-39)."],
        }),
        "esp32s2" => json!({
            "boot_mode": "Hold BOOT (GPIO0), press and release RESET, then release BOOT.",
            "uart": {"tx": "GPIO43", "rx": "GPIO44"},
            "avoid_pins": pins(&[
                ("GPIO0", "Strapping pin: low at reset enters flashing mode."),
                ("GPIO45", "Strapping pin: selects the flash voltage."),
                ("GPIO46", "Strapping pin: selects the boot mode."),
                ("GPIO19-GPIO20", "Native USB pins. Do not use them as GPIO if you need USB."),
            ]),
            "notes": [],
        }),
        "esp32s3" => json!({
            "boot_mode": "Hold BOOT (GPIO0), press and release RESET, then release BOOT. The native USB port can also enter flashing mode by itself.",
            "uart": {"tx": "GPIO43", "rx": "GPIO44"},
            "avoid_pins": pins(&[
                ("GPIO0", "Strapping pin: low at reset enters flashing mode."),
                ("GPIO3", "Strapping pin: selects the JTAG source."),
                ("GPIO45", "Strapping pin: selects the flash voltage."),
                ("GPIO46", "Strapping pin: selects the boot mode."),
                ("GPIO19-GPIO20", "Native USB pins. Do not use them as GPIO if you need USB."),
                ("GPIO26-GPIO32", "Connected to the SPI flash. Do not use."),
            ]),
            "notes": ["Modules with octal PSRAM (such as N8R8) also use GPIO33-GPIO37."],
        }),
        "esp32c3" => json!({
            "boot_mode": "Hold BOOT (GPIO9), press and release RESET/EN, then release BOOT. The native USB port enters flashing mode by itself.",
            "uart": {"tx": "GPIO21", "rx": "GPIO20"},
            "avoid_pins": pins(&[
                ("GPIO2", "Strapping pin: must be high or floating at reset."),
                ("GPIO8", "Strapping pin: affects flashing mode."),
                ("GPIO9", "Strapping pin: low at reset enters flashing mode."),
                ("GPIO18-GPIO19", "Native USB pins. Do not use them as GPIO if you need USB."),
            ]),
            "notes": [],
        }),
        "esp32c6" => json!({
            "boot_mode": "Hold BOOT (GPIO9), press and release RESET/EN, then release BOOT.",
            "uart": {"tx": "GPIO16", "rx": "GPIO17"},
            "avoid_pins": pins(&[
                ("GPIO8", "Strapping pin: affects flashing mode."),
                ("GPIO9", "Strapping pin: low at reset enters flashing mode."),
                ("GPIO12-GPIO13", "Native USB pins. Do not use them as GPIO if you need USB."),
            ]),
            "notes": [],
        }),
        "esp8266" => json!({
            "boot_mode": "Connect GPIO0 to GND (hold the FLASH button), press and release RESET, then release FLASH.",
            "uart": {"tx": "GPIO1", "rx": "GPIO3"},
            "avoid_pins": pins(&[
                ("GPIO0", "Strapping pin: low at reset enters flashing mode."),
                ("GPIO2", "Strapping pin: must be high at reset."),
                ("GPIO15", "Strapping pin: must be low at reset."),
                ("GPIO6-GPIO11", "Connected to the SPI flash. Do not use."),
            ]),
            "notes": ["Pin A0 reads 1 V at most on a bare module (NodeMCU boards have a voltage divider)."],
        }),
        "nrf52840" | "nrf52832" => json!({
            "boot_mode": "No separate boot mode. Flash over SWD with a J-Link or the probe on a DK kit. USB dongles use their own bootloader: press RESET to enter it.",
            "uart": null,
            "avoid_pins": pins(&[
                ("P0.09-P0.10", "NFC pins by default. Enable the matching configuration to use them as GPIO."),
            ]),
            "notes": ["UART pins are free to choose in code. On DK kits, the UART is already wired to the virtual USB port."],
        }),
        "stm32f103c8" => json!({
            "boot_mode": "Flash with ST-Link over SWD (recommended). To flash over UART: set the BOOT0 jumper to 1, press RESET, flash through PA9 (TX) and PA10 (RX), then set BOOT0 back to 0.",
            "uart": {"tx": "PA9", "rx": "PA10"},
            "avoid_pins": pins(&[
                ("PA13", "SWDIO: using it as GPIO breaks the ST-Link connection."),
                ("PA14", "SWCLK: using it as GPIO breaks the ST-Link connection."),
                ("PA11-PA12", "USB pins."),
                ("PB2", "BOOT1: affects the boot mode."),
            ]),
            "notes": ["The Blue Pill LED is on pin PC13 and lights when the pin is low."],
        }),
        "stm32f411ce" => json!({
            "boot_mode": "Hold BOOT0, press and release RESET, then release BOOT0 to enter the USB DFU bootloader. Or flash with ST-Link over SWD.",
            "uart": {"tx": "PA9", "rx": "PA10"},
            "avoid_pins": pins(&[
                ("PA13", "SWDIO: using it as GPIO breaks the ST-Link connection."),
                ("PA14", "SWCLK: using it as GPIO breaks the ST-Link connection."),
                ("PA11-PA12", "USB pins."),
            ]),
            "notes": ["The Black Pill LED is on pin PC13 and lights when the pin is low."],
        }),
        "rp2040" => json!({
            "boot_mode": "Unplug the cable, hold BOOTSEL, plug in the USB cable, then release the button. The board appears as an RPI-RP2 drive.",
            "uart": {"tx": "GP0", "rx": "GP1"},
            "avoid_pins": pins(&[
                ("GP23-GP25", "On the Raspberry Pi Pico these are used for power, USB detection and the LED."),
                ("GP29", "On the Pico this measures the supply voltage (ADC3)."),
            ]),
            "notes": ["The SWD probe uses dedicated pins and takes no GPIO."],
        }),
        _ => return None,
    })
}

fn family_defaults(chip: &Chip) -> Value {
    match chip.family {
        Family::Esp => json!({
            "boot_mode": "Hold BOOT (usually GPIO0 or GPIO9), press and release RESET/EN, then release BOOT.",
            "uart": null,
            "avoid_pins": [],
            "notes": ["FW Deck has no detailed pin table for this chip. Read the 'Strapping Pins' section of the datasheet before wiring."],
        }),
        Family::Nrf => json!({
            "boot_mode": "No separate boot mode. Flash over SWD with a J-Link or the probe on a DK kit.",
            "uart": null,
            "avoid_pins": [],
            "notes": ["UART pins are free to choose in code. See the 'Pin assignments' section of the datasheet."],
        }),
        Family::Stm32 => json!({
            "boot_mode": "Flash with ST-Link over SWD. To enter the system bootloader, set BOOT0 = 1 and press RESET.",
            "uart": null,
            "avoid_pins": pins(&[("SWDIO / SWCLK", "Usually PA13 and PA14. Using them as GPIO breaks the ST-Link connection.")]),
            "notes": ["See the datasheet for the UART pins and bootloader of this chip family."],
        }),
        Family::Rp2 => json!({
            "boot_mode": "Unplug the cable, hold BOOTSEL, plug in the USB cable, then release the button.",
            "uart": null,
            "avoid_pins": [],
            "notes": [],
        }),
    }
}

pub fn chip_guide(key: &str) -> crate::util::Result<Value> {
    let chip = chips::get(key)?;
    let mut guide = chip_facts(key).unwrap_or_else(|| family_defaults(chip));
    let detailed = chip_facts(key).is_some();
    if let Some(map) = guide.as_object_mut() {
        map.insert("chip".into(), json!(chip.key));
        map.insert("label".into(), json!(chip.label));
        map.insert("family".into(), json!(family_label(chip.family)));
        map.insert("detailed".into(), json!(detailed));
        map.insert("methods".into(), json!(chip.methods()));
    }
    Ok(guide)
}

// ---------------------------------------------------------- detect board

/// What a USB id tells us: (label, likely families, advice).
fn identify(vid: u16, pid: u16) -> (&'static str, &'static [&'static str], &'static str) {
    match (vid, pid) {
        (0x303A, 0x1001) => ("Espressif USB-JTAG/serial", &["esp32s3", "esp32c3", "esp32c6", "esp32h2"], "The chip's native USB port. No driver needed."),
        (0x303A, 0x0002) => ("Espressif USB native", &["esp32s2", "esp32s3"], "The chip is in USB flashing mode."),
        (0x303A, _) => ("Espressif USB native", &["esp32s2", "esp32s3", "esp32c3", "esp32c6"], "The chip's native USB port. No driver needed."),
        (0x10C4, 0xEA60) => ("CP210x bridge", &["esp32", "esp8266"], "Silicon Labs USB-UART bridge. Install the CP210x driver if the computer does not recognise it."),
        (0x1A86, 0x7523) => ("CH340 bridge", &["esp32", "esp8266"], "WCH USB-UART bridge. Install the CH340 driver if the computer does not recognise it."),
        (0x1A86, _) => ("CH34x bridge", &["esp32", "esp8266"], "WCH USB-UART bridge. Install the CH34x driver if the computer does not recognise it."),
        (0x0403, _) => ("FTDI bridge", &["esp32", "esp8266", "stm32f103c8"], "USB-UART bridge. Also used on many homemade programmers."),
        (0x1366, _) => ("SEGGER J-Link", &["nrf52840", "nrf52832", "nrf5340", "nrf9160"], "Programmer on nRF DK kits. Flashes over SWD."),
        (0x0483, _) => ("ST-Link", &["stm32f103c8", "stm32f411ce"], "STMicroelectronics programmer. Flashes over SWD."),
        (0x1915, _) => ("Nordic Semiconductor", &["nrf52840"], "Nordic dongle or kit. A dongle enters its bootloader when RESET is pressed."),
        (0x2E8A, _) => ("Raspberry Pi RP2040", &["rp2040"], "RP2040 board. Enter BOOTSEL mode to flash it."),
        (0x239A, _) => ("Adafruit", &["rp2040", "nrf52840", "esp32s2", "esp32s3"], "Adafruit board. It can use several chip families."),
        _ => ("USB serial device", &[], "This device is not recognised. Select the chip manually."),
    }
}

pub fn detect_board() -> Value {
    let boards: Vec<Value> = ports::usb_ports()
        .into_iter()
        .map(|p| {
            let (bridge, guess, advice) = identify(p.vid, p.pid);
            json!({
                "port": p.port, "id": format!("{:04x}:{:04x}", p.vid, p.pid),
                "bridge": bridge, "chip_candidates": guess, "advice": advice,
            })
        })
        .collect();
    let tips: Vec<&str> = if boards.is_empty() {
        vec![
            "Connect the board with a USB cable that carries data. Charge-only cables show no port.",
            "Try another USB port, or plug in directly without a hub.",
            "Boards with a CP210x or CH340 chip need a separate driver on some computers.",
            "RP2040 board: hold BOOTSEL while plugging in the cable to enter flashing mode.",
            "ST-Link and J-Link programmers appear only once plugged in.",
        ]
    } else {
        Vec::new()
    };
    json!({"boards": boards, "tips": tips})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_chip_has_a_guide() {
        for chip in chips::CHIPS {
            let guide = chip_guide(chip.key).unwrap();
            assert!(guide["boot_mode"].as_str().is_some_and(|s| !s.is_empty()), "{}", chip.key);
        }
    }

    #[test]
    fn unknown_chip_is_an_error() {
        assert!(chip_guide("nope").is_err());
    }

    #[test]
    fn explains_a_wrong_boot_mode() {
        let out = explain("A fatal error occurred: Failed to connect to ESP32: Wrong boot mode detected (0x13)!", "esp32");
        let titles: Vec<&str> = out["matches"].as_array().unwrap().iter().filter_map(|m| m["title"].as_str()).collect();
        assert!(titles.contains(&"Chip is not in flashing mode"), "{titles:?}");
    }

    #[test]
    fn family_filter_hides_other_chips_rules() {
        let out = explain("No debuggers connected", "esp32");
        assert!(out["matches"].as_array().unwrap().is_empty());
        let out = explain("No debuggers connected", "nrf52840");
        assert_eq!(out["matches"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn warnings_only_show_alone() {
        let out = explain("main.c:1: warning: unused variable\nundefined reference to `foo'", "");
        let list = out["matches"].as_array().unwrap();
        assert!(list.iter().all(|m| m["severity"] != "warning"));
        assert!(!list.is_empty());
    }

    #[test]
    fn clean_log_has_no_match() {
        assert!(explain("Hard resetting via RTS pin...", "esp32")["matches"].as_array().unwrap().is_empty());
    }

    #[test]
    fn known_usb_bridges_are_named() {
        assert_eq!(identify(0x10C4, 0xEA60).0, "CP210x bridge");
        assert!(identify(0xFFFF, 1).1.is_empty());
    }

    #[test]
    fn doctor_lists_every_flasher() {
        let out = doctor();
        let tools = out["tools"].as_array().unwrap();
        assert!(tools.len() >= chips::METHODS.len());
        assert!(tools.iter().any(|t| t["id"] == "esptool"));
    }
}
