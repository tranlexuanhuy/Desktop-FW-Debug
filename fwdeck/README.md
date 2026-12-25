# FW Deck

Công cụ chạy trên máy (local) cho firmware engineer: serial monitor nhiều khung, nạp firmware, chia phân vùng, giải mã crash.

## Chạy

Bấm đúp `start.command`, hoặc:

```bash
./start.command
```

Trình duyệt mở tại http://127.0.0.1:8765. Cần Python 3 và `pyserial`.

## Tính năng

| Tab | Làm được gì |
|---|---|
| Dự án | Chọn thư mục project (PlatformIO, ESP-IDF, Zephyr, Makefile, CubeMX). Tự tìm file firmware và địa chỉ nạp. Nút Build, Build & Nạp, Clean. |
| Terminal | Tự tìm cổng USB và đoán loại board, báo chương trình đang giữ cổng, nhiều khung chia cột, log có màu theo mức, lọc regex, tự kết nối lại, gợi ý khi gặp lỗi quen thuộc, lưu log, vẽ đồ thị giá trị dạng `temp=27.4` (nút 📈), nút gửi nhanh (chuột phải để xoá). Khung "Lệnh" lưu các lệnh dài, dùng `{port}` và `{dir}`. |
| Nạp firmware | Kéo thả file, tự điền địa chỉ, cảnh báo sai chip / sai offset / file đè nhau, xem trước lệnh, tự đóng monitor khi nạp rồi mở lại. |
| Sản xuất | Nạp hàng loạt: ESP cắm board là tự nạp, nRF / STM32 bấm một nút cho mỗi board. Ghi MAC / UID, PASS / FAIL ra CSV, không nạp lại board đã PASS. Tự dừng khi đóng trang. |
| OTA | ArduinoOTA, HTTP upload, MCUboot SMP qua BLE hoặc UDP (cần `pipx install smpmgr`). |
| Phân vùng | ESP xuất `partitions.csv`; nRF, STM32, RP2040 xuất khối `MEMORY` cho linker script. Kiểm tra căn lề và ranh giới sector. |
| Debug | Đổi Backtrace / PC thành tên hàm và số dòng, giải mã CFSR của Cortex-M, xem dung lượng Flash/RAM từ file `.elf`. |

Ngoài ra:

- Tab Dự án lưu dung lượng Flash/RAM của mỗi lần build và hiện mức tăng giảm.
- Nút 🤖 Tự trả lời trong tab Terminal: thấy chuỗi X trong log thì gửi Y. Luật lặp liên tục tự tắt.

## Thao tác nhanh

- Bấm một thiết bị ở cột trái để mở terminal và kết nối.
- `⌘K` tìm cổng, project, lệnh.
- `Esc` đóng hộp tìm hoặc thu nhỏ khung đang phóng to.

## Chip và công cụ nạp

| Dòng chip | Công cụ |
|---|---|
| ESP32, S2, S3, C3, C6, H2, ESP8266 | esptool |
| nRF52832, nRF52840, nRF5340 | nrfjprog, pyOCD |
| STM32 F103, F411, F407, G071, L476 | OpenOCD, pyOCD, STM32CubeProgrammer, st-flash, dfu-util |
| RP2040 | picotool |

Thêm chip mới: sửa bảng `CHIPS` trong `chips.py`.

## Test

```bash
python3 -m unittest test_fwdeck
```

## Lưu ý

- Server chỉ nghe trên `127.0.0.1` và yêu cầu token, vì khung "Lệnh" chạy được lệnh shell bất kỳ.
- Các mẫu phân vùng là điểm khởi đầu. Đối chiếu với datasheet và phiên bản SoftDevice / bootloader bạn dùng.
