use std::path::Path;
use std::process::Stdio;

use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use super::download::clean_ytdlp_error;
use super::{CancelledError, TempInfoJson};
use crate::core::options::{CookieBrowser, TimeRange, format_timestamp};
use crate::core::platforms::is_probably_url;

/// A single chapter marker reported by `yt-dlp -J`.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct VideoChapter {
    pub title: String,
    pub start_time: f64,
    pub end_time: f64,
}

impl VideoChapter {
    pub fn display_range(&self) -> String {
        let start = self.start_time.max(0.0).floor() as u64;
        let end = self.end_time.max(start as f64 + 1.0).ceil() as u64;
        format!("{}-{}", format_timestamp(start), format_timestamp(end))
    }

    pub fn to_time_range(&self) -> TimeRange {
        let start = self.start_time.max(0.0).floor() as u64;
        let end = self.end_time.max(start as f64 + 1.0).ceil() as u64;
        TimeRange::from_seconds(start, end)
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct VideoInfo {
    #[serde(default)]
    pub title: String,
    pub uploader: Option<String>,
    pub duration: Option<f64>,
    pub webpage_url: Option<String>,
    pub extractor_key: Option<String>,
    #[serde(default)]
    pub thumbnail: Option<String>,
    #[serde(default)]
    pub view_count: Option<u64>,
    #[serde(default)]
    pub upload_date: Option<String>,
    pub formats: Option<Vec<RawFormat>>,
    #[serde(default)]
    pub chapters: Vec<VideoChapter>,
}

#[derive(Debug, Clone, Deserialize)]
struct RawThumbnail {
    url: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RawFormat {
    pub format_id: String,
    pub ext: Option<String>,
    pub vcodec: Option<String>,
    pub acodec: Option<String>,
    pub height: Option<u32>,
    pub width: Option<u32>,
    pub abr: Option<f64>,
    pub tbr: Option<f64>,
    pub filesize: Option<f64>,
    pub filesize_approx: Option<f64>,
    #[serde(default)]
    pub fps: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlaylistEntry {
    pub index: usize,
    pub title: String,
    pub duration: Option<f64>,
    pub uploader: Option<String>,
    pub target_url: String,
    pub playlist_item: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlaylistInfo {
    pub title: String,
    pub uploader: Option<String>,
    pub webpage_url: String,
    pub entries: Vec<PlaylistEntry>,
}

#[derive(Debug)]
pub enum ProbeOutput {
    Single {
        info: VideoInfo,
        info_json: Option<TempInfoJson>,
    },
    Playlist(PlaylistInfo),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeMode {
    Auto,
    Single,
}

#[derive(Debug, Deserialize)]
struct RawChapter {
    title: Option<String>,
    start_time: Option<f64>,
    end_time: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct RawProbePayload {
    #[serde(rename = "_type")]
    kind: Option<String>,
    title: Option<String>,
    uploader: Option<String>,
    channel: Option<String>,
    webpage_url: Option<String>,
    extractor_key: Option<String>,
    duration: Option<f64>,
    thumbnail: Option<String>,
    thumbnails: Option<Vec<RawThumbnail>>,
    view_count: Option<u64>,
    upload_date: Option<String>,
    formats: Option<Vec<RawFormat>>,
    chapters: Option<Vec<RawChapter>>,
    #[serde(default)]
    entries: Vec<Option<RawPlaylistEntry>>,
}

#[derive(Debug, Deserialize)]
struct RawPlaylistEntry {
    id: Option<String>,
    title: Option<String>,
    url: Option<String>,
    webpage_url: Option<String>,
    ie_key: Option<String>,
    extractor_key: Option<String>,
    uploader: Option<String>,
    channel: Option<String>,
    duration: Option<f64>,
    thumbnail: Option<String>,
    thumbnails: Option<Vec<RawThumbnail>>,
    view_count: Option<u64>,
    upload_date: Option<String>,
    formats: Option<Vec<RawFormat>>,
}

#[derive(Debug)]
enum ParsedProbe {
    Single(VideoInfo),
    FlatSingle(String),
    Playlist(PlaylistInfo),
}

/// Probes a URL with `yt-dlp`, returning either single video metadata or a playlist.
pub async fn probe(
    ytdlp: &Path,
    url: &str,
    mode: ProbeMode,
    cookies_browser: Option<CookieBrowser>,
    force_ipv4: bool,
    cancel: &CancellationToken,
) -> Result<ProbeOutput> {
    let mut args = vec!["-J", "--no-warnings"];
    match mode {
        ProbeMode::Auto => args.push("--flat-playlist"),
        ProbeMode::Single => args.push("--no-playlist"),
    }
    if force_ipv4 {
        args.push("--force-ipv4");
    }
    append_cookie_args(&mut args, cookies_browser);
    args.push(url);

    let stdout = run_ytdlp_json(ytdlp, &args, cancel).await?;
    match parse_probe_payload(&stdout, url)? {
        ParsedProbe::Single(info) => {
            let info_json = if info.formats.as_ref().is_some_and(|f| !f.is_empty()) {
                Some(TempInfoJson::write_new(&stdout)?)
            } else {
                None
            };
            Ok(ProbeOutput::Single { info, info_json })
        }
        ParsedProbe::FlatSingle(entry_url) => {
            let mut single_args = vec!["-J", "--no-playlist", "--no-warnings"];
            if force_ipv4 {
                single_args.push("--force-ipv4");
            }
            append_cookie_args(&mut single_args, cookies_browser);
            single_args.push(&entry_url);
            let single_stdout = run_ytdlp_json(ytdlp, &single_args, cancel).await?;
            let info = parse_single_video_info(&single_stdout)?;
            let info_json = Some(TempInfoJson::write_new(&single_stdout)?);
            Ok(ProbeOutput::Single { info, info_json })
        }
        ParsedProbe::Playlist(playlist) => Ok(ProbeOutput::Playlist(playlist)),
    }
}

fn normalize_chapters(raw: Option<Vec<RawChapter>>) -> Vec<VideoChapter> {
    let Some(items) = raw else {
        return Vec::new();
    };
    items
        .into_iter()
        .enumerate()
        .filter_map(|(idx, ch)| {
            let start = ch.start_time?;
            let end = ch.end_time?;
            if !start.is_finite() || !end.is_finite() || start < 0.0 || end <= start {
                return None;
            }
            let title = ch
                .title
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| format!("Chapter {}", idx + 1));
            Some(VideoChapter {
                title,
                start_time: start,
                end_time: end,
            })
        })
        .collect()
}

fn append_cookie_args(args: &mut Vec<&str>, cookies_browser: Option<CookieBrowser>) {
    if let Some(browser) = cookies_browser {
        args.push("--cookies-from-browser");
        args.push(browser.as_ytdlp_arg());
    }
}

async fn run_ytdlp_json(ytdlp: &Path, args: &[&str], cancel: &CancellationToken) -> Result<String> {
    let mut command = Command::new(ytdlp);
    command
        .args(args)
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let child = command.spawn()?;
    let output = tokio::select! {
        _ = cancel.cancelled() => return Err(CancelledError.into()),
        res = child.wait_with_output() => res?,
    };

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let msg = clean_ytdlp_error(&stderr).unwrap_or_else(|| {
            format!(
                "yt-dlp exited with code {}",
                output.status.code().unwrap_or(-1)
            )
        });
        return Err(anyhow!(msg));
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn parse_single_video_info(raw_json: &str) -> Result<VideoInfo> {
    let payload: RawProbePayload = serde_json::from_str(raw_json)
        .map_err(|_| anyhow!("Could not parse video info from yt-dlp."))?;
    let thumbnail = pick_best_thumbnail(payload.thumbnail, payload.thumbnails.as_deref());
    let chapters = normalize_chapters(payload.chapters);
    Ok(VideoInfo {
        title: payload.title.unwrap_or_default(),
        uploader: payload.uploader.or(payload.channel),
        duration: payload.duration,
        webpage_url: payload.webpage_url,
        extractor_key: payload.extractor_key,
        thumbnail,
        view_count: payload.view_count,
        upload_date: payload.upload_date,
        formats: payload.formats,
        chapters,
    })
}

fn parse_probe_payload(raw_json: &str, original_url: &str) -> Result<ParsedProbe> {
    let payload: RawProbePayload = serde_json::from_str(raw_json)
        .map_err(|_| anyhow!("Could not parse video info from yt-dlp."))?;

    if payload.kind.as_deref() != Some("playlist") {
        let thumbnail = pick_best_thumbnail(payload.thumbnail, payload.thumbnails.as_deref());
        let chapters = normalize_chapters(payload.chapters);
        return Ok(ParsedProbe::Single(VideoInfo {
            title: payload.title.unwrap_or_default(),
            uploader: payload.uploader.or(payload.channel),
            duration: payload.duration,
            webpage_url: payload.webpage_url,
            extractor_key: payload.extractor_key,
            thumbnail,
            view_count: payload.view_count,
            upload_date: payload.upload_date,
            formats: payload.formats,
            chapters,
        }));
    }

    let parent_url = payload
        .webpage_url
        .clone()
        .unwrap_or_else(|| original_url.to_string());
    let parent_uploader = payload.uploader.or(payload.channel);
    let mut valid_entries: Vec<(usize, RawPlaylistEntry)> = Vec::new();

    for (idx, maybe_entry) in payload.entries.into_iter().enumerate() {
        let Some(entry) = maybe_entry else {
            continue;
        };
        let has_media_ref = entry.url.is_some()
            || entry.webpage_url.is_some()
            || entry.id.is_some()
            || entry.formats.as_ref().is_some_and(|f| !f.is_empty());
        if has_media_ref {
            valid_entries.push((idx + 1, entry));
        }
    }

    if valid_entries.is_empty() {
        return Err(anyhow!("Playlist contains no downloadable videos."));
    }

    if valid_entries.len() == 1 {
        let (_, entry) = valid_entries.into_iter().next().unwrap();
        if entry.formats.as_ref().is_some_and(|f| !f.is_empty()) {
            let thumbnail = pick_best_thumbnail(
                entry.thumbnail.or(payload.thumbnail),
                entry
                    .thumbnails
                    .as_deref()
                    .or(payload.thumbnails.as_deref()),
            );
            return Ok(ParsedProbe::Single(VideoInfo {
                title: entry.title.or(payload.title).unwrap_or_default(),
                uploader: entry.uploader.or(entry.channel).or(parent_uploader),
                duration: entry.duration.or(payload.duration),
                webpage_url: entry.webpage_url.or(Some(parent_url)),
                extractor_key: entry.extractor_key.or(payload.extractor_key),
                thumbnail,
                view_count: entry.view_count.or(payload.view_count),
                upload_date: entry.upload_date.or(payload.upload_date),
                formats: entry.formats,
                chapters: Vec::new(),
            }));
        }
        let resolved = resolve_entry_target(&entry, &parent_url, original_url);
        return Ok(ParsedProbe::FlatSingle(resolved.unwrap_or(parent_url)));
    }

    let entries = valid_entries
        .into_iter()
        .map(|(index, entry)| {
            let has_inline_formats = entry.formats.as_ref().is_some_and(|f| !f.is_empty());
            let distinct = if has_inline_formats {
                None
            } else {
                resolve_entry_target(&entry, &parent_url, original_url)
            };
            let (target_url, playlist_item) = match distinct {
                Some(url) => (url, None),
                None => (parent_url.clone(), Some(index)),
            };
            PlaylistEntry {
                index,
                title: entry
                    .title
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| format!("Video {index}")),
                duration: entry.duration,
                uploader: entry
                    .uploader
                    .or(entry.channel)
                    .or_else(|| parent_uploader.clone()),
                target_url,
                playlist_item,
            }
        })
        .collect();

    Ok(ParsedProbe::Playlist(PlaylistInfo {
        title: payload
            .title
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| "Playlist".to_string()),
        uploader: parent_uploader,
        webpage_url: parent_url,
        entries,
    }))
}

fn resolve_entry_target(
    entry: &RawPlaylistEntry,
    parent_url: &str,
    original_url: &str,
) -> Option<String> {
    if let Some(wp) = entry.webpage_url.as_deref()
        && is_probably_url(wp)
        && wp != parent_url
        && wp != original_url
    {
        return Some(wp.to_string());
    }
    if let Some(u) = entry.url.as_deref()
        && is_probably_url(u)
        && u != parent_url
        && u != original_url
    {
        return Some(u.to_string());
    }
    if entry.ie_key.as_deref() == Some("Youtube")
        && let Some(id) = entry.id.as_deref()
        && !id.is_empty()
    {
        return Some(format!("https://www.youtube.com/watch?v={id}"));
    }
    None
}

/// Picks a moderately sized, easily decodable thumbnail URL for terminal preview rendering.
fn pick_best_thumbnail(
    primary: Option<String>,
    thumbnails: Option<&[RawThumbnail]>,
) -> Option<String> {
    const TARGET_WIDTH: i32 = 960;

    let best_from_list = thumbnails.and_then(|list| {
        list.iter()
            .filter_map(|t| {
                let url = t.url.as_deref()?.trim();
                if !is_probably_url(url) {
                    return None;
                }
                let lower = url.to_ascii_lowercase();
                let path = lower.split('?').next().unwrap_or(&lower);
                if path.ends_with(".avif") || path.ends_with(".svg") {
                    return None;
                }
                let ext_bonus: i32 = if path.ends_with(".jpg")
                    || path.ends_with(".jpeg")
                    || path.ends_with(".png")
                {
                    40
                } else if path.ends_with(".webp") {
                    20
                } else {
                    0
                };
                let size_score: i32 = match t.width.or(t.height) {
                    Some(w) if (480..=1280).contains(&w) => {
                        1000 - (w as i32 - TARGET_WIDTH).abs() / 2
                    }
                    Some(w) if (160..480).contains(&w) => 650 - (480 - w as i32),
                    Some(w) if w > 1280 => 500 - ((w as i32 - 1280) / 8).min(450),
                    Some(w) if w > 0 => 200 + w as i32,
                    _ => 300,
                };
                Some((size_score + ext_bonus, url.to_string()))
            })
            .max_by_key(|(score, _)| *score)
            .map(|(_, url)| url)
    });

    if best_from_list.is_some() {
        return best_from_list;
    }

    primary
        .map(|s| s.trim().to_string())
        .filter(|s| is_probably_url(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_and_playlist_probe_payloads() {
        let playlist_json = r#"{
            "_type": "playlist",
            "title": "Cool Mix",
            "uploader": "Channel",
            "webpage_url": "https://www.youtube.com/playlist?list=PL1",
            "entries": [
                {"id": "v1", "title": "First", "ie_key": "Youtube", "duration": 60.0},
                null,
                {"id": "v2", "title": "Second", "url": "https://www.youtube.com/watch?v=v2", "duration": 90.0}
            ]
        }"#;

        match parse_probe_payload(playlist_json, "https://www.youtube.com/playlist?list=PL1")
            .unwrap()
        {
            ParsedProbe::Playlist(pl) => {
                assert_eq!(pl.title, "Cool Mix");
                assert_eq!(pl.entries.len(), 2);
                assert_eq!(pl.entries[0].index, 1);
                assert_eq!(
                    pl.entries[0].target_url,
                    "https://www.youtube.com/watch?v=v1"
                );
                assert_eq!(pl.entries[0].playlist_item, None);
                assert_eq!(pl.entries[1].index, 3);
                assert_eq!(
                    pl.entries[1].target_url,
                    "https://www.youtube.com/watch?v=v2"
                );
            }
            other => panic!("expected playlist, got {other:?}"),
        }

        // Inline multi-video carousel (e.g. X/Instagram post) resolves via playlist_item index
        let carousel_json = r#"{
            "_type": "playlist",
            "title": "Carousel Post",
            "webpage_url": "https://x.com/user/status/123",
            "entries": [
                {"id": "1", "title": "Clip 1", "formats": [{"format_id": "mp4"}]},
                {"id": "2", "title": "Clip 2", "formats": [{"format_id": "mp4"}]}
            ]
        }"#;
        match parse_probe_payload(carousel_json, "https://x.com/user/status/123").unwrap() {
            ParsedProbe::Playlist(pl) => {
                assert_eq!(pl.entries.len(), 2);
                assert_eq!(pl.entries[0].target_url, "https://x.com/user/status/123");
                assert_eq!(pl.entries[0].playlist_item, Some(1));
                assert_eq!(pl.entries[1].playlist_item, Some(2));
            }
            other => panic!("expected playlist, got {other:?}"),
        }
    }

    #[test]
    fn picks_best_thumbnail_and_parses_video_metadata() {
        let single_json = r#"{
            "title": "Pixel Art Demo",
            "uploader": "Artist",
            "duration": 17.0,
            "view_count": 12450,
            "upload_date": "20261216",
            "thumbnail": "https://img.example.com/huge-4k.jpg",
            "thumbnails": [
                {"url": "https://img.example.com/tiny.jpg", "width": 64, "height": 36},
                {"url": "https://img.example.com/good.jpg", "width": 480, "height": 270},
                {"url": "https://img.example.com/unsupported.avif", "width": 480, "height": 270},
                {"url": "https://img.example.com/huge.jpg", "width": 1920, "height": 1080}
            ],
            "chapters": [
                {"title": "Intro", "start_time": 0.0, "end_time": 65.0},
                {"title": "", "start_time": 65.0, "end_time": 120.0},
                {"title": "Bad", "start_time": 120.0, "end_time": 100.0}
            ]
        }"#;

        match parse_probe_payload(single_json, "https://x.com/user/status/1").unwrap() {
            ParsedProbe::Single(info) => {
                assert_eq!(
                    info.thumbnail.as_deref(),
                    Some("https://img.example.com/good.jpg")
                );
                assert_eq!(info.view_count, Some(12_450));
                assert_eq!(info.upload_date.as_deref(), Some("20261216"));
                assert_eq!(info.chapters.len(), 2);
                assert_eq!(info.chapters[0].title, "Intro");
                assert_eq!(info.chapters[0].display_range(), "00:00-01:05");
                assert_eq!(info.chapters[1].title, "Chapter 2");
            }
            other => panic!("expected single video, got {other:?}"),
        }
    }
}
