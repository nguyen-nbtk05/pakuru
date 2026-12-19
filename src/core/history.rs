use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::core::options::{ContainerMode, CookieBrowser, FilenameTemplate, PresetMode};
use crate::core::platforms::{detect_platform, extract_canonical_media_key};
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
    #[serde(default)]
    pub embed_tags: Option<bool>,
    #[serde(default)]
    pub container: Option<ContainerMode>,
    #[serde(default)]
    pub playlist_subfolder: Option<bool>,
    #[serde(default)]
    pub filename_template: Option<FilenameTemplate>,
    #[serde(default)]
    pub preset: Option<PresetMode>,
}

/// Rich URL history entry (backward-compatible when reading legacy string-array `history.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default)]
    pub saved_at_unix: u64,
}

impl HistoryEntry {
    pub fn display_platform(&self) -> String {
        self.platform
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| detect_platform(&self.url).label.into_owned())
    }

    pub fn matches_query(&self, query: &str) -> bool {
        let tokens: Vec<String> = query
            .split_whitespace()
            .map(|t| t.to_ascii_lowercase())
            .filter(|t| !t.is_empty())
            .collect();
        if tokens.is_empty() {
            return true;
        }
        let haystack_url = self.url.to_ascii_lowercase();
        let haystack_title = self
            .title
            .as_deref()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let haystack_platform = self.display_platform().to_ascii_lowercase();
        tokens.iter().all(|tok| {
            haystack_title.contains(tok)
                || haystack_platform.contains(tok)
                || haystack_url.contains(tok)
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawHistoryItem {
    Url(String),
    Entry(HistoryEntry),
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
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

pub fn archive_file_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("archive.txt"))
}

pub fn downloaded_keys_set(entries: &[HistoryEntry]) -> HashSet<String> {
    entries
        .iter()
        .map(|entry| extract_canonical_media_key(&entry.url))
        .collect()
}

pub fn load_history_entries() -> Vec<HistoryEntry> {
    history_file_path()
        .map(|p| load_history_entries_from(&p))
        .unwrap_or_default()
}

pub fn load_history_entries_from(path: &Path) -> Vec<HistoryEntry> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(items) = serde_json::from_str::<Vec<RawHistoryItem>>(&raw) else {
        return Vec::new();
    };
    let mut entries = Vec::with_capacity(items.len());
    for item in items {
        let entry = match item {
            RawHistoryItem::Url(u) => HistoryEntry {
                url: u,
                title: None,
                platform: None,
                saved_at_unix: 0,
            },
            RawHistoryItem::Entry(e) => e,
        };
        let url = entry.url.trim();
        if url.is_empty()
            || entries
                .iter()
                .any(|existing: &HistoryEntry| existing.url == url)
        {
            continue;
        }
        entries.push(HistoryEntry {
            url: url.to_string(),
            title: entry
                .title
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty()),
            platform: entry
                .platform
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty()),
            saved_at_unix: entry.saved_at_unix,
        });
    }
    entries.truncate(HISTORY_LIMIT);
    entries
}

fn write_history_entries(path: &Path, entries: &[HistoryEntry]) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut json) = serde_json::to_string_pretty(entries) {
        json.push('\n');
        let _ = fs::write(path, json);
    }
}

/// Prepends `url` (deduped, newest-first, capped at 50) with optional title/platform and persists it best-effort.
pub fn add_history_entry(
    url: &str,
    title: Option<&str>,
    platform: Option<&str>,
) -> Vec<HistoryEntry> {
    let ts = now_unix();
    let Some(path) = history_file_path() else {
        return vec![HistoryEntry {
            url: url.trim().to_string(),
            title: title
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            platform: platform
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            saved_at_unix: ts,
        }];
    };
    add_history_entry_at(&path, url, title, platform, ts)
}

pub fn add_history_entry_at(
    path: &Path,
    url: &str,
    title: Option<&str>,
    platform: Option<&str>,
    now: u64,
) -> Vec<HistoryEntry> {
    let trimmed_url = url.trim();
    if trimmed_url.is_empty() {
        return load_history_entries_from(path);
    }
    let mut existing = load_history_entries_from(path);
    let prior = existing
        .iter()
        .position(|item| item.url == trimmed_url)
        .map(|idx| existing.remove(idx));

    let clean_title = title
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| prior.as_ref().and_then(|p| p.title.clone()));
    let clean_platform = platform
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| prior.as_ref().and_then(|p| p.platform.clone()));

    let mut next = Vec::with_capacity((existing.len() + 1).min(HISTORY_LIMIT));
    next.push(HistoryEntry {
        url: trimmed_url.to_string(),
        title: clean_title,
        platform: clean_platform,
        saved_at_unix: now,
    });
    for item in existing {
        if next.len() >= HISTORY_LIMIT {
            break;
        }
        next.push(item);
    }
    write_history_entries(path, &next);
    next
}

pub fn remove_history_entry(url: &str) -> Vec<HistoryEntry> {
    let Some(path) = history_file_path() else {
        return Vec::new();
    };
    remove_history_entry_at(&path, url)
}

pub fn remove_history_entry_at(path: &Path, url: &str) -> Vec<HistoryEntry> {
    let mut entries = load_history_entries_from(path);
    entries.retain(|entry| entry.url != url);
    write_history_entries(path, &entries);
    entries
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

fn update_state_at(path: &Path, mutate: impl FnOnce(&mut PersistedState)) {
    let mut state = load_state_from(path);
    mutate(&mut state);
    save_state_to(path, &state);
}

pub fn save_theme_preference(mode: ThemeMode) {
    if let Some(path) = state_file_path() {
        save_theme_preference_at(&path, mode);
    }
}

pub fn save_theme_preference_at(path: &Path, mode: ThemeMode) {
    update_state_at(path, |s| s.theme = Some(mode));
}

pub fn save_cookies_preference(browser: Option<CookieBrowser>) {
    if let Some(path) = state_file_path() {
        save_cookies_preference_at(&path, browser);
    }
}

pub fn save_cookies_preference_at(path: &Path, browser: Option<CookieBrowser>) {
    update_state_at(path, |s| s.cookies_browser = browser);
}

pub fn save_out_dir_preference(out_dir: &Path) {
    if let Some(path) = state_file_path() {
        save_out_dir_preference_at(&path, out_dir);
    }
}

pub fn save_out_dir_preference_at(path: &Path, out_dir: &Path) {
    update_state_at(path, |s| s.default_out_dir = Some(out_dir.to_path_buf()));
}

pub fn save_embed_tags_preference(enabled: bool) {
    if let Some(path) = state_file_path() {
        save_embed_tags_preference_at(&path, enabled);
    }
}

pub fn save_embed_tags_preference_at(path: &Path, enabled: bool) {
    update_state_at(path, |s| s.embed_tags = Some(enabled));
}

pub fn save_container_preference(container: ContainerMode) {
    if let Some(path) = state_file_path() {
        save_container_preference_at(&path, container);
    }
}

pub fn save_container_preference_at(path: &Path, container: ContainerMode) {
    update_state_at(path, |s| s.container = Some(container));
}

pub fn save_playlist_subfolder_preference(enabled: bool) {
    if let Some(path) = state_file_path() {
        save_playlist_subfolder_preference_at(&path, enabled);
    }
}

pub fn save_playlist_subfolder_preference_at(path: &Path, enabled: bool) {
    update_state_at(path, |s| s.playlist_subfolder = Some(enabled));
}

pub fn save_filename_template_preference(template: &FilenameTemplate) {
    if let Some(path) = state_file_path() {
        save_filename_template_preference_at(&path, template);
    }
}

pub fn save_filename_template_preference_at(path: &Path, template: &FilenameTemplate) {
    update_state_at(path, |s| s.filename_template = Some(template.clone()));
}

pub fn save_preset_preference(preset: PresetMode) {
    if let Some(path) = state_file_path() {
        save_preset_preference_at(&path, preset);
    }
}

pub fn save_preset_preference_at(path: &Path, preset: PresetMode) {
    update_state_at(path, |s| s.preset = Some(preset));
}

pub fn save_pakuru_update_state(checked_unix: u64, latest_version: Option<String>) {
    if let Some(path) = state_file_path() {
        save_pakuru_update_state_at(&path, checked_unix, latest_version);
    }
}

pub fn save_pakuru_update_state_at(path: &Path, checked_unix: u64, latest_version: Option<String>) {
    update_state_at(path, |s| {
        s.last_pakuru_update_check_unix = checked_unix;
        if latest_version.is_some() {
            s.latest_pakuru_version = latest_version;
        }
    });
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

        assert!(load_history_entries_from(&file).is_empty());

        for i in 0..55 {
            add_history_entry_at(
                &file,
                &format!("https://example.com/{i}"),
                None,
                None,
                i as u64,
            );
        }
        let after_55 = load_history_entries_from(&file);
        assert_eq!(after_55.len(), 50);
        assert_eq!(after_55[0].url, "https://example.com/54");
        assert_eq!(after_55[49].url, "https://example.com/5");

        // Adding an existing URL moves it to the top without creating duplicates.
        let deduped = add_history_entry_at(&file, "https://example.com/10", None, None, 999);
        assert_eq!(deduped.len(), 50);
        assert_eq!(deduped[0].url, "https://example.com/10");
        assert_eq!(
            deduped
                .iter()
                .filter(|u| u.url == "https://example.com/10")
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
            embed_tags: Some(true),
            container: Some(ContainerMode::Mkv),
            playlist_subfolder: Some(true),
            filename_template: Some(FilenameTemplate::UploaderTitle),
            preset: Some(PresetMode::Archive),
        };
        save_state_to(&file, &state);
        assert_eq!(load_state_from(&file), state);

        // Updating preferences preserves existing fields and handles legacy files.
        save_theme_preference_at(&file, ThemeMode::Light);
        save_cookies_preference_at(&file, Some(CookieBrowser::Firefox));
        save_out_dir_preference_at(&file, Path::new("/tmp/music"));
        save_embed_tags_preference_at(&file, false);
        save_container_preference_at(&file, ContainerMode::Best);
        save_playlist_subfolder_preference_at(&file, false);
        save_filename_template_preference_at(&file, &FilenameTemplate::DateTitle);
        save_preset_preference_at(&file, PresetMode::Music);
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
        assert_eq!(updated.embed_tags, Some(false));
        assert_eq!(updated.container, Some(ContainerMode::Best));
        assert_eq!(updated.playlist_subfolder, Some(false));
        assert_eq!(updated.filename_template, Some(FilenameTemplate::DateTitle));
        assert_eq!(updated.preset, Some(PresetMode::Music));

        let legacy = dir.join("legacy-state.json");
        fs::write(&legacy, "{\"last_ytdlp_update_check_unix\": 42}\n").unwrap();
        let loaded_legacy = load_state_from(&legacy);
        assert_eq!(loaded_legacy.last_ytdlp_update_check_unix, 42);
        assert_eq!(loaded_legacy.last_pakuru_update_check_unix, 0);
        assert_eq!(loaded_legacy.latest_pakuru_version, None);
        assert_eq!(loaded_legacy.theme, None);
        assert_eq!(loaded_legacy.cookies_browser, None);
        assert_eq!(loaded_legacy.default_out_dir, None);
        assert_eq!(loaded_legacy.embed_tags, None);
        assert_eq!(loaded_legacy.container, None);
        assert_eq!(loaded_legacy.playlist_subfolder, None);
        assert_eq!(loaded_legacy.filename_template, None);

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

    #[test]
    fn loads_legacy_strings_preserves_metadata_and_matches_queries() {
        let dir = temp_path("rich-history");
        let file = dir.join("history.json");

        fs::write(
            &file,
            "[\"https://youtu.be/abc123\", \"https://x.com/user/status/1\"]\n",
        )
        .unwrap();
        let legacy = load_history_entries_from(&file);
        assert_eq!(legacy.len(), 2);
        assert_eq!(legacy[0].url, "https://youtu.be/abc123");
        assert_eq!(legacy[0].display_platform(), "YouTube");

        add_history_entry_at(
            &file,
            "https://youtu.be/abc123",
            Some("Lo-fi Beats"),
            Some("YouTube"),
            100,
        );
        // Updating without title preserves existing metadata.
        add_history_entry_at(&file, "https://youtu.be/abc123", None, None, 200);
        let updated = load_history_entries_from(&file);
        assert_eq!(updated[0].title.as_deref(), Some("Lo-fi Beats"));
        assert_eq!(updated[0].platform.as_deref(), Some("YouTube"));
        assert_eq!(updated[0].saved_at_unix, 200);
        assert!(updated[0].matches_query("youtube lo-fi"));
        assert!(!updated[0].matches_query("tiktok"));

        let removed = remove_history_entry_at(&file, "https://youtu.be/abc123");
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0].url, "https://x.com/user/status/1");

        let _ = fs::remove_dir_all(&dir);
    }
}
