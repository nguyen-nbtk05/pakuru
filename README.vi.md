# Pakuru

<div align="center">
  <img src="assets/logo-dark.png" alt="pakuru" width="350">
</div>

[English](README.md) | Tiếng Việt

`pakuru` là công cụ tải video và âm thanh trên terminal, chạy trên lõi `yt-dlp`. Hỗ trợ YouTube, X, Instagram, TikTok và hơn 1.800 trang khác với khung xem trước, chọn định dạng (`MP4`, `MKV`, `MP3`, `M4A`, `FLAC`, `WAV`), tách chapter, playlist và hàng đợi tải nhiều link.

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

- Nhấn `Tab` để lấy link từ clipboard, hoặc dán thẳng URL đầy đủ vào ô trống để nạp thông tin ngay.
- Nhấn `Alt+Enter` (hoặc dán cùng lúc nhiều dòng URL) để gom link vào hàng đợi và chọn chung một định dạng. Phím `Backspace` trên ô trống lấy lại link vừa thêm gần nhất.
- Nhấn `Alt+W` để bật chế độ **Watch clipboard**: vừa lướt web vừa copy link là `pakuru` tự bỏ trùng và xếp vào hàng đợi (không tự lấy link cũ đang có sẵn lúc mới bật).
- Nhấn `Ctrl+H` (hoặc bấm `History`) để tìm kiếm lịch sử theo tiêu đề, nền tảng hoặc URL, còn `↑`/`↓` ngay trên ô nhập vẫn duyệt nhanh lịch sử như trước.

Màn hình chọn định dạng hiện thông tin video cùng khung `Preview` trên các terminal hỗ trợ Sixel, Kitty hoặc iTerm2, còn không sẽ hiện thẻ chữ. Dùng `↑`/`↓`, `j`/`k` hoặc `1` đến `9` để chọn độ phân giải video hoặc định dạng âm thanh (`MP3`, `M4A`, `FLAC`, `WAV`) rồi nhấn `Enter`. Các nút tùy chọn bên dưới chỉ hiện khi đúng ngữ cảnh:

- Nhấn `f` để đổi nhanh bộ cấu hình (`Custom`, `Quick`, `Music`, `Archive`).
- Nhấn `c` để đổi container video giữa `MP4`, `MKV` và `BEST`.
- Nhấn `s` để đổi chế độ phụ đề (`off`, `vi,en` hoặc `all`).
- Nhấn `t` trên video lẻ để cắt đoạn theo thời gian (`START-END`, ví dụ `01:20-02:45`).
- Nhấn `h` khi video có chapter để tick chọn từng chương và tách thành các file riêng.
- Nhấn `b` để lọc đoạn quảng cáo SponsorBlock (`off`, `sponsors` hoặc `all`).
- Nhấn `m` để bật/tắt nhúng metadata và ảnh bìa (mặc định bật; `.wav` tự bỏ qua ảnh bìa để tránh lỗi).
- Nhấn `p` khi tải playlist hoặc hàng đợi nhiều link để gom file vào thư mục con riêng.
- Nhấn `n` để đổi mẫu đặt tên file (`title`, `uploader` hoặc `date`).
- Nhấn `d` hoặc bấm khung `Save to` để duyệt thư mục (`1` đến `5` nhảy nhanh tới Downloads, Videos, Music, Desktop hoặc Home, `n` tạo thư mục mới, `e` sửa đường dẫn, `f` mở hộp thoại chọn thư mục hệ điều hành).

Link playlist mở danh sách tick chọn trước (`Space` bật/tắt từng mục, `a` chọn tất cả, `s` trên link ghép `?v=...&list=...` để quay lại một video đơn). Mục đã từng tải trong `history.json` được đánh dấu `✓` và tự bỏ tick nếu playlist vẫn còn tập mới; nhấn `u` (`Skip done`) bất cứ lúc nào để bỏ nhanh các mục đã tải.

Khi tải batch hoặc playlist có link lỗi, `pakuru` vẫn chạy tiếp các mục còn lại rồi hiện nút `Retry (N)` ở màn hình xong để tải lại riêng phần lỗi. Ở màn hình lỗi lẻ, app cũng gợi ý nút cứu lỗi phù hợp (`r` thử lại bằng IPv4 khi bị reset kết nối, `x` thử tắt cookie đăng nhập, `u` cập nhật `yt-dlp`).

Khi tải xong video đơn lớn hơn 10 MB hoặc 25 MB, màn hình `Done` tự hiện nút `[z] 10MB` / `[x] 25MB` để nén 2-pass bằng `ffmpeg` vừa giới hạn gửi chat (Discord/Zalo) mà vẫn giữ nguyên file gốc. Nhấn `o` để mở thư mục, `p` để phát file, hoặc `c` để copy đường dẫn.

Một vài phím tắt khác:

- `Esc`: lùi lại một bước, hoặc hủy lượt tải đang chạy và dọn file `.part`.
- `Ctrl+B`: đổi trình duyệt lấy cookie đăng nhập (`chrome`, `firefox`, `edge`, `brave` và `safari` trên macOS).
- `Ctrl+T`: đổi giao diện (`auto`, `light`, `dark`).
- `Ctrl+C`: thoát `pakuru`.

### Chế độ dòng lệnh cho script

Thêm `--best` để tải chất lượng video cao nhất, hoặc `--mp3`, `--m4a`, `--flac`, `--wav` để tách âm thanh không cần mở giao diện TUI:

```sh
pakuru --best https://youtu.be/dQw4w9WgXcQ
pakuru --flac --preset music -o ~/Music https://youtu.be/dQw4w9WgXcQ
pakuru --best --container mkv --sponsorblock --subs https://youtu.be/dQw4w9WgXcQ
pakuru --best --archive --split-chapters https://youtu.be/dQw4w9WgXcQ
pakuru --best -4 -B urls.txt
FILE=$(pakuru --best https://youtu.be/dQw4w9WgXcQ)
```

Chế độ này ghi tiến trình ra `stderr` và in đường dẫn từng file hoàn tất ra `stdout` mỗi file một dòng. Link ghép `?v=...&list=...` mặc định chỉ tải video đang xem trừ khi thêm `--playlist`, còn `--no-playlist` ép tải một video với mọi link. Các cờ `--preset <quick|music|archive>`, `--container <mp4|mkv|best>`, `--sponsorblock[=CATS]`, `--no-tags`, `--playlist-dir`, `-N`/`--output-template <title|uploader|date|PATTERN>`, `-B`/`--batch-file <FILE>`, `--archive`, `--split-chapters`, `-4`/`--force-ipv4`, `--cookies-from-browser <TRÌNH_DUYỆT>`, `--subs[=LANGS]`, `--section <START-END>` và `-o <THƯ_MỤC>` dùng chung được cho cả TUI lẫn dòng lệnh.

### Cập nhật và kiểm tra môi trường

```sh
pakuru --update
pakuru --doctor
```

`--update` kiểm tra bản `pakuru` mới hơn trên GitHub Releases, xác thực `checksums.sha256` trước khi thay thế file chạy, đồng thời cập nhật `yt-dlp` độc lập trong `~/.pakuru/bin` nếu máy chưa cài qua trình quản lý gói hệ thống. Trong TUI, `pakuru` kiểm tra ngầm mỗi ngày một lần và hiện `↑ vX.Y.Z` trên khung viền khi có bản mới, còn `yt-dlp` tự quản lý được kiểm tra mỗi 7 ngày một lần.

`--doctor` in chi tiết quyền ghi các thư mục cấu hình/lịch sử/lưu file, đường dẫn và phiên bản `yt-dlp` với `ffmpeg`, khả năng nhận diện nền terminal, cùng công cụ clipboard và hộp thoại thư mục có sẵn trên máy.

## Cơ chế hoạt động

`pakuru` tìm `yt-dlp` và `ffmpeg` trên `PATH` trước. Nếu thiếu, app tự tải bản độc lập về `~/.pakuru/bin` (với bản `ffmpeg` tĩnh từ `eugeneware/ffmpeg-static` bản `b6.1.1`). Lịch sử link (`history.json`), thiết lập giao diện/tùy chọn (`state.json`), danh sách archive tùy chọn (`archive.txt`) và mốc kiểm tra cập nhật nằm tại `~/.config/pakuru/`.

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
