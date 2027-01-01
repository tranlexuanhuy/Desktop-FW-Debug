//! Guess the board family from the USB ids of the connected ports.

use crate::serial::ports;
use serde_json::{json, Value};

/// What a USB id tells us: (label, likely families, advice).
fn identify(vid: u16, pid: u16) -> (&'static str, &'static [&'static str], &'static str) {
    match (vid, pid) {
        (0x303A, 0x1001) => (
            "Espressif USB-JTAG/serial",
            &["esp32s3", "esp32c3", "esp32c6", "esp32h2"],
            "The chip's native USB port. No driver needed.",
        ),
        (0x303A, 0x0002) => ("Espressif USB native", &["esp32s2", "esp32s3"], "The chip is in USB flashing mode."),
        (0x303A, _) => (
            "Espressif USB native",
            &["esp32s2", "esp32s3", "esp32c3", "esp32c6"],
            "The chip's native USB port. No driver needed.",
        ),
        (0x10C4, 0xEA60) => (
            "CP210x bridge",
            &["esp32", "esp8266"],
            "Silicon Labs USB-UART bridge. Install the CP210x driver if the computer does not recognise it.",
        ),
        (0x1A86, 0x7523) => (
            "CH340 bridge",
            &["esp32", "esp8266"],
            "WCH USB-UART bridge. Install the CH340 driver if the computer does not recognise it.",
        ),
        (0x1A86, _) => (
            "CH34x bridge",
            &["esp32", "esp8266"],
            "WCH USB-UART bridge. Install the CH34x driver if the computer does not recognise it.",
        ),
        (0x0403, _) => {
            ("FTDI bridge", &["esp32", "esp8266", "stm32f103c8"], "USB-UART bridge. Also used on many homemade programmers.")
        }
        (0x1366, _) => {
            ("SEGGER J-Link", &["nrf52840", "nrf52832", "nrf5340", "nrf9160"], "Programmer on nRF DK kits. Flashes over SWD.")
        }
        (0x0483, _) => ("ST-Link", &["stm32f103c8", "stm32f411ce"], "STMicroelectronics programmer. Flashes over SWD."),
        (0x1915, _) => {
            ("Nordic Semiconductor", &["nrf52840"], "Nordic dongle or kit. A dongle enters its bootloader when RESET is pressed.")
        }
        (0x2E8A, _) => ("Raspberry Pi RP2040", &["rp2040"], "RP2040 board. Enter BOOTSEL mode to flash it."),
        (0x239A, _) => {
            ("Adafruit", &["rp2040", "nrf52840", "esp32s2", "esp32s3"], "Adafruit board. It can use several chip families.")
        }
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
    fn known_usb_bridges_are_named() {
        assert_eq!(identify(0x10C4, 0xEA60).0, "CP210x bridge");
        assert!(identify(0xFFFF, 1).1.is_empty());
    }
}
