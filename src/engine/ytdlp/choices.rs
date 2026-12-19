use std::collections::HashSet;

use super::probe::{RawFormat, VideoInfo};
use crate::core::format::format_bytes;
use crate::core::options::ContainerMode;

const MAX_VIDEO_CHOICES: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceKind {
    Video,
    Audio,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadChoice {
    pub label: String,
    pub primary: String,
    pub meta: String,
    pub kind: ChoiceKind,
    pub args: Vec<String>,
}

impl DownloadChoice {
    /// Returns the display label updated for the selected container mode.
    pub fn display_primary(&self, container: ContainerMode) -> String {
        if self.kind != ChoiceKind::Video || container == ContainerMode::Mp4 {
            return self.primary.clone();
        }
        if let Some(stem) = self.primary.strip_suffix(" · MP4") {
            format!("{stem} · {}", container.display_label())
        } else {
            self.primary.clone()
        }
    }

    /// Returns `yt-dlp` arguments adjusted for `container`.
    pub fn effective_args(&self, container: ContainerMode) -> Vec<String> {
        if self.kind != ChoiceKind::Video || container == ContainerMode::Mp4 {
            return self.args.clone();
        }
        let mut out = Vec::with_capacity(self.args.len());
        let mut skip_next = false;
        for (i, arg) in self.args.iter().enumerate() {
            if skip_next {
                skip_next = false;
                continue;
            }
            if arg == "--merge-output-format" {
                if let Some(fmt) = container.ytdlp_merge_format() {
                    out.push(arg.clone());
                    out.push(fmt.to_string());
                }
                if self.args.get(i + 1).is_some() {
                    skip_next = true;
                }
                continue;
            }
            out.push(arg.clone());
        }
        out
    }

    /// Returns true when `--embed-thumbnail` is safe to pass for this output container/format.
    pub fn supports_thumbnail_embed(&self, container: ContainerMode) -> bool {
        if self.kind == ChoiceKind::Audio {
            return !self
                .args
                .windows(2)
                .any(|w| w[0] == "--audio-format" && w[1].eq_ignore_ascii_case("wav"));
        }
        container != ContainerMode::Best
    }
}

pub fn best_video_choice() -> DownloadChoice {
    DownloadChoice {
        label: "Best available · MP4".to_string(),
        primary: "Best available · MP4".to_string(),
        meta: String::new(),
        kind: ChoiceKind::Video,
        args: vec![
            "-f".into(),
            "bv*+ba/b".into(),
            "--merge-output-format".into(),
            "mp4".into(),
        ],
    }
}

/// Builds the audio-only MP3 download choice.
pub fn mp3_audio_choice(audio_size_label: Option<&str>) -> DownloadChoice {
    extracted_audio_choice("MP3", "mp3", audio_size_label)
}

/// Builds the audio-only M4A download choice.
pub fn m4a_audio_choice(audio_size_label: Option<&str>) -> DownloadChoice {
    extracted_audio_choice("M4A", "m4a", audio_size_label)
}

/// Builds the audio-only FLAC download choice.
pub fn flac_audio_choice(audio_size_label: Option<&str>) -> DownloadChoice {
    extracted_audio_choice("FLAC", "flac", audio_size_label)
}

/// Builds the audio-only WAV download choice.
pub fn wav_audio_choice(audio_size_label: Option<&str>) -> DownloadChoice {
    extracted_audio_choice("WAV", "wav", audio_size_label)
}

fn extracted_audio_choice(
    format_label: &str,
    ytdlp_format: &str,
    audio_size_label: Option<&str>,
) -> DownloadChoice {
    let primary = format!("Audio only · {format_label}");
    let meta = audio_size_label
        .map(|s| format!("~{s}"))
        .unwrap_or_default();
    let label = if meta.is_empty() {
        primary.clone()
    } else {
        format!("{primary} · {meta}")
    };
    DownloadChoice {
        label,
        primary,
        meta,
        kind: ChoiceKind::Audio,
        args: vec![
            "-f".into(),
            "ba/b".into(),
            "-x".into(),
            "--audio-format".into(),
            ytdlp_format.into(),
            "--audio-quality".into(),
            "0".into(),
        ],
    }
}

/// Builds selectable quality choices from probed single-video formats.
pub fn build_choices(info: &VideoInfo) -> Vec<DownloadChoice> {
    let formats = info.formats.as_deref().unwrap_or(&[]);
    let mut choices = Vec::new();

    let duration = info.duration.filter(|&d| d.is_finite() && d > 0.0);

    let best_audio = formats
        .iter()
        .filter(|f| {
            f.acodec.as_deref().is_some_and(|a| a != "none")
                && f.vcodec.as_deref().is_none_or(|v| v == "none")
        })
        .max_by(|a, b| {
            let lhs = a.abr.or(a.tbr).unwrap_or(0.0);
            let rhs = b.abr.or(b.tbr).unwrap_or(0.0);
            lhs.total_cmp(&rhs)
        });
    let audio_size = best_audio.and_then(|a| estimate_format_bytes(a, duration));

    let videos: Vec<&RawFormat> = formats
        .iter()
        .filter(|f| f.vcodec.as_deref().is_some_and(|v| v != "none") && f.height.is_some())
        .collect();

    let mut seen_heights = HashSet::new();
    let mut heights = Vec::new();
    for v in &videos {
        if let Some(h) = v.height
            && seen_heights.insert(h)
        {
            heights.push(h);
        }
    }
    heights.sort_unstable_by(|a, b| b.cmp(a));

    for height in heights.into_iter().take(MAX_VIDEO_CHOICES) {
        let Some(best) = videos
            .iter()
            .copied()
            .filter(|f| f.height == Some(height))
            .max_by(|a, b| score_video(a).total_cmp(&score_video(b)))
        else {
            continue;
        };

        let muxed = best.acodec.as_deref().is_some_and(|a| a != "none");
        let v_size = estimate_format_bytes(best, duration).unwrap_or(0.0);
        let size = v_size
            + if muxed {
                0.0
            } else {
                audio_size.unwrap_or(0.0)
            };
        let size_str = if size > 0.0 {
            let formatted = format_bytes(size);
            if formatted.is_empty() {
                None
            } else {
                Some(format!("~{formatted}"))
            }
        } else {
            None
        };
        let fps_tag = best
            .fps
            .filter(|&f| f >= 50.0)
            .map(|f| format!("{}", f.round() as u32))
            .unwrap_or_default();
        let codec_or_fps = short_video_codec(best.vcodec.as_deref())
            .map(str::to_string)
            .or_else(|| {
                best.fps
                    .filter(|&f| (15.0..50.0).contains(&f))
                    .map(|f| format!("{}fps", f.round() as u32))
            });
        let meta = match (size_str, codec_or_fps) {
            (Some(sz), Some(tag)) => format!("{sz} · {tag}"),
            (Some(sz), None) => sz,
            (None, Some(tag)) => tag,
            (None, None) => String::new(),
        };
        let primary = format!("{height}p{fps_tag} · MP4");
        let label = if meta.is_empty() {
            primary.clone()
        } else {
            format!("{primary} · {meta}")
        };

        choices.push(DownloadChoice {
            label,
            primary,
            meta,
            kind: ChoiceKind::Video,
            args: vec![
                "-f".into(),
                format!("bv*[height={height}]+ba/b[height={height}]/bv*[height<={height}]+ba/b"),
                "--merge-output-format".into(),
                "mp4".into(),
            ],
        });
    }

    if choices.is_empty() {
        choices.push(best_video_choice());
    }

    let audio_size_formatted = audio_size
        .or_else(|| duration.map(|d| 192.0 * 125.0 * d))
        .map(format_bytes)
        .filter(|s| !s.is_empty());
    choices.push(mp3_audio_choice(audio_size_formatted.as_deref()));
    choices.push(m4a_audio_choice(audio_size_formatted.as_deref()));

    // Estimate lossless FLAC size (~60% of 16-bit 44.1 kHz stereo PCM).
    let flac_size_formatted = duration
        .filter(|&d| d.is_finite() && d > 0.0)
        .map(|d| 105_000.0 * d)
        .map(format_bytes)
        .filter(|s| !s.is_empty());
    choices.push(flac_audio_choice(flac_size_formatted.as_deref()));

    // Estimate 16-bit 44.1 kHz stereo uncompressed PCM size (~176.4 KB/s).
    let wav_size_formatted = duration
        .filter(|&d| d.is_finite() && d > 0.0)
        .map(|d| 176_400.0 * d)
        .map(format_bytes)
        .filter(|s| !s.is_empty());
    choices.push(wav_audio_choice(wav_size_formatted.as_deref()));

    choices
}

fn estimate_format_bytes(f: &RawFormat, duration_secs: Option<f64>) -> Option<f64> {
    if let Some(size) = f
        .filesize
        .or(f.filesize_approx)
        .filter(|&s| s.is_finite() && s > 0.0)
    {
        return Some(size);
    }
    let dur = duration_secs?;
    let kbps = f.tbr.or(f.abr).filter(|&b| b.is_finite() && b > 0.0)?;
    Some(kbps * 125.0 * dur)
}

fn short_video_codec(vcodec: Option<&str>) -> Option<&'static str> {
    let raw = vcodec?.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("none") {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("avc") || lower.contains("h264") || lower.contains("264") {
        Some("H.264")
    } else if lower.starts_with("vp09") || lower.starts_with("vp9") {
        Some("VP9")
    } else if lower.starts_with("av01") || lower.starts_with("av1") {
        Some("AV1")
    } else if lower.starts_with("hev") || lower.starts_with("hvc") || lower.contains("265") {
        Some("HEVC")
    } else {
        None
    }
}

/// Builds standard resolution choices shared across multiple playlist videos.
pub fn build_playlist_choices() -> Vec<DownloadChoice> {
    let mut choices = Vec::new();
    for height in [2160u32, 1440, 1080, 720, 480] {
        let primary = format!("{height}p · MP4");
        choices.push(DownloadChoice {
            label: primary.clone(),
            primary,
            meta: String::new(),
            kind: ChoiceKind::Video,
            args: vec![
                "-f".into(),
                format!("bv*[height<={height}]+ba/b[height<={height}]/b"),
                "--merge-output-format".into(),
                "mp4".into(),
            ],
        });
    }
    choices.push(best_video_choice());
    choices.push(mp3_audio_choice(None));
    choices.push(m4a_audio_choice(None));
    choices.push(flac_audio_choice(None));
    choices.push(wav_audio_choice(None));
    choices
}

fn score_video(f: &RawFormat) -> f64 {
    let mut score = f.tbr.unwrap_or(0.0);
    if f.ext.as_deref() == Some("mp4") {
        score += 10_000.0;
    }
    if f.vcodec.as_deref().is_some_and(|v| v.starts_with("avc")) {
        score += 5_000.0;
    }
    score
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_single_video_choices_ranked_with_mp3_and_fallback() {
        let info = VideoInfo {
            title: "Sample".into(),
            uploader: Some("Creator".into()),
            duration: Some(120.0),
            webpage_url: None,
            extractor_key: None,
            thumbnail: None,
            view_count: None,
            upload_date: None,
            chapters: Vec::new(),
            formats: Some(vec![
                RawFormat {
                    format_id: "140".into(),
                    ext: Some("m4a".into()),
                    vcodec: Some("none".into()),
                    acodec: Some("mp4a.40.2".into()),
                    height: None,
                    width: None,
                    abr: Some(128.0),
                    tbr: Some(128.0),
                    filesize: Some(1_000_000.0),
                    filesize_approx: None,
                    fps: None,
                },
                RawFormat {
                    format_id: "137".into(),
                    ext: Some("mp4".into()),
                    vcodec: Some("avc1.640028".into()),
                    acodec: Some("none".into()),
                    height: Some(1080),
                    width: Some(1920),
                    abr: None,
                    tbr: Some(3000.0),
                    filesize: Some(9_000_000.0),
                    filesize_approx: None,
                    fps: Some(59.94),
                },
                RawFormat {
                    format_id: "247".into(),
                    ext: Some("webm".into()),
                    vcodec: Some("vp9".into()),
                    acodec: Some("none".into()),
                    height: Some(720),
                    width: Some(1280),
                    abr: None,
                    tbr: Some(2500.0),
                    filesize: Some(4_000_000.0),
                    filesize_approx: None,
                    fps: Some(30.0),
                },
            ]),
        };

        let choices = build_choices(&info);
        assert_eq!(choices.len(), 6);
        assert_eq!(choices[0].primary, "1080p60 · MP4");
        assert!(choices[0].meta.starts_with('~'));
        assert!(choices[0].meta.contains("H.264"));
        assert!(choices[0].label.starts_with("1080p60 · MP4 · ~"));
        assert_eq!(choices[1].primary, "720p · MP4");
        assert!(choices[1].meta.contains("VP9"));
        assert!(choices[1].label.starts_with("720p · MP4 · ~"));
        assert_eq!(choices[2].primary, "Audio only · MP3");
        assert!(choices[2].label.starts_with("Audio only · MP3 · ~"));
        assert_eq!(choices[2].kind, ChoiceKind::Audio);
        assert_eq!(choices[3].primary, "Audio only · M4A");
        assert_eq!(choices[4].primary, "Audio only · FLAC");
        assert_eq!(choices[5].primary, "Audio only · WAV");
        assert!(choices[5].label.starts_with("Audio only · WAV · ~"));
        assert_eq!(choices[5].kind, ChoiceKind::Audio);

        let empty = VideoInfo {
            title: "Empty".into(),
            uploader: None,
            duration: None,
            webpage_url: None,
            extractor_key: None,
            thumbnail: None,
            view_count: None,
            upload_date: None,
            chapters: Vec::new(),
            formats: None,
        };
        let fallback = build_choices(&empty);
        assert_eq!(fallback.len(), 5);
        assert_eq!(fallback[0].label, "Best available · MP4");
        assert_eq!(fallback[1].label, "Audio only · MP3");
        assert_eq!(fallback[2].label, "Audio only · M4A");
        assert_eq!(fallback[3].label, "Audio only · FLAC");
        assert_eq!(fallback[4].label, "Audio only · WAV");
    }

    #[test]
    fn estimates_filesize_from_bitrate_and_duration_when_missing() {
        let info = VideoInfo {
            title: "X Clip".into(),
            uploader: Some("Artist".into()),
            duration: Some(17.0),
            webpage_url: None,
            extractor_key: None,
            thumbnail: None,
            view_count: None,
            upload_date: None,
            chapters: Vec::new(),
            formats: Some(vec![RawFormat {
                format_id: "hls-2176".into(),
                ext: Some("mp4".into()),
                vcodec: Some("avc1.640020".into()),
                acodec: Some("mp4a.40.2".into()),
                height: Some(1080),
                width: Some(1920),
                abr: None,
                tbr: Some(2176.0),
                filesize: None,
                filesize_approx: None,
                fps: Some(30.0),
            }]),
        };

        let choices = build_choices(&info);
        assert_eq!(choices[0].primary, "1080p · MP4");
        assert!(choices[0].meta.starts_with("~4.4 MB"));
        assert!(choices[0].meta.ends_with("H.264"));
        assert!(choices[1].meta.starts_with('~'));
    }

    #[test]
    fn builds_playlist_choices_with_mp4_resolutions_best_and_audio() {
        let choices = build_playlist_choices();
        assert_eq!(choices[0].label, "2160p · MP4");
        assert_eq!(choices[2].label, "1080p · MP4");
        assert_eq!(choices[5].label, "Best available · MP4");
        assert_eq!(choices[6].label, "Audio only · MP3");
        assert_eq!(choices[7].label, "Audio only · M4A");
        assert_eq!(choices[8].label, "Audio only · FLAC");
        assert_eq!(choices[9].label, "Audio only · WAV");

        assert_eq!(
            choices[2].display_primary(ContainerMode::Mkv),
            "1080p · MKV"
        );
        assert_eq!(
            choices[2].display_primary(ContainerMode::Best),
            "1080p · BEST"
        );
        assert!(
            choices[2]
                .effective_args(ContainerMode::Mkv)
                .windows(2)
                .any(|w| w == ["--merge-output-format", "mkv"])
        );
        assert!(
            !choices[2]
                .effective_args(ContainerMode::Best)
                .iter()
                .any(|a| a == "--merge-output-format")
        );
        assert!(choices[6].supports_thumbnail_embed(ContainerMode::Mp4));
        assert!(choices[7].supports_thumbnail_embed(ContainerMode::Mp4));
        assert!(choices[8].supports_thumbnail_embed(ContainerMode::Mp4));
        assert!(!choices[9].supports_thumbnail_embed(ContainerMode::Mp4));
    }
}
