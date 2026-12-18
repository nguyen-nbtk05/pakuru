# Pakuru

<div align="center">
  <img src="assets/logo-dark.png" alt="pakuru" width="350">
</div>

English | [Tiếng Việt](README.vi.md)

`pakuru` is a terminal downloader built on `yt-dlp`. Give it a link from YouTube, X, Instagram, Threads, TikTok, or another supported site to preview the video, pick a format (MP4, MKV, MP3, M4A, FLAC, or WAV), and track download speed right in your terminal.

## Install

On macOS and Linux, `install.sh` downloads the latest release binary:

```sh
curl -fsSL https://raw.githubusercontent.com/nguyen-nbtk05/pakuru/main/install.sh | sh
```

You can also install through Homebrew:

```sh
brew tap nguyen-nbtk05/pakuru https://github.com/nguyen-nbtk05/pakuru
brew install pakuru
```

On Windows, run `install.ps1` in PowerShell to install the binary and add it to your user `PATH`, or use Scoop:

```powershell
irm https://raw.githubusercontent.com/nguyen-nbtk05/pakuru/main/install.ps1 | iex
```

```powershell
scoop bucket add pakuru https://github.com/nguyen-nbtk05/pakuru
scoop install pakuru
```
If Scoop is not installed, follow the [Scoop installation guide](https://scoop.sh/).

Prebuilt archives and finalized package manifests are also attached to each release on [GitHub Releases](https://github.com/nguyen-nbtk05/pakuru/releases). To build from source, you need Rust 1.85 or newer:

```sh
cargo install --git https://github.com/nguyen-nbtk05/pakuru
```

## Usage

### Interactive mode

Start `pakuru` with one or more URLs to open straight into the picker, pass `-B urls.txt` to load a list file, or run it without arguments for the home screen:

```sh
pakuru https://youtu.be/dQw4w9WgXcQ
pakuru https://youtu.be/first https://youtu.be/second
pakuru -B urls.txt -o ~/Videos
pakuru --theme light
```

On the home screen:

- Press `Tab` to pull a link from your clipboard, or paste a full URL into an empty field to load video info immediately.
- Press `Alt+Enter` (or paste multiple URLs at once) to queue several links into a batch and pick one shared format for all of them. `Backspace` on an empty field pops the last queued link back out.
- Press `Ctrl+H` (or click `History`) to search previous downloads by title, site, or URL, with `↑`/`↓` still available on the home field for quick recall.

The picker shows video details alongside a thumbnail preview in terminals that support Sixel, Kitty, or iTerm2 graphics, and a text card where they are not. Choose a video quality or audio format (`MP3`, `M4A`, `FLAC`, `WAV`) with `↑`/`↓`, `j`/`k`, or keys `1` to `9`, then press `Enter`. Before starting a download, several options sit below the panels (and remember your container, tag embed, folder grouping, and naming choices across runs):

- Press `c` to switch video containers between `MP4`, `MKV`, and `BEST` (useful for 2K/4K VP9 or AV1 streams).
- Press `s` to cycle embedded subtitles (`off`, `vi,en`, or `all`).
- Press `t` on a single video to trim a time range (`START-END`, such as `01:20-02:45`).
- Press `b` to remove SponsorBlock segments (`off`, `sponsors`, or `all`).
- Press `m` to toggle metadata and cover art embedding (`on` by default, with cover art skipped for RIFF `.wav`).
- Press `p` on a playlist or batch queue to toggle saving items into a named subfolder.
- Press `n` to cycle filename templates (`title`, `uploader`, or `date`).
- Press `d`, or click `Save to`, to browse folders (`1` to `5` jump to Downloads, Videos, Music, Desktop, or Home, `n` creates a subfolder, `e` edits a path directly, `f` opens the OS folder dialog).

Playlist links open a checklist first so you can choose which entries to keep (`Space` to toggle, `a` to select all, `s` on a hybrid `?v=...&list=...` link to switch back to one video).

While a download runs, the progress bar and speed graph adjust to your terminal width. When it finishes, press `o` to open the folder, `p` to play a single file, or `c` to copy saved paths. Mouse clicks work across lists, option pills, `Save to`, footer shortcuts, and the home logo:

- `Esc` steps back, or cancels a running download and cleans up `.part` files.
- `Ctrl+B` cycles browser cookies (`chrome`, `firefox`, `edge`, `brave`, and `safari` on macOS).
- `Ctrl+T` switches themes (`auto`, `light`, `dark`).
- `Ctrl+C` exits `pakuru`.

### Scriptable mode

Pass `--best` for the highest available video quality, or `--mp3`, `--m4a`, `--flac`, or `--wav` for audio-only extraction without opening the TUI:

```sh
pakuru --best https://youtu.be/dQw4w9WgXcQ
pakuru --flac -o ~/Music https://youtu.be/dQw4w9WgXcQ
pakuru --best --container mkv --sponsorblock --subs https://youtu.be/dQw4w9WgXcQ
pakuru --m4a --playlist-dir -N uploader -B urls.txt
FILE=$(pakuru --best https://youtu.be/dQw4w9WgXcQ)
```

Scriptable mode writes progress to `stderr` and prints each saved path on its own line to `stdout`. Hybrid `?v=...&list=...` links download only the single video by default unless you pass `--playlist`, while `--no-playlist` forces single-video downloads for any URL. Flags like `--container <mp4|mkv|best>`, `--sponsorblock[=CATS]`, `--no-tags`, `--playlist-dir`, `-N`/`--output-template <title|uploader|date|PATTERN>`, `-B`/`--batch-file <FILE>`, `--cookies-from-browser <BROWSER>`, `--subs[=LANGS]`, `--section <START-END>`, and `-o <DIR>` work in both TUI and scriptable runs.

### Updating and diagnostics

```sh
pakuru --update
pakuru --doctor
```

`--update` checks GitHub Releases for a newer `pakuru` binary, verifies `checksums.sha256` before replacing the executable, and updates the standalone `yt-dlp` binary in `~/.pakuru/bin` when not managed by a system package manager. In interactive mode, `pakuru` checks once a day for new releases and once every 7 days for managed `yt-dlp`, showing `↑ vX.Y.Z` in the frame when an update is out.

`--doctor` prints config/history/output path writability, resolved `yt-dlp` and `ffmpeg` paths and versions, terminal color detection, and available clipboard and folder dialog tools.

## How it works

`pakuru` looks for `yt-dlp` and `ffmpeg` on `PATH` first. If either is missing, it downloads standalone binaries into `~/.pakuru/bin` (using static `ffmpeg` builds from `eugeneware/ffmpeg-static` release `b6.1.1`). Link history (`history.json`), theme and download preferences (`state.json`), and update check timestamps live in `~/.config/pakuru/`.

The interface uses Ratatui and Crossterm in Rust. Its default `auto` theme inspects terminal background brightness (`OSC 11` / `COLORFGBG`) so it matches light or dark terminals automatically, while `light` and `dark` force a full palette across the screen.

## Building from source

```sh
cargo test --all-targets
cargo build --release
./target/release/pakuru <url>
```

## Fair use

Only download content you have permission to keep, and respect the terms of the sites you use and the people who created the work.

## Credits and license

Inspired by [yoinks](https://github.com/pablostanley/yoinks) by Pablo Stanley. Licensed under [MIT](LICENSE).
