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
    pub fn from_seconds(start_secs: u64, end_secs: u64) -> Self {
        Self {
            start_secs: Some(start_secs),
            end_secs: Some(end_secs),
            start_display: Some(format_timestamp(start_secs)),
            end_display: Some(format_timestamp(end_secs)),
        }
    }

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

/// Preferred output container format for video downloads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, clap::ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContainerMode {
    #[default]
    Mp4,
    Mkv,
    Best,
}

impl ContainerMode {
    pub const fn cycle_next(self) -> Self {
        match self {
            Self::Mp4 => Self::Mkv,
            Self::Mkv => Self::Best,
            Self::Best => Self::Mp4,
        }
    }

    pub const fn display_label(self) -> &'static str {
        match self {
            Self::Mp4 => "MP4",
            Self::Mkv => "MKV",
            Self::Best => "BEST",
        }
    }

    pub const fn ytdlp_merge_format(self) -> Option<&'static str> {
        match self {
            Self::Mp4 => Some("mp4"),
            Self::Mkv => Some("mkv"),
            Self::Best => None,
        }
    }
}

/// SponsorBlock segment removal mode via `yt-dlp --sponsorblock-remove`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SponsorBlockMode {
    #[default]
    Off,
    Sponsors,
    All,
    Custom(String),
}

impl SponsorBlockMode {
    pub fn cycle_next(&self) -> Self {
        match self {
            Self::Off => Self::Sponsors,
            Self::Sponsors => Self::All,
            Self::All | Self::Custom(_) => Self::Off,
        }
    }

    pub fn from_cli_arg(value: Option<&str>) -> Self {
        let Some(raw) = value.map(str::trim).filter(|s| !s.is_empty()) else {
            return Self::Sponsors;
        };
        match raw.to_ascii_lowercase().as_str() {
            "off" | "none" | "false" | "0" => Self::Off,
            "sponsor" | "sponsors" => Self::Sponsors,
            "all" | "default" => Self::All,
            _ => Self::Custom(raw.to_string()),
        }
    }

    pub fn ytdlp_categories(&self) -> Option<&str> {
        match self {
            Self::Off => None,
            Self::Sponsors => Some("sponsor"),
            Self::All => Some("all"),
            Self::Custom(cats) => Some(cats.as_str()),
        }
    }

    pub fn pill_label(&self) -> Cow<'static, str> {
        match self {
            Self::Off => Cow::Borrowed("Sponsor:off"),
            Self::Sponsors => Cow::Borrowed("Sponsor:sponsors"),
            Self::All => Cow::Borrowed("Sponsor:all"),
            Self::Custom(cats) => Cow::Owned(format!("Sponsor:{cats}")),
        }
    }
}

/// Filename template presets (or custom `yt-dlp -o` stem) for downloaded files.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilenameTemplate {
    #[default]
    Title,
    UploaderTitle,
    DateTitle,
    Custom(String),
}

impl FilenameTemplate {
    pub fn cycle_next(&self) -> Self {
        match self {
            Self::Title => Self::UploaderTitle,
            Self::UploaderTitle => Self::DateTitle,
            Self::DateTitle | Self::Custom(_) => Self::Title,
        }
    }

    pub fn from_cli_arg(value: &str) -> Self {
        let trimmed = value.trim();
        match trimmed.to_ascii_lowercase().as_str() {
            "" | "title" | "default" => Self::Title,
            "uploader" | "uploader-title" | "uploader_title" | "channel" => Self::UploaderTitle,
            "date" | "date-title" | "date_title" => Self::DateTitle,
            _ => Self::Custom(trimmed.to_string()),
        }
    }

    pub fn ytdlp_template(&self, is_playlist: bool) -> String {
        match self {
            Self::Title => {
                if is_playlist {
                    "%(title).50s-%(playlist_index)s.%(ext)s".to_string()
                } else {
                    "%(title).60s.%(ext)s".to_string()
                }
            }
            Self::UploaderTitle => {
                if is_playlist {
                    "%(playlist_index)02d - %(uploader).30s - %(title).45s.%(ext)s".to_string()
                } else {
                    "%(uploader).30s - %(title).50s.%(ext)s".to_string()
                }
            }
            Self::DateTitle => {
                if is_playlist {
                    "%(playlist_index)02d - %(upload_date>%Y-%m-%d)s - %(title).45s.%(ext)s"
                        .to_string()
                } else {
                    "%(upload_date>%Y-%m-%d)s - %(title).50s.%(ext)s".to_string()
                }
            }
            Self::Custom(tpl) => {
                if tpl.contains("%(ext)") {
                    tpl.clone()
                } else {
                    format!("{tpl}.%(ext)s")
                }
            }
        }
    }

    pub fn pill_label(&self) -> Cow<'static, str> {
        match self {
            Self::Title => Cow::Borrowed("Name:title"),
            Self::UploaderTitle => Cow::Borrowed("Name:uploader"),
            Self::DateTitle => Cow::Borrowed("Name:date"),
            Self::Custom(_) => Cow::Borrowed("Name:custom"),
        }
    }
}

/// Sanitizes a playlist or batch title into a safe single directory component across OSes.
pub fn sanitize_folder_name(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let forbidden =
            matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || ch.is_control();
        cleaned.push(if forbidden { '_' } else { ch });
    }
    let trimmed = cleaned.trim().trim_matches('.').trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        "Playlist".to_string()
    } else {
        trimmed.chars().take(64).collect()
    }
}

/// One-key combination of download options (`Quick`, `Music`, `Archive`, or `Custom`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, clap::ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PresetMode {
    #[default]
    Custom,
    Quick,
    Music,
    Archive,
}

/// Option values applied when selecting a named `PresetMode`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetConfig {
    pub container: ContainerMode,
    pub subtitles: SubtitleMode,
    pub sponsorblock: SponsorBlockMode,
    pub embed_tags: bool,
    pub playlist_subfolder: bool,
    pub filename_template: FilenameTemplate,
    pub prefer_flac: bool,
}

impl PresetMode {
    pub const fn cycle_next(self) -> Self {
        match self {
            Self::Custom => Self::Quick,
            Self::Quick => Self::Music,
            Self::Music => Self::Archive,
            Self::Archive => Self::Custom,
        }
    }

    pub const fn pill_label(self) -> &'static str {
        match self {
            Self::Custom => "Custom",
            Self::Quick => "Quick",
            Self::Music => "Music",
            Self::Archive => "Archive",
        }
    }

    pub fn config(self) -> Option<PresetConfig> {
        match self {
            Self::Custom => None,
            Self::Quick => Some(PresetConfig {
                container: ContainerMode::Mp4,
                subtitles: SubtitleMode::Off,
                sponsorblock: SponsorBlockMode::Sponsors,
                embed_tags: true,
                playlist_subfolder: false,
                filename_template: FilenameTemplate::Title,
                prefer_flac: false,
            }),
            Self::Music => Some(PresetConfig {
                container: ContainerMode::Mp4,
                subtitles: SubtitleMode::Off,
                sponsorblock: SponsorBlockMode::Off,
                embed_tags: true,
                playlist_subfolder: true,
                filename_template: FilenameTemplate::UploaderTitle,
                prefer_flac: true,
            }),
            Self::Archive => Some(PresetConfig {
                container: ContainerMode::Mkv,
                subtitles: SubtitleMode::ViEn,
                sponsorblock: SponsorBlockMode::Off,
                embed_tags: true,
                playlist_subfolder: true,
                filename_template: FilenameTemplate::DateTitle,
                prefer_flac: false,
            }),
        }
    }
}

/// Broad classification of `yt-dlp` failures used to surface targeted one-key recovery actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    NetworkReset,
    CookieLocked,
    AuthRequired,
    OutdatedExtractor,
    Unknown,
}

pub fn classify_ytdlp_error(message: &str) -> ErrorKind {
    let lower = message.to_ascii_lowercase();
    if [
        "could not copy",
        "database is locked",
        "dpapi",
        "app-bound",
        "failed to decrypt",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
        || (lower.contains("cookie") && lower.contains("permission denied"))
    {
        return ErrorKind::CookieLocked;
    }
    if [
        "connection reset",
        "connection aborted",
        "connectionreseterror",
        "transporterror",
        "timed out",
        "timeout",
        "eof occurred",
        "remote end closed",
        "temporary failure",
        "ssl:",
        "errno 104",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        return ErrorKind::NetworkReset;
    }
    if [
        "sign in",
        "signed in",
        "signin",
        "login",
        "logged in",
        "cookie",
        "not a bot",
        "age",
        "18+",
        "private",
        "member",
        "subscriber",
        "confirm you",
        "verify",
        "restricted",
        "unavailable",
        "forbidden",
        "authentication",
        "401",
        "403",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        return ErrorKind::AuthRequired;
    }
    if [
        "unable to extract",
        "signature extraction",
        "nsig extraction",
        "please report this issue",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        return ErrorKind::OutdatedExtractor;
    }
    ErrorKind::Unknown
}

pub fn format_timestamp(total_secs: u64) -> String {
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

    #[test]
    fn cycles_and_maps_container_modes() {
        let mut mode = ContainerMode::Mp4;
        assert_eq!(mode.display_label(), "MP4");
        assert_eq!(mode.ytdlp_merge_format(), Some("mp4"));
        mode = mode.cycle_next();
        assert_eq!(mode, ContainerMode::Mkv);
        assert_eq!(mode.ytdlp_merge_format(), Some("mkv"));
        mode = mode.cycle_next();
        assert_eq!(mode, ContainerMode::Best);
        assert_eq!(mode.ytdlp_merge_format(), None);
        assert_eq!(mode.cycle_next(), ContainerMode::Mp4);
    }

    #[test]
    fn cycles_and_parses_sponsorblock_modes() {
        let mut mode = SponsorBlockMode::Off;
        assert_eq!(mode.ytdlp_categories(), None);
        mode = mode.cycle_next();
        assert_eq!(mode, SponsorBlockMode::Sponsors);
        assert_eq!(mode.ytdlp_categories(), Some("sponsor"));
        mode = mode.cycle_next();
        assert_eq!(mode, SponsorBlockMode::All);
        assert_eq!(mode.ytdlp_categories(), Some("all"));
        assert_eq!(mode.cycle_next(), SponsorBlockMode::Off);

        assert_eq!(
            SponsorBlockMode::from_cli_arg(None),
            SponsorBlockMode::Sponsors
        );
        assert_eq!(
            SponsorBlockMode::from_cli_arg(Some("sponsor,intro")),
            SponsorBlockMode::Custom("sponsor,intro".into())
        );
        assert_eq!(
            SponsorBlockMode::from_cli_arg(Some("off")),
            SponsorBlockMode::Off
        );
    }

    #[test]
    fn cycles_filename_templates_and_sanitizes_folders() {
        let mut tpl = FilenameTemplate::Title;
        assert_eq!(tpl.ytdlp_template(false), "%(title).60s.%(ext)s");
        assert_eq!(
            tpl.ytdlp_template(true),
            "%(title).50s-%(playlist_index)s.%(ext)s"
        );
        tpl = tpl.cycle_next();
        assert_eq!(tpl, FilenameTemplate::UploaderTitle);
        assert_eq!(tpl.pill_label(), "Name:uploader");
        tpl = tpl.cycle_next();
        assert_eq!(tpl, FilenameTemplate::DateTitle);
        assert_eq!(tpl.pill_label(), "Name:date");
        assert_eq!(tpl.cycle_next(), FilenameTemplate::Title);

        assert_eq!(
            FilenameTemplate::from_cli_arg("%(id)s - %(title)s").ytdlp_template(false),
            "%(id)s - %(title)s.%(ext)s"
        );
        assert_eq!(
            sanitize_folder_name("  My: Bad/Playlist? "),
            "My_ Bad_Playlist_"
        );
        assert_eq!(sanitize_folder_name("..."), "Playlist");
    }

    #[test]
    fn cycles_presets_and_classifies_ytdlp_errors() {
        let mut p = PresetMode::Custom;
        assert!(p.config().is_none());
        p = p.cycle_next();
        assert_eq!(p, PresetMode::Quick);
        assert_eq!(p.config().unwrap().container, ContainerMode::Mp4);
        p = p.cycle_next();
        assert_eq!(p, PresetMode::Music);
        assert!(p.config().unwrap().prefer_flac);
        p = p.cycle_next();
        assert_eq!(p, PresetMode::Archive);
        assert_eq!(p.config().unwrap().container, ContainerMode::Mkv);
        assert_eq!(p.cycle_next(), PresetMode::Custom);

        assert_eq!(
            classify_ytdlp_error("ConnectionResetError(104, 'Connection reset by peer')"),
            ErrorKind::NetworkReset
        );
        assert_eq!(
            classify_ytdlp_error("Could not copy Chrome cookie database"),
            ErrorKind::CookieLocked
        );
        assert_eq!(
            classify_ytdlp_error("Sign in to confirm you're not a bot"),
            ErrorKind::AuthRequired
        );
        assert_eq!(
            classify_ytdlp_error("ERROR: Unable to extract uploader id; please report this issue"),
            ErrorKind::OutdatedExtractor
        );
        assert_eq!(
            classify_ytdlp_error("Some unrelated disk error"),
            ErrorKind::Unknown
        );
    }
}
