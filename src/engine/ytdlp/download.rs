use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::{Result, anyhow};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use super::CancelledError;
use super::choices::{ChoiceKind, DownloadChoice};
use crate::core::options::{
    ContainerMode, CookieBrowser, FilenameTemplate, SponsorBlockMode, SubtitleMode, TimeRange,
    sanitize_folder_name,
};

const PROGRESS_PREFIX: &str = "PAKURU|";

#[derive(Debug, Clone, PartialEq)]
pub struct DownloadProgress {
    pub downloaded_bytes: f64,
    pub total_bytes: Option<f64>,
    pub speed: Option<f64>,
    pub eta: Option<f64>,
    pub part: usize,
    pub total_parts: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DownloadEvent {
    Progress(DownloadProgress),
    Processing,
}

#[derive(Clone)]
pub struct DownloadOptions<'a> {
    pub ytdlp: &'a Path,
    pub ffmpeg_location: Option<&'a Path>,
    pub url: &'a str,
    pub info_json_path: Option<&'a Path>,
    pub playlist_item: Option<usize>,
    pub choice: &'a DownloadChoice,
    pub out_dir: &'a Path,
    pub cookies_browser: Option<CookieBrowser>,
    pub subtitles: Option<&'a SubtitleMode>,
    pub section: Option<&'a TimeRange>,
    pub container: ContainerMode,
    pub sponsorblock: Option<&'a SponsorBlockMode>,
    pub embed_tags: bool,
    pub subfolder: Option<&'a str>,
    pub filename_template: Option<&'a FilenameTemplate>,
    pub force_ipv4: bool,
    pub download_archive: Option<&'a Path>,
    pub split_chapters: bool,
    pub output_name_override: Option<&'a str>,
}

pub fn resolve_out_dir(out_dir: &Path) -> Result<PathBuf> {
    if out_dir.is_absolute() {
        Ok(out_dir.to_path_buf())
    } else {
        Ok(std::env::current_dir()?.join(out_dir))
    }
}

pub fn build_download_args(opts: &DownloadOptions<'_>, output_template: &Path) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    if let Some(info_json) = opts.info_json_path {
        args.push("--load-info-json".into());
        args.push(info_json.to_string_lossy().into_owned());
    } else {
        args.push(opts.url.to_string());
    }

    args.extend(opts.choice.effective_args(opts.container));
    if let Some(item) = opts.playlist_item {
        args.push("--playlist-items".into());
        args.push(item.to_string());
    } else {
        args.push("--no-playlist".into());
    }

    if opts.force_ipv4 {
        args.push("--force-ipv4".into());
    }

    if let Some(archive_path) = opts.download_archive {
        args.push("--download-archive".into());
        args.push(archive_path.to_string_lossy().into_owned());
    }

    if opts.split_chapters {
        args.push("--split-chapters".into());
    }

    if let Some(browser) = opts.cookies_browser {
        args.push("--cookies-from-browser".into());
        args.push(browser.as_ytdlp_arg().into());
    }

    if opts.choice.kind == ChoiceKind::Video
        && let Some(langs) = opts.subtitles.and_then(SubtitleMode::ytdlp_langs)
    {
        args.extend([
            "--write-subs".into(),
            "--write-auto-subs".into(),
            "--sub-langs".into(),
            langs.into(),
            "--embed-subs".into(),
        ]);
    }

    if let Some(range) = opts.section {
        args.extend([
            "--download-sections".into(),
            range.as_ytdlp_arg(),
            "--force-keyframes-at-cuts".into(),
        ]);
    }

    if let Some(cats) = opts
        .sponsorblock
        .and_then(SponsorBlockMode::ytdlp_categories)
    {
        args.push("--sponsorblock-remove".into());
        args.push(cats.into());
    }

    if opts.embed_tags {
        args.push("--embed-metadata".into());
        if opts.choice.supports_thumbnail_embed(opts.container) {
            args.push("--embed-thumbnail".into());
        }
    }

    let progress_template = format!(
        "download:{PROGRESS_PREFIX}%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s"
    );

    args.extend([
        "--no-warnings".into(),
        "--newline".into(),
        "--no-quiet".into(),
        "--progress".into(),
        "--progress-template".into(),
        progress_template,
        "--print".into(),
        "after_move:filepath".into(),
        "--no-simulate".into(),
        "-o".into(),
        output_template.to_string_lossy().into_owned(),
    ]);

    if let Some(ffmpeg) = opts.ffmpeg_location {
        args.push("--ffmpeg-location".into());
        args.push(ffmpeg.to_string_lossy().into_owned());
    }

    args
}

/// Runs `yt-dlp` to download a video or audio track, streaming progress and cleaning up on cancel.
pub async fn download<F>(
    opts: DownloadOptions<'_>,
    mut on_event: F,
    cancel: &CancellationToken,
) -> Result<PathBuf>
where
    F: FnMut(DownloadEvent),
{
    let abs_out_dir = resolve_out_dir(opts.out_dir)?;
    let target_dir = match opts.subfolder.map(str::trim).filter(|s| !s.is_empty()) {
        Some(folder) => abs_out_dir.join(sanitize_folder_name(folder)),
        None => abs_out_dir,
    };
    tokio::fs::create_dir_all(&target_dir).await?;

    let output_template = if let Some(stem) = opts
        .output_name_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        target_dir.join(format!("{}.%(ext)s", sanitize_folder_name(stem)))
    } else {
        let tpl = opts
            .filename_template
            .cloned()
            .unwrap_or_default()
            .ytdlp_template(opts.playlist_item.is_some());
        target_dir.join(tpl)
    };
    let args = build_download_args(&opts, &output_template);

    let mut command = Command::new(opts.ytdlp);
    command
        .args(&args)
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = command.spawn()?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow!("Failed to capture yt-dlp stdout."))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| anyhow!("Failed to capture yt-dlp stderr."))?;

    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let mut reader = BufReader::new(stderr);
        let _ = reader.read_to_end(&mut buf).await;
        String::from_utf8_lossy(&buf).into_owned()
    });

    let mut reader = BufReader::new(stdout);
    let mut line_buf = Vec::new();
    let mut parser = DownloadLineParser::default();
    let mut cancelled = false;

    loop {
        line_buf.clear();
        tokio::select! {
            _ = cancel.cancelled() => {
                cancelled = true;
                break;
            }
            read_res = reader.read_until(b'\n', &mut line_buf) => {
                if read_res? == 0 {
                    break;
                }
                let raw_line = String::from_utf8_lossy(&line_buf);
                if let Some(event) = parser.feed_line(&raw_line) {
                    on_event(event);
                }
            }
        }
    }

    if cancelled {
        kill_process_tree(&mut child).await;
        stderr_task.abort();
        remove_partials(&parser.destinations).await;
        return Err(CancelledError.into());
    }

    let status = tokio::select! {
        _ = cancel.cancelled() => {
            kill_process_tree(&mut child).await;
            stderr_task.abort();
            remove_partials(&parser.destinations).await;
            return Err(CancelledError.into());
        }
        res = child.wait() => res?,
    };
    let stderr_text = stderr_task.await.unwrap_or_default();

    if status.success()
        && let Some(filepath) = parser.filepath
    {
        return Ok(filepath);
    }

    let msg = clean_ytdlp_error(&stderr_text).unwrap_or_else(|| {
        format!(
            "Download failed (yt-dlp exit code {}).",
            status.code().unwrap_or(-1)
        )
    });
    Err(anyhow!(msg))
}

#[derive(Debug, Default)]
struct DownloadLineParser {
    filepath: Option<PathBuf>,
    destinations: Vec<PathBuf>,
    part: usize,
    total_parts: usize,
    last_downloaded: f64,
}

impl DownloadLineParser {
    fn feed_line(&mut self, raw_line: &str) -> Option<DownloadEvent> {
        let line = raw_line.trim();
        if line.is_empty() {
            return None;
        }
        if self.total_parts == 0 {
            self.total_parts = 1;
        }

        if let Some(rest) = line.strip_prefix(PROGRESS_PREFIX) {
            let mut parts = rest.split('|');
            let downloaded_bytes = parse_opt_f64(parts.next()).unwrap_or(0.0);
            let total = parse_opt_f64(parts.next());
            let total_estimate = parse_opt_f64(parts.next());
            let speed = parse_opt_f64(parts.next());
            let eta = parse_opt_f64(parts.next());

            if downloaded_bytes < self.last_downloaded {
                self.part += 1;
            }
            self.last_downloaded = downloaded_bytes;

            return Some(DownloadEvent::Progress(DownloadProgress {
                downloaded_bytes,
                total_bytes: total.or(total_estimate),
                speed,
                eta,
                part: self.part,
                total_parts: self.total_parts.max(1),
            }));
        }

        if let Some((_, after)) = line.split_once("Downloading 1 format(s):") {
            let count = after.trim().split('+').filter(|s| !s.is_empty()).count();
            if count > 0 {
                self.total_parts = count;
            }
            return None;
        }

        if line.contains("[Merger]") || line.contains("[ExtractAudio]") {
            if let Some(rest) = line.strip_prefix("[Merger] Merging formats into \"")
                && let Some(target) = rest.strip_suffix('"')
            {
                self.destinations.push(PathBuf::from(target));
            } else if let Some(target) = line.strip_prefix("[ExtractAudio] Destination: ") {
                self.destinations.push(PathBuf::from(target));
            }
            return Some(DownloadEvent::Processing);
        }

        if let Some(target) = line.strip_prefix("[download] Destination: ") {
            self.destinations.push(PathBuf::from(target));
            return None;
        }

        if is_absolute_path_line(line) {
            self.filepath = Some(PathBuf::from(line));
        }
        None
    }
}

fn is_absolute_path_line(line: &str) -> bool {
    Path::new(line).is_absolute() || line.starts_with('/')
}

async fn kill_process_tree(child: &mut tokio::process::Child) {
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        let _ = Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    let _ = child.kill().await;
    let _ = child.wait().await;
}

pub async fn remove_partials(destinations: &[PathBuf]) {
    for dest in destinations {
        let base = dest.as_os_str().to_string_lossy();
        let part = PathBuf::from(format!("{base}.part"));
        let ytdl = PathBuf::from(format!("{base}.ytdl"));
        let _ = tokio::fs::remove_file(dest).await;
        let _ = tokio::fs::remove_file(part).await;
        let _ = tokio::fs::remove_file(ytdl).await;
    }
}

fn parse_opt_f64(value: Option<&str>) -> Option<f64> {
    let v = value?.trim();
    if v.is_empty() || v == "NA" || v == "None" {
        return None;
    }
    let parsed = v.parse::<f64>().ok()?;
    parsed.is_finite().then_some(parsed)
}

pub fn clean_ytdlp_error(stderr: &str) -> Option<String> {
    let last_error_line = stderr
        .lines()
        .map(str::trim)
        .rfind(|line| line.starts_with("ERROR:"))?;

    let mut msg = last_error_line.strip_prefix("ERROR:")?.trim_start();
    if msg.starts_with('[')
        && let Some(close_idx) = msg.find(']')
    {
        msg = msg[close_idx + 1..].trim_start();
    }
    (!msg.is_empty()).then(|| msg.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_download_progress_parts_processing_and_filepath() {
        let mut parser = DownloadLineParser::default();

        assert_eq!(
            parser.feed_line("[info] abc: Downloading 1 format(s): 137+140"),
            None
        );
        assert_eq!(
            parser.feed_line("[download] Destination: /tmp/video.f137.mp4"),
            None
        );
        assert_eq!(
            parser.feed_line("PAKURU|512|1024|NA|2048|2"),
            Some(DownloadEvent::Progress(DownloadProgress {
                downloaded_bytes: 512.0,
                total_bytes: Some(1024.0),
                speed: Some(2048.0),
                eta: Some(2.0),
                part: 0,
                total_parts: 2,
            }))
        );
        // Byte count resetting signals part 2 (audio)
        assert_eq!(
            parser.feed_line("PAKURU|128|NA|512|1024|NA"),
            Some(DownloadEvent::Progress(DownloadProgress {
                downloaded_bytes: 128.0,
                total_bytes: Some(512.0),
                speed: Some(1024.0),
                eta: None,
                part: 1,
                total_parts: 2,
            }))
        );
        assert_eq!(
            parser.feed_line("[Merger] Merging formats into \"/tmp/video.mp4\"\r\n"),
            Some(DownloadEvent::Processing)
        );
        assert_eq!(parser.feed_line("/tmp/video.mp4\r\n"), None);
        assert_eq!(parser.filepath, Some(PathBuf::from("/tmp/video.mp4")));
        assert_eq!(parser.destinations.len(), 2);
    }

    #[test]
    fn cleans_ytdlp_stderr_errors_without_regex() {
        let stderr = "WARNING: something\nERROR: [youtube] dQw4w9WgXcQ: Video unavailable\n";
        assert_eq!(
            clean_ytdlp_error(stderr).as_deref(),
            Some("dQw4w9WgXcQ: Video unavailable")
        );
        assert_eq!(
            clean_ytdlp_error("ERROR: Unsupported URL").as_deref(),
            Some("Unsupported URL")
        );
        assert_eq!(clean_ytdlp_error("just warnings"), None);
    }

    #[test]
    fn resolves_relative_output_directory_to_absolute_path() {
        let abs = resolve_out_dir(Path::new("downloads")).unwrap();
        assert!(abs.is_absolute());
        assert!(abs.ends_with("downloads"));
    }

    #[tokio::test]
    async fn remove_partials_cleans_up_temp_files() {
        let base = std::env::temp_dir().join(format!(
            "pakuru-partial-{}-{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        let part = PathBuf::from(format!("{}.part", base.display()));
        let ytdl = PathBuf::from(format!("{}.ytdl", base.display()));
        std::fs::write(&base, b"1").unwrap();
        std::fs::write(&part, b"2").unwrap();
        std::fs::write(&ytdl, b"3").unwrap();

        remove_partials(std::slice::from_ref(&base)).await;
        assert!(!base.exists());
        assert!(!part.exists());
        assert!(!ytdl.exists());
    }

    #[test]
    fn builds_download_args_with_cookies_subtitles_tags_container_and_section() {
        use crate::core::options::parse_time_range;
        use crate::engine::ytdlp::choices::{
            best_video_choice, mp3_audio_choice, wav_audio_choice,
        };

        let video_choice = best_video_choice();
        let audio_choice = mp3_audio_choice(None);
        let wav_choice = wav_audio_choice(None);
        let subs = SubtitleMode::ViEn;
        let sb = SponsorBlockMode::Sponsors;
        let range = parse_time_range("01:20-02:45").unwrap();
        let tpl = Path::new("/tmp/out/%(title)s.%(ext)s");

        let video_args = build_download_args(
            &DownloadOptions {
                ytdlp: Path::new("yt-dlp"),
                ffmpeg_location: None,
                url: "https://youtu.be/abc",
                info_json_path: None,
                playlist_item: None,
                choice: &video_choice,
                out_dir: Path::new("/tmp/out"),
                cookies_browser: Some(CookieBrowser::Chrome),
                subtitles: Some(&subs),
                section: Some(&range),
                container: ContainerMode::Mkv,
                sponsorblock: Some(&sb),
                embed_tags: true,
                subfolder: None,
                filename_template: None,
                force_ipv4: true,
                download_archive: Some(Path::new("/tmp/archive.txt")),
                split_chapters: true,
                output_name_override: None,
            },
            tpl,
        );
        assert!(video_args.iter().any(|a| a == "--force-ipv4"));
        assert!(
            video_args
                .windows(2)
                .any(|w| w == ["--download-archive", "/tmp/archive.txt"])
        );
        assert!(video_args.iter().any(|a| a == "--split-chapters"));
        assert!(
            video_args
                .windows(2)
                .any(|w| w == ["--cookies-from-browser", "chrome"])
        );
        assert!(video_args.windows(2).any(|w| w == ["--sub-langs", "vi,en"]));
        assert!(video_args.iter().any(|a| a == "--embed-subs"));
        assert!(
            video_args
                .windows(2)
                .any(|w| w == ["--download-sections", "*01:20-02:45"])
        );
        assert!(video_args.iter().any(|a| a == "--force-keyframes-at-cuts"));
        assert!(
            video_args
                .windows(2)
                .any(|w| w == ["--merge-output-format", "mkv"])
        );
        assert!(
            video_args
                .windows(2)
                .any(|w| w == ["--sponsorblock-remove", "sponsor"])
        );
        assert!(video_args.iter().any(|a| a == "--embed-metadata"));
        assert!(video_args.iter().any(|a| a == "--embed-thumbnail"));

        let audio_args = build_download_args(
            &DownloadOptions {
                ytdlp: Path::new("yt-dlp"),
                ffmpeg_location: None,
                url: "https://youtu.be/abc",
                info_json_path: None,
                playlist_item: None,
                choice: &audio_choice,
                out_dir: Path::new("/tmp/out"),
                cookies_browser: None,
                subtitles: Some(&subs),
                section: None,
                container: ContainerMode::Mp4,
                sponsorblock: None,
                embed_tags: true,
                subfolder: None,
                filename_template: None,
                force_ipv4: false,
                download_archive: None,
                split_chapters: false,
                output_name_override: None,
            },
            tpl,
        );
        assert!(!audio_args.iter().any(|a| a == "--embed-subs"));
        assert!(!audio_args.iter().any(|a| a == "--cookies-from-browser"));
        assert!(audio_args.iter().any(|a| a == "--embed-metadata"));
        assert!(audio_args.iter().any(|a| a == "--embed-thumbnail"));

        let wav_args = build_download_args(
            &DownloadOptions {
                ytdlp: Path::new("yt-dlp"),
                ffmpeg_location: None,
                url: "https://youtu.be/abc",
                info_json_path: None,
                playlist_item: None,
                choice: &wav_choice,
                out_dir: Path::new("/tmp/out"),
                cookies_browser: None,
                subtitles: None,
                section: None,
                container: ContainerMode::Mp4,
                sponsorblock: None,
                embed_tags: true,
                subfolder: None,
                filename_template: None,
                force_ipv4: false,
                download_archive: None,
                split_chapters: false,
                output_name_override: None,
            },
            tpl,
        );
        assert!(wav_args.iter().any(|a| a == "--embed-metadata"));
        assert!(!wav_args.iter().any(|a| a == "--embed-thumbnail"));
    }
}
