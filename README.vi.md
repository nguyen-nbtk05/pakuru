# Pakuru

<div align="center">
  <img src="assets/logo-dark.png" alt="pakuru" width="350">
</div>

[English](README.md) | Tiếng Việt

`pakuru` là công cụ tải video và tách nhạc MP3 ngay trên terminal, chạy trên lõi `yt-dlp`. Dán link từ YouTube, X, Instagram, Threads, TikTok hoặc các trang được `yt-dlp` hỗ trợ, chọn độ phân giải MP4 hoặc MP3 rồi lưu về thư mục `~/Downloads`.

## Cài đặt

Trên macOS và Linux, bạn có thể cài nhanh bản build sẵn bằng `install.sh`:

```sh
curl -fsSL https://raw.githubusercontent.com/nguyen-nbtk05/pakuru/main/install.sh | sh
```

Bạn cũng có thể tải file thực thi cho Linux, macOS hoặc Windows tại [GitHub Releases](https://github.com/nguyen-nbtk05/pakuru/releases), hoặc tự biên dịch từ mã nguồn với Rust từ 1.85 trở lên:

```sh
cargo install --git https://github.com/nguyen-nbtk05/pakuru
```

## Cách dùng

### Giao diện tương tác

Chạy `pakuru` kèm URL để vào thẳng màn hình chọn chất lượng, hoặc chạy không tham số để mở ô nhập link:

```sh
pakuru https://youtu.be/dQw4w9WgXcQ
pakuru
pakuru -o ~/Videos
pakuru --theme light
```

Khi mở ô nhập mà chưa truyền URL, nhấn `Tab` để dán link đang có trong clipboard. Dán một đường link đầy đủ vào ô trống sẽ tự lấy thông tin video ngay, còn phím `↑`/`↓` giúp duyệt lại tối đa 50 link đã tải trước đó.

Ở màn hình chọn chất lượng, dùng `↑`/`↓`, `j`/`k` hoặc phím số (`1` đến `9`) để chọn rồi nhấn `Enter`. Trước khi tải, nhấn `s` để đổi chế độ nhúng phụ đề (`off`, `vi,en` hoặc `all`) hoặc `t` để cắt đoạn (`START-END`, ví dụ `01:20-02:45`). Với link playlist hoặc bài đăng nhiều video, danh sách chọn mục sẽ mở ra trước: nhấn `Space` để chọn hoặc bỏ từng mục, `a` để chọn hoặc bỏ toàn bộ, và `s` trên link ghép `?v=...&list=...` nếu bạn chỉ muốn tải video đang xem.

`pakuru` hỗ trợ thao tác chuột (rê để đổi mục đang chọn, cuộn danh sách, click nút và click vào logo để quay lại màn hình chính). Các phím điều khiển chính gồm:

- `Esc`: quay lại màn hình trước, hoặc hủy lượt tải đang chạy và xóa các file `.part` dở dang.
- `Ctrl+B`: bật hoặc đổi phiên đăng nhập trình duyệt (`chrome`, `firefox`, `edge`, `brave`, thêm `safari` trên macOS) khi gặp link riêng tư, giới hạn độ tuổi hoặc bị chặn xác minh; mục `Browser login` cũng tự hiện gợi ý ở màn hình lỗi cần đăng nhập.
- `Ctrl+T`: đổi và lưu giao diện `auto`, `light`, `dark`.
- `Ctrl+C`: thoát ứng dụng.
- Khi tải xong: nhấn `o` để mở thư mục chứa file, `p` để phát file (với lượt tải một video), hoặc `c` để copy đường dẫn. Khi thoát app, đường dẫn các file đã lưu cũng được in lại ra terminal.

### Chế độ chạy dòng lệnh cho script

Dùng cờ `--best` để tải bản MP4 chất lượng cao nhất hoặc `--mp3` để tách âm thanh mà không mở giao diện toàn màn hình:

```sh
pakuru --best https://youtu.be/dQw4w9WgXcQ
pakuru --mp3 -o ~/Music https://youtu.be/dQw4w9WgXcQ
pakuru --best --cookies-from-browser chrome --subs --section 01:20-02:45 https://youtu.be/dQw4w9WgXcQ
pakuru --best --playlist https://www.youtube.com/playlist?list=...
FILE=$(pakuru --best https://youtu.be/dQw4w9WgXcQ)
```

Chế độ này ghi tiến độ ra `stderr` và in từng đường dẫn file hoàn tất ra `stdout` trên một dòng riêng để tiện nối lệnh trong shell. Với link ghép `?v=...&list=...`, `pakuru` mặc định chỉ tải video đơn để tránh script vô tình kéo cả trăm video trong playlist; thêm `--playlist` nếu muốn tải cả bộ, hoặc `--no-playlist` để luôn tải một video. Các cờ `--cookies-from-browser <trình duyệt>`, `--subs` (hoặc `--subs=LANGS`) và `--section <START-END>` dùng được cho cả TUI lẫn script.

### Cập nhật

```sh
pakuru --update
```

Lệnh này kiểm tra bản phát hành `pakuru` mới hơn trên GitHub Releases (đối chiếu `checksums.sha256` trước khi thay thế file thực thi) đồng thời cập nhật bản `yt-dlp` độc lập nằm trong `~/.pakuru/bin`. Nếu máy bạn đã cài `yt-dlp` trên `PATH` qua trình quản lý gói hệ thống, `pakuru` dùng nguyên bản đó và không tự ghi đè. Ở chế độ tương tác, app cũng kiểm tra nền tối đa mỗi ngày một lần để hiện thông báo `↑ vX.Y.Z` trên TUI khi có bản `pakuru` mới, và kiểm tra `yt-dlp` tự quản lý tối đa 7 ngày một lần.

## Cơ chế hoạt động

`pakuru` tìm `yt-dlp` và `ffmpeg` trên `PATH` trước. Nếu thiếu, app tự tải bản độc lập về `~/.pakuru/bin` (dùng bản tĩnh `ffmpeg` từ `eugeneware/ffmpeg-static` bản `b6.1.1`) để việc ghép hình tiếng độ phân giải cao và xuất MP3 chạy được ngay. Lịch sử link, thiết lập giao diện/trình duyệt đăng nhập và mốc kiểm tra cập nhật được lưu tại `~/.config/pakuru/`.

Giao diện terminal viết bằng Rust với Ratatui và Crossterm. Chế độ mặc định `auto` giữ nguyên màu chữ và màu nền sẵn có của terminal, còn `light` và `dark` áp dụng bảng màu cố định cho toàn bộ cửa sổ.

## Biên dịch từ mã nguồn

```sh
cargo test --all-targets
cargo build --release
./target/release/pakuru <url>
```

## Lưu ý bản quyền

Chỉ tải về những nội dung bạn có quyền lưu trữ, đồng thời tôn trọng điều khoản của nền tảng và công sức của người sáng tạo.

## Ghi nhận và giấy phép

Lấy cảm hứng từ [yoinks](https://github.com/pablostanley/yoinks) của Pablo Stanley. Phát hành theo giấy phép [MIT](LICENSE).
