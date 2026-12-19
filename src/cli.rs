use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use clap::Parser;

use crate::core::history::PersistedState;
use crate::core::options::{
    ContainerMode, CookieBrowser, FilenameTemplate, PresetMode, SponsorBlockMode, SubtitleMode,
};
use crate::core::theme::ThemeMode;

/// Preferences merged from CLI flags and persisted `state.json`.
#[derive(Debug, Clone)]
pub struct ResolvedLaunchPrefs {
    pub theme: ThemeMode,
    pub cookies: Option<CookieBrowser>,
    pub out_dir: PathBuf,
    pub out_dir_overridden: bool,
    pub embed_tags: bool,
    pub container: ContainerMode,
    pub playlist_subfolder: bool,
    pub filename_template: FilenameTemplate,
    pub subs: SubtitleMode,
    pub sponsorblock: SponsorBlockMode,
    pub preset: PresetMode,
    pub force_ipv4: bool,
    pub use_archive: bool,
    pub split_chapters: bool,
}

/// Command-line interface for `pakuru`.
#[derive(Debug, Parser, PartialEq, Eq)]
#[command(
    name = "pakuru",
    version,
    disable_version_flag = true,
    about = "Grab any video or audio · No ads · No bloat",
    after_help = "Powered by yt-dlp — supports YouTube, X, Instagram, TikTok, and 1,800+ sites."
)]
pub struct Cli {
    /// One or more video or playlist URLs
    #[arg(value_name = "URL")]
    pub urls: Vec<String>,

    /// Read newline-separated URLs from a file (skipping blank lines and # comments)
    #[arg(short = 'B', long = "batch-file", value_name = "FILE")]
    pub batch_file: Option<PathBuf>,

    /// Color theme for this run (defaults to saved preference or auto)
    #[arg(long, value_enum)]
    pub theme: Option<ThemeMode>,

    /// Read cookies from a browser (chrome, firefox, edge, brave, safari)
    #[arg(long = "cookies-from-browser", value_enum, value_name = "BROWSER")]
    pub cookies_from_browser: Option<CookieBrowser>,

    /// Download and embed subtitles (defaults to vi,en; pass --subs=LANGS to customize)
    #[arg(
        long,
        value_name = "LANGS",
        num_args = 0..=1,
        default_missing_value = "vi,en",
        require_equals = true
    )]
    pub subs: Option<String>,

    /// Cut a time range (e.g. 01:20-02:45)
    #[arg(long, value_name = "RANGE")]
    pub section: Option<String>,

    /// Output directory
    #[arg(short = 'o', long = "output", value_name = "DIR")]
    pub output: Option<PathBuf>,

    /// Preferred output container for video (mp4, mkv, or best)
    #[arg(long, value_enum)]
    pub container: Option<ContainerMode>,

    /// Remove SponsorBlock segments (defaults to sponsor; pass --sponsorblock=CATEGORIES)
    #[arg(
        long,
        value_name = "CATEGORIES",
        num_args = 0..=1,
        default_missing_value = "sponsor",
        require_equals = true
    )]
    pub sponsorblock: Option<String>,

    /// Embed metadata and cover art tags (enabled by default)
    #[arg(long, conflicts_with = "no_tags")]
    pub tags: bool,

    /// Disable embedding metadata and cover art tags
    #[arg(long = "no-tags", conflicts_with = "tags")]
    pub no_tags: bool,

    /// Group playlist/batch items into a named subfolder under the output directory
    #[arg(long = "playlist-dir", conflicts_with = "no_playlist_dir")]
    pub playlist_dir: bool,

    /// Keep playlist/batch items flat in the output directory
    #[arg(long = "no-playlist-dir", conflicts_with = "playlist_dir")]
    pub no_playlist_dir: bool,

    /// Filename template preset (title, uploader, date) or custom yt-dlp -o pattern
    #[arg(short = 'N', long = "output-template", value_name = "TEMPLATE")]
    pub output_template: Option<String>,

    /// Skip the picker and download best available video directly (scriptable mode)
    #[arg(long, conflicts_with_all = ["mp3", "m4a", "flac", "wav"])]
    pub best: bool,

    /// Skip the picker and download audio-only MP3 directly (scriptable mode)
    #[arg(long, conflicts_with_all = ["best", "m4a", "flac", "wav"])]
    pub mp3: bool,

    /// Skip the picker and download audio-only M4A directly (scriptable mode)
    #[arg(long, conflicts_with_all = ["best", "mp3", "flac", "wav"])]
    pub m4a: bool,

    /// Skip the picker and download audio-only FLAC directly (scriptable mode)
    #[arg(long, conflicts_with_all = ["best", "mp3", "m4a", "wav"])]
    pub flac: bool,

    /// Skip the picker and download audio-only WAV directly (scriptable mode)
    #[arg(long, conflicts_with_all = ["best", "mp3", "m4a", "flac"])]
    pub wav: bool,

    /// Treat hybrid video+playlist URLs as a playlist in scriptable mode
    #[arg(long, conflicts_with = "no_playlist")]
    pub playlist: bool,

    /// Download only the single video even if the URL references a playlist
    #[arg(long, conflicts_with = "playlist")]
    pub no_playlist: bool,

    /// Apply a saved option preset (quick, music, archive, or custom)
    #[arg(long, value_enum)]
    pub preset: Option<PresetMode>,

    /// Track downloaded IDs in ~/.config/pakuru/archive.txt to skip duplicates
    #[arg(long)]
    pub archive: bool,

    /// Split downloaded media into separate files by embedded chapters
    #[arg(long = "split-chapters")]
    pub split_chapters: bool,

    /// Force connections over IPv4 (helps on broken IPv6 or reset connections)
    #[arg(short = '4', long = "force-ipv4")]
    pub force_ipv4: bool,

    /// Update pakuru and the bundled yt-dlp binary
    #[arg(long)]
    pub update: bool,

    /// Check environment, tools, paths, and terminal compatibility
    #[arg(long)]
    pub doctor: bool,

    /// Show version
    #[arg(short = 'v', long = "version", action = clap::ArgAction::Version)]
    pub version_flag: Option<bool>,
}

impl Cli {
    /// Returns true when running in scriptable non-TUI mode (`--best`, `--mp3`, `--m4a`, `--flac`, or `--wav`).
    pub fn is_headless(&self) -> bool {
        self.best || self.mp3 || self.m4a || self.flac || self.wav
    }

    /// Collects positional URLs plus optional `-B`/`--batch-file` lines, trimmed and deduped in order.
    pub fn collect_urls(&self) -> Result<Vec<String>> {
        let mut all = Vec::new();
        for url in &self.urls {
            push_unique_url(&mut all, url);
        }
        if let Some(path) = self.batch_file.as_deref() {
            for url in load_batch_file_urls(path)? {
                push_unique_url(&mut all, &url);
            }
        }
        Ok(all)
    }

    /// Resolves effective runtime options from CLI overrides plus persisted user state.
    pub fn resolve_prefs(
        &self,
        persisted: &PersistedState,
        default_dir: PathBuf,
    ) -> ResolvedLaunchPrefs {
        let preset = self.preset.or(persisted.preset).unwrap_or_default();
        let preset_cfg = self.preset.and_then(PresetMode::config);

        let embed_tags = if self.no_tags {
            false
        } else if self.tags {
            true
        } else if let Some(ref cfg) = preset_cfg {
            cfg.embed_tags
        } else {
            persisted.embed_tags.unwrap_or(true)
        };
        let playlist_subfolder = if self.playlist_dir {
            true
        } else if self.no_playlist_dir {
            false
        } else if let Some(ref cfg) = preset_cfg {
            cfg.playlist_subfolder
        } else {
            persisted.playlist_subfolder.unwrap_or(false)
        };
        let filename_template = self
            .output_template
            .as_deref()
            .map(FilenameTemplate::from_cli_arg)
            .or_else(|| preset_cfg.as_ref().map(|c| c.filename_template.clone()))
            .or_else(|| persisted.filename_template.clone())
            .unwrap_or_default();
        let subs = self
            .subs
            .as_deref()
            .map(|s| SubtitleMode::from_cli_arg(Some(s)))
            .or_else(|| preset_cfg.as_ref().map(|c| c.subtitles.clone()))
            .unwrap_or_default();
        let sponsorblock = self
            .sponsorblock
            .as_deref()
            .map(|s| SponsorBlockMode::from_cli_arg(Some(s)))
            .or_else(|| preset_cfg.as_ref().map(|c| c.sponsorblock.clone()))
            .unwrap_or_default();
        let container = self
            .container
            .or_else(|| preset_cfg.as_ref().map(|c| c.container))
            .or(persisted.container)
            .unwrap_or_default();

        ResolvedLaunchPrefs {
            theme: self.theme.or(persisted.theme).unwrap_or(ThemeMode::Auto),
            cookies: self.cookies_from_browser.or(persisted.cookies_browser),
            out_dir_overridden: self.output.is_some(),
            out_dir: self
                .output
                .clone()
                .or_else(|| persisted.default_out_dir.clone())
                .unwrap_or(default_dir),
            embed_tags,
            container,
            playlist_subfolder,
            filename_template,
            subs,
            sponsorblock,
            preset,
            force_ipv4: self.force_ipv4,
            use_archive: self.archive,
            split_chapters: self.split_chapters,
        }
    }
}

pub fn load_batch_file_urls(path: &Path) -> Result<Vec<String>> {
    let raw = fs::read_to_string(path)
        .with_context(|| format!("Failed to read batch file {}", path.display()))?;
    Ok(parse_batch_url_lines(&raw))
}

pub fn parse_batch_url_lines(raw: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        push_unique_url(&mut urls, trimmed);
    }
    urls
}

fn push_unique_url(out: &mut Vec<String>, raw: &str) {
    let trimmed = raw.trim();
    if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
        out.push(trimmed.to_string());
    }
}

#[cfg(test)]
mod tests {
    use clap::error::ErrorKind;

    use super::*;

    #[test]
    fn parses_url_and_spaced_theme_option() {
        let cli = Cli::try_parse_from(["pakuru", "--theme", "light", "https://example.com/video"])
            .expect("should parse");
        assert_eq!(cli.theme, Some(ThemeMode::Light));
        assert_eq!(cli.urls, vec!["https://example.com/video"]);
    }

    #[test]
    fn parses_equals_theme_option_after_url() {
        let cli = Cli::try_parse_from(["pakuru", "https://example.com/video", "--theme=dark"])
            .expect("should parse");
        assert_eq!(cli.theme, Some(ThemeMode::Dark));
        assert_eq!(cli.urls, vec!["https://example.com/video"]);
    }

    #[test]
    fn rejects_missing_invalid_and_unknown_options() {
        assert!(Cli::try_parse_from(["pakuru", "--theme"]).is_err());
        assert!(Cli::try_parse_from(["pakuru", "--theme", "sepia"]).is_err());
        assert!(Cli::try_parse_from(["pakuru", "--wat"]).is_err());
        let multi = Cli::try_parse_from(["pakuru", "one", "two"]).expect("multi url");
        assert_eq!(multi.urls, vec!["one", "two"]);
    }

    #[test]
    fn supports_help_and_lowercase_v_version_flags() {
        let help = Cli::try_parse_from(["pakuru", "-h"]).unwrap_err();
        assert_eq!(help.kind(), ErrorKind::DisplayHelp);

        let help_long = Cli::try_parse_from(["pakuru", "--help"]).unwrap_err();
        assert_eq!(help_long.kind(), ErrorKind::DisplayHelp);

        let ver = Cli::try_parse_from(["pakuru", "-v"]).unwrap_err();
        assert_eq!(ver.kind(), ErrorKind::DisplayVersion);

        let ver_long = Cli::try_parse_from(["pakuru", "--version"]).unwrap_err();
        assert_eq!(ver_long.kind(), ErrorKind::DisplayVersion);
    }

    #[test]
    fn parses_roadmap_flags_and_enforces_conflicts() {
        let best = Cli::try_parse_from([
            "pakuru",
            "-o",
            "/tmp/out",
            "--best",
            "--no-playlist",
            "https://example.com/v",
        ])
        .expect("should parse");
        assert!(best.best);
        assert!(!best.mp3);
        assert!(best.no_playlist);
        assert!(best.is_headless());
        assert_eq!(best.output, Some(PathBuf::from("/tmp/out")));

        let mp3 = Cli::try_parse_from([
            "pakuru",
            "--output=/tmp/music",
            "--mp3",
            "--playlist",
            "https://example.com/p",
        ])
        .expect("should parse");
        assert!(mp3.mp3);
        assert!(mp3.playlist);
        assert!(mp3.is_headless());

        let update = Cli::try_parse_from(["pakuru", "--update"]).expect("should parse");
        assert!(update.update);
        assert!(!update.is_headless());

        let power = Cli::try_parse_from([
            "pakuru",
            "--best",
            "--cookies-from-browser",
            "chrome",
            "--subs",
            "--section",
            "01:20-02:45",
            "https://example.com/v",
        ])
        .expect("should parse power flags");
        assert_eq!(power.cookies_from_browser, Some(CookieBrowser::Chrome));
        assert_eq!(power.subs.as_deref(), Some("vi,en"));
        assert_eq!(power.section.as_deref(), Some("01:20-02:45"));
        assert_eq!(power.urls, vec!["https://example.com/v"]);

        let custom_subs =
            Cli::try_parse_from(["pakuru", "--best", "--subs=all", "https://example.com/v"])
                .expect("should parse custom subs");
        assert_eq!(custom_subs.subs.as_deref(), Some("all"));

        assert!(Cli::try_parse_from(["pakuru", "--best", "--mp3", "https://example.com"]).is_err());
        assert!(Cli::try_parse_from(["pakuru", "--best", "--m4a", "https://example.com"]).is_err());
        assert!(
            Cli::try_parse_from(["pakuru", "--best", "--flac", "https://example.com"]).is_err()
        );
        assert!(Cli::try_parse_from(["pakuru", "--best", "--wav", "https://example.com"]).is_err());
        assert!(Cli::try_parse_from(["pakuru", "--mp3", "--wav", "https://example.com"]).is_err());
        assert!(Cli::try_parse_from(["pakuru", "--tags", "--no-tags"]).is_err());

        let m4a = Cli::try_parse_from(["pakuru", "--m4a", "https://example.com/audio"]).unwrap();
        assert!(m4a.m4a);
        assert!(m4a.is_headless());

        let flac = Cli::try_parse_from([
            "pakuru",
            "--flac",
            "--no-tags",
            "--sponsorblock=sponsor,intro",
            "--playlist-dir",
            "--output-template",
            "uploader",
            "--container",
            "mkv",
            "-B",
            "urls.txt",
        ])
        .unwrap();
        assert!(flac.flac);
        assert!(flac.no_tags);
        assert!(flac.playlist_dir);
        assert_eq!(flac.container, Some(ContainerMode::Mkv));
        assert_eq!(flac.sponsorblock.as_deref(), Some("sponsor,intro"));
        assert_eq!(flac.output_template.as_deref(), Some("uploader"));
        assert_eq!(flac.batch_file, Some(PathBuf::from("urls.txt")));

        let doctor = Cli::try_parse_from(["pakuru", "--doctor"]).unwrap();
        assert!(doctor.doctor);
        assert!(!doctor.is_headless());

        let v4_cli = Cli::try_parse_from([
            "pakuru",
            "--preset",
            "archive",
            "--archive",
            "--split-chapters",
            "-4",
            "https://example.com/v",
        ])
        .unwrap();
        let prefs = v4_cli.resolve_prefs(&PersistedState::default(), PathBuf::from("/tmp"));
        assert_eq!(prefs.preset, PresetMode::Archive);
        assert_eq!(prefs.container, ContainerMode::Mkv);
        assert_eq!(prefs.subs, SubtitleMode::ViEn);
        assert!(prefs.playlist_subfolder);
        assert!(prefs.use_archive);
        assert!(prefs.split_chapters);
        assert!(prefs.force_ipv4);

        let lines = parse_batch_url_lines(
            "# comment\n\nhttps://youtu.be/1\n  https://youtu.be/2  \nhttps://youtu.be/1\n",
        );
        assert_eq!(lines, vec!["https://youtu.be/1", "https://youtu.be/2"]);

        let wav = Cli::try_parse_from(["pakuru", "--wav", "https://example.com/audio"]).unwrap();
        assert!(wav.wav);
        assert!(!wav.best);
        assert!(!wav.mp3);
        assert!(wav.is_headless());
        assert!(
            Cli::try_parse_from([
                "pakuru",
                "--playlist",
                "--no-playlist",
                "https://example.com"
            ])
            .is_err()
        );
    }
}
