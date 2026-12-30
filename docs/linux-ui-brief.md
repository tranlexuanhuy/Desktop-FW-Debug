# Brief: thiết kế lại mục Linux của FW Deck

Repo: FW Deck (Tauri + Rust, UI HTML/JS/CSS thuần, không framework, không build step). Mục Linux là `<section id="linux">` trong `fwdeck/rust/ui/index.html`, code ở `ui/linux.js`, style trong `ui/style.css`.

## Việc cần làm

Thiết kế lại **bố cục cột bên trái của mục Linux và style của mục Linux** cho gọn, đẹp, dễ thao tác, **rất ít chữ**.
Người dùng chỉ cần: chọn thư mục dự án hoặc dán link Git, nhập IP / User / Cổng SSH, rồi bấm Build, Deploy, Run, Log. Tool tự nhận diện mọi lệnh (backend do Claude Code làm).

Tham khảo chức năng và các trạng thái ở `docs/ui-demo-linux-reference.html` (mockup của Claude Code, mở bằng trình duyệt). Đó chỉ là gợi ý về thông tin cần có. Bố cục và style bạn thiết kế lại cho tốt hơn, không bắt buộc giống.

## Thông tin cần có trên màn hình

1. **Nguồn**: nút Chọn thư mục, ô dán link Git, nút Tải. Sau khi tải: tên dự án + nhãn nhận diện (vd "C++ · CMake", "systemd", nhánh Git).
2. **Board**: IP, User, Cổng SSH. Trạng thái kết nối (chấm màu), kiến trúc (aarch64), hệ điều hành. Trạng thái "Cần khoá SSH" kèm nút "Cài khoá".
3. **Hành động**: Build, Deploy, Run, Log, Dừng, Gửi file, và một nút chính "Build & Deploy & Run". Thanh tiến trình 3 bước Build › Chép › Chạy (mỗi bước: chờ, đang chạy, xong, lỗi).
4. **Lệnh đã nhận diện**: gập sẵn. Mở ra thấy lệnh build, file chép, lệnh chạy, lệnh log, công tắc "Build trên board / trên máy".
5. **Bên phải**: một khung có 3 tab Output, Log board, Terminal SSH.
6. Thẻ lỗi gọn khi thiếu công cụ trên board (vd "Thiếu cmake" + nút "Cài bằng apt").
7. Trạng thái rỗng (chưa có dự án): các phần phụ thuộc mờ đi, không để trang trắng.

## Quy tắc

- Ít chữ: ưu tiên icon, nhãn ngắn, chấm màu, badge. Không câu giải thích dài. Giải thích phụ để trong tooltip.
- Chỉ đổi mục Linux. **Không đổi** thanh điều hướng chính bên trái app (aside, các tab Dự án, Terminal...), không đổi các tab khác.
- Dùng lại biến màu `--bg --panel --raised --line --accent --green --red...` trong `ui/style.css`, hỗ trợ cả theme sáng và tối. Được thêm class mới cho mục Linux, không sửa class chung làm đổi tab khác.
- Tiếng Việt. Điều khiển được bằng bàn phím. Tương phản đủ.
- Vanilla JS, không thêm thư viện.

## Giao việc

**Bước 1 (làm ngay, CHƯA sửa `ui/`)**: tạo `docs/ui-demo-linux-new.html`, mockup tĩnh một file (CSS nhúng trong file, mở bằng trình duyệt, không cần backend). Có nút nhỏ góc dưới phải để đổi giữa 5 trạng thái: Chưa có dự án, Đã nhận diện, Cần khoá SSH, Chạy xong, Lỗi, và công tắc sáng/tối. Xong thì tóm tắt bố cục trong 3-5 dòng và dừng chờ duyệt.

**Bước 2 (chỉ khi được duyệt)**: đưa vào `ui/` thật.
