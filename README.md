# Pakuru

<div align="center">
  <img src="assets/logo-dark.png" alt="pakuru" width="350">
</div>

English | [Tiếng Việt](README.vi.md)

`pakuru` is a terminal video downloader built on `yt-dlp`. Paste a link from YouTube, X, Instagram, Threads, TikTok, or other sites supported by `yt-dlp`, pick a video resolution or MP3 audio, and save the file to `~/Downloads`.

## Install

On macOS and Linux, you can install the latest release binary with `install.sh`:

```sh
curl -fsSL https://raw.githubusercontent.com/nguyen-nbtk05/pakuru/main/install.sh | sh
```

You can also download prebuilt binaries for Linux, macOS, and Windows from [GitHub Releases](https://github.com/nguyen-nbtk05/pakuru/releases), or build from source with Rust 1.85 or newer:

```sh
cargo install --git https://github.com/nguyen-nbtk05/pakuru
```

## Usage

### Interactive mode

Run `pakuru` with a URL to jump to the format picker, or run it without arguments to open the input prompt:

```sh
pakuru https://youtu.be/dQw4w9WgXcQ
pakuru
pakuru -o ~/Videos
pakuru --theme light
```

When the input box opens without a URL, pressing `Tab` pastes a link from your clipboard. Pasting a full link into an empty box starts loading video info immediately, and `↑`/`↓` steps through the last 50 links you downloaded.

In the format picker, select a quality with `↑`/`↓`, `j`/`k`, or keys `1` to `9`, then press `Enter`. You can also press `s` to cycle embedded subtitles (`off`, `vi,en`, or `all`) and `t` to trim a clip (`START-END`, such as `01:20-02:45`). Links to playlists or multi-video posts open a selection list first, where `Space` toggles one item, `a` toggles all items, and `s` switches a hybrid `?v=...&list=...` link to the single video.

`pakuru` supports mouse clicks, hover highlights, and scroll-wheel navigation across lists, buttons, and footer shortcuts (clicking the logo returns to the home screen). Keyboard shortcuts:

- `Esc` goes back or cancels a running download and deletes partial `.part` files.
- `Ctrl+B` cycles browser login (`chrome`, `firefox`, `edge`, `brave`, and `safari` on macOS) for private, age-restricted, or sign-in-protected links; error screens also surface a `Browser login` prompt when a site asks you to sign in.
- `Ctrl+T` switches between `auto`, `light`, and `dark` themes and saves your choice.
- `Ctrl+C` exits the app.
- After a download finishes, press `o` to open the output folder, `p` to play a single file, or `c` to copy the saved path. `pakuru` also prints the saved paths to the terminal on exit.

### Scriptable mode

Pass `--best` for the highest available MP4 quality or `--mp3` for audio extraction without opening the full-screen interface:

```sh
pakuru --best https://youtu.be/dQw4w9WgXcQ
pakuru --mp3 -o ~/Music https://youtu.be/dQw4w9WgXcQ
pakuru --best --cookies-from-browser chrome --subs --section 01:20-02:45 https://youtu.be/dQw4w9WgXcQ
pakuru --best --playlist https://www.youtube.com/playlist?list=...
FILE=$(pakuru --best https://youtu.be/dQw4w9WgXcQ)
```

Scriptable mode writes progress to `stderr` and prints each saved file path on its own line to `stdout`. Hybrid `?v=...&list=...` links download only the single video by default so scripts do not pull an entire playlist by accident; pass `--playlist` to download all videos, or `--no-playlist` to force single-video mode on any link. The `--cookies-from-browser <browser>`, `--subs` (or `--subs=LANGS`), and `--section <START-END>` options work in both interactive and scriptable mode.

### Updating

```sh
pakuru --update
```

This command checks GitHub Releases for a newer `pakuru` binary (verifying `checksums.sha256` before replacing the executable) and updates the standalone `yt-dlp` binary managed inside `~/.pakuru/bin`. If you installed `yt-dlp` on your `PATH` through a system package manager, `pakuru` uses your system copy and leaves its updates to you. In interactive mode, `pakuru` checks once a day in the background for new `pakuru` releases and displays a subtle `↑ vX.Y.Z` notice in the TUI when an update is available, while checking its managed `yt-dlp` at most once every 7 days.

## How it works

`pakuru` checks your `PATH` for `yt-dlp` and `ffmpeg` first. If either tool is missing, it downloads the standalone binary into `~/.pakuru/bin` (using static `ffmpeg` builds from `eugeneware/ffmpeg-static` release `b6.1.1`) so high-resolution merges and MP3 extraction work out of the box. Link history, saved theme and browser-login preferences, and update timestamps live in `~/.config/pakuru/`.

Built in Rust with Ratatui and Crossterm, the terminal interface defaults to the `auto` theme, which keeps your terminal's foreground and background colors, while `light` and `dark` paint a fixed palette across the window.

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
