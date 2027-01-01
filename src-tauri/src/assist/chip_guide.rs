//! Per-chip cheat sheet: how to enter flashing mode, UART pins, pins to avoid.

use crate::firmware::chip::{self, Chip, Family};
use serde_json::{json, Value};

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
    let chip = chip::get(key)?;
    let mut guide = chip_facts(key).unwrap_or_else(|| family_defaults(chip));
    let detailed = chip_facts(key).is_some();
    if let Some(map) = guide.as_object_mut() {
        map.insert("chip".into(), json!(chip.key));
        map.insert("label".into(), json!(chip.label));
        map.insert("family".into(), json!(chip.family.label()));
        map.insert("detailed".into(), json!(detailed));
        map.insert("methods".into(), json!(chip.methods()));
    }
    Ok(guide)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::firmware::chip::CHIPS;

    #[test]
    fn every_chip_has_a_guide() {
        for chip in CHIPS {
            let guide = chip_guide(chip.key).unwrap();
            assert!(guide["boot_mode"].as_str().is_some_and(|s| !s.is_empty()), "{}", chip.key);
        }
    }

    #[test]
    fn unknown_chip_is_an_error() {
        assert!(chip_guide("nope").is_err());
    }
}
