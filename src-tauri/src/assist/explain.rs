//! Plain-language explanations of common build, flash and boot errors.

use crate::firmware::chip::{self, Family};
use serde_json::{json, Value};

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
    let family = chip::get(chip).ok().map(|c| c.family);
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
