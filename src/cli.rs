use std::path::PathBuf;

use clap::Parser;

use crate::core::options::CookieBrowser;
use crate::core::theme::ThemeMode;

/// Command-line interface for `pakuru`.
#[derive(Debug, Parser, PartialEq, Eq)]
#[command(
    name = "pakuru",
    version,
    disable_version_flag = true,
    about = "Pakuru any video · Paste · Pakuru · Done!",
    after_help = "Powered by yt-dlp — YouTube, X, Instagram, Threads, TikTok & 1800+ sites."
)]
pub struct Cli {
    /// Video or playlist URL to download
    pub url: Option<String>,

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

    /// Skip the picker and download best available MP4 directly (scriptable mode)
    #[arg(long, conflicts_with_all = ["mp3", "wav"])]
    pub best: bool,

    /// Skip the picker and download audio-only MP3 directly (scriptable mode)
    #[arg(long, conflicts_with_all = ["best", "wav"])]
    pub mp3: bool,

    /// Skip the picker and download audio-only WAV directly (scriptable mode)
    #[arg(long, conflicts_with_all = ["best", "mp3"])]
    pub wav: bool,

    /// Treat hybrid video+playlist URLs as a playlist in scriptable mode
    #[arg(long, conflicts_with = "no_playlist")]
    pub playlist: bool,

    /// Download only the single video even if the URL references a playlist
    #[arg(long, conflicts_with = "playlist")]
    pub no_playlist: bool,

    /// Update pakuru and the bundled yt-dlp binary
    #[arg(long)]
    pub update: bool,

    /// Show version
    #[arg(short = 'v', long = "version", action = clap::ArgAction::Version)]
    pub version_flag: Option<bool>,
}

impl Cli {
    /// Returns true when running in scriptable non-TUI mode (`--best`, `--mp3`, or `--wav`).
    pub fn is_headless(&self) -> bool {
        self.best || self.mp3 || self.wav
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
        assert_eq!(cli.url.as_deref(), Some("https://example.com/video"));
    }

    #[test]
    fn parses_equals_theme_option_after_url() {
        let cli = Cli::try_parse_from(["pakuru", "https://example.com/video", "--theme=dark"])
            .expect("should parse");
        assert_eq!(cli.theme, Some(ThemeMode::Dark));
        assert_eq!(cli.url.as_deref(), Some("https://example.com/video"));
    }

    #[test]
    fn rejects_missing_invalid_unknown_and_extra_positional() {
        assert!(Cli::try_parse_from(["pakuru", "--theme"]).is_err());
        assert!(Cli::try_parse_from(["pakuru", "--theme", "sepia"]).is_err());
        assert!(Cli::try_parse_from(["pakuru", "--wat"]).is_err());
        assert!(Cli::try_parse_from(["pakuru", "one", "two"]).is_err());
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
        assert_eq!(power.url.as_deref(), Some("https://example.com/v"));

        let custom_subs =
            Cli::try_parse_from(["pakuru", "--best", "--subs=all", "https://example.com/v"])
                .expect("should parse custom subs");
        assert_eq!(custom_subs.subs.as_deref(), Some("all"));

        assert!(Cli::try_parse_from(["pakuru", "--best", "--mp3", "https://example.com"]).is_err());
        assert!(Cli::try_parse_from(["pakuru", "--best", "--wav", "https://example.com"]).is_err());
        assert!(Cli::try_parse_from(["pakuru", "--mp3", "--wav", "https://example.com"]).is_err());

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
