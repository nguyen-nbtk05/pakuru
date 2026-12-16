use std::path::Path;

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Formats a byte count into a compact human-readable string (`B`, `KB`, `MB`, `GB`).
pub fn format_bytes(bytes: f64) -> String {
    if !bytes.is_finite() || bytes <= 0.0 {
        return String::new();
    }
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 10.0 || unit == 0 {
        format!("{} {}", value.round() as u64, UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// Formats a duration in seconds into `m:ss` or `h:mm:ss`.
pub fn format_duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return String::new();
    }
    let s = seconds.round() as u64;
    let h = s / 3600;
    let m = (s % 3600) / 60;
    let sec = s % 60;
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

/// Truncates `text` to fit within `max_width` display columns, appending `…` if cut.
pub fn truncate(text: &str, max_width: usize) -> String {
    if text.width() <= max_width {
        return text.to_string();
    }
    if max_width == 0 {
        return String::new();
    }
    if max_width == 1 {
        return "…".to_string();
    }
    take_prefix_width(text, max_width - 1) + "…"
}

/// Replaces leading home directory with `~` and middle-ellipsizes before extension if needed.
pub fn shorten_path(filepath: &str, homedir: Option<&str>, max_width: usize) -> String {
    let pretty = match homedir {
        Some(home) if !home.is_empty() => Path::new(filepath)
            .strip_prefix(home)
            .map(|rel| {
                if rel.as_os_str().is_empty() {
                    "~".to_string()
                } else {
                    let sep = if filepath.contains('\\') || home.contains('\\') {
                        '\\'
                    } else {
                        '/'
                    };
                    format!("~{sep}{}", rel.display())
                }
            })
            .unwrap_or_else(|_| filepath.to_string()),
        _ => filepath.to_string(),
    };

    if pretty.width() <= max_width {
        return pretty;
    }

    let ext = extract_short_extension(&pretty);
    let budget = max_width.saturating_sub(ext.width() + 1);
    format!("{}…{ext}", take_prefix_width(&pretty, budget))
}

/// Word-wraps text into left-flush lines of at most `width` display columns.
pub fn wrap_text(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut line_w = 0;

    for word in text.split_whitespace() {
        let word_w = word.width();
        if line.is_empty() {
            if word_w <= width {
                line.push_str(word);
                line_w = word_w;
            } else {
                // Split overlong unspaced tokens so narrow panels never clip mid-word.
                for chunk in split_word_to_width(word, width) {
                    let cw = chunk.width();
                    if line.is_empty() {
                        line = chunk;
                        line_w = cw;
                    } else {
                        lines.push(std::mem::replace(&mut line, chunk));
                        line_w = cw;
                    }
                }
            }
        } else if line_w + 1 + word_w <= width {
            line.push(' ');
            line.push_str(word);
            line_w += 1 + word_w;
        } else {
            lines.push(std::mem::take(&mut line));
            if word_w <= width {
                line.push_str(word);
                line_w = word_w;
            } else {
                for chunk in split_word_to_width(word, width) {
                    let cw = chunk.width();
                    if line.is_empty() {
                        line = chunk;
                        line_w = cw;
                    } else {
                        lines.push(std::mem::replace(&mut line, chunk));
                        line_w = cw;
                    }
                }
            }
        }
    }

    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

pub fn format_speed(bytes_per_second: f64) -> String {
    if !bytes_per_second.is_finite() || bytes_per_second <= 0.0 {
        return String::new();
    }
    let formatted = format_bytes(bytes_per_second);
    if formatted.is_empty() {
        String::new()
    } else {
        format!("{formatted}/s")
    }
}

pub fn format_eta(seconds: f64) -> String {
    format_duration(seconds)
}

/// Formats a large count compactly (`950`, `12.4K`, `1.2M`, `3.4B`).
pub fn format_count(count: u64) -> String {
    if count >= 1_000_000_000 {
        format!("{:.1}B", count as f64 / 1_000_000_000.0)
    } else if count >= 1_000_000 {
        format!("{:.1}M", count as f64 / 1_000_000.0)
    } else if count >= 100_000 {
        format!("{}K", (count as f64 / 1_000.0).round() as u64)
    } else if count >= 1_000 {
        format!("{:.1}K", count as f64 / 1_000.0)
    } else {
        count.to_string()
    }
}

/// Formats yt-dlp's `YYYYMMDD` upload date into `YYYY-MM-DD`.
pub fn format_upload_date(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()) {
        Some(format!("{}-{}-{}", &s[0..4], &s[4..6], &s[6..8]))
    } else {
        None
    }
}

fn take_prefix_width(text: &str, max_width: usize) -> String {
    let mut out = String::new();
    let mut width = 0;
    for ch in text.chars() {
        let cw = ch.width().unwrap_or(0);
        if width + cw > max_width {
            break;
        }
        out.push(ch);
        width += cw;
    }
    out
}

fn split_word_to_width(word: &str, max_width: usize) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0;
    for ch in word.chars() {
        let cw = ch.width().unwrap_or(0);
        if !cur.is_empty() && cur_w + cw > max_width {
            chunks.push(std::mem::take(&mut cur));
            cur_w = 0;
        }
        cur.push(ch);
        cur_w += cw;
    }
    if !cur.is_empty() {
        chunks.push(cur);
    }
    chunks
}

fn extract_short_extension(path: &str) -> String {
    let Some(ext) = Path::new(path).extension().and_then(|e| e.to_str()) else {
        return String::new();
    };
    if !ext.is_empty()
        && ext.len() <= 5
        && ext.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        format!(".{ext}")
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_and_speed_and_duration() {
        assert_eq!(format_bytes(0.0), "");
        assert_eq!(format_bytes(-5.0), "");
        assert_eq!(format_bytes(f64::NAN), "");
        assert_eq!(format_bytes(512.0), "512 B");
        assert_eq!(format_bytes(1024.0), "1.0 KB");
        assert_eq!(format_bytes(1536.0), "1.5 KB");
        assert_eq!(format_bytes(10.0 * 1024.0), "10 KB");
        assert_eq!(format_bytes(2.5 * 1024.0 * 1024.0), "2.5 MB");

        assert_eq!(format_speed(0.0), "");
        assert_eq!(format_speed(2048.0), "2.0 KB/s");

        assert_eq!(format_duration(0.0), "");
        assert_eq!(format_duration(65.0), "1:05");
        assert_eq!(format_duration(3661.0), "1:01:01");
        assert_eq!(format_eta(42.0), "0:42");
        assert_eq!(format_count(842), "842");
        assert_eq!(format_count(12_450), "12.4K");
        assert_eq!(format_count(1_250_000), "1.2M");
        assert_eq!(
            format_upload_date("20261216").as_deref(),
            Some("2026-12-16")
        );
        assert_eq!(format_upload_date("invalid"), None);
    }

    #[test]
    fn truncates_ascii_vietnamese_and_emoji_by_display_width() {
        assert_eq!(truncate("hello", 10), "hello");
        assert_eq!(truncate("hello world", 5), "hell…");
        // Wide emoji occupies 2 display columns, so max_width=5 fits "ab" + "…" or "ab😀…" -> wait:
        // "ab"(2) + "😀"(2) = 4 <= 4, so "ab😀…" fits inside 5 cols!
        assert_eq!(truncate("ab😀cd", 5), "ab😀…");
        assert_eq!(truncate("Tiếng Việt dài quá trời", 12), "Tiếng Việt …");
    }

    #[test]
    fn shortens_paths_preserving_home_tilde_and_extension() {
        assert_eq!(
            shorten_path("/home/nora/Downloads/video.mp4", Some("/home/nora"), 60),
            "~/Downloads/video.mp4"
        );
        // Should not rewrite /home/nora2 when home is /home/nora.
        assert_eq!(
            shorten_path("/home/nora2/video.mp4", Some("/home/nora"), 60),
            "/home/nora2/video.mp4"
        );
        let shortened = shorten_path(
            "/home/nora/Downloads/a_very_long_video_filename_here.mp4",
            Some("/home/nora"),
            25,
        );
        assert!(shortened.starts_with("~/Downloads/"));
        assert!(shortened.ends_with("….mp4"));
        assert!(shortened.width() <= 25);
    }

    #[test]
    fn wraps_text_into_left_flush_lines() {
        assert_eq!(
            wrap_text("hello world from pakuru cli", 12),
            vec!["hello world", "from pakuru", "cli"]
        );
        assert_eq!(
            wrap_text("supercalifragilistic", 8),
            vec!["supercal", "ifragili", "stic"]
        );
    }
}
