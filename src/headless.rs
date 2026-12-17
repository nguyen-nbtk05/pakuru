use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;

use anyhow::{Result, anyhow};
use tokio_util::sync::CancellationToken;

use crate::cli::Cli;
use crate::core::format::{format_bytes, format_eta, format_speed, truncate};
use crate::core::history::add_to_history;
use crate::core::options::{CookieBrowser, SubtitleMode, TimeRange, parse_time_range};
use crate::core::platforms::{is_hybrid_video_playlist_url, is_probably_url};
use crate::engine::ffmpeg::ensure_ffmpeg;
use crate::engine::ytdlp::{
    DownloadChoice, DownloadEvent, DownloadOptions, DownloadProgress, ProbeMode, ProbeOutput,
    TempInfoJson, best_video_choice, download, ensure_ytdlp, is_cancelled, mp3_audio_choice, probe,
    wav_audio_choice,
};

/// Executes scriptable non-TUI mode (`--best`, `--mp3`, or `--wav`).
/// Status/progress go to `stderr`; completed filepaths go to `stdout` (one per line).
pub async fn run(
    cli: &Cli,
    saved_cookies: Option<CookieBrowser>,
    default_dir: PathBuf,
) -> Result<()> {
    let raw_url = cli
        .url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("a URL is required when using --best, --mp3, or --wav."))?;

    if !is_probably_url(raw_url) {
        return Err(anyhow!("that doesn't look like a link: {raw_url}"));
    }

    let cookies_browser = cli.cookies_from_browser.or(saved_cookies);
    let subtitles = SubtitleMode::from_cli_arg(cli.subs.as_deref());
    let subtitles = (subtitles != SubtitleMode::Off).then_some(subtitles);
    let section = cli
        .section
        .as_deref()
        .map(parse_time_range)
        .transpose()
        .map_err(|msg| anyhow!("invalid --section: {msg}"))?;

    let out_dir = cli.output.clone().unwrap_or(default_dir);
    let choice = if cli.mp3 {
        mp3_audio_choice(None)
    } else if cli.wav {
        wav_audio_choice(None)
    } else {
        best_video_choice()
    };

    let cancel = CancellationToken::new();
    let cancel_signal = cancel.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            cancel_signal.cancel();
        }
    });

    let ytdlp = ensure_ytdlp(|msg| eprintln!("pakuru: {msg}"), &cancel).await?;

    let probe_mode = resolve_headless_probe_mode(cli, raw_url);
    eprintln!("pakuru: probing {raw_url}…");
    let probed = probe(ytdlp.path(), raw_url, probe_mode, cookies_browser, &cancel).await?;

    let ffmpeg = ensure_ffmpeg(|msg| eprintln!("pakuru: {msg}"), &cancel).await?;
    let is_tty_err = io::stderr().is_terminal();

    match probed {
        ProbeOutput::Single { info, info_json } => {
            let label = if info.title.is_empty() {
                choice.label.clone()
            } else {
                format!("{} · {}", truncate(&info.title, 48), choice.label)
            };
            let filepath = download_one(
                HeadlessDownloadTarget {
                    ytdlp: ytdlp.path(),
                    ffmpeg: ffmpeg.as_deref(),
                    url: raw_url,
                    info_json: info_json.as_ref(),
                    playlist_item: None,
                    choice: &choice,
                    out_dir: &out_dir,
                    label: &label,
                    cookies_browser,
                    subtitles: subtitles.as_ref(),
                    section: section.as_ref(),
                    is_tty_err,
                },
                &cancel,
            )
            .await?;

            add_to_history(raw_url);
            println!("{}", filepath.display());
        }
        ProbeOutput::Playlist(playlist) => {
            let total = playlist.entries.len();
            eprintln!("pakuru: playlist \"{}\" ({total} videos)", playlist.title);
            let mut saved = Vec::with_capacity(total);
            for (idx, entry) in playlist.entries.iter().enumerate() {
                let prefix = format!("[{}/{}] {}", idx + 1, total, truncate(&entry.title, 42));
                let filepath = download_one(
                    HeadlessDownloadTarget {
                        ytdlp: ytdlp.path(),
                        ffmpeg: ffmpeg.as_deref(),
                        url: &entry.target_url,
                        info_json: None,
                        playlist_item: entry.playlist_item,
                        choice: &choice,
                        out_dir: &out_dir,
                        label: &prefix,
                        cookies_browser,
                        subtitles: subtitles.as_ref(),
                        section: section.as_ref(),
                        is_tty_err,
                    },
                    &cancel,
                )
                .await?;
                println!("{}", filepath.display());
                saved.push(filepath);
            }
            add_to_history(raw_url);
        }
    }

    Ok(())
}

pub fn resolve_headless_probe_mode(cli: &Cli, raw_url: &str) -> ProbeMode {
    if cli.no_playlist {
        ProbeMode::Single
    } else if cli.playlist {
        ProbeMode::Auto
    } else if is_hybrid_video_playlist_url(raw_url) {
        // Guard scripts from unexpectedly downloading entire mixes on ?v=...&list=... links.
        ProbeMode::Single
    } else {
        ProbeMode::Auto
    }
}

struct HeadlessDownloadTarget<'a> {
    ytdlp: &'a std::path::Path,
    ffmpeg: Option<&'a std::path::Path>,
    url: &'a str,
    info_json: Option<&'a TempInfoJson>,
    playlist_item: Option<usize>,
    choice: &'a DownloadChoice,
    out_dir: &'a std::path::Path,
    label: &'a str,
    cookies_browser: Option<CookieBrowser>,
    subtitles: Option<&'a SubtitleMode>,
    section: Option<&'a TimeRange>,
    is_tty_err: bool,
}

async fn download_one(
    target: HeadlessDownloadTarget<'_>,
    cancel: &CancellationToken,
) -> Result<PathBuf> {
    let is_tty_err = target.is_tty_err;
    eprintln!("pakuru: downloading {}", target.label);

    let mut progress_printer = |event: DownloadEvent| {
        if !is_tty_err {
            return;
        }
        match event {
            DownloadEvent::Progress(p) => {
                let line = format_headless_progress(&p);
                let mut err = io::stderr().lock();
                let _ = write!(err, "\r\x1b[2K{line}");
                let _ = err.flush();
            }
            DownloadEvent::Processing => {
                let mut err = io::stderr().lock();
                let _ = write!(err, "\r\x1b[2K  processing…");
                let _ = err.flush();
            }
        }
    };

    let attempt = download(
        DownloadOptions {
            ytdlp: target.ytdlp,
            ffmpeg_location: target.ffmpeg,
            url: target.url,
            info_json_path: target.info_json.map(TempInfoJson::path),
            playlist_item: target.playlist_item,
            choice: target.choice,
            out_dir: target.out_dir,
            cookies_browser: target.cookies_browser,
            subtitles: target.subtitles,
            section: target.section,
        },
        &mut progress_printer,
        cancel,
    )
    .await;

    let filepath = match attempt {
        Ok(path) => path,
        Err(err) if is_cancelled(&err) => {
            if is_tty_err {
                eprintln!();
            }
            return Err(err);
        }
        Err(_) if target.info_json.is_some() => {
            if is_tty_err {
                eprintln!("\r\x1b[2K  link expired — grabbing a fresh one…");
            }
            download(
                DownloadOptions {
                    ytdlp: target.ytdlp,
                    ffmpeg_location: target.ffmpeg,
                    url: target.url,
                    info_json_path: None,
                    playlist_item: target.playlist_item,
                    choice: target.choice,
                    out_dir: target.out_dir,
                    cookies_browser: target.cookies_browser,
                    subtitles: target.subtitles,
                    section: target.section,
                },
                &mut progress_printer,
                cancel,
            )
            .await?
        }
        Err(err) => {
            if is_tty_err {
                eprintln!();
            }
            return Err(err);
        }
    };

    if is_tty_err {
        eprintln!("\r\x1b[2K  saved {}", filepath.display());
    } else {
        eprintln!("pakuru: saved {}", filepath.display());
    }
    Ok(filepath)
}

fn format_headless_progress(p: &DownloadProgress) -> String {
    let part = if p.total_parts > 1 {
        format!("part {}/{} ", p.part + 1, p.total_parts)
    } else {
        String::new()
    };
    let speed = p.speed.map(format_speed).unwrap_or_default();
    if let Some(total) = p.total_bytes.filter(|&t| t > 0.0) {
        let pct = ((p.downloaded_bytes / total) * 100.0).clamp(0.0, 100.0);
        let eta = p
            .eta
            .map(format_eta)
            .filter(|s| !s.is_empty())
            .map(|e| format!("{e} left"))
            .unwrap_or_default();
        format!("  {part}{pct:>5.1}%  {speed:>10}  {eta}")
    } else {
        let bytes = format_bytes(p.downloaded_bytes);
        format!("  {part}{bytes:>8}  {speed}")
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    #[test]
    fn resolves_headless_probe_mode_safely_for_hybrid_links() {
        let default_cli =
            Cli::try_parse_from(["pakuru", "--best", "https://youtu.be/abc?list=PL1"]).unwrap();
        assert_eq!(
            resolve_headless_probe_mode(&default_cli, "https://youtu.be/abc?list=PL1"),
            ProbeMode::Single
        );

        let playlist_cli = Cli::try_parse_from([
            "pakuru",
            "--best",
            "--playlist",
            "https://youtu.be/abc?list=PL1",
        ])
        .unwrap();
        assert_eq!(
            resolve_headless_probe_mode(&playlist_cli, "https://youtu.be/abc?list=PL1"),
            ProbeMode::Auto
        );

        let pure_playlist = Cli::try_parse_from([
            "pakuru",
            "--best",
            "https://www.youtube.com/playlist?list=PL1",
        ])
        .unwrap();
        assert_eq!(
            resolve_headless_probe_mode(
                &pure_playlist,
                "https://www.youtube.com/playlist?list=PL1"
            ),
            ProbeMode::Auto
        );

        let no_playlist_cli = Cli::try_parse_from([
            "pakuru",
            "--best",
            "--no-playlist",
            "https://www.youtube.com/playlist?list=PL1",
        ])
        .unwrap();
        assert_eq!(
            resolve_headless_probe_mode(
                &no_playlist_cli,
                "https://www.youtube.com/playlist?list=PL1"
            ),
            ProbeMode::Single
        );
    }
}
