# Pakuru

<div align="center">
  <img src="assets/logo-dark.png" alt="pakuru" width="350">
</div>

[English](README.md) | Tiếng Việt

`pakuru` là công cụ tải video và tách âm thanh trên terminal, chạy trên lõi `yt-dlp`. Đưa vào đường link từ YouTube, X, Instagram, Threads, TikTok hoặc trang khác được `yt-dlp` hỗ trợ để xem trước video, chọn định dạng (`MP4`, `MKV`, `MP3`, `M4A`, `FLAC` hoặc `WAV`) và theo dõi tốc độ tải ngay trong terminal.

## Cài đặt

Trên macOS và Linux, chạy `install.sh` để tải bản phát hành mới nhất:

```sh
curl -fsSL https://raw.githubusercontent.com/nguyen-nbtk05/pakuru/main/install.sh | sh
```

Hoặc cài qua Homebrew:

```sh
brew tap nguyen-nbtk05/pakuru https://github.com/nguyen-nbtk05/pakuru
brew install pakuru
```

Trên Windows, chạy `install.ps1` trong PowerShell để cài file thực thi và tự thêm vào `PATH` người dùng, hoặc cài bằng Scoop:

```powershell
irm https://raw.githubusercontent.com/nguyen-nbtk05/pakuru/main/install.ps1 | iex
```

```powershell
scoop bucket add pakuru https://github.com/nguyen-nbtk05/pakuru
scoop install pakuru
```

Các gói nén sẵn cùng file manifest cũng được đính kèm tại mỗi bản phát hành trên [GitHub Releases](https://github.com/nguyen-nbtk05/pakuru/releases). Để tự biên dịch từ mã nguồn, cần Rust 1.85 trở lên:

```sh
cargo install --git https://github.com/nguyen-nbtk05/pakuru
```

## Cách dùng

### Giao diện tương tác

Chạy `pakuru` kèm một hoặc nhiều URL để vào thẳng phần chọn định dạng, truyền `-B urls.txt` để nạp danh sách link từ file, hoặc chạy không tham số để mở màn hình chính:

```sh
pakuru https://youtu.be/dQw4w9WgXcQ
pakuru https://youtu.be/first https://youtu.be/second
pakuru -B urls.txt -o ~/Videos
pakuru --theme light
```

Tại màn hình chính:

- Nhấn `Tab` để lấy link đang có trong clipboard, hoặc dán thẳng URL đầy đủ vào ô trống để app nạp thông tin ngay.
- Nhấn `Alt+Enter` (hoặc dán cùng lúc nhiều dòng URL) để gom link vào hàng đợi và chọn chung một định dạng cho cả đợt tải. Phím `Backspace` trên ô trống sẽ lấy lại link vừa thêm gần nhất.
- Nhấn `Ctrl+H` (hoặc bấm `History`) để mở khung tìm kiếm lịch sử theo tiêu đề, nền tảng hoặc URL, còn phím `↑`/`↓` ngay trên ô nhập vẫn duyệt nhanh lịch sử như trước.

Màn hình chọn định dạng hiện thông tin video cùng khung xem trước `Preview` trên các terminal hỗ trợ đồ họa Sixel, Kitty hoặc iTerm2, còn không sẽ hiện thẻ tóm tắt chữ. Dùng `↑`/`↓`, `j`/`k` hoặc phím số `1` đến `9` để chọn độ phân giải video hoặc định dạng âm thanh (`MP3`, `M4A`, `FLAC`, `WAV`) rồi nhấn `Enter`. Bên dưới các khung có thêm các nút chỉnh trước khi tải (container, gắn thẻ tag, gom thư mục playlist và kiểu đặt tên file được tự nhớ cho các lần sau):

- Nhấn `c` để đổi container video giữa `MP4`, `MKV` và `BEST` (hợp với luồng 2K/4K VP9 hoặc AV1).
- Nhấn `s` để đổi chế độ phụ đề (`off`, `vi,en` hoặc `all`).
- Nhấn `t` trên video lẻ để cắt đoạn theo thời gian (`START-END`, ví dụ `01:20-02:45`).
- Nhấn `b` để bật cắt đoạn quảng cáo SponsorBlock (`off`, `sponsors` hoặc `all`).
- Nhấn `m` để bật/tắt nhúng metadata và ảnh bìa (mặc định bật; định dạng RIFF `.wav` tự bỏ qua ảnh bìa để tránh lỗi).
- Nhấn `p` khi tải playlist hoặc hàng đợi nhiều link để gom file vào thư mục con riêng.
- Nhấn `n` để đổi mẫu đặt tên file (`title`, `uploader` hoặc `date`).
- Nhấn `d` hoặc bấm vào khung `Save to` để mở trình duyệt thư mục (`1` đến `5` nhảy nhanh tới Downloads, Videos, Music, Desktop hoặc Home, `n` tạo thư mục mới, `e` sửa đường dẫn, `f` mở hộp thoại chọn thư mục của hệ điều hành).

Link playlist mở danh sách tick chọn trước (`Space` bật/tắt từng mục, `a` chọn tất cả, `s` trên link ghép `?v=...&list=...` để quay lại một video đơn).

Trong lúc tải, thanh tiến trình và biểu đồ tốc độ tự co giãn theo cửa sổ. Tải xong, nhấn `o` để mở thư mục chứa file, `p` để phát file vừa lưu, hoặc `c` để copy đường dẫn. Giao diện hỗ trợ thao tác chuột cho danh sách, các nút tùy chọn, khung `Save to`, thanh chân trang và logo:

- `Esc`: lùi lại một bước, hoặc hủy lượt tải đang chạy và dọn file `.part`.
- `Ctrl+B`: đổi trình duyệt lấy cookie đăng nhập (`chrome`, `firefox`, `edge`, `brave` và `safari` trên macOS).
- `Ctrl+T`: đổi giao diện (`auto`, `light`, `dark`).
- `Ctrl+C`: thoát `pakuru`.

### Chế độ dòng lệnh cho script

Thêm `--best` để tải chất lượng video cao nhất, hoặc `--mp3`, `--m4a`, `--flac`, `--wav` để tách âm thanh không cần mở giao diện TUI:

```sh
pakuru --best https://youtu.be/dQw4w9WgXcQ
pakuru --flac -o ~/Music https://youtu.be/dQw4w9WgXcQ
pakuru --best --container mkv --sponsorblock --subs https://youtu.be/dQw4w9WgXcQ
pakuru --m4a --playlist-dir -N uploader -B urls.txt
FILE=$(pakuru --best https://youtu.be/dQw4w9WgXcQ)
```

Chế độ này ghi tiến trình ra `stderr` và in đường dẫn từng file hoàn tất ra `stdout` mỗi file một dòng. Link ghép `?v=...&list=...` mặc định chỉ tải video đang xem trừ khi thêm `--playlist`, còn `--no-playlist` ép tải một video với mọi link. Các cờ `--container <mp4|mkv|best>`, `--sponsorblock[=CATS]`, `--no-tags`, `--playlist-dir`, `-N`/`--output-template <title|uploader|date|PATTERN>`, `-B`/`--batch-file <FILE>`, `--cookies-from-browser <TRÌNH_DUYỆT>`, `--subs[=LANGS]`, `--section <START-END>` và `-o <THƯ_MỤC>` dùng chung được cho cả TUI lẫn dòng lệnh.

### Cập nhật và kiểm tra môi trường

```sh
pakuru --update
pakuru --doctor
```

`--update` kiểm tra bản `pakuru` mới hơn trên GitHub Releases, xác thực `checksums.sha256` trước khi thay thế file chạy, đồng thời cập nhật `yt-dlp` độc lập trong `~/.pakuru/bin` nếu máy chưa cài qua trình quản lý gói hệ thống. Trong TUI, `pakuru` kiểm tra ngầm mỗi ngày một lần và hiện `↑ vX.Y.Z` trên khung viền khi có bản mới, còn `yt-dlp` tự quản lý được kiểm tra mỗi 7 ngày một lần.

`--doctor` in chi tiết quyền ghi các thư mục cấu hình/lịch sử/lưu file, đường dẫn và phiên bản `yt-dlp` với `ffmpeg`, khả năng nhận diện nền terminal, cùng công cụ clipboard và hộp thoại thư mục có sẵn trên máy.

## Cơ chế hoạt động

`pakuru` tìm `yt-dlp` và `ffmpeg` trên `PATH` trước. Nếu thiếu, app tự tải bản độc lập về `~/.pakuru/bin` (với bản `ffmpeg` tĩnh từ `eugeneware/ffmpeg-static` bản `b6.1.1`). Lịch sử link (`history.json`), thiết lập giao diện/tùy chọn tải (`state.json`) và mốc kiểm tra cập nhật nằm tại `~/.config/pakuru/`.

Giao diện viết bằng Rust với Ratatui và Crossterm. Giao diện mặc định `auto` tự đo độ sáng nền terminal (`OSC 11` / `COLORFGBG`) để chọn chữ và màu nhấn phù hợp với nền sáng hoặc tối, còn `light` và `dark` tô kín bảng màu cố định cho cả cửa sổ.

## Biên dịch từ mã nguồn

```sh
cargo test --all-targets
cargo build --release
./target/release/pakuru <url>
```

## Lưu ý bản quyền

Chỉ tải những nội dung bạn có quyền lưu trữ, đồng thời tôn trọng điều khoản của nền tảng và công sức của người sáng tạo.

## Ghi nhận và giấy phép

Lấy cảm hứng từ [yoinks](https://github.com/pablostanley/yoinks) của Pablo Stanley. Phát hành theo giấy phép [MIT](LICENSE).
