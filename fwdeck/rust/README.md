# FW Deck (Rust + Tauri)

Bản Rust của FW Deck, chạy thành app Mac. Tính năng giống bản Python (xem `../README.md`).

## Build app

```bash
./make-app.sh
```

Kết quả: `dist/FW Deck.app`. Cần Rust 1.90 trở lên và Xcode Command Line Tools.

## Chạy trong trình duyệt (không mở cửa sổ app)

```bash
cargo run --release -- --serve
```

Mở http://127.0.0.1:8766.

## Test

```bash
cargo test
```

## Cấu trúc

| File | Nội dung |
|---|---|
| `src/chips.rs` | Danh sách chip, lệnh nạp, phân vùng. Thêm chip mới ở đây. |
| `src/ports.rs` | Cổng serial, monitor, thiết bị demo |
| `src/jobs.rs` | Chạy lệnh ngoài và stream output |
| `src/project.rs` | Nhận diện project và file build |
| `src/production.rs` | Nạp hàng loạt |
| `src/ota.rs` | OTA |
| `src/analyze.rs` | Giải mã crash, dung lượng |
| `src/api.rs`, `src/server.rs` | API và HTTP server local |
| `ui/` | Giao diện (nhúng vào file chạy khi build) |

## Ghi chú

- Dữ liệu (lệnh đã lưu, luật tự trả lời, CSV sản xuất) nằm ở `~/Library/Application Support/FWDeck`.
- File tải xuống (log, `partitions.csv`, CSV) được lưu vào `~/Downloads`.
- App vẫn cần các công cụ nạp cài sẵn trên máy: `esptool`, `openocd`, `nrfjprog`...
