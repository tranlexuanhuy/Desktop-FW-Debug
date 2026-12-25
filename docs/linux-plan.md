# FW Deck cho embedded Linux: phân tích và lộ trình

Ngày: 25/12/2026. Phần "hiện trạng" dựa trên mã nguồn. Phần khó khăn và đề xuất là kiến thức chung về embedded Linux, chưa đối chiếu với dự án cụ thể của bạn.

## 1. Linux khác MCU ở đâu

| | MCU (ESP, nRF, STM32) | Embedded Linux (i.MX, Rockchip, Allwinner, STM32MP, Pi CM) |
|---|---|---|
| Thứ cần nạp | 1 đến 4 file | Bootloader, kernel, device tree, rootfs (vài trăm MB đến vài GB) |
| Cách đưa code lên | Nạp flash | Nạp image một lần, sau đó chép file qua mạng |
| Kết nối chính | UART | UART khi boot, SSH khi đã chạy |
| Debug | Log, crash dump, JTAG | dmesg, journal, gdbserver, strace, perf |
| Build | Vài giây đến vài phút, trên máy Mac | Yocto và Buildroot cần máy Linux, build hàng giờ |

Hệ quả: không thể chỉ thêm "một chip mới" vào danh sách. Cần khái niệm **thiết bị Linux** có cả cổng serial lẫn địa chỉ SSH.

## 2. Khó khăn thường gặp

**Bring-up và boot**
- Board không boot, không rõ chết ở tầng nào: ROM, SPL, U-Boot, kernel hay init.
- Lỡ nhịp ngắt autoboot của U-Boot. Gõ lại chuỗi `setenv` dài cho TFTP/NFS boot.
- Sai `bootargs` hoặc device tree: driver không probe, thiếu regulator, sai pinmux.

**Nạp image**
- Mỗi hãng một công cụ: `uuu` (NXP), `rkdeveloptool` (Rockchip), `sunxi-fel` (Allwinner), `STM32_Programmer_CLI` (STM32MP), `rpiboot` (Pi CM), hoặc ghi thẻ SD bằng `dd`.
- `dd` nhầm ổ đĩa làm mất dữ liệu máy tính.

**Vòng sửa code**
- Sửa một dòng nhưng phải build, `scp`, dừng service, chạy lại, đọc log. Toàn lệnh gõ tay.
- Sai toolchain hoặc sysroot: lỗi `GLIBC_x.y not found`, `exec format error`.

**Debug**
- Kernel panic, oops: stack chỉ có địa chỉ, phải có đúng `vmlinux` để giải mã. Reboot xong là mất log.
- Ứng dụng segfault: phải bật core dump, lấy về, mở bằng đúng gdb cross.
- Rò bộ nhớ, CPU cao, nóng, watchdog reset: khó thấy nếu không theo dõi theo thời gian.
- Boot chậm: không biết đoạn nào tốn giây.

**Hiện trường**
- Nhiều board, quên IP, quên board nào chạy bản nào.
- OTA hỏng làm brick (cần A/B với SWUpdate, RAUC hoặc Mender).

## 3. FW Deck hiện có và còn thiếu

**Dùng lại được:** mở nhiều serial cùng lúc, hiện được prompt không xuống dòng như `login:`, màu ANSI cơ bản, tự kết nối lại, tự trả lời, lệnh lưu sẵn, chạy lệnh ngoài, chart liên kết với log.

**Còn thiếu (đã kiểm tra trong mã):**
- Danh sách baud tối đa 1000000. Rockchip thường dùng 1500000.
- Ô nhập serial gửi từng dòng: không gửi được `Ctrl+C`, `Tab`, phím mũi tên xuống board.
- Lệnh chạy ngoài không có stdin, nên không dùng được SSH tương tác.
- Bỏ qua mã điều khiển con trỏ: `vi`, `top`, `menuconfig` hiển thị sai.
- Không có loại thiết bị Linux, không có SSH, chép file hay deploy.

## 4. Lộ trình

Cỡ việc: S nhỏ, M vừa, L lớn.

### Giai đoạn 0: Console dùng được cho Linux
| Việc | Cỡ |
|---|---|
| Thêm baud 1500000 và ô nhập baud tuỳ ý | S |
| Nút và phím gửi `Ctrl+C`, `Ctrl+D`, `Ctrl+Z`, `Tab`, `Esc` | S |
| Chế độ terminal đầy đủ (nhúng xterm.js): gõ trực tiếp, `vi`, `top` | M |

Xong khi: đăng nhập, sửa file bằng `vi`, dừng lệnh bằng `Ctrl+C` qua UART.

### Giai đoạn 1: Vòng sửa code và chạy (giá trị cao nhất)
| Việc | Cỡ |
|---|---|
| Hồ sơ thiết bị: tên, cổng serial, IP, user, khoá SSH | M |
| Terminal SSH | M |
| Nút **Deploy & Run**: build, `rsync`, restart service, xem log | M |
| Xem `journalctl -f` và `dmesg -w`, lọc theo mức lỗi | S |
| Kéo thả file lên và xuống board | S |

Chỉ dùng khoá SSH. Không lưu mật khẩu. Xong khi: sửa một dòng C, bấm một nút, thấy log mới.

### Giai đoạn 2: Debug
| Việc | Cỡ |
|---|---|
| Chart CPU, RAM, nhiệt độ, tiến trình qua SSH | M |
| Đọc dòng và áp thật từ INA qua `/sys/class/hwmon` nếu board có | S |
| Phân tích thời gian boot từ timestamp của kernel | S |
| Giải mã oops/panic bằng `vmlinux` và `addr2line` cross | M |
| Đọc log panic sau reboot qua `pstore`/`ramoops` | S |
| Một nút chạy `gdbserver` và mở gdb cross | M |
| Gói chẩn đoán: dmesg, journal, phiên bản, cấu hình vào một file | S |

### Giai đoạn 3: Boot và nạp image
| Việc | Cỡ |
|---|---|
| Tự ngắt autoboot, chạy kịch bản U-Boot đã lưu | S |
| Máy chủ TFTP/NFS để boot kernel qua mạng | M |
| Nạp image bằng công cụ của đúng SoC bạn dùng | M mỗi hãng |
| Ghi thẻ SD: chỉ hiện ổ tháo rời, bắt xác nhận tên và dung lượng | M |
| Xem, so sánh device tree (`dtc`) | S |

### Giai đoạn 4: Nhiều dự án, nhiều board
| Việc | Cỡ |
|---|---|
| Build trên máy Linux từ xa hoặc Docker (Yocto, Buildroot, kernel) | L |
| Ghi phiên bản image của từng board | S |
| OTA A/B (SWUpdate, RAUC hoặc Mender) | L |

## 5. Lưu ý phần cứng

- Nhiều SoC dùng UART 1.8 V. Mạch USB-UART 3.3 V có thể làm hỏng chân. Kiểm tra mức áp trước khi cắm.
- INA trên board lấy mẫu chậm. Muốn đo xung ngắn hay dòng ngủ vẫn cần PPK2 hoặc máy đo ngoài.

## 6. Đề xuất

Làm giai đoạn 0, rồi giai đoạn 1. Hai phần này không phụ thuộc hãng chip. Giai đoạn 3 chỉ làm khi đã biết SoC cụ thể.

Cần biết trước khi làm giai đoạn 1 trở đi:
1. SoC và board nào?
2. Build bằng gì: Yocto, Buildroot, hay chỉ cross-compile ứng dụng?
3. Có máy Linux để build không?
4. Ứng dụng viết bằng gì: C/C++, Rust, Python?
