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
    ("python3", "Python 3", if cfg!(windows) { "python" } else { "python3" }, if cfg!(windows) { "Tải Python từ python.org, tick 'Add to PATH' khi cài" } else { "brew install python" }, "Cài esptool, pyocd và PlatformIO"),
    ("pio", "PlatformIO", "pio", "pip install platformio", "Build project mẫu và project PlatformIO"),
    ("git", "Git", "git", if cfg!(windows) { "Tải Git từ git-scm.com" } else { "xcode-select --install" }, "Tải mã nguồn và ví dụ"),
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
        title: "Chip đang không ở chế độ nạp",
        meaning: "Chip khởi động chạy chương trình cũ thay vì chờ nhận firmware mới.",
        fix: &[
            "Giữ nút BOOT (hoặc nối GPIO0 xuống GND).",
            "Nhấn rồi nhả nút EN/RESET, sau đó nhả BOOT.",
            "Bấm nạp lại. Board có mạch tự động vào chế độ nạp thì thử cáp USB khác.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["failed to connect to esp", "no serial data received", "timed out waiting for packet header", "chip stopped responding"],
        families: ESP,
        title: "Không kết nối được với chip ESP",
        meaning: "Máy tính mở được cổng nhưng chip không trả lời. Thường do cáp, chế độ nạp hoặc cổng sai.",
        fix: &[
            "Dùng cáp USB có truyền dữ liệu. Cáp chỉ sạc sẽ không hoạt động.",
            "Giữ nút BOOT, nhấn RESET, nhả BOOT rồi nạp lại.",
            "Rút các thiết bị nối vào chân GPIO0, GPIO2, TX, RX khi nạp.",
            "Đổi sang cổng USB khác trên máy, tránh hub USB không có nguồn.",
            "Kiểm tra đã chọn đúng cổng serial trong danh sách thiết bị.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["could not open port", "could not configure port", "resource busy", "device or resource busy", "access is denied", "permissionerror", "denied: '/dev/"],
        families: ANY,
        title: "Cổng serial đang bận hoặc không có quyền",
        meaning: "Một chương trình khác (serial monitor, Arduino IDE, terminal) đang giữ cổng, hoặc hệ điều hành chưa cho phép truy cập.",
        fix: &[
            "Đóng serial monitor ở mọi chương trình khác, kể cả khung Terminal đang mở cùng cổng trong FW Deck.",
            "Rút cáp rồi cắm lại.",
            "Linux: chạy `sudo usermod -aG dialout $USER`, rồi đăng xuất và đăng nhập lại.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["brownout detector was triggered"],
        families: ESP,
        title: "Chip bị sụt nguồn (brownout)",
        meaning: "Điện áp tụt xuống dưới ngưỡng an toàn nên chip tự khởi động lại. Hay xảy ra khi bật Wi-Fi hoặc Bluetooth.",
        fix: &[
            "Dùng cáp USB ngắn, chất lượng tốt, cắm thẳng vào máy thay vì qua hub.",
            "Cấp nguồn riêng 5V đủ dòng (từ 500 mA trở lên).",
            "Thêm tụ 100 µF gần chân 3V3 nếu mạch tự làm.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["guru meditation error", "loadprohibited", "storeprohibited", "instrfetchprohibited"],
        families: ESP,
        title: "Chương trình bị crash (Guru Meditation)",
        meaning: "CPU truy cập bộ nhớ không hợp lệ. Nguyên nhân phổ biến là con trỏ NULL, mảng tràn hoặc dùng biến đã giải phóng.",
        fix: &[
            "Chép các dòng 'Backtrace:' vào tab Debug và bấm Giải mã để biết dòng code gây lỗi.",
            "Kiểm tra con trỏ có NULL trước khi dùng.",
            "Kiểm tra chỉ số mảng và kích thước buffer.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["stack canary watchpoint triggered", "stack overflow"],
        families: ANY,
        title: "Tràn stack",
        meaning: "Một task hoặc hàm dùng nhiều bộ nhớ stack hơn mức được cấp.",
        fix: &[
            "Tăng kích thước stack của task (ví dụ từ 2048 lên 4096).",
            "Đừng khai báo mảng lớn làm biến cục bộ, dùng biến static hoặc malloc.",
            "Tránh đệ quy sâu.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["task watchdog got triggered", "task_wdt", "rtcwdt_rtc_reset", "wdt reset"],
        families: ANY,
        title: "Watchdog khởi động lại chip",
        meaning: "Chương trình bị kẹt trong vòng lặp hoặc chờ quá lâu nên bộ canh chừng (watchdog) reset chip.",
        fix: &[
            "Tìm vòng lặp while không thoát hoặc hàm chờ không có giới hạn thời gian.",
            "Thêm delay hoặc nhường CPU (vTaskDelay, yield) trong vòng lặp dài.",
            "Chia việc nặng ra nhiều lần xử lý nhỏ.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["invalid header: 0xffffffff", "flash read err", "invalid image header", "image requires chip revision"],
        families: ESP,
        title: "Flash trống hoặc firmware sai địa chỉ",
        meaning: "Bootloader không tìm thấy chương trình hợp lệ ở địa chỉ nó đọc.",
        fix: &[
            "Nạp đủ ba file: bootloader, partition table và app, mỗi file đúng địa chỉ.",
            "Chọn đúng chip. Firmware của ESP32 không chạy trên ESP32-S3.",
            "Thử 'Xoá toàn bộ flash' rồi nạp lại.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["a fatal error occurred: the chip stopped responding", "invalid head of packet"],
        families: ESP,
        title: "Đường truyền nạp bị lỗi giữa chừng",
        meaning: "Kết nối rớt hoặc tốc độ truyền quá cao so với chất lượng cáp.",
        fix: &["Giảm tốc độ nạp xuống 115200.", "Đổi cáp USB hoặc cổng USB.", "Nạp lại từ đầu."],
        severity: "error",
    },
    Rule {
        needles: &["no accessible rp2040", "no accessible rp2", "no accessible rp"],
        families: RP2,
        title: "Không thấy board RP2040 ở chế độ BOOTSEL",
        meaning: "picotool chỉ nạp được khi board hiện lên như một ổ đĩa USB (RPI-RP2).",
        fix: &["Rút cáp.", "Giữ nút BOOTSEL trên board.", "Cắm cáp USB vào máy rồi nhả nút.", "Bấm nạp lại."],
        severity: "error",
    },
    Rule {
        needles: &["no debuggers connected", "cannot connect to j-link", "no j-link", "no segger"],
        families: NRF,
        title: "Không thấy mạch nạp J-Link",
        meaning: "Máy tính không tìm thấy mạch nạp (trên kit DK hoặc J-Link rời).",
        fix: &[
            "Kit DK: cắm cáp vào cổng USB của mạch nạp (nhãn nRF USB hoặc DEBUG), không phải cổng USB của chip.",
            "Bật công tắc nguồn của kit.",
            "Cài SEGGER J-Link driver nếu máy chưa có.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["approtect", "ap protection", "the device is protected", "readback protection", "cannot read memory"],
        families: NRF,
        title: "Chip bị khoá bảo vệ (APPROTECT)",
        meaning: "Firmware cũ đã bật khoá đọc và ghi qua debug. Cần xoá toàn bộ chip để mở khoá.",
        fix: &["Bấm 'Recover nRF' (xoá cả flash và khoá).", "Nạp lại firmware sau khi recover xong."],
        severity: "error",
    },
    Rule {
        needles: &["unable to connect to the target", "init mode failed", "no st-link detected", "stlink_usb_open", "error: open failed", "could not find stm32"],
        families: STM,
        title: "Không kết nối được STM32 qua ST-Link",
        meaning: "Mạch nạp không thấy chip, hoặc không thấy cả ST-Link.",
        fix: &[
            "Kiểm tra dây SWD: SWDIO, SWCLK, GND và 3V3.",
            "Board cần được cấp nguồn khi nạp.",
            "Giữ nút RESET trên board, bấm nạp, nhả RESET sau khi thấy chữ 'Connecting'.",
            "Nếu chân PA13/PA14 từng bị dùng làm GPIO, chip đã mất SWD: giữ BOOT0 = 1 rồi xoá flash.",
            "Rút cáp ST-Link, cắm lại.",
        ],
        severity: "error",
    },
    Rule {
        needles: &["command not found", "is not recognized as an internal or external command", "no such file or directory: 'esptool", "os error 2"],
        families: ANY,
        title: "Máy chưa cài công cụ cần dùng",
        meaning: "FW Deck gọi một chương trình bên ngoài nhưng không tìm thấy nó.",
        fix: &["Mở trang Kiểm tra máy để xem công cụ nào còn thiếu và lệnh cài.", "Cài xong thì mở lại FW Deck."],
        severity: "error",
    },
    Rule {
        needles: &["region `flash' overflowed", "region `rom' overflowed", "will not fit in region", "section `.text' will not fit"],
        families: ANY,
        title: "Firmware lớn hơn bộ nhớ flash",
        meaning: "Chương trình sau khi build không còn vừa dung lượng flash của chip.",
        fix: &["Bật tối ưu kích thước (-Os).", "Bỏ thư viện hoặc tính năng không dùng.", "Chọn chip hoặc phân vùng có flash lớn hơn."],
        severity: "error",
    },
    Rule {
        needles: &["region `ram' overflowed", "region `dram0_0_seg' overflowed", "dram0_0_seg' overflowed"],
        families: ANY,
        title: "Hết RAM khi build",
        meaning: "Biến toàn cục và buffer cố định đã dùng vượt dung lượng RAM của chip.",
        fix: &["Giảm kích thước các mảng toàn cục.", "Dùng const cho dữ liệu cố định để đưa vào flash.", "Dùng heap cho buffer chỉ cần lúc chạy."],
        severity: "error",
    },
    Rule {
        needles: &["undefined reference to"],
        families: ANY,
        title: "Linker không tìm thấy hàm hoặc biến",
        meaning: "Code gọi một hàm đã khai báo nhưng chưa có phần định nghĩa nào được build.",
        fix: &["Kiểm tra file .c/.cpp chứa hàm đó có nằm trong project.", "Thêm thư viện còn thiếu vào platformio.ini hoặc CMakeLists.txt.", "Kiểm tra tên hàm viết đúng, nhất là khi trộn C và C++ (extern \"C\")."],
        severity: "error",
    },
    Rule {
        needles: &["fatal error:", "no such file or directory"],
        families: ANY,
        title: "Không tìm thấy file #include",
        meaning: "Trình biên dịch không thấy file header được gọi trong code.",
        fix: &["Kiểm tra tên file đúng chữ hoa chữ thường.", "Cài thư viện chứa file đó (lib_deps trong platformio.ini hoặc component trong ESP-IDF).", "Thêm thư mục chứa header vào include path."],
        severity: "error",
    },
    Rule {
        needles: &["a fatal error occurred: this chip is", "chip is esp", "this esp32 board"],
        families: ESP,
        title: "Chọn sai loại chip",
        meaning: "Chip thật khác với chip đã chọn trong FW Deck hoặc trong project.",
        fix: &["Đọc tên chip trong thông báo gốc, chọn lại đúng chip.", "Build lại project với đúng board."],
        severity: "error",
    },
    Rule {
        needles: &["warning: "],
        families: ANY,
        title: "Cảnh báo từ trình biên dịch",
        meaning: "Build vẫn chạy nhưng code có chỗ đáng nghi. Cảnh báo thường chỉ ra lỗi thật về sau.",
        fix: &["Đọc dòng cảnh báo để biết file và dòng.", "Sửa các cảnh báo về biến chưa khởi tạo hoặc kiểu dữ liệu."],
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
    let esp_boot = "Giữ nút BOOT (GPIO0 xuống GND), nhấn rồi nhả RESET/EN, sau đó nhả BOOT.";
    Some(match key {
        "esp32" => json!({
            "boot_mode": esp_boot,
            "uart": {"tx": "GPIO1", "rx": "GPIO3"},
            "avoid_pins": pins(&[
                ("GPIO0", "Chân strapping: mức thấp lúc reset sẽ vào chế độ nạp."),
                ("GPIO2", "Chân strapping: phải thả nổi hoặc mức thấp khi nạp."),
                ("GPIO12", "Chân strapping: mức cao lúc reset đặt sai điện áp flash, chip không khởi động."),
                ("GPIO15", "Chân strapping: ảnh hưởng log lúc khởi động."),
                ("GPIO6-GPIO11", "Nối với flash SPI bên trong, không dùng được."),
                ("GPIO34-GPIO39", "Chỉ làm đầu vào, không có điện trở kéo nội."),
            ]),
            "notes": ["ADC2 không đọc được khi đang bật Wi-Fi, dùng chân ADC1 (GPIO32-39)."],
        }),
        "esp32s2" => json!({
            "boot_mode": "Giữ nút BOOT (GPIO0), nhấn rồi nhả RESET, sau đó nhả BOOT.",
            "uart": {"tx": "GPIO43", "rx": "GPIO44"},
            "avoid_pins": pins(&[
                ("GPIO0", "Chân strapping: mức thấp lúc reset sẽ vào chế độ nạp."),
                ("GPIO45", "Chân strapping: chọn điện áp flash."),
                ("GPIO46", "Chân strapping: chọn chế độ boot."),
                ("GPIO19-GPIO20", "Là chân USB native, đừng dùng làm GPIO nếu cần cổng USB."),
            ]),
            "notes": [],
        }),
        "esp32s3" => json!({
            "boot_mode": "Giữ nút BOOT (GPIO0), nhấn rồi nhả RESET, sau đó nhả BOOT. Cổng USB native cũng tự vào chế độ nạp được.",
            "uart": {"tx": "GPIO43", "rx": "GPIO44"},
            "avoid_pins": pins(&[
                ("GPIO0", "Chân strapping: mức thấp lúc reset sẽ vào chế độ nạp."),
                ("GPIO3", "Chân strapping: chọn nguồn JTAG."),
                ("GPIO45", "Chân strapping: chọn điện áp flash."),
                ("GPIO46", "Chân strapping: chọn chế độ boot."),
                ("GPIO19-GPIO20", "Là chân USB native, đừng dùng làm GPIO nếu cần cổng USB."),
                ("GPIO26-GPIO32", "Nối với flash SPI, không dùng được."),
            ]),
            "notes": ["Module có PSRAM octal (như N8R8) chiếm thêm GPIO33-GPIO37."],
        }),
        "esp32c3" => json!({
            "boot_mode": "Giữ nút BOOT (GPIO9), nhấn rồi nhả RESET/EN, sau đó nhả BOOT. Cổng USB native tự vào chế độ nạp.",
            "uart": {"tx": "GPIO21", "rx": "GPIO20"},
            "avoid_pins": pins(&[
                ("GPIO2", "Chân strapping: phải ở mức cao hoặc thả nổi lúc reset."),
                ("GPIO8", "Chân strapping: ảnh hưởng chế độ nạp."),
                ("GPIO9", "Chân strapping: mức thấp lúc reset sẽ vào chế độ nạp."),
                ("GPIO18-GPIO19", "Là chân USB native, đừng dùng làm GPIO nếu cần cổng USB."),
            ]),
            "notes": [],
        }),
        "esp32c6" => json!({
            "boot_mode": "Giữ nút BOOT (GPIO9), nhấn rồi nhả RESET/EN, sau đó nhả BOOT.",
            "uart": {"tx": "GPIO16", "rx": "GPIO17"},
            "avoid_pins": pins(&[
                ("GPIO8", "Chân strapping: ảnh hưởng chế độ nạp."),
                ("GPIO9", "Chân strapping: mức thấp lúc reset sẽ vào chế độ nạp."),
                ("GPIO12-GPIO13", "Là chân USB native, đừng dùng làm GPIO nếu cần cổng USB."),
            ]),
            "notes": [],
        }),
        "esp8266" => json!({
            "boot_mode": "Nối GPIO0 xuống GND (giữ nút FLASH), nhấn rồi nhả RESET, sau đó nhả nút FLASH.",
            "uart": {"tx": "GPIO1", "rx": "GPIO3"},
            "avoid_pins": pins(&[
                ("GPIO0", "Chân strapping: mức thấp lúc reset sẽ vào chế độ nạp."),
                ("GPIO2", "Chân strapping: phải ở mức cao lúc reset."),
                ("GPIO15", "Chân strapping: phải ở mức thấp lúc reset."),
                ("GPIO6-GPIO11", "Nối với flash SPI, không dùng được."),
            ]),
            "notes": ["Chân A0 chỉ đọc tối đa 1V trên module trần (board NodeMCU đã có chia áp)."],
        }),
        "nrf52840" | "nrf52832" => json!({
            "boot_mode": "Không có chế độ boot riêng. Nạp qua SWD bằng J-Link hoặc mạch nạp trên kit DK. Dongle USB dùng bootloader riêng, nhấn nút RESET để vào.",
            "uart": null,
            "avoid_pins": pins(&[
                ("P0.09-P0.10", "Mặc định là chân NFC, muốn dùng làm GPIO phải bật cấu hình tương ứng."),
            ]),
            "notes": ["Chân UART là tuỳ ý, chọn trong code. Trên kit DK, UART nối sẵn ra cổng USB ảo."],
        }),
        "stm32f103c8" => json!({
            "boot_mode": "Nạp bằng ST-Link qua SWD (nên dùng). Muốn nạp qua UART: đặt jumper BOOT0 = 1, nhấn RESET, nạp qua PA9 (TX) và PA10 (RX), xong đưa BOOT0 về 0.",
            "uart": {"tx": "PA9", "rx": "PA10"},
            "avoid_pins": pins(&[
                ("PA13", "SWDIO: dùng làm GPIO sẽ mất kết nối ST-Link."),
                ("PA14", "SWCLK: dùng làm GPIO sẽ mất kết nối ST-Link."),
                ("PA11-PA12", "Là chân USB."),
                ("PB2", "BOOT1: ảnh hưởng chế độ boot."),
            ]),
            "notes": ["LED trên board Blue Pill nối chân PC13 và sáng khi chân ở mức thấp."],
        }),
        "stm32f411ce" => json!({
            "boot_mode": "Giữ nút BOOT0, nhấn rồi nhả RESET, sau đó nhả BOOT0 để vào bootloader USB DFU. Hoặc nạp bằng ST-Link qua SWD.",
            "uart": {"tx": "PA9", "rx": "PA10"},
            "avoid_pins": pins(&[
                ("PA13", "SWDIO: dùng làm GPIO sẽ mất kết nối ST-Link."),
                ("PA14", "SWCLK: dùng làm GPIO sẽ mất kết nối ST-Link."),
                ("PA11-PA12", "Là chân USB."),
            ]),
            "notes": ["LED trên board Black Pill nối chân PC13 và sáng khi chân ở mức thấp."],
        }),
        "rp2040" => json!({
            "boot_mode": "Rút cáp, giữ nút BOOTSEL, cắm cáp USB rồi nhả nút. Board hiện thành ổ đĩa RPI-RP2.",
            "uart": {"tx": "GP0", "rx": "GP1"},
            "avoid_pins": pins(&[
                ("GP23-GP25", "Trên Raspberry Pi Pico đã dùng cho nguồn, nhận biết USB và LED."),
                ("GP29", "Trên Pico đo điện áp nguồn (ADC3)."),
            ]),
            "notes": ["Mạch nạp SWD dùng chân riêng, không chiếm GPIO."],
        }),
        _ => return None,
    })
}

fn family_defaults(chip: &Chip) -> Value {
    match chip.family {
        Family::Esp => json!({
            "boot_mode": "Giữ nút BOOT (thường là GPIO0 hoặc GPIO9), nhấn rồi nhả RESET/EN, sau đó nhả BOOT.",
            "uart": null,
            "avoid_pins": [],
            "notes": ["Chip này chưa có bảng chân chi tiết trong FW Deck. Xem datasheet mục 'Strapping Pins' trước khi nối chân."],
        }),
        Family::Nrf => json!({
            "boot_mode": "Không có chế độ boot riêng. Nạp qua SWD bằng J-Link hoặc mạch nạp trên kit DK.",
            "uart": null,
            "avoid_pins": [],
            "notes": ["Chân UART là tuỳ ý, chọn trong code. Xem datasheet mục 'Pin assignments'."],
        }),
        Family::Stm32 => json!({
            "boot_mode": "Nạp bằng ST-Link qua SWD. Muốn vào bootloader hệ thống, đặt BOOT0 = 1 rồi nhấn RESET.",
            "uart": null,
            "avoid_pins": pins(&[("SWDIO / SWCLK", "Thường là PA13 và PA14. Dùng làm GPIO sẽ mất kết nối ST-Link.")]),
            "notes": ["Xem datasheet để biết chân UART và bootloader của dòng chip này."],
        }),
        Family::Rp2 => json!({
            "boot_mode": "Rút cáp, giữ nút BOOTSEL, cắm cáp USB rồi nhả nút.",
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
        (0x303A, 0x1001) => ("Espressif USB-JTAG/serial", &["esp32s3", "esp32c3", "esp32c6", "esp32h2"], "Cổng USB native của chip, không cần driver."),
        (0x303A, 0x0002) => ("Espressif USB native", &["esp32s2", "esp32s3"], "Chip đang ở chế độ nạp qua USB."),
        (0x303A, _) => ("Espressif USB native", &["esp32s2", "esp32s3", "esp32c3", "esp32c6"], "Cổng USB native của chip, không cần driver."),
        (0x10C4, 0xEA60) => ("Cầu nối CP210x", &["esp32", "esp8266"], "Cầu nối USB-UART của Silicon Labs. Máy chưa nhận thì cài driver CP210x."),
        (0x1A86, 0x7523) => ("Cầu nối CH340", &["esp32", "esp8266"], "Cầu nối USB-UART của WCH. Máy chưa nhận thì cài driver CH340."),
        (0x1A86, _) => ("Cầu nối CH34x", &["esp32", "esp8266"], "Cầu nối USB-UART của WCH. Máy chưa nhận thì cài driver CH34x."),
        (0x0403, _) => ("Cầu nối FTDI", &["esp32", "esp8266", "stm32f103c8"], "Cầu nối USB-UART. Cũng dùng trên nhiều mạch nạp tự làm."),
        (0x1366, _) => ("SEGGER J-Link", &["nrf52840", "nrf52832", "nrf5340", "nrf9160"], "Mạch nạp trên kit nRF DK, nạp qua SWD."),
        (0x0483, _) => ("ST-Link", &["stm32f103c8", "stm32f411ce"], "Mạch nạp của STMicroelectronics, nạp qua SWD."),
        (0x1915, _) => ("Nordic Semiconductor", &["nrf52840"], "Dongle hoặc kit Nordic. Dongle vào bootloader khi nhấn RESET."),
        (0x2E8A, _) => ("Raspberry Pi RP2040", &["rp2040"], "Board RP2040. Muốn nạp thì vào chế độ BOOTSEL."),
        (0x239A, _) => ("Adafruit", &["rp2040", "nrf52840", "esp32s2", "esp32s3"], "Board Adafruit, có thể là nhiều dòng chip."),
        _ => ("Thiết bị USB serial", &[], "Chưa nhận ra thiết bị này. Chọn chip bằng tay."),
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
            "Cắm board vào máy bằng cáp USB có truyền dữ liệu. Cáp chỉ sạc sẽ không hiện cổng.",
            "Thử cổng USB khác, hoặc cắm thẳng không qua hub.",
            "Board dùng chip CP210x hoặc CH340 cần cài driver riêng trên một số máy.",
            "Board RP2040: giữ nút BOOTSEL khi cắm cáp để vào chế độ nạp.",
            "Mạch nạp ST-Link hoặc J-Link chỉ hiện khi đã cắm vào máy.",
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
        assert!(titles.contains(&"Chip đang không ở chế độ nạp"), "{titles:?}");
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
        assert_eq!(identify(0x10C4, 0xEA60).0, "Cầu nối CP210x");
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
