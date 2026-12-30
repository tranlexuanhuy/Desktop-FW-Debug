//! Starter projects for beginners. Each one is a PlatformIO project (Arduino
//! framework) that the Project tab already knows how to build and flash.

use crate::chips::{self, Family};
use crate::util::{err, io, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

struct Example {
    id: &'static str,
    title: &'static str,
    level: &'static str,
    description: &'static str,
    learn: &'static [&'static str],
    source: &'static str,
}

static EXAMPLES: &[Example] = &[
    Example {
        id: "blink",
        title: "Blink: flash an LED",
        level: "Beginner",
        description: "Turns the board LED on and off every 500 ms. A first program to check that the board and the flashing path work.",
        learn: &["pinMode, digitalWrite", "delay", "The setup() and loop() structure"],
        source: r#"#include <Arduino.h>

// Some boards do not define an LED pin. Change this number to match your board.
#ifndef LED_BUILTIN
#define LED_BUILTIN 2
#endif

void setup() {
  pinMode(LED_BUILTIN, OUTPUT);
}

void loop() {
  digitalWrite(LED_BUILTIN, HIGH);
  delay(500);
  digitalWrite(LED_BUILTIN, LOW);
  delay(500);
}
"#,
    },
    Example {
        id: "serial-hello",
        title: "Serial: print text to the Terminal",
        level: "Beginner",
        description: "Prints one line per second to the serial port. Open the Terminal tab at 115200 baud to see it, and type text to get an answer back.",
        learn: &["Serial.begin, Serial.println", "Reading data from the computer", "Choosing the right baud rate"],
        source: r#"#include <Arduino.h>

unsigned long last = 0;
int count = 0;

void setup() {
  Serial.begin(115200);
  Serial.println("Hello from FW Deck!");
}

void loop() {
  if (millis() - last >= 1000) {
    last = millis();
    Serial.printf("Running for %d seconds\n", ++count);
  }
  while (Serial.available()) {
    char c = Serial.read();
    Serial.printf("You sent: %c\n", c);
  }
}
"#,
    },
    Example {
        id: "button",
        title: "Button: read an input pin",
        level: "Beginner",
        description: "Reads a button wired from BUTTON_PIN to GND and prints its state to the Terminal when pressed or released.",
        learn: &["INPUT_PULLUP", "Using digitalRead", "Button debounce"],
        source: r#"#include <Arduino.h>

// Wire a button between this pin and GND. Change the pin number to match your board.
#define BUTTON_PIN 4

int lastState = HIGH;
unsigned long lastChange = 0;

void setup() {
  Serial.begin(115200);
  pinMode(BUTTON_PIN, INPUT_PULLUP);
}

void loop() {
  int state = digitalRead(BUTTON_PIN);
  if (state != lastState && millis() - lastChange > 30) {
    lastChange = millis();
    lastState = state;
    Serial.println(state == LOW ? "Button PRESSED" : "Button RELEASED");
  }
}
"#,
    },
    Example {
        id: "wifi-scan",
        title: "Wi-Fi: scan nearby networks",
        level: "Intermediate",
        description: "Scans for 2.4 GHz Wi-Fi networks and prints them with signal strength. Runs on ESP32 and ESP8266 only.",
        learn: &["WiFi.scanNetworks", "What RSSI is", "Station mode"],
        source: r#"#include <Arduino.h>
#if defined(ESP8266)
#include <ESP8266WiFi.h>
#else
#include <WiFi.h>
#endif

void setup() {
  Serial.begin(115200);
  WiFi.mode(WIFI_STA);
  WiFi.disconnect();
  delay(100);
}

void loop() {
  Serial.println("Scanning...");
  int n = WiFi.scanNetworks();
  for (int i = 0; i < n; i++) {
    Serial.printf("%2d. %-32s %4d dBm\n", i + 1, WiFi.SSID(i).c_str(), WiFi.RSSI(i));
  }
  Serial.printf("Found %d networks\n\n", n);
  delay(5000);
}
"#,
    },
];

/// (PlatformIO platform, board) for a chip, or None when there is no template yet.
fn pio_target(key: &str) -> Option<(&'static str, &'static str)> {
    Some(match key {
        "esp32" => ("espressif32", "esp32dev"),
        "esp32s2" => ("espressif32", "esp32-s2-saola-1"),
        "esp32s3" => ("espressif32", "esp32-s3-devkitc-1"),
        "esp32c3" => ("espressif32", "esp32-c3-devkitm-1"),
        "esp32c6" => ("espressif32", "esp32-c6-devkitc-1"),
        "esp8266" => ("espressif8266", "nodemcuv2"),
        "rp2040" => ("raspberrypi", "pico"),
        "stm32f103c8" => ("ststm32", "bluepill_f103c8"),
        "stm32f411ce" => ("ststm32", "blackpill_f411ce"),
        "nrf52840" => ("nordicnrf52", "nrf52840_dk"),
        _ => return None,
    })
}

fn wifi_chip(key: &str) -> bool {
    chips::get(key).is_ok_and(|c| c.family == Family::Esp)
}

fn supports(example: &Example, key: &str) -> bool {
    pio_target(key).is_some() && (example.id != "wifi-scan" || wifi_chip(key))
}

pub fn list() -> Value {
    let supported: Vec<&str> = chips::CHIPS.iter().map(|c| c.key).filter(|k| pio_target(k).is_some()).collect();
    let items: Vec<Value> = EXAMPLES
        .iter()
        .map(|e| {
            let chips: Vec<&&str> = supported.iter().filter(|k| supports(e, k)).collect();
            json!({
                "id": e.id, "title": e.title, "level": e.level, "description": e.description,
                "learn": e.learn, "chips": chips, "source": e.source,
            })
        })
        .collect();
    json!({"examples": items})
}

fn platformio_ini(key: &str) -> Result<String> {
    let (platform, board) = pio_target(key).ok_or_else(|| format!("No starter project for chip {key}"))?;
    let mut ini = format!("[env:{board}]\nplatform = {platform}\nboard = {board}\nframework = arduino\nmonitor_speed = 115200\n");
    if key == "esp32c3" || key == "esp32s3" || key == "esp32c6" {
        // The USB port of these chips is the chip itself: without this flag Serial prints nothing.
        ini.push_str("build_flags = -DARDUINO_USB_MODE=1 -DARDUINO_USB_CDC_ON_BOOT=1\n");
    }
    Ok(ini)
}

/// Folder names can come from the page: keep them to one safe path component.
fn safe_folder(name: &str) -> Result<String> {
    let name = name.trim();
    let ok = !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        && name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_');
    if ok { Ok(name.to_string()) } else { err("The folder name may only contain letters, digits, - and _") }
}

/// Write the project under `parent/name`. Never touches an existing project.
pub fn create(id: &str, chip: &str, parent: &str, name: &str) -> Result<Value> {
    let example = EXAMPLES.iter().find(|e| e.id == id).ok_or("No such example")?;
    if !supports(example, chip) {
        return err("This example does not support the selected chip");
    }
    let parent = PathBuf::from(crate::util::expand_home(parent));
    if !parent.is_dir() {
        return err("The parent folder does not exist");
    }
    let folder = if name.trim().is_empty() { format!("{id}-{chip}") } else { safe_folder(name)? };
    let dir = parent.join(folder);
    if dir.join("platformio.ini").exists() || dir.join("src").exists() {
        return err("This folder already has a project. Use another name so nothing is overwritten.");
    }
    write_project(&dir, &platformio_ini(chip)?, example.source)?;
    Ok(json!({"dir": dir.to_string_lossy(), "board": pio_target(chip).map(|t| t.1)}))
}

fn write_project(dir: &Path, ini: &str, source: &str) -> Result<()> {
    io(std::fs::create_dir_all(dir.join("src")))?;
    io(std::fs::write(dir.join("platformio.ini"), ini))?;
    io(std::fs::write(dir.join("src/main.cpp"), source))?;
    io(std::fs::write(dir.join(".gitignore"), ".pio\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::TempDir;

    #[test]
    fn wifi_example_is_esp_only() {
        let list = list();
        let wifi = list["examples"].as_array().unwrap().iter().find(|e| e["id"] == "wifi-scan").unwrap();
        let chips = wifi["chips"].as_array().unwrap();
        assert!(chips.iter().any(|c| c == "esp32"));
        assert!(!chips.iter().any(|c| c == "rp2040"));
    }

    #[test]
    fn creates_a_project_and_refuses_to_overwrite() {
        let temp = TempDir::new();
        let parent = temp.0.to_string_lossy().into_owned();
        let out = create("blink", "esp32", &parent, "my-blink").unwrap();
        let dir = PathBuf::from(out["dir"].as_str().unwrap());
        assert!(std::fs::read_to_string(dir.join("platformio.ini")).unwrap().contains("board = esp32dev"));
        assert!(dir.join("src/main.cpp").exists());
        assert!(create("blink", "esp32", &parent, "my-blink").is_err());
    }

    #[test]
    fn usb_native_chips_get_the_serial_flag() {
        assert!(platformio_ini("esp32c3").unwrap().contains("USB_CDC_ON_BOOT"));
        assert!(!platformio_ini("esp32").unwrap().contains("USB_CDC_ON_BOOT"));
    }

    #[test]
    fn rejects_unsafe_folder_names() {
        for bad in ["../x", "a/b", ".hidden", "", "a b"] {
            assert!(safe_folder(bad).is_err(), "{bad}");
        }
        assert!(safe_folder("blink_1").is_ok());
    }

    #[test]
    fn unsupported_chip_is_refused() {
        let temp = TempDir::new();
        assert!(create("blink", "nrf51822", &temp.0.to_string_lossy(), "x").is_err());
        assert!(create("wifi-scan", "rp2040", &temp.0.to_string_lossy(), "x").is_err());
    }
}
