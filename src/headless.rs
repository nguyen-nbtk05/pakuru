use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;

use anyhow::{Result, anyhow};
use tokio_util::sync::CancellationToken;

use crate::cli::{Cli, ResolvedLaunchPrefs};
use crate::core::format::{format_bytes, format_eta, format_speed, truncate};
use crate::core::history::{PersistedState, add_history_entry, archive_file_path};
use crate::core::options::{SponsorBlockMode, SubtitleMode, TimeRange, parse_time_range};
use crate::core::platforms::{detect_platform, is_hybrid_video_playlist_url, is_probably_url};
use crate::engine::ffmpeg::ensure_ffmpeg;
use crate::engine::ytdlp::{
    DownloadChoice, DownloadEvent, DownloadOptions, DownloadProgress, ProbeMode, ProbeOutput,
    TempInfoJson, best_video_choice, download, ensure_ytdlp, flac_audio_choice, is_cancelled,
    m4a_audio_choice, mp3_audio_choice, probe, wav_audio_choice,
};

/// Executes scriptable non-TUI mode (`--best`, `--mp3`, `--m4a`, `--flac`, or `--wav`).
/// Status/progress go to `stderr`; completed filepaths go to `stdout` (one per line).
pub async fn run(cli: &Cli, persisted: &PersistedState, default_dir: PathBuf) -> Result<()> {
    let urls = cli.collect_urls()?;
    if urls.is_empty() {
        return Err(anyhow!(
            "a URL or --batch-file is required when using --best, --mp3, --m4a, --flac, or --wav."
        ));
    }
    for raw_url in &urls {
        if !is_probably_url(raw_url) {
            return Err(anyhow!("that doesn't look like a link: {raw_url}"));
        }
    }

    let prefs = cli.resolve_prefs(persisted, default_dir);
    let subtitles = (prefs.subs != SubtitleMode::Off).then_some(prefs.subs.clone());
    let sponsorblock =
        (prefs.sponsorblock != SponsorBlockMode::Off).then_some(prefs.sponsorblock.clone());
    let section = cli
        .section
        .as_deref()
        .map(parse_time_range)
        .transpose()
        .map_err(|msg| anyhow!("invalid --section: {msg}"))?;

    let choice = resolve_headless_choice(cli);
    let batch_subfolder = cli
        .batch_file
        .as_deref()
        .and_then(|p| p.file_stem())
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Batch")
        .to_string();

    let cancel = CancellationToken::new();
    let cancel_signal = cancel.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            cancel_signal.cancel();
        }
    });

    let ytdlp = ensure_ytdlp(|msg| eprintln!("pakuru: {msg}"), &cancel).await?;
    let ffmpeg = ensure_ffmpeg(|msg| eprintln!("pakuru: {msg}"), &cancel).await?;
    let archive_path = prefs.use_archive.then(archive_file_path).flatten();
    let is_tty_err = io::stderr().is_terminal();
    let total_urls = urls.len();

    for (url_idx, raw_url) in urls.iter().enumerate() {
        let url_prefix = if total_urls > 1 {
            format!("[{}/{total_urls}] ", url_idx + 1)
        } else {
            String::new()
        };
        let probe_mode = resolve_headless_probe_mode(cli, raw_url);
        eprintln!("pakuru: {url_prefix}probing {raw_url}…");
        let probed = probe(
            ytdlp.path(),
            raw_url,
            probe_mode,
            prefs.cookies,
            prefs.force_ipv4,
            &cancel,
        )
        .await?;
        let platform_label = detect_platform(raw_url).label.into_owned();

        match probed {
            ProbeOutput::Single { info, info_json } => {
                let primary = choice.display_primary(prefs.container);
                let label = if info.title.is_empty() {
                    format!("{url_prefix}{primary}")
                } else {
                    format!("{url_prefix}{} · {primary}", truncate(&info.title, 48))
                };
                let subfolder = (prefs.playlist_subfolder && total_urls > 1)
                    .then_some(batch_subfolder.as_str());
                let filepath = download_one(
                    HeadlessDownloadTarget {
                        ytdlp: ytdlp.path(),
                        ffmpeg: ffmpeg.as_deref(),
                        url: raw_url,
                        info_json: info_json.as_ref(),
                        playlist_item: None,
                        choice: &choice,
                        prefs: &prefs,
                        label: &label,
                        subtitles: subtitles.as_ref(),
                        sponsorblock: sponsorblock.as_ref(),
                        section: section.as_ref(),
                        subfolder,
                        archive_path: archive_path.as_deref(),
                        is_tty_err,
                    },
                    &cancel,
                )
                .await?;

                let title_opt = (!info.title.trim().is_empty()).then_some(info.title.as_str());
                add_history_entry(raw_url, title_opt, Some(&platform_label));
                println!("{}", filepath.display());
            }
            ProbeOutput::Playlist(playlist) => {
                let total = playlist.entries.len();
                eprintln!(
                    "pakuru: {url_prefix}playlist \"{}\" ({total} videos)",
                    playlist.title
                );
                let subfolder = prefs
                    .playlist_subfolder
                    .then_some(playlist.title.as_str())
                    .filter(|s| !s.trim().is_empty());
                for (idx, entry) in playlist.entries.iter().enumerate() {
                    let prefix = format!(
                        "{url_prefix}[{}/{}] {}",
                        idx + 1,
                        total,
                        truncate(&entry.title, 42)
                    );
                    let filepath = download_one(
                        HeadlessDownloadTarget {
                            ytdlp: ytdlp.path(),
                            ffmpeg: ffmpeg.as_deref(),
                            url: &entry.target_url,
                            info_json: None,
                            playlist_item: entry.playlist_item,
                            choice: &choice,
                            prefs: &prefs,
                            label: &prefix,
                            subtitles: subtitles.as_ref(),
                            sponsorblock: sponsorblock.as_ref(),
                            section: section.as_ref(),
                            subfolder,
                            archive_path: archive_path.as_deref(),
                            is_tty_err,
                        },
                        &cancel,
                    )
                    .await?;
                    println!("{}", filepath.display());
                }
                let title_opt =
                    (!playlist.title.trim().is_empty()).then_some(playlist.title.as_str());
                add_history_entry(raw_url, title_opt, Some(&platform_label));
            }
        }
    }

    Ok(())
}

pub fn resolve_headless_choice(cli: &Cli) -> DownloadChoice {
    if cli.mp3 {
        mp3_audio_choice(None)
    } else if cli.m4a {
        m4a_audio_choice(None)
    } else if cli.flac {
        flac_audio_choice(None)
    } else if cli.wav {
        wav_audio_choice(None)
    } else {
        best_video_choice()
    }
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
    prefs: &'a ResolvedLaunchPrefs,
    label: &'a str,
    subtitles: Option<&'a SubtitleMode>,
    sponsorblock: Option<&'a SponsorBlockMode>,
    section: Option<&'a TimeRange>,
    subfolder: Option<&'a str>,
    archive_path: Option<&'a std::path::Path>,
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

    let first_opts = DownloadOptions {
        ytdlp: target.ytdlp,
        ffmpeg_location: target.ffmpeg,
        url: target.url,
        info_json_path: target.info_json.map(TempInfoJson::path),
        playlist_item: target.playlist_item,
        choice: target.choice,
        out_dir: &target.prefs.out_dir,
        cookies_browser: target.prefs.cookies,
        subtitles: target.subtitles,
        section: target.section,
        container: target.prefs.container,
        sponsorblock: target.sponsorblock,
        embed_tags: target.prefs.embed_tags,
        subfolder: target.subfolder,
        filename_template: Some(&target.prefs.filename_template),
        force_ipv4: target.prefs.force_ipv4,
        download_archive: target.archive_path,
        split_chapters: target.prefs.split_chapters,
        output_name_override: None,
    };

    let attempt = download(first_opts.clone(), &mut progress_printer, cancel).await;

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
            let retry_opts = DownloadOptions {
                info_json_path: None,
                ..first_opts
            };
            download(retry_opts, &mut progress_printer, cancel).await?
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

    #[test]
    fn resolves_headless_choices_for_audio_formats() {
        let m4a = Cli::try_parse_from(["pakuru", "--m4a", "https://example.com"]).unwrap();
        assert_eq!(resolve_headless_choice(&m4a).primary, "Audio only · M4A");

        let flac = Cli::try_parse_from(["pakuru", "--flac", "https://example.com"]).unwrap();
        assert_eq!(resolve_headless_choice(&flac).primary, "Audio only · FLAC");
    }
}
