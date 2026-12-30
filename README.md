# MeRemote

**Điều khiển máy tính và tay cầm ảo qua trình duyệt - máy chủ Rust gọn nhẹ, tối ưu cho Microsoft Edge và Chromium.**

## Cấu trúc thư mục

```text
MeRemote/
├── README.md                  <- Hướng dẫn sử dụng
├── LICENSE                    <- Giấy phép MIT
├── app/
│   ├── START_APP.bat          <- Khởi chạy máy chủ Rust (tự build nếu chưa có .exe)
│   ├── INSTALL_ONE_CLICK.bat  <- Đăng ký khởi động nhanh một chạm từ tiện ích
│   ├── UNINSTALL_ONE_CLICK.bat<- Gỡ đăng ký khởi động nhanh một chạm
│   ├── assets/                <- Biểu tượng ứng dụng (icon.png, icon.ico)
│   ├── locales/               <- Từ điển gốc (vi.json, en.json)
│   ├── host/                  <- Mã nguồn máy chủ Rust (Cargo + src/)
│   │   └── src/
│   │       ├── main.rs        <- Khởi động, router, định vị tài nguyên
│   │       ├── api.rs         <- HTTP REST API & trang HTML
│   │       ├── ws.rs          <- WebSocket (join, device, screen) & điều phối input
│   │       ├── state.rs       <- Cấu hình, TOTP 30s, ghép nối, phiên, rate limiter
│   │       ├── files.rs       <- Tải lên / tải xuống tệp an toàn
│   │       ├── pages.rs       <- HTML nội tuyến cho trang trạng thái / ghép nối
│   │       ├── native_host.rs <- Giao thức Native Messaging Edge/Chrome
│   │       └── win_input.rs   <- Win32 FFI (chuột, phím, clipboard, chụp màn hình, thông báo)
│   └── web/                   <- Giao diện điều khiển trên điện thoại / thiết bị khách
│       ├── controller.html
│       ├── css/controller.css
│       └── js/ (app.js, layouts.js, i18n.js)
├── extension/                 <- Tiện ích Manifest V3 cho Microsoft Edge / Chrome
│   ├── manifest.json
│   ├── background.js
│   ├── assets/                <- icon-16/48/128.png
│   ├── popup/                 <- popup.html, popup.css, popup.js
│   ├── dashboard/             <- dashboard.html, dashboard.css, dashboard.js
│   └── shared/i18n.js
└── tests/
    └── smoke_test.py          <- Kiểm thử tự động toàn luồng
```

## Vì sao bản 0.0.1 cần chạy cài đặt một chạm (và lộ trình 0.0.2)?

- **Hiện tại (bản 0.0.1):** Tiện ích đang ở dạng tải giải nén (chưa lên cửa hàng Edge Add-ons / Chrome Web Store), nên mỗi máy tính cài sẽ có một mã **Extension ID ngẫu nhiên khác nhau**. Để đảm bảo an toàn, Microsoft Edge và Chrome không cho phép tiện ích tự chạy file `.exe` nếu chưa đăng ký đúng Extension ID đó trong hệ thống. Vì vậy bạn cần chạy `app/INSTALL_ONE_CLICK.bat` **một lần duy nhất** để liên kết tiện ích với máy chủ `meremote-host.exe`.
- **Từ bản 0.0.2 trở đi:** Sau khi tiện ích được duyệt trên cửa hàng và có **Extension ID cố định**, MeRemote sẽ cung cấp bộ cài **`.msi`** tự đăng ký sẵn mọi thứ. Bạn chỉ cần cài `.msi` và cài tiện ích từ cửa hàng là nhấn **Bật máy chủ** dùng ngay - không còn bước chạy `.bat` hay copy/dán ID nữa.

## 1. Chạy máy chủ Rust

- Chạy `app/START_APP.bat` (tự biên dịch nếu chưa có `app/meremote-host.exe` và mở máy chủ tại cổng `8765`).
- Hoặc bật/tắt trực tiếp ngay trong tiện ích: chạy **1 lần** `app/INSTALL_ONE_CLICK.bat`, dán Extension ID (32 chữ cái thường `a-p`) từ `edge://extensions` hoặc `chrome://extensions`, sau đó nhấn nút **Bật máy chủ** trong popup hoặc bảng điều khiển. Gỡ đăng ký bằng `app/UNINSTALL_ONE_CLICK.bat`.
- Cả 3 file `.bat` tự nhận diện ngôn ngữ hệ thống Windows (tiếng Việt hoặc tiếng Anh).

## 2. Cài đặt tiện ích

1. Mở `edge://extensions` (hoặc `chrome://extensions`).
2. Bật chế độ nhà phát triển.
3. Chọn **Tải tiện ích đã giải nén** và trỏ tới thư mục `extension/`.

## 3. Kết nối thiết bị & bảo mật

- **Local**: mã QR có hiệu lực **2 phút**, mã 6 số tự đổi mỗi **30 giây** tính từ lúc tạo mã, tự xóa sau khi kết nối thành công.
- **Remote**: mã QR có hiệu lực **5 phút**, mã 6 số tự đổi mỗi **30 giây** tính từ lúc tạo mã, tự xóa sau khi kết nối thành công.
- **Trực tiếp kết nối**: đặt riêng cho từng thiết bị ngay trong bảng **Phiên kết nối** và mặc định **Tắt**. Thiết bị mới luôn phải qua bước **Chờ duyệt kết nối** rồi nhập mã 6 số. Khi bạn **Bật** công tắc cho một thiết bị đã từng ghép nối, lần sau thiết bị đó có thể vào thẳng máy tính không cần duyệt hay mã 6 số - đồng thời Windows sẽ hiện thông báo ngay để bạn biết.
- **Liên kết thiết bị (`/d/<slug>`)**: sau khi ghép nối lần đầu, bấm vào **Mã thiết bị** trong bảng phiên để sao chép liên kết tái sử dụng (chỉ cần host đang mở; xóa phiên sẽ vô hiệu hóa liên kết).

## 4. Cài đặt mặc định

| Mục | Mặc định |
| --- | --- |
| Ngôn ngữ | Tự động |
| Chủ đề giao diện | Tự động |
| Chế độ hoạt động | Tay cầm / Điều khiển PC |
| Quyền thao tác mặc định | Chỉ xem |
| Tốc độ khung hình | 60 |
| Chất lượng hình ảnh | Tốt nhất |
| Tỷ lệ độ phân giải | 100% |
| Thư mục lưu tệp | `Documents\MeRemote` (tự ưu tiên `OneDrive\Documents\MeRemote` nếu có) |

## 5. Giao diện trên điện thoại / thiết bị khác

- Luồng màn hình PC làm nền toàn khung, hỗ trợ **chạm 2 ngón phóng to (1x-4x)**, **kéo 2 ngón dọc để cuộn**.
- Nút 3 gạch ngang góc trên trái mở ngăn cài đặt (chế độ Tay cầm/Điều khiển, chất lượng, FPS, tỷ lệ độ phân giải, xoay màn hình, cài đặt vị trí/độ mờ/độ lớn cho cả nút tay cầm lẫn nút bong bóng, dán lên máy tính, truyền toàn bộ loại tệp, ngắt kết nối).
- Chế độ Điều khiển: chạm = chuột trái, nhấn giữ = chuột phải, chạm hai lần = nhấp đúp, kéo 1 ngón = kéo chuột, `Ctrl+V` trên bàn phím = chuyển nội dung clipboard từ thiết bị điều khiển lên máy tính và dán.
- Hai nút bong bóng di chuyển được bên phải: **Gõ chữ** (nhập văn bản Unicode) và **Bàn phím 61 phím** (hỗ trợ tổ hợp `Ctrl` / `Shift` / `Alt` / `Win` và phím `Fn`).

## 6. Kiểm thử

```text
py tests/smoke_test.py
```

---

**MeRemote 0.0.1**
