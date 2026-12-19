use std::path::{Path, PathBuf};
use std::process::Stdio;

use anyhow::{Result, anyhow};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use crate::engine::ytdlp::CancelledError;

const SAFETY_FACTOR: f64 = 0.90;
const MIN_VIDEO_BITRATE_KBPS: u32 = 80;

/// Checks whether a downloaded filepath is a video suitable for size-limited shrinking.
pub fn is_shrinkable_video(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "mp4" | "mkv" | "webm" | "mov" | "m4v"
            )
        })
}

/// Computes target H.264 video bitrate and AAC audio bitrate to stay safely inside `target_mb`.
pub fn compute_shrink_bitrates(target_mb: u64, duration_secs: f64) -> Result<(u32, u32)> {
    if !duration_secs.is_finite() || duration_secs <= 0.0 {
        return Err(anyhow!("Could not determine video duration."));
    }
    let target_bits = (target_mb as f64) * 1024.0 * 1024.0 * 8.0 * SAFETY_FACTOR;
    let total_kbps = (target_bits / duration_secs) / 1000.0;
    let audio_kbps = if total_kbps < 400.0 {
        64
    } else if total_kbps < 1200.0 {
        96
    } else {
        128
    };
    let raw_video = total_kbps - f64::from(audio_kbps);
    if raw_video < f64::from(MIN_VIDEO_BITRATE_KBPS) {
        return Err(anyhow!(
            "Video is too long to shrink cleanly into {target_mb} MB."
        ));
    }
    Ok((raw_video.floor() as u32, audio_kbps))
}

/// Parses `Duration: HH:MM:SS.xx` from `ffmpeg -i` stderr output.
pub fn parse_ffmpeg_duration(stderr: &str) -> Option<f64> {
    let idx = stderr.find("Duration:")?;
    let rest = stderr[idx + "Duration:".len()..].trim_start();
    let token = rest.split(',').next()?.trim();
    let mut parts = token.split(':');
    let hours: f64 = parts.next()?.parse().ok()?;
    let mins: f64 = parts.next()?.parse().ok()?;
    let secs: f64 = parts.next()?.parse().ok()?;
    let total = hours * 3600.0 + mins * 60.0 + secs;
    (total.is_finite() && total > 0.0).then_some(total)
}

/// Builds output path `<stem>_<target_mb>mb.mp4` beside `input` without overwriting the source.
pub fn shrunk_output_path(input: &Path, target_mb: u64) -> PathBuf {
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let filename = format!("{stem}_{target_mb}mb.mp4");
    input
        .parent()
        .map(|p| p.join(&filename))
        .unwrap_or_else(|| PathBuf::from(filename))
}

struct PassLogGuard {
    prefix: PathBuf,
}

impl Drop for PassLogGuard {
    fn drop(&mut self) {
        let base = self.prefix.to_string_lossy();
        for suffix in [
            "-0.log",
            "-0.log.mbtree",
            "-0.log.temp",
            "-0.log.mbtree.temp",
        ] {
            let _ = std::fs::remove_file(format!("{base}{suffix}"));
        }
    }
}

/// Re-encodes `input` into an MP4 targeted to stay safely under `target_mb` via 2-pass `ffmpeg`.
pub async fn shrink_video_to_limit(
    ffmpeg_bin: &Path,
    input: &Path,
    target_mb: u64,
    cancel: &CancellationToken,
) -> Result<PathBuf> {
    let duration = probe_duration_secs(ffmpeg_bin, input, cancel).await?;
    let (video_kbps, audio_kbps) = compute_shrink_bitrates(target_mb, duration)?;
    let out_path = shrunk_output_path(input, target_mb);
    let passlog_prefix = std::env::temp_dir().join(format!(
        "pakuru-passlog-{}-{}",
        std::process::id(),
        fastrand::u64(..)
    ));
    let _guard = PassLogGuard {
        prefix: passlog_prefix.clone(),
    };
    let null_sink = if cfg!(windows) { "NUL" } else { "/dev/null" };

    // Pass 1
    let mut pass1 = Command::new(ffmpeg_bin);
    pass1
        .arg("-y")
        .arg("-i")
        .arg(input)
        .args([
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-b:v",
            &format!("{video_kbps}k"),
            "-pass",
            "1",
            "-passlogfile",
        ])
        .arg(&passlog_prefix)
        .args(["-an", "-f", "null", null_sink])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let out1 = tokio::select! {
        _ = cancel.cancelled() => return Err(CancelledError.into()),
        res = pass1.output() => res?,
    };
    if !out1.status.success() {
        return Err(anyhow!("ffmpeg pass 1 failed while shrinking video."));
    }

    // Pass 2
    let mut pass2 = Command::new(ffmpeg_bin);
    pass2
        .arg("-y")
        .arg("-i")
        .arg(input)
        .args([
            "-c:v",
            "libx264",
            "-preset",
            "medium",
            "-b:v",
            &format!("{video_kbps}k"),
            "-pass",
            "2",
            "-passlogfile",
        ])
        .arg(&passlog_prefix)
        .args([
            "-c:a",
            "aac",
            "-b:a",
            &format!("{audio_kbps}k"),
            "-movflags",
            "+faststart",
        ])
        .arg(&out_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let out2 = tokio::select! {
        _ = cancel.cancelled() => {
            let _ = tokio::fs::remove_file(&out_path).await;
            return Err(CancelledError.into());
        }
        res = pass2.output() => res?,
    };
    if !out2.status.success() {
        let _ = tokio::fs::remove_file(&out_path).await;
        return Err(anyhow!("ffmpeg pass 2 failed while shrinking video."));
    }

    Ok(out_path)
}

async fn probe_duration_secs(
    ffmpeg_bin: &Path,
    input: &Path,
    cancel: &CancellationToken,
) -> Result<f64> {
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.arg("-i")
        .arg(input)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let out = tokio::select! {
        _ = cancel.cancelled() => return Err(CancelledError.into()),
        res = cmd.output() => res?,
    };
    let stderr = String::from_utf8_lossy(&out.stderr);
    parse_ffmpeg_duration(&stderr).ok_or_else(|| anyhow!("Could not read video duration."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_duration_and_computes_safe_bitrates() {
        let sample = "  Duration: 00:01:30.50, start: 0.000000, bitrate: 3200 kb/s";
        let secs = parse_ffmpeg_duration(sample).expect("duration");
        assert!((secs - 90.5).abs() < 0.01);

        let (v, a) = compute_shrink_bitrates(10, 60.0).expect("10mb fits 60s");
        assert_eq!(a, 128);
        assert!(v > 1000 && v < 1300);

        assert!(compute_shrink_bitrates(10, 3600.0).is_err());
        assert!(is_shrinkable_video(Path::new("clip.MP4")));
        assert!(!is_shrinkable_video(Path::new("song.flac")));
        assert_eq!(
            shrunk_output_path(Path::new("/tmp/my clip.mkv"), 10),
            PathBuf::from("/tmp/my clip_10mb.mp4")
        );
    }
}
