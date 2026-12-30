# Brief: đưa thiết kế Linux v2 vào ui/ thật

Thiết kế đã duyệt: `docs/ui-demo-linux-v2.html`. Đưa đúng bố cục, style, hành vi đó vào `fwdeck/rust/ui/` (`index.html` mục `<section id="linux">`, `linux.js`, `style.css`).

## Phân vai
- Bạn: chỉ sửa `fwdeck/rust/ui/*`. KHÔNG sửa `src/`. Claude Code đang làm backend Rust trong cùng worktree này (chỉ `src/`), hai bên không đụng file của nhau. Không commit, không đổi branch.
- Chỉ đổi mục Linux. Không đổi thanh điều hướng chính, không đổi tab khác. Class mới đặt trong `#linux` hoặc có tiền tố `lx-`. Không sửa class chung làm đổi tab khác.
- Vanilla JS, không thư viện. Dùng hàm có sẵn trong `app.js` (`api`, `$`, `$$`, `el`, `attempt`, `notify`, `ask`, `append`, `logLine`, `store`, `load`, `makeTerm`...). Đọc `linux.js` hiện tại và giữ phần terminal SSH, kéo thả file, ssh events đang chạy tốt.
- Ít chữ, tiếng Việt, sáng/tối đều đẹp, phím tắt như mockup.

## Hợp đồng API (JSON, gọi bằng `api(path, body)`)

Backend đang được làm. Cho tới khi tôi báo "backend xong" thì endpoint mới chưa có. Cứ viết code theo hợp đồng, xử lý lỗi bằng `attempt`.

1. `POST /api/linux/load {dir}` -> `{config, saved, info}`
   - `config.target = {host, user, port, key}`
   - `config.deploy = {build, files:[...], dest, restart, stop, log, build_on}`. `restart` là lệnh Chạy. `build_on` là `"board"` hoặc `"local"`.
   - `info = {name, kinds:[{id, label}], services:[...], git:{branch}|null}`. `kinds[].label` ví dụ "C++ · CMake". Hiển thị làm nhãn.
2. `POST /api/linux/clone {url}` -> `{dir}`. Tải dự án từ link Git (có thể mất vài chục giây). Xong thì gọi `/api/linux/load` với `dir`.
3. `POST /api/linux/probe {config}` -> `{state, arch, os, missing:[...], message}`
   - `state`: `"ok"` | `"need_key"` | `"unreachable"` | `"bad_target"`.
   - `arch` như `aarch64`, `os` như `Debian 12`, `missing` là công cụ build còn thiếu trên board (`["cmake"]`).
   - Gọi khi nhập xong IP/User/Cổng (debounce) và khi bấm nút thử lại. `need_key` hiện trạng thái "Cần khoá SSH" + nút "Cài khoá".
4. `POST /api/linux/install-key {config, cols, rows}` -> `{}`. Mở phiên SSH ở kênh `ssh` (giống `/api/pty/open`). Chuyển sang tab Terminal SSH để người dùng nhập mật khẩu một lần. Khi nhận event `{channel:"ssh", kind:"closed"}` thì gọi lại probe.
5. `POST /api/linux/run {action, dir, config, packages?}` -> `{}`. `action`:
   - `"all"`: build + chép + chạy (nút chính).
   - `"build"`, `"deploy"` (chỉ chép file lên board), `"run"`, `"stop"`, `"log"`, `"restart"` (như run).
   - `"install"` với `packages:["cmake"]`: cài gói bằng apt trên board (nút "Cài bằng apt").
   - Các action cũ `"journal"`, `"dmesg"`, `"push"`, `"pull"` vẫn dùng như trước.
6. `POST /api/linux/save {dir, config}` như cũ.

## Events (SSE đã có, xem `linuxEvent` trong `linux.js`)
- Kênh `linux`: output build/deploy/run. Kênh `linux-log`: log theo dõi từ board. Kênh `ssh`: terminal.
- Mới: `{channel:"linux", kind:"step", text:"build:run"}`. `text` = `<bước>:<trạng thái>`; bước là `build` | `copy` | `run`, trạng thái là `run` | `ok` | `fail`. Dùng cập nhật thanh tiến trình Build › Chép › Chạy.
- Giữ `kind:"done"` với `text:"ok"|"fail"` như cũ.

## Giao việc
Làm theo thứ tự: (1) bố cục + style tĩnh khớp mockup, các nút hiện có chạy đúng với API cũ; (2) nối probe, clone, install-key, step events, popover "Lệnh"; (3) thanh công cụ vùng dữ liệu: tìm, lọc lỗi/cảnh báo, chia đôi, phóng to, tự cuộn, chép, xoá, thời gian.
Kiểm tra: `cd fwdeck/rust && cargo run --release -- --serve` rồi mở http://127.0.0.1:8766 (tab Linux). Nếu cổng bận, báo lại cho tôi. Xong từng bước thì tóm tắt 3-5 dòng.
