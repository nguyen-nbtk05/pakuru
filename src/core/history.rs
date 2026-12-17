use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::options::CookieBrowser;
use crate::core::theme::ThemeMode;

const HISTORY_LIMIT: usize = 50;
pub const YTDLP_UPDATE_INTERVAL_SECS: u64 = 7 * 24 * 60 * 60;
pub const PAKURU_UPDATE_INTERVAL_SECS: u64 = 24 * 60 * 60;

/// Persistent non-history metadata stored alongside `history.json`.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedState {
    #[serde(default)]
    pub last_ytdlp_update_check_unix: u64,
    #[serde(default)]
    pub last_pakuru_update_check_unix: u64,
    #[serde(default)]
    pub latest_pakuru_version: Option<String>,
    #[serde(default)]
    pub theme: Option<ThemeMode>,
    #[serde(default)]
    pub cookies_browser: Option<CookieBrowser>,
    #[serde(default)]
    pub default_out_dir: Option<PathBuf>,
}

pub fn config_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join(".config").join("pakuru"))
}

pub fn history_file_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("history.json"))
}

pub fn state_file_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("state.json"))
}

pub fn load_history() -> Vec<String> {
    history_file_path()
        .map(|p| load_history_from(&p))
        .unwrap_or_default()
}

pub fn load_history_from(path: &Path) -> Vec<String> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<String>>(&raw).unwrap_or_default()
}

/// Prepends `url` (deduped, newest-first, capped at 50) and persists it best-effort.
pub fn add_to_history(url: &str) -> Vec<String> {
    let Some(path) = history_file_path() else {
        return vec![url.to_string()];
    };
    add_to_history_at(&path, url)
}

pub fn add_to_history_at(path: &Path, url: &str) -> Vec<String> {
    let mut next = Vec::with_capacity(HISTORY_LIMIT);
    next.push(url.to_string());
    for entry in load_history_from(path) {
        if entry != url {
            next.push(entry);
            if next.len() >= HISTORY_LIMIT {
                break;
            }
        }
    }

    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut json) = serde_json::to_string_pretty(&next) {
        json.push('\n');
        let _ = fs::write(path, json);
    }
    next
}

pub fn load_state() -> PersistedState {
    state_file_path()
        .map(|p| load_state_from(&p))
        .unwrap_or_default()
}

pub fn load_state_from(path: &Path) -> PersistedState {
    let Ok(raw) = fs::read_to_string(path) else {
        return PersistedState::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

pub fn save_state(state: &PersistedState) {
    if let Some(path) = state_file_path() {
        save_state_to(&path, state);
    }
}

pub fn save_state_to(path: &Path, state: &PersistedState) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut json) = serde_json::to_string_pretty(state) {
        json.push('\n');
        let _ = fs::write(path, json);
    }
}

pub fn save_theme_preference(mode: ThemeMode) {
    if let Some(path) = state_file_path() {
        save_theme_preference_at(&path, mode);
    }
}

pub fn save_theme_preference_at(path: &Path, mode: ThemeMode) {
    let mut state = load_state_from(path);
    state.theme = Some(mode);
    save_state_to(path, &state);
}

pub fn save_cookies_preference(browser: Option<CookieBrowser>) {
    if let Some(path) = state_file_path() {
        save_cookies_preference_at(&path, browser);
    }
}

pub fn save_cookies_preference_at(path: &Path, browser: Option<CookieBrowser>) {
    let mut state = load_state_from(path);
    state.cookies_browser = browser;
    save_state_to(path, &state);
}

pub fn save_out_dir_preference(out_dir: &Path) {
    if let Some(path) = state_file_path() {
        save_out_dir_preference_at(&path, out_dir);
    }
}

pub fn save_out_dir_preference_at(path: &Path, out_dir: &Path) {
    let mut state = load_state_from(path);
    state.default_out_dir = Some(out_dir.to_path_buf());
    save_state_to(path, &state);
}

pub fn save_pakuru_update_state(checked_unix: u64, latest_version: Option<String>) {
    if let Some(path) = state_file_path() {
        save_pakuru_update_state_at(&path, checked_unix, latest_version);
    }
}

pub fn save_pakuru_update_state_at(path: &Path, checked_unix: u64, latest_version: Option<String>) {
    let mut state = load_state_from(path);
    state.last_pakuru_update_check_unix = checked_unix;
    if latest_version.is_some() {
        state.latest_pakuru_version = latest_version;
    }
    save_state_to(path, &state);
}

fn should_check_interval(now_unix: u64, last_checked_unix: u64, interval_secs: u64) -> bool {
    last_checked_unix == 0 || now_unix.saturating_sub(last_checked_unix) >= interval_secs
}

pub fn should_check_ytdlp_update(now_unix: u64, last_checked_unix: u64) -> bool {
    should_check_interval(now_unix, last_checked_unix, YTDLP_UPDATE_INTERVAL_SECS)
}

pub fn should_check_pakuru_update(now_unix: u64, last_checked_unix: u64) -> bool {
    should_check_interval(now_unix, last_checked_unix, PAKURU_UPDATE_INTERVAL_SECS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pakuru-history-test-{}-{}-{}",
            std::process::id(),
            fastrand::u64(..),
            name
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn loads_dedups_and_caps_history_at_50() {
        let dir = temp_path("history");
        let file = dir.join("history.json");

        assert!(load_history_from(&file).is_empty());

        for i in 0..55 {
            add_to_history_at(&file, &format!("https://example.com/{i}"));
        }
        let after_55 = load_history_from(&file);
        assert_eq!(after_55.len(), 50);
        assert_eq!(after_55[0], "https://example.com/54");
        assert_eq!(after_55[49], "https://example.com/5");

        // Adding an existing URL moves it to the top without creating duplicates.
        let deduped = add_to_history_at(&file, "https://example.com/10");
        assert_eq!(deduped.len(), 50);
        assert_eq!(deduped[0], "https://example.com/10");
        assert_eq!(
            deduped
                .iter()
                .filter(|u| u.as_str() == "https://example.com/10")
                .count(),
            1
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn persists_and_evaluates_ytdlp_update_state() {
        let dir = temp_path("state");
        let file = dir.join("state.json");

        assert_eq!(load_state_from(&file), PersistedState::default());

        let state = PersistedState {
            last_ytdlp_update_check_unix: 1_700_000_000,
            last_pakuru_update_check_unix: 1_700_000_500,
            latest_pakuru_version: Some("v0.2.1".to_string()),
            theme: Some(ThemeMode::Dark),
            cookies_browser: Some(CookieBrowser::Chrome),
            default_out_dir: Some(PathBuf::from("/tmp/videos")),
        };
        save_state_to(&file, &state);
        assert_eq!(load_state_from(&file), state);

        // Updating preferences preserves existing fields and handles legacy files.
        save_theme_preference_at(&file, ThemeMode::Light);
        save_cookies_preference_at(&file, Some(CookieBrowser::Firefox));
        save_out_dir_preference_at(&file, Path::new("/tmp/music"));
        save_pakuru_update_state_at(&file, 1_700_010_000, Some("v0.3.0".to_string()));
        let updated = load_state_from(&file);
        assert_eq!(updated.last_ytdlp_update_check_unix, 1_700_000_000);
        assert_eq!(updated.last_pakuru_update_check_unix, 1_700_010_000);
        assert_eq!(updated.latest_pakuru_version.as_deref(), Some("v0.3.0"));
        assert_eq!(updated.theme, Some(ThemeMode::Light));
        assert_eq!(updated.cookies_browser, Some(CookieBrowser::Firefox));
        assert_eq!(
            updated.default_out_dir.as_deref(),
            Some(Path::new("/tmp/music"))
        );

        let legacy = dir.join("legacy-state.json");
        fs::write(&legacy, "{\"last_ytdlp_update_check_unix\": 42}\n").unwrap();
        let loaded_legacy = load_state_from(&legacy);
        assert_eq!(loaded_legacy.last_ytdlp_update_check_unix, 42);
        assert_eq!(loaded_legacy.last_pakuru_update_check_unix, 0);
        assert_eq!(loaded_legacy.latest_pakuru_version, None);
        assert_eq!(loaded_legacy.theme, None);
        assert_eq!(loaded_legacy.cookies_browser, None);
        assert_eq!(loaded_legacy.default_out_dir, None);

        assert!(should_check_ytdlp_update(1_700_000_000, 0));
        assert!(!should_check_ytdlp_update(1_700_100_000, 1_700_000_000));
        assert!(should_check_ytdlp_update(
            1_700_000_000 + YTDLP_UPDATE_INTERVAL_SECS,
            1_700_000_000
        ));
        assert!(should_check_pakuru_update(1_700_000_000, 0));
        assert!(!should_check_pakuru_update(1_700_010_000, 1_700_000_000));
        assert!(should_check_pakuru_update(
            1_700_000_000 + PAKURU_UPDATE_INTERVAL_SECS,
            1_700_000_000
        ));

        let _ = fs::remove_dir_all(&dir);
    }
}
