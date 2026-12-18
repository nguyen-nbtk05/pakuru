# Pakuru

<div align="center">
  <img src="assets/logo-dark.png" alt="pakuru" width="350">
</div>

[English](README.md) | Tiếng Việt

`pakuru` là công cụ tải video và tách âm thanh trên terminal, chạy trên lõi `yt-dlp`. Đưa vào một đường link từ YouTube, X, Instagram, Threads, TikTok hoặc trang khác được `yt-dlp` hỗ trợ, bạn có thể xem trước thumbnail, chọn chất lượng MP4 hoặc xuất file MP3 và WAV rồi theo dõi tốc độ tải ngay trong cửa sổ terminal.

## Cài đặt

Trên macOS và Linux, script `install.sh` sẽ cài sẵn bản phát hành mới nhất về máy:

```sh
curl -fsSL https://raw.githubusercontent.com/nguyen-nbtk05/pakuru/main/install.sh | sh
```

Trên Windows, chạy `install.ps1` trong PowerShell để cài file thực thi và tự thêm vào `PATH` người dùng:

```powershell
irm https://raw.githubusercontent.com/nguyen-nbtk05/pakuru/main/install.ps1 | iex
```

Các gói tải sẵn cho Linux, macOS và Windows đều có tại [GitHub Releases](https://github.com/nguyen-nbtk05/pakuru/releases). Nếu muốn tự biên dịch từ mã nguồn, bạn cần Rust từ 1.85 trở lên:

```sh
cargo install --git https://github.com/nguyen-nbtk05/pakuru
```

## Cách dùng

### Giao diện tương tác

Chạy `pakuru` kèm URL để vào thẳng màn hình chọn định dạng, hoặc chạy không tham số để mở màn hình chính:

```sh
pakuru https://youtu.be/dQw4w9WgXcQ
pakuru
pakuru -o ~/Videos
pakuru --theme light
```

Ở màn hình chính, nhấn `Tab` để lấy link đang có trong clipboard, hoặc dán thẳng một URL đầy đủ vào ô trống để app nạp thông tin video ngay. Phím `↑` và `↓` dùng để duyệt lại tối đa 50 link bạn đã tải gần đây.

Màn hình chọn định dạng hiển thị thông tin video cùng khung xem trước `Preview` nếu terminal hỗ trợ đồ họa Sixel, Kitty hoặc iTerm2, còn không thì hiện thẻ thông tin chữ thay cho ảnh. Bạn dùng `↑`/`↓`, `j`/`k` hoặc phím số `1` đến `9` để chọn độ phân giải MP4, `MP3` hoặc `WAV`, rồi nhấn `Enter` để tải. Trước khi bắt đầu, bạn có thể chỉnh thêm phụ đề, đoạn cắt và thư mục lưu:

- Nhấn `s` để đổi chế độ nhúng phụ đề (`off`, `vi,en` hoặc `all`).
- Nhấn `t` để cắt một đoạn theo thời gian (`START-END`, ví dụ `01:20-02:45`).
- Nhấn `d` hoặc bấm vào khung `Save to` ngay dưới danh sách định dạng để mở trình duyệt thư mục. Trong đó, nhấn `1` đến `5` để nhảy nhanh tới Downloads, Videos, Music, Desktop hoặc Home, bấm `Enter` để mở thư mục con, nhấn `s` để chốt thư mục đang xem, `n` để tạo thư mục mới, `e` để tự nhập đường dẫn, hoặc `f` để mở hộp thoại chọn thư mục của hệ điều hành. Nếu không truyền cờ `-o` từ dòng lệnh, `pakuru` sẽ ghi nhớ thư mục này cho các lần sau.

Với link playlist hoặc bài đăng nhiều video, app mở danh sách mục để bạn chọn trước: nhấn `Space` để đánh dấu hoặc bỏ từng mục, `a` để chọn hoặc bỏ tất cả, và `s` trên link ghép `?v=...&list=...` nếu chỉ muốn tải một video đang xem.

Trong lúc tải, thanh tiến trình và biểu đồ tốc độ mạng tự giãn theo kích thước cửa sổ terminal. Khi tải xong, nhấn `o` để mở thư mục chứa file, `p` để phát file vừa tải về, hoặc `c` để copy đường dẫn. `pakuru` cũng in lại danh sách đường dẫn file đã lưu ra terminal lúc thoát app.

Bạn có thể thao tác bằng chuột trong giao diện: cuộn danh sách, bấm chọn định dạng, bấm khung `Save to`, dùng các nút dưới thanh chân trang, hoặc bấm vào logo để quay về màn hình chính. Một vài phím tắt khác:

- `Esc`: lùi lại một bước, hoặc hủy lượt tải đang chạy và xóa các file `.part` còn dở.
- `Ctrl+B`: đổi trình duyệt lấy cookie đăng nhập (`chrome`, `firefox`, `edge`, `brave` và `safari` trên macOS) khi gặp link riêng tư hoặc giới hạn độ tuổi. Khi một trang yêu cầu đăng nhập, màn hình lỗi cũng hiện nút `Browser login`.
- `Ctrl+T`: đổi giữa các giao diện `auto`, `light`, `dark` và lưu lại lựa chọn.
- `Ctrl+C`: thoát `pakuru`.

### Chế độ dòng lệnh cho script

Thêm `--best` để tải MP4 chất lượng cao nhất, `--mp3` để xuất file MP3 hoặc `--wav` để xuất âm thanh WAV không nén mà không mở giao diện TUI:

```sh
pakuru --best https://youtu.be/dQw4w9WgXcQ
pakuru --mp3 -o ~/Music https://youtu.be/dQw4w9WgXcQ
pakuru --wav -o ~/Music https://youtu.be/dQw4w9WgXcQ
pakuru --best --cookies-from-browser chrome --subs --section 01:20-02:45 https://youtu.be/dQw4w9WgXcQ
pakuru --best --playlist https://www.youtube.com/playlist?list=...
FILE=$(pakuru --best https://youtu.be/dQw4w9WgXcQ)
```

Ở chế độ này, tiến trình tải được ghi ra `stderr`, còn đường dẫn từng file hoàn tất được in ra `stdout` mỗi file một dòng để tiện nối lệnh trong shell. Với link ghép `?v=...&list=...`, mặc định app chỉ tải video đơn để script không vô tình kéo cả playlist; truyền thêm `--playlist` nếu muốn tải hết danh sách, hoặc `--no-playlist` để ép tải một video với mọi link. Các cờ `--cookies-from-browser <trình duyệt>`, `--subs` (hoặc `--subs=LANGS`), `--section <START-END>` và `-o <THƯ_MỤC>` hoạt động trên cả giao diện TUI lẫn dòng lệnh.

### Cập nhật

```sh
pakuru --update
```

Lệnh này kiểm tra bản phát hành `pakuru` mới hơn trên GitHub Releases, đối chiếu `checksums.sha256` trước khi thay thế file thực thi, đồng thời cập nhật bản `yt-dlp` độc lập nằm trong `~/.pakuru/bin`. Nếu máy bạn đã có `yt-dlp` trên `PATH` cài qua trình quản lý gói hệ thống, `pakuru` dùng nguyên bản đó và không can thiệp vào việc cập nhật của nó.

Khi chạy giao diện tương tác, `pakuru` cũng kiểm tra ngầm tối đa mỗi ngày một lần và hiện thông báo `↑ vX.Y.Z` trên khung viền nếu có bản mới, còn bản `yt-dlp` do app tự quản lý được kiểm tra tối đa mỗi 7 ngày một lần.

## Cơ chế hoạt động

`pakuru` tìm `yt-dlp` và `ffmpeg` có sẵn trên `PATH` trước. Nếu thiếu công cụ nào, app tự tải bản độc lập về `~/.pakuru/bin` (với bản `ffmpeg` tĩnh từ `eugeneware/ffmpeg-static` bản `b6.1.1`) để việc ghép video độ phân giải cao cũng như chuyển đổi sang MP3 và WAV chạy được ngay. Lịch sử link đã tải, lựa chọn giao diện, trình duyệt lấy cookie, thư mục lưu mặc định và mốc kiểm tra cập nhật nằm tại `~/.config/pakuru/`.

Giao diện được viết bằng Rust với Ratatui và Crossterm. Giao diện mặc định `auto` giữ nguyên màu chữ và màu nền sẵn có của terminal, còn `light` và `dark` áp dụng bảng màu cố định cho toàn bộ cửa sổ.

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
