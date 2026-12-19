use std::borrow::Cow;

use url::Url;

/// Recognized video hosting platform metadata.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Platform {
    pub key: &'static str,
    pub label: Cow<'static, str>,
}

const KNOWN_PLATFORMS: &[(&[&str], &str, &str)] = &[
    (
        &["youtube.com", "youtu.be", "music.youtube.com"],
        "youtube",
        "YouTube",
    ),
    (&["x.com", "twitter.com"], "x", "X / Twitter"),
    (&["instagram.com"], "instagram", "Instagram"),
    (&["threads.net", "threads.com"], "threads", "Threads"),
    (&["tiktok.com"], "tiktok", "TikTok"),
    (&["vimeo.com"], "vimeo", "Vimeo"),
    (&["twitch.tv"], "twitch", "Twitch"),
    (&["reddit.com"], "reddit", "Reddit"),
    (&["facebook.com", "fb.watch"], "facebook", "Facebook"),
];

pub fn detect_platform(raw_url: &str) -> Platform {
    let Ok(parsed) = Url::parse(raw_url.trim()) else {
        return Platform {
            key: "unknown",
            label: Cow::Borrowed("Unknown site"),
        };
    };
    let Some(host) = parsed.host_str() else {
        return Platform {
            key: "unknown",
            label: Cow::Borrowed("Unknown site"),
        };
    };
    let hostname = host.to_ascii_lowercase();

    for (hosts, key, label) in KNOWN_PLATFORMS {
        if hosts
            .iter()
            .any(|h| hostname == *h || hostname.ends_with(&format!(".{h}")))
        {
            return Platform {
                key,
                label: Cow::Borrowed(label),
            };
        }
    }

    Platform {
        key: "generic",
        label: Cow::Owned(hostname),
    }
}

/// Validates that `input` is a single HTTP/HTTPS URL without embedded whitespace/control chars.
pub fn is_probably_url(input: &str) -> bool {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Ok(parsed) = Url::parse(trimmed) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https") && parsed.has_host()
}

/// Returns true if `raw_url` references both a specific video and a playlist (`list=`).
pub fn is_hybrid_video_playlist_url(raw_url: &str) -> bool {
    let Ok(parsed) = Url::parse(raw_url.trim()) else {
        return false;
    };
    let has_list = parsed
        .query_pairs()
        .any(|(k, v)| k == "list" && !v.is_empty());
    if !has_list {
        return false;
    }
    let has_video_param = parsed.query_pairs().any(|(k, v)| k == "v" && !v.is_empty());
    if has_video_param {
        return true;
    }
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    if (host == "youtu.be" || host.ends_with(".youtu.be")) && parsed.path().len() > 1 {
        return true;
    }
    // Generic watch/video paths carrying ?list= when not explicitly /playlist
    parsed.path() != "/playlist" && parsed.path().starts_with("/shorts/")
}

/// Removes `list` and `index` query parameters so `yt-dlp` targets only the single video.
pub fn strip_playlist_query(raw_url: &str) -> String {
    let Ok(mut parsed) = Url::parse(raw_url.trim()) else {
        return raw_url.trim().to_string();
    };
    let kept: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| k != "list" && k != "index")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if kept.is_empty() {
        parsed.set_query(None);
    } else {
        let mut ser = parsed.query_pairs_mut();
        ser.clear();
        for (k, v) in kept {
            ser.append_pair(&k, &v);
        }
    }
    parsed.into()
}

/// Computes a stable dedup key for comparing playlist entries against history records.
pub fn extract_canonical_media_key(raw_url: &str) -> String {
    let trimmed = raw_url.trim();
    let Ok(mut parsed) = Url::parse(trimmed) else {
        return trimmed.trim_end_matches('/').to_ascii_lowercase();
    };
    let host = parsed.host_str().unwrap_or_default().to_ascii_lowercase();
    let is_yt = host == "youtube.com"
        || host.ends_with(".youtube.com")
        || host == "youtu.be"
        || host.ends_with(".youtu.be");
    if is_yt {
        if (host == "youtu.be" || host.ends_with(".youtu.be"))
            && let Some(id) = parsed.path().strip_prefix('/').filter(|s| !s.is_empty())
        {
            let clean_id = id.split('/').next().unwrap_or(id);
            return format!("yt:{clean_id}");
        }
        if let Some((_, v)) = parsed
            .query_pairs()
            .find(|(k, v)| k == "v" && !v.is_empty())
        {
            return format!("yt:{v}");
        }
        if let Some(id) = parsed
            .path()
            .strip_prefix("/shorts/")
            .filter(|s| !s.is_empty())
        {
            let clean_id = id.split('/').next().unwrap_or(id);
            return format!("yt:{clean_id}");
        }
    }
    parsed.set_fragment(None);
    let mut normalized = parsed.to_string();
    while normalized.ends_with('/') {
        normalized.pop();
    }
    normalized
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_all_supported_platforms_and_subdomains() {
        assert_eq!(detect_platform("https://youtu.be/abc").key, "youtube");
        assert_eq!(
            detect_platform("https://music.youtube.com/watch?v=1").label,
            "YouTube"
        );
        assert_eq!(
            detect_platform("https://m.youtube.com/watch?v=1").key,
            "youtube"
        );
        assert_eq!(detect_platform("https://x.com/u/status/1").key, "x");
        assert_eq!(detect_platform("https://twitter.com/u/status/1").key, "x");
        assert_eq!(
            detect_platform("https://www.instagram.com/reel/1").key,
            "instagram"
        );
        assert_eq!(
            detect_platform("https://threads.net/@u/post/1").key,
            "threads"
        );
        assert_eq!(
            detect_platform("https://www.threads.com/@u/post/1").key,
            "threads"
        );
        assert_eq!(detect_platform("https://www.tiktok.com/@u").key, "tiktok");
        assert_eq!(detect_platform("https://vimeo.com/123").key, "vimeo");
        assert_eq!(detect_platform("https://www.twitch.tv/u").key, "twitch");
        assert_eq!(detect_platform("https://old.reddit.com/r/x").key, "reddit");
        assert_eq!(detect_platform("https://fb.watch/abc").key, "facebook");
        let generic = detect_platform("https://media.example.org/clip");
        assert_eq!(generic.key, "generic");
        assert_eq!(generic.label, "media.example.org");
        assert_eq!(detect_platform("not a url").key, "unknown");
    }

    #[test]
    fn validates_urls_and_rejects_multiline_or_non_http() {
        assert!(is_probably_url("https://youtu.be/dQw4w9WgXcQ"));
        assert!(is_probably_url("  http://example.com/v.mp4  "));
        assert!(!is_probably_url("https://example.com/a\nb"));
        assert!(!is_probably_url("https://example.com/a b"));
        assert!(!is_probably_url("ftp://example.com/file"));
        assert!(!is_probably_url("not a url"));
        assert!(!is_probably_url(""));
    }

    #[test]
    fn detects_and_strips_hybrid_playlist_urls() {
        assert!(is_hybrid_video_playlist_url(
            "https://www.youtube.com/watch?v=abc123&list=PLxyz&index=2"
        ));
        assert!(is_hybrid_video_playlist_url(
            "https://youtu.be/abc123?list=PLxyz"
        ));
        assert!(!is_hybrid_video_playlist_url(
            "https://www.youtube.com/playlist?list=PLxyz"
        ));
        assert!(!is_hybrid_video_playlist_url(
            "https://www.youtube.com/watch?v=abc123"
        ));

        assert_eq!(
            strip_playlist_query("https://www.youtube.com/watch?v=abc123&list=PLxyz&index=2&t=10"),
            "https://www.youtube.com/watch?v=abc123&t=10"
        );
        assert_eq!(
            strip_playlist_query("https://youtu.be/abc123?list=PLxyz"),
            "https://youtu.be/abc123"
        );
    }

    #[test]
    fn extracts_canonical_keys_for_youtube_and_generic_urls() {
        assert_eq!(
            extract_canonical_media_key("https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=PL1"),
            "yt:dQw4w9WgXcQ"
        );
        assert_eq!(
            extract_canonical_media_key("https://youtu.be/dQw4w9WgXcQ?t=10"),
            "yt:dQw4w9WgXcQ"
        );
        assert_eq!(
            extract_canonical_media_key("https://youtube.com/shorts/abc123/"),
            "yt:abc123"
        );
        assert_eq!(
            extract_canonical_media_key("https://x.com/user/status/99/#top"),
            "https://x.com/user/status/99"
        );
    }
}
