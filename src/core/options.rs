use std::borrow::Cow;

use serde::{Deserialize, Serialize};

/// Supported web browsers for `yt-dlp --cookies-from-browser`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CookieBrowser {
    Chrome,
    Firefox,
    Edge,
    Brave,
    Safari,
}

impl CookieBrowser {
    pub const fn as_ytdlp_arg(self) -> &'static str {
        match self {
            Self::Chrome => "chrome",
            Self::Firefox => "firefox",
            Self::Edge => "edge",
            Self::Brave => "brave",
            Self::Safari => "safari",
        }
    }

    pub const fn display_label(self) -> &'static str {
        match self {
            Self::Chrome => "Chrome",
            Self::Firefox => "Firefox",
            Self::Edge => "Edge",
            Self::Brave => "Brave",
            Self::Safari => "Safari",
        }
    }

    pub const fn login_label(self) -> &'static str {
        match self {
            Self::Chrome => "Login:Chrome",
            Self::Firefox => "Login:Firefox",
            Self::Edge => "Login:Edge",
            Self::Brave => "Login:Brave",
            Self::Safari => "Login:Safari",
        }
    }

    /// Cycles browser cookie source (`off -> chrome -> firefox -> edge -> brave -> [safari] -> off`).
    pub const fn cycle_next(current: Option<Self>) -> Option<Self> {
        match current {
            None => Some(Self::Chrome),
            Some(Self::Chrome) => Some(Self::Firefox),
            Some(Self::Firefox) => Some(Self::Edge),
            Some(Self::Edge) => Some(Self::Brave),
            Some(Self::Brave) => {
                #[cfg(target_os = "macos")]
                {
                    Some(Self::Safari)
                }
                #[cfg(not(target_os = "macos"))]
                {
                    None
                }
            }
            Some(Self::Safari) => None,
        }
    }
}

/// Subtitle download and embedding preference for video downloads.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SubtitleMode {
    #[default]
    Off,
    ViEn,
    All,
    Custom(String),
}

impl SubtitleMode {
    pub fn cycle_next(&self) -> Self {
        match self {
            Self::Off => Self::ViEn,
            Self::ViEn => Self::All,
            Self::All | Self::Custom(_) => Self::Off,
        }
    }

    pub fn from_cli_arg(value: Option<&str>) -> Self {
        match value.map(str::trim) {
            None => Self::ViEn,
            Some("") | Some("off") | Some("none") => Self::Off,
            Some("all") => Self::All,
            Some("vi,en") => Self::ViEn,
            Some(langs) => Self::Custom(langs.to_string()),
        }
    }

    pub fn ytdlp_langs(&self) -> Option<&str> {
        match self {
            Self::Off => None,
            Self::ViEn => Some("vi,en"),
            Self::All => Some("all"),
            Self::Custom(langs) => Some(langs.as_str()),
        }
    }

    pub fn short_label(&self) -> Cow<'static, str> {
        match self {
            Self::Off => Cow::Borrowed("off"),
            Self::ViEn => Cow::Borrowed("vi,en"),
            Self::All => Cow::Borrowed("all"),
            Self::Custom(langs) => Cow::Owned(langs.clone()),
        }
    }
}

/// Validated clip time range translated into a `yt-dlp --download-sections` filter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeRange {
    start_secs: Option<u64>,
    end_secs: Option<u64>,
    start_display: Option<String>,
    end_display: Option<String>,
}

impl TimeRange {
    pub fn display_label(&self) -> String {
        format!(
            "{}-{}",
            self.start_display.as_deref().unwrap_or(""),
            self.end_display.as_deref().unwrap_or("")
        )
    }

    pub fn as_ytdlp_arg(&self) -> String {
        let start = self.start_display.as_deref().unwrap_or("00:00");
        let end = self.end_display.as_deref().unwrap_or("inf");
        format!("*{start}-{end}")
    }
}

/// Parses `START-END` (accepting `SS`, `MM:SS`, `HH:MM:SS`, or one open endpoint `-END` / `START-`).
pub fn parse_time_range(raw: &str) -> Result<TimeRange, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Enter START-END (e.g. 01:20-02:45)".to_string());
    }
    let Some((raw_start, raw_end)) = trimmed.split_once('-') else {
        return Err("Use START-END (e.g. 01:20-02:45)".to_string());
    };
    if raw_end.contains('-') {
        return Err("Only one '-' is allowed in START-END".to_string());
    }

    let start = parse_optional_timestamp(raw_start.trim())?;
    let end = parse_optional_timestamp(raw_end.trim())?;

    if start.is_none() && end.is_none() {
        return Err("Provide at least a start or end time".to_string());
    }
    if let (Some((s_secs, _)), Some((e_secs, _))) = (&start, &end)
        && s_secs >= e_secs
    {
        return Err("End time must be after start time".to_string());
    }

    Ok(TimeRange {
        start_secs: start.as_ref().map(|(secs, _)| *secs),
        end_secs: end.as_ref().map(|(secs, _)| *secs),
        start_display: start.map(|(_, text)| text),
        end_display: end.map(|(_, text)| text),
    })
}

fn parse_optional_timestamp(part: &str) -> Result<Option<(u64, String)>, String> {
    if part.is_empty() {
        return Ok(None);
    }
    let fields: Vec<&str> = part.split(':').collect();
    let total_secs = match fields.as_slice() {
        [secs] => parse_uint(secs)?,
        [mins, secs] => {
            let m = parse_uint(mins)?;
            let s = parse_under_60(secs)?;
            m.checked_mul(60)
                .and_then(|v| v.checked_add(s))
                .ok_or_else(|| "Timestamp is too large".to_string())?
        }
        [hours, mins, secs] => {
            let h = parse_uint(hours)?;
            let m = parse_under_60(mins)?;
            let s = parse_under_60(secs)?;
            h.checked_mul(3600)
                .and_then(|v| v.checked_add(m * 60 + s))
                .ok_or_else(|| "Timestamp is too large".to_string())?
        }
        _ => return Err("Use SS, MM:SS, or HH:MM:SS".to_string()),
    };
    Ok(Some((total_secs, format_timestamp(total_secs))))
}

fn parse_uint(raw: &str) -> Result<u64, String> {
    if raw.is_empty() || !raw.chars().all(|c| c.is_ascii_digit()) {
        return Err("Use digits in SS, MM:SS, or HH:MM:SS".to_string());
    }
    raw.parse::<u64>()
        .map_err(|_| "Timestamp is too large".to_string())
}

fn parse_under_60(raw: &str) -> Result<u64, String> {
    let val = parse_uint(raw)?;
    if val >= 60 {
        return Err("Minutes and seconds must be under 60".to_string());
    }
    Ok(val)
}

fn format_timestamp(total_secs: u64) -> String {
    let h = total_secs / 3600;
    let m = (total_secs % 3600) / 60;
    let s = total_secs % 60;
    if h > 0 {
        format!("{h:02}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_cookie_browsers_and_formats_ytdlp_args() {
        assert_eq!(CookieBrowser::Chrome.as_ytdlp_arg(), "chrome");
        assert_eq!(CookieBrowser::Firefox.display_label(), "Firefox");
        assert_eq!(CookieBrowser::Chrome.login_label(), "Login:Chrome");

        let mut cur = None;
        let mut visited = Vec::new();
        for _ in 0..7 {
            cur = CookieBrowser::cycle_next(cur);
            visited.push(cur);
            if cur.is_none() {
                break;
            }
        }
        assert_eq!(visited.first(), Some(&Some(CookieBrowser::Chrome)));
        assert_eq!(visited.last(), Some(&None));
    }

    #[test]
    fn cycles_and_parses_subtitle_modes() {
        let mut mode = SubtitleMode::Off;
        mode = mode.cycle_next();
        assert_eq!(mode, SubtitleMode::ViEn);
        assert_eq!(mode.ytdlp_langs(), Some("vi,en"));
        mode = mode.cycle_next();
        assert_eq!(mode, SubtitleMode::All);
        assert_eq!(mode.ytdlp_langs(), Some("all"));
        mode = mode.cycle_next();
        assert_eq!(mode, SubtitleMode::Off);
        assert_eq!(mode.ytdlp_langs(), None);

        assert_eq!(SubtitleMode::from_cli_arg(None), SubtitleMode::ViEn);
        assert_eq!(
            SubtitleMode::from_cli_arg(Some("ja,en")),
            SubtitleMode::Custom("ja,en".into())
        );
        assert_eq!(SubtitleMode::from_cli_arg(Some("off")), SubtitleMode::Off);
    }

    #[test]
    fn parses_and_validates_time_ranges() {
        let full = parse_time_range("1:20 - 02:45").expect("valid range");
        assert_eq!(full.start_secs, Some(80));
        assert_eq!(full.end_secs, Some(165));
        assert_eq!(full.display_label(), "01:20-02:45");
        assert_eq!(full.as_ytdlp_arg(), "*01:20-02:45");

        let open_start = parse_time_range("-90").expect("open start");
        assert_eq!(open_start.display_label(), "-01:30");
        assert_eq!(open_start.as_ytdlp_arg(), "*00:00-01:30");

        let open_end = parse_time_range("1:02:03-").expect("open end");
        assert_eq!(open_end.display_label(), "01:02:03-");
        assert_eq!(open_end.as_ytdlp_arg(), "*01:02:03-inf");

        assert!(parse_time_range("").is_err());
        assert!(parse_time_range("01:20").is_err());
        assert!(parse_time_range("-").is_err());
        assert!(parse_time_range("01:60-02:00").is_err());
        assert!(parse_time_range("02:00-01:00").is_err());
        assert!(parse_time_range("01:00-01:00").is_err());
        assert!(parse_time_range("1:2:3-1:2:4").is_ok());
        assert!(parse_time_range("1:2:3-4").is_err());
        assert!(parse_time_range("1:2:3:4-5").is_err());
    }
}
