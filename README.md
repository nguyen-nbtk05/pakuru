# Pakuru

<div align="center">
  <img src="assets/logo-dark.png" alt="pakuru" width="350">
</div>

English | [Tiếng Việt](README.vi.md)

`pakuru` is a terminal downloader built on `yt-dlp`. Grab video or audio from YouTube, X, Instagram, TikTok, and 1,800+ other sites with previews, format picking (`MP4`, `MKV`, `MP3`, `M4A`, `FLAC`, `WAV`), chapters, playlists, and batch queues.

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

Prebuilt archives and finalized manifests are attached to every release on [GitHub Releases](https://github.com/nguyen-nbtk05/pakuru/releases). To build from source, you need Rust 1.85 or newer:

```sh
cargo install --git https://github.com/nguyen-nbtk05/pakuru
```

## Usage

### Interactive mode

Start `pakuru` with one or more URLs to jump straight into the picker, pass `-B urls.txt` to load a list file, or run it without arguments for the home screen:

```sh
pakuru https://youtu.be/dQw4w9WgXcQ
pakuru https://youtu.be/first https://youtu.be/second
pakuru -B urls.txt -o ~/Videos
pakuru --theme light
```

On the home screen:

- Press `Tab` to pull a link from your clipboard, or paste a full URL into an empty field to load video info right away.
- Press `Alt+Enter` (or paste multiple URLs at once) to queue links into a batch and pick one shared format. `Backspace` on an empty field pops the last link back out.
- Press `Alt+W` to toggle Clipboard Watch mode: leave `pakuru` open while browsing and every new link you copy gets queued automatically (skipping duplicates and whatever was already in your clipboard when Watch started).
- Press `Ctrl+H` (or click `History`) to search previous downloads by title, site, or URL. `↑`/`↓` on the home field still steps through recent links.

The picker shows video details alongside a thumbnail preview in terminals with Sixel, Kitty, or iTerm2 graphics, and a text card where they are not. Choose a video quality or audio format (`MP3`, `M4A`, `FLAC`, `WAV`) with `↑`/`↓`, `j`/`k`, or `1` to `9`, then press `Enter`. Options sit neatly below the panels and appear only when relevant:

- Press `f` to cycle presets (`Custom`, `Quick`, `Music`, `Archive`) and update container, subtitles, SponsorBlock, folder grouping, and naming together.
- Press `c` to switch video containers between `MP4`, `MKV`, and `BEST`.
- Press `s` to cycle embedded subtitles (`off`, `vi,en`, or `all`).
- Press `t` on a single video to trim a time range (`START-END`, such as `01:20-02:45`).
- Press `h` when a video has chapters to tick specific chapters and save them as separate files.
- Press `b` to remove SponsorBlock segments (`off`, `sponsors`, or `all`).
- Press `m` to toggle metadata and cover art embedding (`on` by default; cover art is skipped on RIFF `.wav`).
- Press `p` on a playlist or batch queue to toggle saving items into a named subfolder.
- Press `n` to cycle filename templates (`title`, `uploader`, or `date`).
- Press `d`, or click `Save to`, to browse folders (`1` to `5` jump to Downloads, Videos, Music, Desktop, or Home, `n` creates a subfolder, `e` edits a path directly, `f` opens the OS folder dialog).

Playlist links open a checklist first (`Space` to toggle, `a` to select all, `s` on a hybrid `?v=...&list=...` link to switch back to one video). Entries already found in `history.json` are marked with `✓` and automatically unchecked when newer entries exist; press `u` (`Skip done`) to clear downloaded items anytime.

Batch and playlist downloads continue past individual link failures and show a `Retry (N)` button on completion so you only re-run what failed. On single errors, `pakuru` suggests targeted recovery actions (`r` to retry over IPv4 on connection resets, `x` to retry without browser login on auth errors, `u` to update `yt-dlp` when an extractor breaks).

When a single video finishes and exceeds 10 MB or 25 MB, the done screen shows `[z] 10MB` / `[x] 25MB` buttons that run a 2-pass `ffmpeg` encode to fit chat upload limits without overwriting the original file. Press `o` to open the folder, `p` to play a file, or `c` to copy saved paths.

Other shortcuts:

- `Esc` steps back, or cancels a running download and removes partial `.part` files.
- `Ctrl+B` cycles browser cookies (`chrome`, `firefox`, `edge`, `brave`, and `safari` on macOS).
- `Ctrl+T` switches themes (`auto`, `light`, `dark`).
- `Ctrl+C` exits `pakuru`.

### Scriptable mode

Pass `--best` for the highest available video quality, or `--mp3`, `--m4a`, `--flac`, or `--wav` for audio-only extraction without opening the TUI:

```sh
pakuru --best https://youtu.be/dQw4w9WgXcQ
pakuru --flac --preset music -o ~/Music https://youtu.be/dQw4w9WgXcQ
pakuru --best --container mkv --sponsorblock --subs https://youtu.be/dQw4w9WgXcQ
pakuru --best --archive --split-chapters https://youtu.be/dQw4w9WgXcQ
pakuru --best -4 -B urls.txt
FILE=$(pakuru --best https://youtu.be/dQw4w9WgXcQ)
```

Scriptable mode writes progress to `stderr` and prints each saved path on its own line to `stdout`. Hybrid `?v=...&list=...` links download only the single video by default unless you pass `--playlist`, while `--no-playlist` forces single-video downloads for any URL. Flags including `--preset <quick|music|archive>`, `--container <mp4|mkv|best>`, `--sponsorblock[=CATS]`, `--no-tags`, `--playlist-dir`, `-N`/`--output-template <title|uploader|date|PATTERN>`, `-B`/`--batch-file <FILE>`, `--archive`, `--split-chapters`, `-4`/`--force-ipv4`, `--cookies-from-browser <BROWSER>`, `--subs[=LANGS]`, `--section <START-END>`, and `-o <DIR>` work in both TUI and scriptable runs.

### Updating and diagnostics

```sh
pakuru --update
pakuru --doctor
```

`--update` checks GitHub Releases for a newer `pakuru` binary, verifies `checksums.sha256` before replacing the executable, and updates the standalone `yt-dlp` binary in `~/.pakuru/bin` when not managed by a system package manager. In interactive mode, `pakuru` checks once a day for new releases and once every 7 days for managed `yt-dlp`, showing `↑ vX.Y.Z` in the frame when an update is out.

`--doctor` prints config/history/output path writability, resolved `yt-dlp` and `ffmpeg` paths and versions, terminal color detection, and available clipboard and folder dialog tools.

## How it works

`pakuru` looks for `yt-dlp` and `ffmpeg` on `PATH` first. If either is missing, it downloads standalone binaries into `~/.pakuru/bin` (using static `ffmpeg` builds from `eugeneware/ffmpeg-static` release `b6.1.1`). Link history (`history.json`), saved preferences (`state.json`), optional archive IDs (`archive.txt`), and update check timestamps live in `~/.config/pakuru/`.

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
