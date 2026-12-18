# Pakuru

<div align="center">
  <img src="assets/logo-dark.png" alt="pakuru" width="350">
</div>

English | [Tiếng Việt](README.vi.md)

`pakuru` is a terminal downloader built on `yt-dlp`. Give it a link from YouTube, X, Instagram, Threads, TikTok, or another supported site to preview the video, pick MP4, MP3, or WAV, and watch download speed right in your terminal.

## Install

On macOS and Linux, `install.sh` installs the latest release binary:

```sh
curl -fsSL https://raw.githubusercontent.com/nguyen-nbtk05/pakuru/main/install.sh | sh
```

On Windows, run `install.ps1` in PowerShell to install the binary and add it to your user `PATH`:

```powershell
irm https://raw.githubusercontent.com/nguyen-nbtk05/pakuru/main/install.ps1 | iex
```

Prebuilt archives for Linux, macOS, and Windows are on [GitHub Releases](https://github.com/nguyen-nbtk05/pakuru/releases). You can also build from source with Rust 1.85 or newer:

```sh
cargo install --git https://github.com/nguyen-nbtk05/pakuru
```

## Usage

### Interactive mode

Start `pakuru` with a URL to jump straight to the format picker, or run it without arguments to open the home screen:

```sh
pakuru https://youtu.be/dQw4w9WgXcQ
pakuru
pakuru -o ~/Videos
pakuru --theme light
```

On the home screen, press `Tab` to pull a link from your clipboard, or paste a full URL into an empty field to load video info immediately. Use `↑` and `↓` to step through the last 50 links you downloaded.

The picker shows video details alongside a thumbnail preview in terminals that support Sixel, Kitty, or iTerm2 graphics, and shows a text card where they are not. Choose an MP4 resolution, `MP3`, or `WAV` with `↑`/`↓`, `j`/`k`, or keys `1` to `9`, then press `Enter`. Before starting a download, you can adjust subtitles, clip range, and output folder:

- Press `s` to cycle embedded subtitles (`off`, `vi,en`, or `all`).
- Press `t` to trim a time range (`START-END`, such as `01:20-02:45`).
- Press `d`, or click the `Save to` box under the format list, to open the folder browser. Inside it, use `1` to `5` to jump to Downloads, Videos, Music, Desktop, or Home, open subfolders with `Enter`, press `s` to save into the current folder, press `n` to create one, press `e` to type a path, or press `f` for the native OS folder dialog. Unless `-o` was passed on the command line, `pakuru` remembers the folder you pick.

Playlist and multi-video links open a checklist first so you can pick what to keep. Press `Space` to toggle one item, `a` to toggle all of them, or `s` on a hybrid `?v=...&list=...` link to switch back to the single video.

While a download runs, the progress bar and live speed graph scale with your terminal window. When it finishes, press `o` to open the output folder, `p` to play a single file, or `c` to copy the saved path. `pakuru` also prints each saved path to the terminal when it exits.

You can also drive the interface with a mouse: scroll lists, click format rows or footer shortcuts, click the `Save to` box, and click the logo to return home. Other shortcuts:

- `Esc` goes back one step, or cancels an active download and removes partial `.part` files.
- `Ctrl+B` cycles browser cookies (`chrome`, `firefox`, `edge`, `brave`, and `safari` on macOS) for private or age-restricted links. Error screens also show a `Browser login` prompt when a site asks you to sign in.
- `Ctrl+T` switches between `auto`, `light`, and `dark` themes and saves your choice.
- `Ctrl+C` exits `pakuru`.

### Scriptable mode

Pass `--best` for the highest available MP4 quality, `--mp3` for MP3 audio, or `--wav` for uncompressed WAV audio to run without the TUI:

```sh
pakuru --best https://youtu.be/dQw4w9WgXcQ
pakuru --mp3 -o ~/Music https://youtu.be/dQw4w9WgXcQ
pakuru --wav -o ~/Music https://youtu.be/dQw4w9WgXcQ
pakuru --best --cookies-from-browser chrome --subs --section 01:20-02:45 https://youtu.be/dQw4w9WgXcQ
pakuru --best --playlist https://www.youtube.com/playlist?list=...
FILE=$(pakuru --best https://youtu.be/dQw4w9WgXcQ)
```

Scriptable mode writes progress to `stderr` and prints each saved path on its own line to `stdout`. Hybrid `?v=...&list=...` links download only the single video by default so a script does not pull an entire playlist by mistake; pass `--playlist` to grab all items, or `--no-playlist` to force single-video mode on any link. `--cookies-from-browser <browser>`, `--subs` (or `--subs=LANGS`), `--section <START-END>`, and `-o <DIR>` work in both interactive and scriptable runs.

### Updating

```sh
pakuru --update
```

This checks GitHub Releases for a newer `pakuru` binary, verifies `checksums.sha256` before replacing the executable, and updates the standalone `yt-dlp` binary inside `~/.pakuru/bin`. If you installed `yt-dlp` on your `PATH` through a package manager, `pakuru` uses your system copy and leaves updates to it alone.

In interactive mode, `pakuru` also checks in the background at most once a day and shows an `↑ vX.Y.Z` notice in the frame when a newer `pakuru` release is out, while checking its managed `yt-dlp` copy at most once every 7 days.

## How it works

`pakuru` looks for `yt-dlp` and `ffmpeg` on your `PATH` first. If either is missing, it downloads standalone binaries into `~/.pakuru/bin` (using static `ffmpeg` builds from `eugeneware/ffmpeg-static` release `b6.1.1`) so format merges as well as MP3 and WAV conversion work right away. Link history, theme and cookie settings, your saved output folder, and update check timestamps live in `~/.config/pakuru/`.

The interface is written in Rust with Ratatui and Crossterm. Its default `auto` theme keeps your terminal's own foreground and background colors, while `light` and `dark` paint a fixed palette across the full window.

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
