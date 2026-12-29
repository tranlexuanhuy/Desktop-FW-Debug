# FW Deck

Công cụ chạy trên máy cho firmware engineer: serial monitor nhiều khung, nạp firmware, nạp hàng loạt, OTA, chia phân vùng, giải mã crash. Hỗ trợ ESP32, nRF, STM32, RP2040 và board Linux (SSH).

## Tải về

Vào trang [Releases](https://github.com/tranlexuanhuy/Desktop-FW-Debug/releases/latest) và tải file đúng với máy của bạn:

| Máy | File |
|---|---|
| Mac chip Apple (M1, M2, M3, M4) | [FW-Deck-Mac-arm64.zip](https://github.com/tranlexuanhuy/Desktop-FW-Debug/releases/latest/download/FW-Deck-Mac-arm64.zip) |
| Mac chip Intel | [FW-Deck-Mac-x64.zip](https://github.com/tranlexuanhuy/Desktop-FW-Debug/releases/latest/download/FW-Deck-Mac-x64.zip) |
| Windows 10/11 (64-bit) | [FW-Deck-Windows-x64-setup.exe](https://github.com/tranlexuanhuy/Desktop-FW-Debug/releases/latest/download/FW-Deck-Windows-x64-setup.exe) |

Không biết Mac của bạn dùng chip nào: bấm  → About This Mac, xem dòng "Chip".

### Cài trên Mac

1. Giải nén, kéo `FW Deck.app` vào thư mục `Applications`.
2. App chưa ký số, nên macOS sẽ chặn lần mở đầu. Mở Terminal và chạy:
   ```bash
   xattr -cr "/Applications/FW Deck.app"
   ```
3. Mở `FW Deck` bình thường.

### Cài trên Windows

1. Chạy file `setup.exe` vừa tải. Nếu Windows hiện "Windows protected your PC", bấm **More info** rồi **Run anyway**.
2. Mở `FW Deck` từ Start menu.

### Cập nhật

Từ bản 1.0.1, khi có bản mới, app hiện thanh thông báo. Bấm **Cập nhật** để tải và cài, hoặc **Để sau** để dùng tiếp bản đang có.

### Công cụ nạp cần cài riêng

FW Deck gọi các công cụ nạp có sẵn trên máy, nên bạn cần cài thứ mình dùng: `esptool` (ESP32), `openocd` (STM32), `nrfjprog` hoặc `nrfutil` (nRF), `picotool` (RP2040)... Khi thiếu công cụ nào, app báo tên và cách cài.

## Tự build

Xem [fwdeck/rust/README.md](fwdeck/rust/README.md). Cần Rust 1.90 trở lên.

Mỗi lần đẩy tag dạng `v1.0.1` (khớp version trong `fwdeck/rust/Cargo.toml`), GitHub Actions tự build ba bản trên, ký bản cập nhật và đính vào Release (xem [.github/workflows/release.yml](.github/workflows/release.yml)).
