mod input;
mod view;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ratatui_image::picker::Picker;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::core::clipboard::{read_clipboard, write_clipboard};
use crate::core::folder_picker::{NativeFolderOutcome, pick_folder_native};
use crate::core::history::{
    HistoryEntry, add_history_entry, archive_file_path, downloaded_keys_set, load_history_entries,
    remove_history_entry, save_container_preference, save_cookies_preference,
    save_embed_tags_preference, save_filename_template_preference, save_out_dir_preference,
    save_playlist_subfolder_preference, save_preset_preference, save_theme_preference,
};
use crate::core::opener::{open_file, open_folder_or_reveal};
use crate::core::options::{
    ContainerMode, CookieBrowser, FilenameTemplate, PresetMode, SponsorBlockMode, SubtitleMode,
    TimeRange, parse_time_range,
};
use crate::core::platforms::{
    Platform, detect_platform, is_hybrid_video_playlist_url, is_probably_url, strip_playlist_query,
};
use crate::core::theme::{Theme, ThemeMode};
use crate::engine::ffmpeg::ensure_ffmpeg;
use crate::engine::shrink::shrink_video_to_limit;
use crate::engine::update::{UpdateOutcome, run_update_command};
use crate::engine::ytdlp::{
    ChoiceKind, DownloadChoice, DownloadEvent, DownloadOptions, DownloadProgress, PlaylistEntry,
    ProbeMode, ProbeOutput, TempInfoJson, VideoChapter, VideoInfo, YtDlpSource, build_choices,
    build_playlist_choices, download, ensure_ytdlp, is_cancelled, probe,
};
use crate::tui::hit_map::{ClickAction, HitMap};
use crate::tui::widgets::chapter_picker::ChapterPickerState;
use crate::tui::widgets::folder_picker::{FolderActivation, FolderInputMode, FolderPickerState};
use crate::tui::widgets::history_picker::HistoryPickerState;
use crate::tui::widgets::logo::LogoAnimator;
use crate::tui::widgets::playlist_picker::PlaylistPickerState;
use crate::tui::widgets::text_input::TextInputState;
use crate::tui::widgets::thumbnail::{ReadyThumbnail, ThumbnailState, fetch_thumbnail};

const SPEED_HISTORY_CAP: usize = 64;

const SPINNER_INTERVAL: Duration = Duration::from_millis(80);
const ANIM_FRAME_INTERVAL: Duration = Duration::from_millis(33);
const LIST_REVEAL_MS: f64 = 160.0;
const DONE_PULSE_MS: u64 = 550;
const ERROR_FLASH_MS: u64 = 260;
const TOAST_MS: u64 = 2000;

/// Launch configuration passed from `main` (or tests) into `AppState`.
#[derive(Debug, Clone)]
pub struct TuiLaunchConfig {
    pub initial_urls: Vec<String>,
    pub clipboard_url: Option<String>,
    pub initial_theme_mode: ThemeMode,
    pub initial_cookies: Option<CookieBrowser>,
    pub initial_subs: SubtitleMode,
    pub initial_section: Option<TimeRange>,
    pub initial_container: ContainerMode,
    pub initial_embed_tags: bool,
    pub initial_playlist_subfolder: bool,
    pub initial_filename_template: FilenameTemplate,
    pub initial_sponsorblock: SponsorBlockMode,
    pub initial_preset: PresetMode,
    pub initial_force_ipv4: bool,
    pub initial_use_archive: bool,
    pub out_dir: PathBuf,
    pub out_dir_overridden: bool,
    pub force_no_playlist: bool,
    pub animated: bool,
    pub persist_prefs: bool,
    pub initial_update_available: Option<String>,
}

/// Result returned when the TUI exits so `main` can print downloaded file paths.
#[derive(Debug, Default, Clone)]
pub struct TuiOutcome {
    pub filepaths: Vec<PathBuf>,
    pub available_update: Option<String>,
}

/// Metadata recorded when a batch item fails so the user can retry only failed entries.
#[derive(Debug, Clone)]
pub struct FailedBatchItem {
    pub url: String,
    pub title: String,
    pub playlist_item: Option<usize>,
    pub error: String,
}

/// Asynchronous notifications sent from background probe/download tasks to the TUI loop.
#[derive(Debug)]
pub enum AppEvent {
    ProbeStatus {
        run_id: u64,
        status: String,
    },
    ProbeFinished {
        run_id: u64,
        url: String,
        ytdlp: YtDlpSource,
        result: Box<Result<ProbeOutput, String>>,
    },
    DownloadStatus {
        run_id: u64,
        message: String,
    },
    DownloadVideoStarted {
        run_id: u64,
        index: usize,
        total: usize,
        title: String,
    },
    DownloadProgress {
        run_id: u64,
        event: DownloadEvent,
    },
    DownloadRefreshing {
        run_id: u64,
    },
    DownloadFinished {
        run_id: u64,
        result: Result<Vec<PathBuf>, String>,
        failed: Vec<FailedBatchItem>,
    },
    ShrinkFinished {
        run_id: u64,
        target_mb: u64,
        result: Result<PathBuf, String>,
    },
    YtDlpUpdated {
        result: Result<String, String>,
    },
    ClipboardPolled(String),
    Toast {
        message: String,
        is_error: bool,
    },
    ThumbnailLoaded {
        thumb_id: u64,
        image: Option<Box<ReadyThumbnail>>,
    },
    NativeFolderPicked {
        request_id: u64,
        result: Result<NativeFolderOutcome, String>,
    },
    UpdateAvailable(String),
}

#[derive(Debug)]
pub enum Phase {
    Input {
        warning: Option<String>,
    },
    Probing {
        status: String,
    },
    PlaylistPicking(PlaylistPickerState),
    Picking {
        highlight: usize,
    },
    Downloading {
        choice: DownloadChoice,
        video_index: usize,
        video_total: usize,
        video_title: String,
        progress: Option<DownloadProgress>,
        processing: bool,
        refreshing: bool,
        status_override: Option<String>,
    },
    Done {
        filepaths: Vec<PathBuf>,
    },
    Error {
        message: String,
    },
}

pub struct AppState {
    pub theme_mode: ThemeMode,
    pub cookies_browser: Option<CookieBrowser>,
    pub subtitles: SubtitleMode,
    pub container: ContainerMode,
    pub sponsorblock: SponsorBlockMode,
    pub embed_tags: bool,
    pub playlist_subfolder: bool,
    pub filename_template: FilenameTemplate,
    pub preset: PresetMode,
    pub force_ipv4: bool,
    pub force_ipv4_next: bool,
    pub skip_cookies_once: bool,
    pub use_archive: bool,
    pub watch_clipboard: bool,
    pub last_watched_clip: Option<String>,
    pub clip_section: Option<TimeRange>,
    pub clip_editing: bool,
    pub clip_input: TextInputState,
    pub clip_error: Option<String>,
    pub chapters: Vec<VideoChapter>,
    pub selected_chapters: Vec<bool>,
    pub split_selected_chapters: bool,
    pub chapter_picker: Option<ChapterPickerState>,
    pub failed_items: Vec<FailedBatchItem>,
    pub last_choice: Option<DownloadChoice>,
    pub shrinking_target_mb: Option<u64>,
    pub updating_ytdlp: bool,
    pub url: String,
    pub url_input: TextInputState,
    pub url_queue: Vec<String>,
    pub clipboard_url: Option<String>,
    pub history_entries: Vec<HistoryEntry>,
    pub history_picker: Option<HistoryPickerState>,
    pub out_dir: PathBuf,
    pub out_dir_overridden: bool,
    pub folder_picker: Option<FolderPickerState>,
    pub force_no_playlist: bool,
    pub animated: bool,
    pub persist_prefs: bool,
    pub platform: Option<Platform>,
    pub video_info: Option<VideoInfo>,
    pub info_json: Option<Arc<TempInfoJson>>,
    pub ytdlp: Option<YtDlpSource>,
    pub playlist_backup: Option<PlaylistPickerState>,
    pub pending_entries: Vec<PlaylistEntry>,
    pub pending_queue: Vec<String>,
    pub choices: Vec<DownloadChoice>,
    pub image_picker: Option<Picker>,
    pub thumbnail: ThumbnailState,
    pub speed_samples: VecDeque<u64>,
    pub peak_speed: f64,
    pub phase: Phase,
    pub logo: LogoAnimator,
    pub hit_map: HitMap,
    pub hovered_action: Option<ClickAction>,
    pub spinner_tick: usize,
    pub last_spinner_step: Instant,
    pub displayed_progress: f64,
    pub last_anim_step: Instant,
    pub list_entered_at: Instant,
    pub error_flash_until: Option<Instant>,
    pub done_entered_at: Option<Instant>,
    pub toast: Option<(String, bool, Instant)>,
    pub available_update: Option<String>,
    pub should_quit: bool,
    pub outcome: TuiOutcome,
    active_run_id: u64,
    active_cancel: Option<CancellationToken>,
    active_task: Option<JoinHandle<()>>,
    thumb_id: u64,
    thumb_cancel: Option<CancellationToken>,
    thumb_task: Option<JoinHandle<()>>,
    folder_task: Option<JoinHandle<()>>,
    watch_task: Option<JoinHandle<()>>,
    tx: mpsc::UnboundedSender<AppEvent>,
}

impl AppState {
    pub fn new(
        config: TuiLaunchConfig,
        tx: mpsc::UnboundedSender<AppEvent>,
        image_picker: Option<Picker>,
    ) -> Self {
        let history_entries = if config.persist_prefs {
            load_history_entries()
        } else {
            Vec::new()
        };
        let history: Vec<String> = history_entries.iter().map(|e| e.url.clone()).collect();
        let clean_initial: Vec<String> = config
            .initial_urls
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let single_initial = (clean_initial.len() == 1).then(|| clean_initial[0].clone());
        let batch_initial = (clean_initial.len() > 1).then_some(clean_initial);
        let now = Instant::now();

        let mut app = Self {
            theme_mode: config.initial_theme_mode,
            cookies_browser: config.initial_cookies,
            subtitles: config.initial_subs,
            container: config.initial_container,
            sponsorblock: config.initial_sponsorblock,
            embed_tags: config.initial_embed_tags,
            playlist_subfolder: config.initial_playlist_subfolder,
            filename_template: config.initial_filename_template,
            preset: config.initial_preset,
            force_ipv4: config.initial_force_ipv4,
            force_ipv4_next: false,
            skip_cookies_once: false,
            use_archive: config.initial_use_archive,
            watch_clipboard: false,
            last_watched_clip: None,
            clip_section: config.initial_section,
            clip_editing: false,
            clip_input: TextInputState::new(Vec::new()),
            clip_error: None,
            chapters: Vec::new(),
            selected_chapters: Vec::new(),
            split_selected_chapters: false,
            chapter_picker: None,
            failed_items: Vec::new(),
            last_choice: None,
            shrinking_target_mb: None,
            updating_ytdlp: false,
            url: single_initial.clone().unwrap_or_default(),
            url_input: TextInputState::new(history),
            url_queue: Vec::new(),
            clipboard_url: config.clipboard_url,
            history_entries,
            history_picker: None,
            out_dir: config.out_dir,
            out_dir_overridden: config.out_dir_overridden,
            folder_picker: None,
            force_no_playlist: config.force_no_playlist,
            animated: config.animated,
            persist_prefs: config.persist_prefs,
            platform: None,
            video_info: None,
            info_json: None,
            ytdlp: None,
            playlist_backup: None,
            pending_entries: Vec::new(),
            pending_queue: Vec::new(),
            choices: Vec::new(),
            image_picker,
            thumbnail: ThumbnailState::None,
            speed_samples: VecDeque::with_capacity(SPEED_HISTORY_CAP),
            peak_speed: 0.0,
            phase: if single_initial.is_some() {
                Phase::Probing {
                    status: "warming up…".to_string(),
                }
            } else {
                Phase::Input { warning: None }
            },
            logo: LogoAnimator::new(config.animated),
            hit_map: HitMap::default(),
            hovered_action: None,
            spinner_tick: 0,
            last_spinner_step: now,
            displayed_progress: 0.0,
            last_anim_step: now,
            list_entered_at: now,
            error_flash_until: None,
            done_entered_at: None,
            toast: None,
            available_update: config.initial_update_available.clone(),
            should_quit: false,
            outcome: TuiOutcome {
                filepaths: Vec::new(),
                available_update: config.initial_update_available,
            },
            active_run_id: 0,
            active_cancel: None,
            active_task: None,
            thumb_id: 0,
            thumb_cancel: None,
            thumb_task: None,
            folder_task: None,
            watch_task: None,
            tx,
        };

        if let Some(target) = single_initial {
            app.start_probe(target, None);
        } else if let Some(batch) = batch_initial {
            app.enter_batch_picking(batch);
        }
        app
    }

    pub fn theme(&self) -> Theme {
        Theme::for_mode(self.theme_mode)
    }

    pub fn cycle_theme(&mut self) {
        self.theme_mode = self.theme_mode.next();
        if self.persist_prefs {
            save_theme_preference(self.theme_mode);
        }
    }

    pub fn cycle_cookies(&mut self) {
        self.cookies_browser = CookieBrowser::cycle_next(self.cookies_browser);
        if self.persist_prefs {
            save_cookies_preference(self.cookies_browser);
        }
        let msg = match self.cookies_browser {
            Some(browser) => format!(
                "Browser login: {} (for private / 18+ links)",
                browser.display_label()
            ),
            None => "Browser login: off".to_string(),
        };
        self.set_toast(msg, false);
    }

    pub fn cycle_subtitles(&mut self) {
        self.subtitles = self.subtitles.cycle_next();
        self.preset = PresetMode::Custom;
        if self.persist_prefs {
            save_preset_preference(self.preset);
        }
    }

    pub fn cycle_container(&mut self) {
        self.container = self.container.cycle_next();
        self.preset = PresetMode::Custom;
        if self.persist_prefs {
            save_container_preference(self.container);
            save_preset_preference(self.preset);
        }
    }

    pub fn cycle_sponsorblock(&mut self) {
        self.sponsorblock = self.sponsorblock.cycle_next();
        self.preset = PresetMode::Custom;
        if self.persist_prefs {
            save_preset_preference(self.preset);
        }
    }

    pub fn toggle_embed_tags(&mut self) {
        self.embed_tags = !self.embed_tags;
        self.preset = PresetMode::Custom;
        if self.persist_prefs {
            save_embed_tags_preference(self.embed_tags);
            save_preset_preference(self.preset);
        }
    }

    pub fn toggle_playlist_subfolder(&mut self) {
        self.playlist_subfolder = !self.playlist_subfolder;
        self.preset = PresetMode::Custom;
        if self.persist_prefs {
            save_playlist_subfolder_preference(self.playlist_subfolder);
            save_preset_preference(self.preset);
        }
    }

    pub fn cycle_filename_template(&mut self) {
        self.filename_template = self.filename_template.cycle_next();
        self.preset = PresetMode::Custom;
        if self.persist_prefs {
            save_filename_template_preference(&self.filename_template);
            save_preset_preference(self.preset);
        }
    }

    pub fn cycle_preset(&mut self) {
        self.preset = self.preset.cycle_next();
        if let Some(cfg) = self.preset.config() {
            self.container = cfg.container;
            self.subtitles = cfg.subtitles;
            self.sponsorblock = cfg.sponsorblock;
            self.embed_tags = cfg.embed_tags;
            self.playlist_subfolder = cfg.playlist_subfolder;
            self.filename_template = cfg.filename_template;
            if cfg.prefer_flac
                && let Some(flac_idx) = self
                    .choices
                    .iter()
                    .position(|c| c.kind == ChoiceKind::Audio && c.primary.contains("FLAC"))
                && let Phase::Picking { ref mut highlight } = self.phase
            {
                *highlight = flac_idx;
            }
            if self.persist_prefs {
                save_container_preference(self.container);
                save_embed_tags_preference(self.embed_tags);
                save_playlist_subfolder_preference(self.playlist_subfolder);
                save_filename_template_preference(&self.filename_template);
            }
        }
        if self.persist_prefs {
            save_preset_preference(self.preset);
        }
    }

    pub fn open_chapter_picker(&mut self) {
        if self.chapters.len() < 2
            || !self.pending_entries.is_empty()
            || !self.pending_queue.is_empty()
        {
            return;
        }
        self.cancel_folder_picker();
        self.clip_editing = false;
        self.chapter_picker = Some(ChapterPickerState::new(
            self.chapters.clone(),
            self.selected_chapters.clone(),
        ));
    }

    pub fn close_chapter_picker(&mut self) {
        self.chapter_picker = None;
    }

    pub fn confirm_chapter_picker(&mut self) {
        let Some(picker) = self.chapter_picker.take() else {
            return;
        };
        if picker.selected_count() == 0 {
            self.split_selected_chapters = false;
            self.selected_chapters = vec![true; self.chapters.len()];
            self.set_toast("No chapters selected — kept full video", false);
            return;
        }
        self.selected_chapters = picker.selected;
        self.split_selected_chapters = true;
        let count = self.selected_chapters.iter().filter(|&&s| s).count();
        self.set_toast(format!("Selected {count} chapter(s) to split"), false);
    }

    pub fn selected_chapter_count(&self) -> usize {
        self.selected_chapters.iter().filter(|&&s| s).count()
    }

    pub fn toggle_watch_clipboard(&mut self) {
        if self.watch_clipboard {
            self.stop_watch_clipboard();
            self.set_toast("Clipboard watch: off", false);
            return;
        }
        self.watch_clipboard = true;
        self.last_watched_clip = None;
        let tx = self.tx.clone();
        let interval = if cfg!(target_os = "windows") {
            Duration::from_millis(1800)
        } else {
            Duration::from_millis(900)
        };
        self.watch_task = Some(tokio::spawn(async move {
            loop {
                let text = read_clipboard().await;
                if tx.send(AppEvent::ClipboardPolled(text)).is_err() {
                    break;
                }
                tokio::time::sleep(interval).await;
            }
        }));
        self.set_toast("Watching clipboard — copy links to queue", false);
    }

    pub fn stop_watch_clipboard(&mut self) {
        self.watch_clipboard = false;
        self.last_watched_clip = None;
        if let Some(handle) = self.watch_task.take() {
            handle.abort();
        }
    }

    pub fn ingest_watched_clipboard(&mut self, text: &str) {
        if !self.watch_clipboard || !matches!(self.phase, Phase::Input { .. }) {
            return;
        }
        let normalized = text.trim().to_string();
        if self.last_watched_clip.is_none() {
            // Seed with whatever was already in clipboard when Watch turned on.
            self.last_watched_clip = Some(normalized);
            return;
        }
        if self.last_watched_clip.as_deref() == Some(normalized.as_str()) {
            return;
        }
        self.last_watched_clip = Some(normalized.clone());
        let mut added = 0usize;
        for line in normalized.lines() {
            let trimmed = line.trim();
            if is_probably_url(trimmed) && !self.url_queue.iter().any(|u| u == trimmed) {
                self.url_queue.push(trimmed.to_string());
                added += 1;
            }
        }
        if added > 0 {
            let total = self.url_queue.len();
            self.set_toast(
                format!("+{added} queued from clipboard ({total} total)"),
                false,
            );
        }
    }

    pub fn retry_with_ipv4(&mut self) {
        let target = self.url.clone();
        if target.is_empty() {
            self.reset_to_input();
            return;
        }
        self.force_ipv4_next = true;
        self.start_probe(target, None);
    }

    pub fn retry_without_cookies(&mut self) {
        let target = self.url.clone();
        if target.is_empty() {
            self.reset_to_input();
            return;
        }
        self.skip_cookies_once = true;
        self.start_probe(target, None);
    }

    pub fn trigger_ytdlp_update(&mut self) {
        if self.updating_ytdlp {
            return;
        }
        self.updating_ytdlp = true;
        self.set_toast("Updating yt-dlp…", false);
        let tx = self.tx.clone();
        let cancel = CancellationToken::new();
        tokio::spawn(async move {
            let result = match run_update_command(&cancel).await {
                Ok(UpdateOutcome::Updated { after, .. }) => {
                    Ok(format!("Updated yt-dlp to {}", after.unwrap_or_default()))
                }
                Ok(UpdateOutcome::InstalledFresh { version, .. }) => {
                    Ok(format!("Installed yt-dlp {}", version.unwrap_or_default()))
                }
                Ok(UpdateOutcome::SystemManaged { .. }) => {
                    Ok("System yt-dlp detected — update via package manager".to_string())
                }
                Err(err) => Err(err.to_string()),
            };
            let _ = tx.send(AppEvent::YtDlpUpdated { result });
        });
    }

    pub fn retry_failed_batch(&mut self) {
        let failed = std::mem::take(&mut self.failed_items);
        if failed.is_empty() {
            return;
        }
        let Some(choice) = self.last_choice.clone() else {
            return;
        };
        if failed.iter().any(|f| f.playlist_item.is_some()) {
            self.pending_entries = failed
                .into_iter()
                .enumerate()
                .map(|(i, f)| PlaylistEntry {
                    index: i + 1,
                    title: f.title,
                    duration: None,
                    uploader: None,
                    target_url: f.url,
                    playlist_item: f.playlist_item,
                })
                .collect();
            self.pending_queue.clear();
        } else {
            self.pending_queue = failed.into_iter().map(|f| f.url).collect();
            self.pending_entries.clear();
        }
        self.choices = vec![choice];
        self.start_download(0);
    }

    pub fn start_shrink(&mut self, target_mb: u64) {
        if self.shrinking_target_mb.is_some() {
            return;
        }
        let Phase::Done { ref filepaths } = self.phase else {
            return;
        };
        if filepaths.len() != 1 {
            return;
        }
        let input = filepaths[0].clone();
        self.shrinking_target_mb = Some(target_mb);
        self.set_toast(format!("Shrinking to {target_mb} MB…"), false);
        self.cancel_background();
        let run_id = self.active_run_id;
        let cancel = CancellationToken::new();
        self.active_cancel = Some(cancel.clone());
        let tx = self.tx.clone();
        self.active_task = Some(tokio::spawn(async move {
            let ffmpeg = match ensure_ffmpeg(|_| {}, &cancel).await {
                Ok(loc) => loc,
                Err(err) if is_cancelled(&err) => return,
                Err(err) => {
                    let _ = tx.send(AppEvent::ShrinkFinished {
                        run_id,
                        target_mb,
                        result: Err(err.to_string()),
                    });
                    return;
                }
            };
            let ffmpeg_bin = ffmpeg
                .as_deref()
                .unwrap_or_else(|| std::path::Path::new("ffmpeg"));
            let result = shrink_video_to_limit(ffmpeg_bin, &input, target_mb, &cancel)
                .await
                .map_err(|e| e.to_string());
            if !cancel.is_cancelled() {
                let _ = tx.send(AppEvent::ShrinkFinished {
                    run_id,
                    target_mb,
                    result,
                });
            }
        }));
    }

    pub fn open_history_picker(&mut self) {
        if self.persist_prefs {
            self.history_entries = load_history_entries();
        }
        self.history_picker = Some(HistoryPickerState::new(self.history_entries.clone()));
    }

    pub fn close_history_picker(&mut self) {
        self.history_picker = None;
    }

    pub fn remove_selected_history_entry(&mut self) {
        let Some(ref mut hp) = self.history_picker else {
            return;
        };
        let Some(url) = hp.remove_selected() else {
            return;
        };
        if self.persist_prefs {
            self.history_entries = remove_history_entry(&url);
        } else {
            self.history_entries.retain(|e| e.url != url);
        }
        let urls: Vec<String> = self.history_entries.iter().map(|e| e.url.clone()).collect();
        self.url_input.set_history(urls);
    }

    pub fn queue_current_url(&mut self) {
        let raw = self.url_input.value();
        let trimmed = raw.trim();
        if !is_probably_url(trimmed) {
            self.phase = Phase::Input {
                warning: Some("Enter a valid URL before adding to queue".to_string()),
            };
            self.trigger_error_flash();
            return;
        }
        if !self.url_queue.iter().any(|u| u == trimmed) {
            self.url_queue.push(trimmed.to_string());
        }
        self.url_input.clear();
        if let Phase::Input { ref mut warning } = self.phase {
            *warning = None;
        }
        let count = self.url_queue.len();
        self.set_toast(format!("Queued {count} link(s) — ↵ when ready"), false);
    }

    pub fn pop_last_queued_url(&mut self) -> bool {
        if let Some(last) = self.url_queue.pop() {
            self.url_input.set_value_undoable(&last);
            if let Phase::Input { ref mut warning } = self.phase {
                *warning = None;
            }
            true
        } else {
            false
        }
    }

    pub fn clear_url_queue(&mut self) {
        self.url_queue.clear();
        self.set_toast("Cleared queue", false);
    }

    pub fn paste_multi_urls(&mut self, text: &str) -> bool {
        let extracted: Vec<String> = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#') && is_probably_url(line))
            .map(ToString::to_string)
            .collect();
        if extracted.len() < 2 {
            return false;
        }
        let cur = self.url_input.value().trim().to_string();
        if is_probably_url(&cur) && !self.url_queue.iter().any(|u| u == &cur) {
            self.url_queue.push(cur);
        }
        for u in extracted {
            if !self.url_queue.iter().any(|existing| existing == &u) {
                self.url_queue.push(u);
            }
        }
        self.url_input.clear();
        if let Phase::Input { ref mut warning } = self.phase {
            *warning = None;
        }
        let count = self.url_queue.len();
        self.set_toast(
            format!("Queued {count} link(s) — press ↵ to pick format"),
            false,
        );
        true
    }

    pub fn submit_input_or_queue(&mut self) {
        let val = self.url_input.value();
        let trimmed = val.trim();
        if self.url_queue.is_empty() {
            self.submit_url(trimmed);
            return;
        }
        if !trimmed.is_empty() {
            if !is_probably_url(trimmed) {
                self.phase = Phase::Input {
                    warning: Some("That doesn’t look like a link — paste a full url".to_string()),
                };
                self.trigger_error_flash();
                return;
            }
            if !self.url_queue.iter().any(|u| u == trimmed) {
                self.url_queue.push(trimmed.to_string());
            }
            self.url_input.clear();
        }
        let batch = std::mem::take(&mut self.url_queue);
        if batch.len() == 1 {
            self.submit_url(&batch[0]);
        } else {
            self.enter_batch_picking(batch);
        }
    }

    pub fn enter_batch_picking(&mut self, urls: Vec<String>) {
        if urls.is_empty() {
            return;
        }
        self.cancel_background();
        self.cancel_thumbnail();
        self.stop_watch_clipboard();
        self.url = urls[0].clone();
        self.pending_queue = urls;
        self.pending_entries.clear();
        self.playlist_backup = None;
        self.video_info = None;
        self.info_json = None;
        self.platform = None;
        self.chapters.clear();
        self.selected_chapters.clear();
        self.split_selected_chapters = false;
        self.chapter_picker = None;
        self.failed_items.clear();
        self.choices = build_playlist_choices();
        self.clip_editing = false;
        self.clip_error = None;
        self.cancel_folder_picker();
        self.history_picker = None;
        self.hovered_action = None;
        self.list_entered_at = Instant::now();
        self.phase = Phase::Picking { highlight: 0 };
    }

    pub fn open_clip_editor(&mut self) {
        if !self.pending_entries.is_empty() || !self.pending_queue.is_empty() {
            return;
        }
        self.cancel_folder_picker();
        self.chapter_picker = None;
        self.clip_editing = true;
        self.clip_error = None;
        let current = self
            .clip_section
            .as_ref()
            .map(TimeRange::display_label)
            .unwrap_or_default();
        self.clip_input.set_value(&current);
    }

    pub fn commit_clip_editor(&mut self) {
        let raw = self.clip_input.value();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            self.clip_section = None;
            self.clip_editing = false;
            self.clip_error = None;
            return;
        }
        match parse_time_range(trimmed) {
            Ok(range) => {
                self.clip_section = Some(range);
                self.clip_editing = false;
                self.clip_error = None;
            }
            Err(err) => {
                self.clip_error = Some(err);
                self.trigger_error_flash();
            }
        }
    }

    pub fn cancel_clip_editor(&mut self) {
        self.clip_editing = false;
        self.clip_error = None;
    }

    pub fn open_folder_picker(&mut self) {
        self.clip_editing = false;
        self.clip_error = None;
        self.hovered_action = None;
        self.folder_picker = Some(FolderPickerState::new(&self.out_dir));
    }

    pub fn cancel_folder_picker(&mut self) {
        if let Some(handle) = self.folder_task.take() {
            handle.abort();
        }
        self.folder_picker = None;
        self.hovered_action = None;
    }

    pub fn apply_chosen_out_dir(&mut self, dir: PathBuf) {
        if let Some(handle) = self.folder_task.take() {
            handle.abort();
        }
        let normalized: PathBuf = dir.components().collect();
        self.out_dir = normalized;
        self.folder_picker = None;
        self.hovered_action = None;
        if self.persist_prefs && !self.out_dir_overridden {
            save_out_dir_preference(&self.out_dir);
        }
    }

    pub fn confirm_current_folder_picker(&mut self) {
        let Some(chosen) = self.folder_picker.as_ref().map(|fp| fp.current_dir.clone()) else {
            return;
        };
        self.apply_chosen_out_dir(chosen);
    }

    pub fn activate_folder_picker_row(&mut self, idx: usize) {
        let Some(ref mut fp) = self.folder_picker else {
            return;
        };
        if let FolderActivation::Selected(path) = fp.activate_row(idx) {
            self.apply_chosen_out_dir(path);
        } else if fp.error.is_some() {
            self.trigger_error_flash();
        }
    }

    pub fn activate_folder_picker_preset(&mut self, idx: usize) {
        let Some(ref mut fp) = self.folder_picker else {
            return;
        };
        if let FolderActivation::Selected(path) = fp.activate_preset(idx) {
            self.apply_chosen_out_dir(path);
        } else if fp.error.is_some() {
            self.trigger_error_flash();
        }
    }

    pub fn commit_folder_picker_inline(&mut self) {
        let Some(ref mut fp) = self.folder_picker else {
            return;
        };
        if fp.input_mode == FolderInputMode::Browse {
            return;
        }
        if let Some(chosen) = fp.commit_inline_input() {
            self.apply_chosen_out_dir(chosen);
        } else if fp.error.is_some() {
            self.trigger_error_flash();
        }
    }

    pub fn launch_native_folder_picker(&mut self) {
        let Some(ref mut fp) = self.folder_picker else {
            return;
        };
        if fp.waiting_native {
            return;
        }
        fp.input_mode = FolderInputMode::Browse;
        fp.waiting_native = true;
        fp.error = None;
        fp.native_request_id = fp.native_request_id.wrapping_add(1);
        let request_id = fp.native_request_id;
        let start_dir = fp.current_dir.clone();
        if let Some(handle) = self.folder_task.take() {
            handle.abort();
        }
        let tx = self.tx.clone();
        self.folder_task = Some(tokio::spawn(async move {
            let result = pick_folder_native(&start_dir).await;
            let _ = tx.send(AppEvent::NativeFolderPicked { request_id, result });
        }));
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.toast = Some((
            msg.into(),
            is_error,
            Instant::now() + Duration::from_millis(TOAST_MS),
        ));
    }

    pub fn trigger_error_flash(&mut self) {
        if self.animated {
            self.error_flash_until = Some(Instant::now() + Duration::from_millis(ERROR_FLASH_MS));
        }
    }

    pub fn is_error_flashing(&self, now: Instant) -> bool {
        self.error_flash_until.is_some_and(|until| now < until)
    }

    pub fn list_reveal_progress(&self, now: Instant) -> f64 {
        if !self.animated {
            return 1.0;
        }
        let elapsed = now
            .saturating_duration_since(self.list_entered_at)
            .as_secs_f64()
            * 1000.0;
        (elapsed / LIST_REVEAL_MS).clamp(0.0, 1.0)
    }

    pub fn is_done_pulsing(&self, now: Instant) -> bool {
        self.animated
            && self.done_entered_at.is_some_and(|t| {
                now.saturating_duration_since(t) < Duration::from_millis(DONE_PULSE_MS)
            })
    }

    pub fn shimmer_phase(&self, now: Instant) -> f64 {
        now.saturating_duration_since(self.last_spinner_step)
            .as_secs_f64()
            * 1.4
            + (self.spinner_tick as f64) * 0.11
    }

    pub fn open_done_folder(&mut self) {
        let Phase::Done { ref filepaths } = self.phase else {
            return;
        };
        match open_folder_or_reveal(filepaths, &self.out_dir) {
            Ok(()) => self.set_toast("✓ Opened folder", false),
            Err(err) => self.set_toast(format!("✗ {err}"), true),
        }
    }

    pub fn play_done_file(&mut self) {
        let Phase::Done { ref filepaths } = self.phase else {
            return;
        };
        if filepaths.len() != 1 {
            return;
        }
        match open_file(&filepaths[0]) {
            Ok(()) => self.set_toast("✓ Opening file…", false),
            Err(err) => self.set_toast(format!("✗ {err}"), true),
        }
    }

    pub fn copy_done_paths(&mut self) {
        let Phase::Done { ref filepaths } = self.phase else {
            return;
        };
        if filepaths.is_empty() {
            return;
        }
        let payload = filepaths
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let count = filepaths.len();
        let tx = self.tx.clone();
        tokio::spawn(async move {
            let msg = match write_clipboard(&payload).await {
                Ok(()) => (
                    if count > 1 {
                        format!("✓ Copied {count} paths")
                    } else {
                        "✓ Copied path".to_string()
                    },
                    false,
                ),
                Err(err) => (format!("✗ {err}"), true),
            };
            let _ = tx.send(AppEvent::Toast {
                message: msg.0,
                is_error: msg.1,
            });
        });
    }

    /// Computes how soon the UI needs to wake up for logo shimmer, progress lerp, or timers.
    pub fn next_tick_delay(&mut self, now: Instant) -> Duration {
        let mut delay = self.logo.advance(now);

        if self.toast.as_ref().is_some_and(|(_, _, exp)| now >= *exp) {
            self.toast = None;
        }
        if self.error_flash_until.is_some_and(|until| now >= until) {
            self.error_flash_until = None;
        }

        let dt = now
            .saturating_duration_since(self.last_anim_step)
            .as_secs_f64();
        self.last_anim_step = now;

        let mut lerp_active = false;
        let mut shimmer_active = false;
        if let Phase::Downloading {
            progress,
            processing,
            refreshing,
            status_override,
            ..
        } = &self.phase
        {
            if status_override.is_some() || *processing || *refreshing {
                shimmer_active = true;
            } else if let Some(p) = progress {
                if let Some(total) = p.total_bytes.filter(|&t| t > 0.0) {
                    let target = (p.downloaded_bytes / total).clamp(0.0, 1.0);
                    if self.animated {
                        let alpha = (1.0 - (-14.0 * dt.max(0.001)).exp()).min(1.0);
                        self.displayed_progress += (target - self.displayed_progress) * alpha;
                        if (target - self.displayed_progress).abs() < 0.002 {
                            self.displayed_progress = target;
                        } else {
                            lerp_active = true;
                        }
                    } else {
                        self.displayed_progress = target;
                    }
                } else {
                    shimmer_active = true;
                }
            } else {
                shimmer_active = true;
            }
        }

        let thumb_loading = matches!(self.phase, Phase::Picking { .. })
            && matches!(self.thumbnail, ThumbnailState::Loading);
        let native_folder_waiting = self
            .folder_picker
            .as_ref()
            .is_some_and(|fp| fp.waiting_native);
        let spinner_active = matches!(
            self.phase,
            Phase::Probing { .. } | Phase::Downloading { .. }
        ) || thumb_loading
            || native_folder_waiting;
        if spinner_active {
            let since = now.saturating_duration_since(self.last_spinner_step);
            if since >= SPINNER_INTERVAL {
                self.spinner_tick = self.spinner_tick.wrapping_add(1);
                self.last_spinner_step = now;
                delay = delay.min(SPINNER_INTERVAL);
            } else {
                delay = delay.min(SPINNER_INTERVAL - since);
            }
        }

        let stagger_active = self.animated
            && matches!(
                self.phase,
                Phase::Picking { .. } | Phase::PlaylistPicking(_)
            )
            && now.saturating_duration_since(self.list_entered_at)
                < Duration::from_millis(LIST_REVEAL_MS as u64 + 35);
        if self.animated
            && (lerp_active
                || shimmer_active
                || stagger_active
                || thumb_loading
                || self.is_done_pulsing(now)
                || self.is_error_flashing(now))
        {
            delay = delay.min(ANIM_FRAME_INTERVAL);
        }

        if let Some((_, _, exp)) = self.toast {
            delay = delay.min(exp.saturating_duration_since(now));
        }
        if let Some(until) = self.error_flash_until {
            delay = delay.min(until.saturating_duration_since(now));
        }

        delay
    }

    pub fn cancel_background(&mut self) {
        self.active_run_id = self.active_run_id.wrapping_add(1);
        if let Some(cancel) = self.active_cancel.take() {
            cancel.cancel();
        }
    }

    pub fn cancel_thumbnail(&mut self) {
        self.thumb_id = self.thumb_id.wrapping_add(1);
        if let Some(cancel) = self.thumb_cancel.take() {
            cancel.cancel();
        }
        self.thumbnail = ThumbnailState::None;
    }

    fn start_thumbnail_fetch(&mut self, url: Option<String>) {
        self.cancel_thumbnail();
        let Some(picker) = self.image_picker.clone() else {
            return;
        };
        let Some(url) = url.filter(|u| !u.trim().is_empty()) else {
            return;
        };
        let thumb_id = self.thumb_id;
        let cancel = CancellationToken::new();
        self.thumb_cancel = Some(cancel.clone());
        self.thumbnail = ThumbnailState::Loading;
        let tx = self.tx.clone();
        self.thumb_task = Some(tokio::spawn(async move {
            let image = fetch_thumbnail(url, picker, cancel.clone())
                .await
                .map(Box::new);
            if !cancel.is_cancelled() {
                let _ = tx.send(AppEvent::ThumbnailLoaded { thumb_id, image });
            }
        }));
    }

    fn record_speed_sample(&mut self, speed: Option<f64>) {
        if let Some(s) = speed.filter(|v| v.is_finite() && *v >= 0.0) {
            if self.speed_samples.len() >= SPEED_HISTORY_CAP {
                self.speed_samples.pop_front();
            }
            self.speed_samples.push_back(s.round() as u64);
            if s > self.peak_speed {
                self.peak_speed = s;
            }
        }
    }

    pub async fn shutdown(&mut self) {
        self.stop_watch_clipboard();
        self.cancel_background();
        self.cancel_thumbnail();
        self.cancel_folder_picker();
        if let Some(handle) = self.active_task.take() {
            let _ = tokio::time::timeout(Duration::from_millis(350), handle).await;
        }
        if let Some(handle) = self.thumb_task.take() {
            let _ = tokio::time::timeout(Duration::from_millis(150), handle).await;
        }
    }

    pub fn reset_to_input(&mut self) {
        self.cancel_background();
        self.cancel_thumbnail();
        self.url.clear();
        self.url_input.clear();
        self.platform = None;
        self.video_info = None;
        self.info_json = None;
        self.playlist_backup = None;
        self.pending_entries.clear();
        self.pending_queue.clear();
        self.choices.clear();
        self.chapters.clear();
        self.selected_chapters.clear();
        self.split_selected_chapters = false;
        self.chapter_picker = None;
        self.failed_items.clear();
        self.shrinking_target_mb = None;
        self.force_ipv4_next = false;
        self.skip_cookies_once = false;
        self.speed_samples.clear();
        self.peak_speed = 0.0;
        self.clip_editing = false;
        self.clip_error = None;
        self.history_picker = None;
        self.cancel_folder_picker();
        self.hovered_action = None;
        self.displayed_progress = 0.0;
        self.done_entered_at = None;
        self.phase = Phase::Input { warning: None };
    }

    pub fn cancel_run_keep_url(&mut self) {
        let kept = self.url.clone();
        self.reset_to_input();
        if !kept.is_empty() {
            self.url_input.set_value_undoable(&kept);
        }
    }

    pub fn submit_url(&mut self, raw: &str) {
        let trimmed = raw.trim();
        if !is_probably_url(trimmed) {
            self.phase = Phase::Input {
                warning: Some("That doesn’t look like a link — paste a full url".to_string()),
            };
            self.trigger_error_flash();
            return;
        }
        let target = trimmed.to_string();
        self.url = target.clone();
        self.start_probe(target, None);
    }

    pub fn start_probe(&mut self, target_url: String, override_mode: Option<ProbeMode>) {
        self.stop_watch_clipboard();
        self.cancel_background();
        self.cancel_thumbnail();
        let run_id = self.active_run_id;
        let cancel = CancellationToken::new();
        self.active_cancel = Some(cancel.clone());

        self.url = target_url.clone();
        self.platform = Some(detect_platform(&target_url));
        self.video_info = None;
        self.info_json = None;
        self.playlist_backup = None;
        self.pending_entries.clear();
        self.pending_queue.clear();
        self.choices.clear();
        self.chapters.clear();
        self.selected_chapters.clear();
        self.split_selected_chapters = false;
        self.chapter_picker = None;
        self.failed_items.clear();
        self.clip_editing = false;
        self.clip_error = None;
        self.history_picker = None;
        self.hovered_action = None;
        self.phase = Phase::Probing {
            status: "warming up…".to_string(),
        };

        let mode = override_mode.unwrap_or(if self.force_no_playlist {
            ProbeMode::Single
        } else {
            ProbeMode::Auto
        });
        let cached_ytdlp = self.ytdlp.clone();
        let cookies_browser = (!self.skip_cookies_once)
            .then_some(self.cookies_browser)
            .flatten();
        let force_ipv4 = self.force_ipv4 || self.force_ipv4_next;
        let tx = self.tx.clone();

        self.active_task = Some(tokio::spawn(async move {
            let ytdlp = match cached_ytdlp {
                Some(src) => src,
                None => {
                    let res = ensure_ytdlp(
                        |msg| {
                            let _ = tx.send(AppEvent::ProbeStatus {
                                run_id,
                                status: msg.to_string(),
                            });
                        },
                        &cancel,
                    )
                    .await;
                    match res {
                        Ok(src) => src,
                        Err(err) if is_cancelled(&err) => return,
                        Err(err) => {
                            let _ = tx.send(AppEvent::ProbeFinished {
                                run_id,
                                url: target_url,
                                ytdlp: YtDlpSource::System(PathBuf::from("yt-dlp")),
                                result: Box::new(Err(err.to_string())),
                            });
                            return;
                        }
                    }
                }
            };

            if cancel.is_cancelled() {
                return;
            }
            let _ = tx.send(AppEvent::ProbeStatus {
                run_id,
                status: "Fetching video info…".to_string(),
            });

            let result = probe(
                ytdlp.path(),
                &target_url,
                mode,
                cookies_browser,
                force_ipv4,
                &cancel,
            )
            .await
            .map_err(|e| e.to_string());
            if cancel.is_cancelled() {
                return;
            }

            let _ = tx.send(AppEvent::ProbeFinished {
                run_id,
                url: target_url,
                ytdlp,
                result: Box::new(result),
            });
        }));
    }

    pub fn handle_app_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::ProbeStatus { run_id, status } => {
                if run_id == self.active_run_id
                    && let Phase::Probing {
                        status: ref mut cur,
                    } = self.phase
                {
                    *cur = status;
                }
            }
            AppEvent::ProbeFinished {
                run_id,
                url,
                ytdlp,
                result,
            } => {
                if run_id != self.active_run_id {
                    return;
                }
                self.ytdlp = Some(ytdlp);
                match *result {
                    Ok(ProbeOutput::Single { info, info_json }) => {
                        let thumb_url = info.thumbnail.clone();
                        self.choices = build_choices(&info);
                        self.chapters = info.chapters.clone();
                        self.selected_chapters = vec![true; self.chapters.len()];
                        self.split_selected_chapters = false;
                        self.chapter_picker = None;
                        self.video_info = Some(info);
                        self.info_json = info_json.map(Arc::new);
                        self.pending_entries.clear();
                        self.pending_queue.clear();
                        self.playlist_backup = None;
                        self.clip_editing = false;
                        self.clip_error = None;
                        self.cancel_folder_picker();
                        self.hovered_action = None;
                        self.list_entered_at = Instant::now();
                        self.phase = Phase::Picking { highlight: 0 };
                        self.start_thumbnail_fetch(thumb_url);
                    }
                    Ok(ProbeOutput::Playlist(playlist)) => {
                        let hybrid = !self.force_no_playlist && is_hybrid_video_playlist_url(&url);
                        let done_keys = downloaded_keys_set(&self.history_entries);
                        let picker =
                            PlaylistPickerState::new_with_downloaded(playlist, hybrid, &done_keys);
                        let done_count = picker.downloaded_count();
                        if done_count > 0 && done_count < picker.playlist.entries.len() {
                            self.set_toast(
                                format!("{done_count} already downloaded — auto-skipped"),
                                false,
                            );
                        }
                        self.hovered_action = None;
                        self.list_entered_at = Instant::now();
                        self.phase = Phase::PlaylistPicking(picker);
                    }
                    Err(message) => {
                        self.toast = None;
                        self.phase = Phase::Error { message };
                    }
                }
            }
            AppEvent::DownloadStatus { run_id, message } => {
                if run_id == self.active_run_id
                    && let Phase::Downloading {
                        ref mut status_override,
                        ..
                    } = self.phase
                {
                    *status_override = Some(message);
                }
            }
            AppEvent::DownloadVideoStarted {
                run_id,
                index,
                total,
                title,
            } => {
                if run_id == self.active_run_id
                    && let Phase::Downloading {
                        ref mut video_index,
                        ref mut video_total,
                        ref mut video_title,
                        ref mut progress,
                        ref mut processing,
                        ref mut refreshing,
                        ref mut status_override,
                        ..
                    } = self.phase
                {
                    *video_index = index;
                    *video_total = total;
                    *video_title = title;
                    *progress = None;
                    *processing = false;
                    *refreshing = false;
                    *status_override = None;
                    self.displayed_progress = 0.0;
                    self.speed_samples.clear();
                    self.peak_speed = 0.0;
                }
            }
            AppEvent::DownloadProgress { run_id, event } => {
                if run_id == self.active_run_id
                    && let Phase::Downloading {
                        ref mut progress,
                        ref mut processing,
                        ref mut status_override,
                        ..
                    } = self.phase
                {
                    *status_override = None;
                    match event {
                        DownloadEvent::Progress(p) => {
                            let speed = p.speed;
                            *progress = Some(p);
                            *processing = false;
                            self.record_speed_sample(speed);
                        }
                        DownloadEvent::Processing => {
                            *processing = true;
                        }
                    }
                }
            }
            AppEvent::DownloadRefreshing { run_id } => {
                if run_id == self.active_run_id
                    && let Phase::Downloading {
                        ref mut progress,
                        ref mut refreshing,
                        ref mut processing,
                        ..
                    } = self.phase
                {
                    *progress = None;
                    *processing = false;
                    *refreshing = true;
                    self.displayed_progress = 0.0;
                    self.speed_samples.clear();
                    self.peak_speed = 0.0;
                }
            }
            AppEvent::DownloadFinished {
                run_id,
                result,
                failed,
            } => {
                if run_id != self.active_run_id {
                    return;
                }
                self.hovered_action = None;
                self.failed_items = failed;
                match result {
                    Ok(filepaths) => {
                        self.outcome.filepaths = filepaths.clone();
                        if self.persist_prefs {
                            if !self.pending_queue.is_empty() {
                                for q_url in self.pending_queue.iter().rev() {
                                    let plat = detect_platform(q_url).label.into_owned();
                                    add_history_entry(q_url, None, Some(&plat));
                                }
                            } else {
                                let title = self
                                    .playlist_backup
                                    .as_ref()
                                    .map(|p| p.playlist.title.as_str())
                                    .or_else(|| self.video_info.as_ref().map(|i| i.title.as_str()));
                                let plat = self.platform.as_ref().map(|p| p.label.as_ref());
                                add_history_entry(&self.url, title, plat);
                            }
                            self.history_entries = load_history_entries();
                            let urls: Vec<String> =
                                self.history_entries.iter().map(|e| e.url.clone()).collect();
                            self.url_input.set_history(urls);
                        }
                        self.done_entered_at = Some(Instant::now());
                        self.phase = Phase::Done { filepaths };
                    }
                    Err(message) => {
                        self.toast = None;
                        self.trigger_error_flash();
                        self.phase = Phase::Error { message };
                    }
                }
            }
            AppEvent::ShrinkFinished {
                run_id,
                target_mb,
                result,
            } => {
                if run_id != self.active_run_id {
                    return;
                }
                self.shrinking_target_mb = None;
                match result {
                    Ok(out_path) => {
                        let size_note = std::fs::metadata(&out_path)
                            .map(|m| crate::core::format::format_bytes(m.len() as f64))
                            .unwrap_or_else(|_| format!("{target_mb} MB"));
                        let name = out_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("shrunk.mp4");
                        self.set_toast(format!("Saved {name} ({size_note})"), false);
                        if !self.outcome.filepaths.contains(&out_path) {
                            self.outcome.filepaths.push(out_path);
                        }
                    }
                    Err(err) => {
                        self.set_toast(err, true);
                        self.trigger_error_flash();
                    }
                }
            }
            AppEvent::YtDlpUpdated { result } => {
                self.updating_ytdlp = false;
                match result {
                    Ok(msg) => self.set_toast(msg, false),
                    Err(err) => self.set_toast(format!("yt-dlp update failed: {err}"), true),
                }
            }
            AppEvent::ClipboardPolled(text) => {
                self.ingest_watched_clipboard(&text);
            }
            AppEvent::Toast { message, is_error } => {
                self.set_toast(message, is_error);
            }
            AppEvent::ThumbnailLoaded { thumb_id, image } => {
                if thumb_id == self.thumb_id {
                    self.thumbnail = match image {
                        Some(img) => ThumbnailState::Ready(img),
                        None => ThumbnailState::Failed,
                    };
                }
            }
            AppEvent::NativeFolderPicked { request_id, result } => {
                let Some(ref mut fp) = self.folder_picker else {
                    return;
                };
                if fp.native_request_id != request_id {
                    return;
                }
                fp.waiting_native = false;
                match result {
                    Ok(NativeFolderOutcome::Picked(path)) => self.apply_chosen_out_dir(path),
                    Ok(NativeFolderOutcome::Canceled) => {}
                    Err(err) => {
                        fp.error = Some(err);
                        self.trigger_error_flash();
                    }
                }
            }
            AppEvent::UpdateAvailable(tag) => {
                self.outcome.available_update = Some(tag.clone());
                self.available_update = Some(tag);
            }
        }
    }

    pub fn confirm_playlist_selection(&mut self) {
        let Phase::PlaylistPicking(mut picker) =
            std::mem::replace(&mut self.phase, Phase::Input { warning: None })
        else {
            return;
        };

        let indices = picker.selected_indices();
        if indices.is_empty() {
            picker.warning = Some("select at least one video with space".to_string());
            self.trigger_error_flash();
            self.phase = Phase::PlaylistPicking(picker);
            return;
        }

        self.pending_entries = indices
            .into_iter()
            .map(|i| picker.playlist.entries[i].clone())
            .collect();
        self.pending_queue.clear();
        self.choices = build_playlist_choices();
        self.playlist_backup = Some(picker);
        self.clip_editing = false;
        self.clip_error = None;
        self.hovered_action = None;
        self.list_entered_at = Instant::now();
        self.phase = Phase::Picking { highlight: 0 };
    }

    pub fn switch_hybrid_to_single_video(&mut self) {
        let single_url = strip_playlist_query(&self.url);
        self.start_probe(single_url, Some(ProbeMode::Single));
    }

    pub fn start_download(&mut self, choice_idx: usize) {
        let Some(choice) = self.choices.get(choice_idx).cloned() else {
            return;
        };

        self.cancel_background();
        self.stop_watch_clipboard();
        let run_id = self.active_run_id;
        let cancel = CancellationToken::new();
        self.active_cancel = Some(cancel.clone());
        self.clip_editing = false;
        self.clip_error = None;
        self.chapter_picker = None;
        self.failed_items.clear();
        self.last_choice = Some(choice.clone());
        self.shrinking_target_mb = None;
        self.hovered_action = None;
        self.displayed_progress = 0.0;
        self.speed_samples.clear();
        self.peak_speed = 0.0;
        self.last_anim_step = Instant::now();

        let is_playlist_batch = !self.pending_entries.is_empty();
        let is_queue_batch = !self.pending_queue.is_empty();
        let selected_chapter_jobs: Vec<(usize, VideoChapter)> = if !is_playlist_batch
            && !is_queue_batch
            && self.split_selected_chapters
            && !self.chapters.is_empty()
        {
            self.chapters
                .iter()
                .enumerate()
                .filter(|(i, _)| self.selected_chapters.get(*i).copied().unwrap_or(false))
                .map(|(i, ch)| (i, ch.clone()))
                .collect()
        } else {
            Vec::new()
        };
        let is_chapter_batch = !selected_chapter_jobs.is_empty();
        let is_batch = is_playlist_batch || is_queue_batch || is_chapter_batch;
        let total = if is_playlist_batch {
            self.pending_entries.len()
        } else if is_queue_batch {
            self.pending_queue.len()
        } else if is_chapter_batch {
            selected_chapter_jobs.len()
        } else {
            1
        };
        let initial_title = if is_playlist_batch {
            self.pending_entries[0].title.clone()
        } else if is_queue_batch {
            format!(
                "{} · {}",
                detect_platform(&self.pending_queue[0]).label,
                self.pending_queue[0]
            )
        } else if is_chapter_batch {
            selected_chapter_jobs[0].1.title.clone()
        } else {
            self.video_info
                .as_ref()
                .map(|i| i.title.clone())
                .unwrap_or_default()
        };

        self.phase = Phase::Downloading {
            choice: choice.clone(),
            video_index: 0,
            video_total: total,
            video_title: initial_title,
            progress: None,
            processing: false,
            refreshing: false,
            status_override: None,
        };

        let cached_ytdlp = self.ytdlp.clone();
        let out_dir = self.out_dir.clone();
        let url = self.url.clone();
        let info_json = self.info_json.clone();
        let entries = self.pending_entries.clone();
        let queue_urls = self.pending_queue.clone();
        let cookies_browser = (!self.skip_cookies_once)
            .then_some(self.cookies_browser)
            .flatten();
        let force_ipv4 = self.force_ipv4 || self.force_ipv4_next;
        let archive_path = self.use_archive.then(archive_file_path).flatten();
        let subtitles = self.subtitles.clone();
        let container = self.container;
        let sponsorblock =
            (self.sponsorblock != SponsorBlockMode::Off).then(|| self.sponsorblock.clone());
        let embed_tags = self.embed_tags;
        let filename_template = self.filename_template.clone();
        let subfolder = if self.playlist_subfolder && is_playlist_batch {
            self.playlist_backup
                .as_ref()
                .map(|p| p.playlist.title.clone())
                .filter(|t| !t.trim().is_empty())
        } else if self.playlist_subfolder && is_queue_batch {
            Some("Batch".to_string())
        } else if self.playlist_subfolder && is_chapter_batch {
            self.video_info
                .as_ref()
                .map(|i| i.title.clone())
                .filter(|t| !t.trim().is_empty())
        } else {
            None
        };
        let section = (!is_batch).then(|| self.clip_section.clone()).flatten();
        let tx = self.tx.clone();

        self.active_task = Some(tokio::spawn(async move {
            let ytdlp = match cached_ytdlp {
                Some(src) => src,
                None => {
                    let res = ensure_ytdlp(
                        |msg| {
                            let _ = tx.send(AppEvent::DownloadStatus {
                                run_id,
                                message: msg.to_string(),
                            });
                        },
                        &cancel,
                    )
                    .await;
                    match res {
                        Ok(src) => src,
                        Err(err) if is_cancelled(&err) => return,
                        Err(err) => {
                            let _ = tx.send(AppEvent::DownloadFinished {
                                run_id,
                                result: Err(err.to_string()),
                                failed: Vec::new(),
                            });
                            return;
                        }
                    }
                }
            };

            let ffmpeg = match ensure_ffmpeg(
                |msg| {
                    let _ = tx.send(AppEvent::DownloadStatus {
                        run_id,
                        message: msg.to_string(),
                    });
                },
                &cancel,
            )
            .await
            {
                Ok(loc) => loc,
                Err(err) if is_cancelled(&err) => return,
                Err(_) => None,
            };

            if is_playlist_batch || is_queue_batch || is_chapter_batch {
                type Item = (
                    String,
                    Option<usize>,
                    String,
                    Option<TimeRange>,
                    Option<String>,
                );
                let items: Vec<Item> = if is_playlist_batch {
                    entries
                        .into_iter()
                        .map(|e| (e.target_url, e.playlist_item, e.title, None, None))
                        .collect()
                } else if is_queue_batch {
                    queue_urls
                        .into_iter()
                        .map(|u| {
                            let label = format!("{} · {u}", detect_platform(&u).label);
                            (u, None, label, None, None)
                        })
                        .collect()
                } else {
                    selected_chapter_jobs
                        .into_iter()
                        .map(|(i, ch)| {
                            let range = ch.to_time_range();
                            let stem = format!("{:02} - {}", i + 1, ch.title);
                            (url.clone(), None, ch.title, Some(range), Some(stem))
                        })
                        .collect()
                };

                let mut saved = Vec::with_capacity(items.len());
                let mut failed = Vec::new();
                let total = items.len();
                for (idx, (item_url, playlist_item, title, item_section, name_override)) in
                    items.into_iter().enumerate()
                {
                    if cancel.is_cancelled() {
                        return;
                    }
                    let _ = tx.send(AppEvent::DownloadVideoStarted {
                        run_id,
                        index: idx,
                        total,
                        title: title.clone(),
                    });
                    let res = download(
                        DownloadOptions {
                            ytdlp: ytdlp.path(),
                            ffmpeg_location: ffmpeg.as_deref(),
                            url: &item_url,
                            info_json_path: None,
                            playlist_item,
                            choice: &choice,
                            out_dir: &out_dir,
                            cookies_browser,
                            subtitles: Some(&subtitles),
                            section: item_section.as_ref(),
                            container,
                            sponsorblock: sponsorblock.as_ref(),
                            embed_tags,
                            subfolder: subfolder.as_deref(),
                            filename_template: Some(&filename_template),
                            force_ipv4,
                            download_archive: archive_path.as_deref(),
                            split_chapters: false,
                            output_name_override: name_override.as_deref(),
                        },
                        |ev| {
                            let _ = tx.send(AppEvent::DownloadProgress { run_id, event: ev });
                        },
                        &cancel,
                    )
                    .await;

                    match res {
                        Ok(path) => saved.push(path),
                        Err(err) if is_cancelled(&err) => return,
                        Err(err) => {
                            failed.push(FailedBatchItem {
                                url: item_url,
                                title,
                                playlist_item,
                                error: err.to_string(),
                            });
                        }
                    }
                }
                if !cancel.is_cancelled() {
                    let result = if saved.is_empty() && !failed.is_empty() {
                        Err(failed[0].error.clone())
                    } else {
                        Ok(saved)
                    };
                    let _ = tx.send(AppEvent::DownloadFinished {
                        run_id,
                        result,
                        failed,
                    });
                }
                return;
            }

            let first_opts = DownloadOptions {
                ytdlp: ytdlp.path(),
                ffmpeg_location: ffmpeg.as_deref(),
                url: &url,
                info_json_path: info_json.as_deref().map(TempInfoJson::path),
                playlist_item: None,
                choice: &choice,
                out_dir: &out_dir,
                cookies_browser,
                subtitles: Some(&subtitles),
                section: section.as_ref(),
                container,
                sponsorblock: sponsorblock.as_ref(),
                embed_tags,
                subfolder: None,
                filename_template: Some(&filename_template),
                force_ipv4,
                download_archive: archive_path.as_deref(),
                split_chapters: false,
                output_name_override: None,
            };

            let first_attempt = download(
                first_opts.clone(),
                |ev| {
                    let _ = tx.send(AppEvent::DownloadProgress { run_id, event: ev });
                },
                &cancel,
            )
            .await;

            let final_res = match first_attempt {
                Ok(path) => Ok(vec![path]),
                Err(err) if is_cancelled(&err) => return,
                Err(_) if info_json.is_some() => {
                    let _ = tx.send(AppEvent::DownloadRefreshing { run_id });
                    let retry_opts = DownloadOptions {
                        info_json_path: None,
                        ..first_opts
                    };
                    match download(
                        retry_opts,
                        |ev| {
                            let _ = tx.send(AppEvent::DownloadProgress { run_id, event: ev });
                        },
                        &cancel,
                    )
                    .await
                    {
                        Ok(path) => Ok(vec![path]),
                        Err(err) if is_cancelled(&err) => return,
                        Err(err) => Err(err.to_string()),
                    }
                }
                Err(err) => Err(err.to_string()),
            };

            if !cancel.is_cancelled() {
                let _ = tx.send(AppEvent::DownloadFinished {
                    run_id,
                    result: final_res,
                    failed: Vec::new(),
                });
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;

    use super::*;
    use crate::engine::ytdlp::PlaylistInfo;
    use crate::engine::ytdlp::probe::RawFormat;
    use crate::tui::hit_map::ClickAction;

    fn make_app() -> (AppState, mpsc::UnboundedReceiver<AppEvent>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let app = AppState::new(
            TuiLaunchConfig {
                initial_urls: Vec::new(),
                clipboard_url: Some("https://youtu.be/dQw4w9WgXcQ".into()),
                initial_theme_mode: ThemeMode::Auto,
                initial_cookies: None,
                initial_subs: SubtitleMode::Off,
                initial_section: None,
                initial_container: ContainerMode::Mp4,
                initial_embed_tags: true,
                initial_playlist_subfolder: false,
                initial_filename_template: FilenameTemplate::Title,
                initial_sponsorblock: SponsorBlockMode::Off,
                initial_preset: PresetMode::Custom,
                initial_force_ipv4: false,
                initial_use_archive: false,
                out_dir: PathBuf::from("/tmp/pakuru-test"),
                out_dir_overridden: false,
                force_no_playlist: false,
                animated: false,
                persist_prefs: false,
                initial_update_available: None,
            },
            tx,
            None,
        );
        (app, rx)
    }

    fn render_at(app: &mut AppState, width: u16, height: u16) -> Buffer {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        let now = Instant::now();
        terminal
            .draw(|f| {
                app.render(f.area(), f.buffer_mut(), now);
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    #[test]
    fn renders_all_seven_phases_without_panicking_on_small_and_large_terminals() {
        let (mut app, _rx) = make_app();

        // 1. Input
        render_at(&mut app, 40, 16);
        render_at(&mut app, 120, 40);

        // 2. Probing
        app.url = "https://youtu.be/dQw4w9WgXcQ".into();
        app.platform = Some(detect_platform(&app.url));
        app.phase = Phase::Probing {
            status: "Fetching video info…".into(),
        };
        render_at(&mut app, 40, 16);
        render_at(&mut app, 120, 40);

        // 3. PlaylistPicking
        let pl = PlaylistInfo {
            title: "Lo-Fi Study Mix".into(),
            uploader: Some("Chillhop".into()),
            webpage_url: "https://youtube.com/playlist?list=PL1".into(),
            entries: vec![
                PlaylistEntry {
                    index: 1,
                    title: "Track 1".into(),
                    duration: Some(180.0),
                    uploader: None,
                    target_url: "https://youtu.be/1".into(),
                    playlist_item: None,
                },
                PlaylistEntry {
                    index: 2,
                    title: "Track 2".into(),
                    duration: Some(200.0),
                    uploader: None,
                    target_url: "https://youtu.be/2".into(),
                    playlist_item: None,
                },
            ],
        };
        app.phase = Phase::PlaylistPicking(PlaylistPickerState::new(pl, true));
        render_at(&mut app, 40, 16);
        render_at(&mut app, 120, 40);

        // 4. Picking
        let info = VideoInfo {
            title: "Sample Video With A Fairly Long Title To Wrap Cleanly".into(),
            uploader: Some("Creator".into()),
            duration: Some(125.0),
            webpage_url: None,
            extractor_key: None,
            thumbnail: None,
            view_count: None,
            upload_date: None,
            chapters: Vec::new(),
            formats: Some(vec![RawFormat {
                format_id: "137".into(),
                ext: Some("mp4".into()),
                vcodec: Some("avc1".into()),
                acodec: Some("none".into()),
                height: Some(1080),
                width: Some(1920),
                abr: None,
                tbr: Some(3000.0),
                filesize: Some(5_000_000.0),
                filesize_approx: None,
                fps: Some(60.0),
            }]),
        };
        app.choices = build_choices(&info);
        app.video_info = Some(info);
        app.phase = Phase::Picking { highlight: 0 };
        render_at(&mut app, 40, 16);
        render_at(&mut app, 80, 24);
        render_at(&mut app, 120, 40);

        // 5. Downloading
        app.phase = Phase::Downloading {
            choice: app.choices[0].clone(),
            video_index: 0,
            video_total: 2,
            video_title: "Track 1".into(),
            progress: Some(DownloadProgress {
                downloaded_bytes: 512_000.0,
                total_bytes: Some(1_024_000.0),
                speed: Some(256_000.0),
                eta: Some(2.0),
                part: 0,
                total_parts: 2,
            }),
            processing: false,
            refreshing: false,
            status_override: None,
        };
        render_at(&mut app, 40, 16);
        render_at(&mut app, 120, 40);

        // 6. Done
        app.phase = Phase::Done {
            filepaths: vec![PathBuf::from("/tmp/pakuru-test/video.mp4")],
        };
        render_at(&mut app, 40, 16);
        render_at(&mut app, 120, 40);

        // 7. Error
        app.phase = Phase::Error {
            message: "Network timeout while fetching info.".into(),
        };
        render_at(&mut app, 40, 16);
        render_at(&mut app, 120, 40);
    }

    #[test]
    fn cycles_theme_and_records_clickable_hit_targets() {
        let (mut app, _rx) = make_app();
        render_at(&mut app, 100, 30);

        assert!(app.hit_map.hit_test(50, 9).is_some() || app.hit_map.hit_test(50, 10).is_some());

        app.handle_key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL));
        assert_eq!(app.theme_mode, ThemeMode::Light);

        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.url_input.value(), "https://youtu.be/dQw4w9WgXcQ");
    }

    #[tokio::test]
    async fn handles_playlist_to_picking_and_back_and_keyboard_navigation() {
        let (mut app, _rx) = make_app();
        app.ytdlp = Some(YtDlpSource::System(PathBuf::from("yt-dlp")));
        app.url = "https://www.youtube.com/watch?v=1&list=PL1".into();

        let pl = PlaylistInfo {
            title: "Mix".into(),
            uploader: Some("Artist".into()),
            webpage_url: app.url.clone(),
            entries: vec![
                PlaylistEntry {
                    index: 1,
                    title: "One".into(),
                    duration: Some(30.0),
                    uploader: None,
                    target_url: "https://youtu.be/1".into(),
                    playlist_item: None,
                },
                PlaylistEntry {
                    index: 2,
                    title: "Two".into(),
                    duration: Some(45.0),
                    uploader: None,
                    target_url: "https://youtu.be/2".into(),
                    playlist_item: None,
                },
            ],
        };
        app.handle_app_event(AppEvent::ProbeFinished {
            run_id: 0,
            url: app.url.clone(),
            ytdlp: YtDlpSource::System(PathBuf::from("yt-dlp")),
            result: Box::new(Ok(ProbeOutput::Playlist(pl))),
        });
        assert!(matches!(app.phase, Phase::PlaylistPicking(_)));

        app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        match &app.phase {
            Phase::PlaylistPicking(p) => assert!(p.warning.is_some()),
            other => panic!("expected PlaylistPicking warning, got {other:?}"),
        }

        app.handle_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(matches!(app.phase, Phase::Picking { highlight: 0 }));
        assert_eq!(app.pending_entries.len(), 1);

        app.handle_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE));
        match app.phase {
            Phase::Picking { highlight } => assert_eq!(highlight, app.choices.len() - 1),
            _ => panic!("expected Picking"),
        }
        app.handle_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE));
        assert!(matches!(app.phase, Phase::Picking { highlight: 0 }));

        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(matches!(app.phase, Phase::PlaylistPicking(_)));
    }

    #[tokio::test]
    async fn cancelling_probe_via_logo_click_preserves_url_in_input() {
        let (mut app, _rx) = make_app();
        app.submit_url("https://youtu.be/dQw4w9WgXcQ");
        assert!(matches!(app.phase, Phase::Probing { .. }));

        render_at(&mut app, 80, 24);
        app.dispatch_click(ClickAction::GoHome);
        assert!(matches!(app.phase, Phase::Input { warning: None }));
        assert_eq!(app.url_input.value(), "https://youtu.be/dQw4w9WgXcQ");
        app.shutdown().await;
    }

    #[test]
    fn hover_moves_focus_and_options_work_in_picking_and_done() {
        let (mut app, _rx) = make_app();
        render_at(&mut app, 100, 30);
        let has_target = |app: &AppState, action: ClickAction| -> bool {
            (0..30u16).any(|y| (0..100u16).any(|x| app.hit_map.hit_test(x, y) == Some(action)))
        };
        let buf_text = |buf: &Buffer| -> String {
            (0..buf.area.height)
                .map(|y| {
                    (0..buf.area.width)
                        .map(|x| buf[(x, y)].symbol())
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n")
        };

        assert!(!has_target(&app, ClickAction::CycleCookies));
        app.handle_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL));
        assert_eq!(app.cookies_browser, Some(CookieBrowser::Chrome));
        let buf = render_at(&mut app, 100, 30);
        assert!(has_target(&app, ClickAction::CycleCookies));
        assert!(buf_text(&buf).contains("Login:Chrome"));
        // Cycle back off and verify default Picking hides the Login pill.
        while app.cookies_browser.is_some() {
            app.handle_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::CONTROL));
        }

        let info = VideoInfo {
            title: "Demo".into(),
            uploader: Some("Creator".into()),
            duration: Some(90.0),
            webpage_url: None,
            extractor_key: None,
            thumbnail: None,
            view_count: None,
            upload_date: None,
            chapters: Vec::new(),
            formats: Some(vec![
                RawFormat {
                    format_id: "137".into(),
                    ext: Some("mp4".into()),
                    vcodec: Some("avc1".into()),
                    acodec: Some("none".into()),
                    height: Some(1080),
                    width: Some(1920),
                    abr: None,
                    tbr: Some(3000.0),
                    filesize: Some(5_000_000.0),
                    filesize_approx: None,
                    fps: Some(60.0),
                },
                RawFormat {
                    format_id: "136".into(),
                    ext: Some("mp4".into()),
                    vcodec: Some("avc1".into()),
                    acodec: Some("none".into()),
                    height: Some(720),
                    width: Some(1280),
                    abr: None,
                    tbr: Some(1500.0),
                    filesize: Some(3_000_000.0),
                    filesize_approx: None,
                    fps: None,
                },
            ]),
        };
        app.choices = build_choices(&info);
        app.video_info = Some(info);
        app.phase = Phase::Picking { highlight: 0 };
        let picking_buf = render_at(&mut app, 100, 30);
        assert!(!has_target(&app, ClickAction::CycleCookies));
        assert!(!buf_text(&picking_buf).contains("Cookies"));

        // Hovering row 1 moves highlight directly to index 1.
        let mut choice1_pos = None;
        for y in 0..30u16 {
            for x in 0..100u16 {
                if app.hit_map.hit_test(x, y) == Some(ClickAction::SelectChoice(1)) {
                    choice1_pos = Some((x, y));
                    break;
                }
            }
        }
        let (hx, hy) = choice1_pos.expect("choice 1 hit target");
        app.handle_terminal_event(crossterm::event::Event::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: hx,
            row: hy,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(matches!(app.phase, Phase::Picking { highlight: 1 }));

        // `s` cycles subtitles and `t` edits + validates clip range.
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));
        assert_eq!(app.subtitles, SubtitleMode::ViEn);
        app.handle_key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE));
        assert!(app.clip_editing);
        for ch in "bad".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.clip_editing);
        assert!(app.clip_error.is_some());
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!app.clip_editing);

        app.handle_key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE));
        for ch in "00:10-00:30".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!app.clip_editing);
        assert_eq!(
            app.clip_section
                .as_ref()
                .map(TimeRange::display_label)
                .as_deref(),
            Some("00:10-00:30")
        );

        // Mouse wheel scrolls format choice highlight in Picking.
        app.handle_terminal_event(crossterm::event::Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: 0,
            row: 0,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(matches!(app.phase, Phase::Picking { highlight: 0 }));
        app.handle_terminal_event(crossterm::event::Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 0,
            row: 0,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(matches!(app.phase, Phase::Picking { highlight: 1 }));

        // Done screen shows [p] only for single-file downloads.
        app.phase = Phase::Done {
            filepaths: vec![PathBuf::from("/tmp/pakuru-test/video.mp4")],
        };
        render_at(&mut app, 100, 30);
        assert!(has_target(&app, ClickAction::OpenFolder));
        assert!(has_target(&app, ClickAction::PlayFile));
        assert!(has_target(&app, ClickAction::CopyPath));

        app.phase = Phase::Done {
            filepaths: vec![
                PathBuf::from("/tmp/pakuru-test/1.mp4"),
                PathBuf::from("/tmp/pakuru-test/2.mp4"),
            ],
        };
        render_at(&mut app, 100, 30);
        assert!(has_target(&app, ClickAction::OpenFolder));
        assert!(!has_target(&app, ClickAction::PlayFile));
        assert!(has_target(&app, ClickAction::CopyPath));

        // Auth-related Error screen shows a clear Browser login tip and footer action.
        app.toast = None;
        app.phase = Phase::Error {
            message: "Sign in to confirm you're not a bot".into(),
        };
        let err_buf = render_at(&mut app, 100, 30);
        let err_screen = buf_text(&err_buf);
        assert!(has_target(&app, ClickAction::CycleCookies));
        assert!(err_screen.contains("Need sign-in?"));
        assert!(err_screen.contains("Browser login"));
    }

    fn buf_text(buf: &Buffer) -> String {
        (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn renders_outer_frame_preview_thumbnail_and_speed_sparkline() {
        let (mut app, _rx) = make_app();

        // 1. Input screen: outer frame + top bar (left brand, right out_dir) + bottom bar
        let input_buf = render_at(&mut app, 100, 30);
        let top_row: String = (0..100).map(|x| input_buf[(x, 0)].symbol()).collect();
        assert!(top_row.starts_with("╭─ ◈ PAKURU v"));
        assert!(top_row.contains("/tmp/pakuru-test"));
        assert!(top_row.ends_with("─╮"));
        assert_eq!(input_buf[(0, 29)].symbol(), "╰");
        assert_eq!(input_buf[(99, 29)].symbol(), "╯");
        assert_eq!(input_buf[(0, 27)].symbol(), "├");
        assert_eq!(app.hit_map.hit_test(5, 0), Some(ClickAction::GoHome));

        // 2. Picking without native graphics (e.g. Ptyxis): shows Video card, no Preview mosaic
        let info = VideoInfo {
            title: "Pixel Art Showcase".into(),
            uploader: Some("Artist".into()),
            duration: Some(17.0),
            webpage_url: None,
            extractor_key: None,
            thumbnail: Some("https://img.example.com/thumb.jpg".into()),
            view_count: Some(12_450),
            upload_date: Some("20261216".into()),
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
        app.platform = Some(detect_platform("https://x.com/artist/status/1"));
        app.choices = build_choices(&info);
        app.video_info = Some(info);
        app.phase = Phase::Picking { highlight: 0 };

        let card_buf = render_at(&mut app, 100, 30);
        let card_text = buf_text(&card_buf);
        assert!(card_text.contains("Pick format"));
        assert!(card_text.contains("Video"));
        assert!(!card_text.contains("Preview"));
        assert!(card_text.contains("H.264"));
        assert!(card_text.contains("12.4K views"));
        assert!(card_text.contains("2026-12-16"));

        // 2b. Picking screen with native graphics protocol (Sixel/Kitty): shows HD Preview panel
        let mut picker = Picker::halfblocks();
        picker.set_protocol_type(ratatui_image::picker::ProtocolType::Sixel);
        let dyn_img = image::DynamicImage::new_rgb8(32, 18);
        app.thumbnail = ThumbnailState::Ready(Box::new(ReadyThumbnail {
            protocol: picker.new_resize_protocol(dyn_img),
        }));
        let pick_buf = render_at(&mut app, 100, 30);
        let pick_text = buf_text(&pick_buf);
        assert!(pick_text.contains("Preview"));
        assert!(pick_text.contains("H.264"));

        // 3. Downloading screen: live speed sparkline panel
        app.phase = Phase::Downloading {
            choice: app.choices[0].clone(),
            video_index: 0,
            video_total: 1,
            video_title: "Pixel Art Showcase".into(),
            progress: None,
            processing: false,
            refreshing: false,
            status_override: None,
        };
        for speed in [500_000.0, 1_200_000.0, 2_400_000.0, 1_800_000.0] {
            app.handle_app_event(AppEvent::DownloadProgress {
                run_id: app.active_run_id,
                event: DownloadEvent::Progress(DownloadProgress {
                    downloaded_bytes: 2_000_000.0,
                    total_bytes: Some(4_500_000.0),
                    speed: Some(speed),
                    eta: Some(2.0),
                    part: 0,
                    total_parts: 1,
                }),
            });
        }
        assert_eq!(app.speed_samples.len(), 4);
        assert!(app.peak_speed >= 2_400_000.0);
        app.next_tick_delay(Instant::now());

        let dl_buf = render_at(&mut app, 100, 30);
        let dl_text = buf_text(&dl_buf);
        assert!(dl_text.contains("Speed"));
        assert!(dl_text.contains("peak"));
        assert!(
            ["▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"]
                .iter()
                .any(|bar| dl_text.contains(bar))
        );
    }

    #[test]
    fn displays_in_tui_update_notice_and_handles_click() {
        let (mut app, _rx) = make_app();
        app.clipboard_url = None;
        app.handle_app_event(AppEvent::UpdateAvailable("v0.2.1".to_string()));

        let home_buf = render_at(&mut app, 100, 30);
        let home_text = buf_text(&home_buf);
        assert!(home_text.contains("↑ v0.2.1"));
        assert!(home_text.contains("pakuru --update"));
        assert_eq!(app.outcome.available_update.as_deref(), Some("v0.2.1"));

        app.dispatch_click(ClickAction::UpdateNotice);
        let toast_msg = app.toast.as_ref().map(|(m, _, _)| m.as_str()).unwrap_or("");
        assert!(toast_msg.contains("v0.2.1"));
        assert!(toast_msg.contains("pakuru --update"));
    }

    #[test]
    fn save_to_box_opens_hybrid_folder_picker_and_updates_out_dir() {
        let root = std::env::temp_dir().join(format!("pakuru-save-box-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let child = root.join("Anime");
        std::fs::create_dir_all(&child).unwrap();

        let (mut app, _rx) = make_app();
        app.out_dir = root.clone();
        let info = VideoInfo {
            title: "Save Path Test".into(),
            uploader: Some("Channel".into()),
            duration: Some(90.0),
            webpage_url: None,
            extractor_key: Some("Youtube".into()),
            thumbnail: None,
            view_count: None,
            upload_date: None,
            chapters: Vec::new(),
            formats: None,
        };
        app.choices = build_choices(&info);
        app.video_info = Some(info);
        app.phase = Phase::Picking { highlight: 0 };

        let buf = render_at(&mut app, 100, 30);
        let text = buf_text(&buf);
        assert!(text.contains("Save to"));
        assert!(text.contains("[d] choose"));

        // Press 'd' to open the TUI folder browser.
        app.handle_terminal_event(Event::Key(KeyEvent::new(
            KeyCode::Char('d'),
            KeyModifiers::NONE,
        )));
        assert!(app.folder_picker.is_some());
        let browse_buf = render_at(&mut app, 100, 30);
        let browse_text = buf_text(&browse_buf);
        assert!(browse_text.contains("Use this folder"));
        assert!(browse_text.contains("System picker"));
        assert!(browse_text.contains("Anime/"));

        // Open manual path prompt ('e'), cycle presets via Tab, and undo via Ctrl+Z.
        app.handle_terminal_event(Event::Key(KeyEvent::new(
            KeyCode::Char('e'),
            KeyModifiers::NONE,
        )));
        let before_tab = app.folder_picker.as_ref().unwrap().text_input.value();
        app.handle_terminal_event(Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)));
        assert_ne!(
            app.folder_picker.as_ref().unwrap().text_input.value(),
            before_tab
        );
        app.handle_terminal_event(Event::Key(KeyEvent::new(
            KeyCode::Char('z'),
            KeyModifiers::CONTROL,
        )));
        assert_eq!(
            app.folder_picker.as_ref().unwrap().text_input.value(),
            before_tab
        );

        // Reject existing regular file as destination.
        let file_probe = root.join("regular-file.txt");
        std::fs::write(&file_probe, b"x").unwrap();
        app.folder_picker
            .as_mut()
            .unwrap()
            .text_input
            .set_value(&file_probe.to_string_lossy());
        app.handle_terminal_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        assert!(app.folder_picker.as_ref().unwrap().error.is_some());

        // Commit valid custom directory from EditPath prompt.
        let custom_dir = root.join("CustomOut");
        app.folder_picker
            .as_mut()
            .unwrap()
            .text_input
            .set_value(&custom_dir.to_string_lossy());
        app.handle_terminal_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        assert!(app.folder_picker.is_none());
        assert_eq!(app.out_dir, custom_dir);

        // Clicking EditOutDir opens folder picker, and NativeFolderPicked updates out_dir.
        app.dispatch_click(ClickAction::EditOutDir);
        assert!(app.folder_picker.is_some());
        {
            let fp = app.folder_picker.as_mut().unwrap();
            fp.waiting_native = true;
            fp.native_request_id = 7;
        }
        app.handle_app_event(AppEvent::NativeFolderPicked {
            request_id: 7,
            result: Ok(NativeFolderOutcome::Picked(child.clone())),
        });
        assert!(app.folder_picker.is_none());
        assert_eq!(app.out_dir, child);

        // Esc cancels without altering out_dir.
        app.dispatch_click(ClickAction::EditOutDir);
        assert!(app.folder_picker.is_some());
        app.handle_terminal_event(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        assert!(app.folder_picker.is_none());
        assert_eq!(app.out_dir, child);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn renders_responsive_wide_terminal_and_wav_choice() {
        let (mut app, _rx) = make_app();
        let info = VideoInfo {
            title: "Wide Terminal Responsive Render".into(),
            uploader: Some("Creator".into()),
            duration: Some(120.0),
            webpage_url: None,
            extractor_key: Some("Youtube".into()),
            thumbnail: None,
            view_count: Some(50_000),
            upload_date: Some("20261217".into()),
            chapters: Vec::new(),
            formats: None,
        };
        app.choices = build_choices(&info);
        app.video_info = Some(info);
        app.phase = Phase::Picking { highlight: 0 };

        let wide_pick = render_at(&mut app, 180, 50);
        let wide_text = buf_text(&wide_pick);
        assert!(wide_text.contains("Audio only · MP3"));
        assert!(wide_text.contains("Audio only · WAV"));
        assert!(wide_text.contains("Save to"));
        // Verify Download panel stretches wider than the old 44-col hard cap on wide terminals.
        assert!(wide_text.contains("────────────────────────────────────────"));

        app.phase = Phase::Downloading {
            choice: app.choices.last().unwrap().clone(),
            video_index: 0,
            video_total: 1,
            video_title: "Wide Audio".into(),
            progress: Some(DownloadProgress {
                downloaded_bytes: 5_000_000.0,
                total_bytes: Some(10_000_000.0),
                speed: Some(1_000_000.0),
                eta: Some(5.0),
                part: 0,
                total_parts: 1,
            }),
            processing: false,
            refreshing: false,
            status_override: None,
        };
        render_at(&mut app, 180, 50);
    }

    #[test]
    fn home_ctrl_z_undoes_tab_paste_and_cancel_kept_url_silently() {
        let (mut app, _rx) = make_app();
        let home_buf = render_at(&mut app, 100, 30);
        let home_text = buf_text(&home_buf);
        // Ctrl+Z stays a hidden mechanism and must not appear in footer hints.
        assert!(!home_text.contains("^z"));

        app.handle_terminal_event(Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)));
        assert_eq!(app.url_input.value(), "https://youtu.be/dQw4w9WgXcQ");

        app.handle_terminal_event(Event::Key(KeyEvent::new(
            KeyCode::Char('z'),
            KeyModifiers::CONTROL,
        )));
        assert_eq!(app.url_input.value(), "");

        app.url = "https://youtu.be/dQw4w9WgXcQ".into();
        app.cancel_run_keep_url();
        assert_eq!(app.url_input.value(), "https://youtu.be/dQw4w9WgXcQ");
        app.handle_terminal_event(Event::Key(KeyEvent::new(
            KeyCode::Char('z'),
            KeyModifiers::CONTROL,
        )));
        assert_eq!(app.url_input.value(), "");
    }

    #[test]
    fn batch_queue_and_multiline_paste_enter_picking_cleanly() {
        let (mut app, _rx) = make_app();
        app.handle_terminal_event(Event::Paste(
            "https://youtu.be/first\n# note\nhttps://youtu.be/second\n".into(),
        ));
        assert_eq!(app.url_queue.len(), 2);
        app.handle_terminal_event(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        assert!(matches!(app.phase, Phase::Picking { .. }));
        assert_eq!(app.pending_queue.len(), 2);

        let rendered = render_at(&mut app, 110, 32);
        let text = buf_text(&rendered);
        assert!(text.contains("Batch Queue (2 links)"));
        assert!(text.contains("[c] MP4"));
        assert!(text.contains("[b] Sponsor:off"));
        assert!(text.contains("[m] Tags:on"));
        assert!(text.contains("[p] Folder:flat"));
        assert!(text.contains("[n] Name:title"));

        app.handle_terminal_event(Event::Key(KeyEvent::new(
            KeyCode::Char('c'),
            KeyModifiers::NONE,
        )));
        let mkv_text = buf_text(&render_at(&mut app, 110, 32));
        assert!(mkv_text.contains("[c] MKV"));
        assert!(mkv_text.contains("1080p · MKV"));
    }

    #[test]
    fn history_picker_opens_filters_and_submits_or_loads_input() {
        let (mut app, _rx) = make_app();
        app.history_entries = vec![
            HistoryEntry {
                url: "https://youtu.be/one".into(),
                title: Some("Rust Stream".into()),
                platform: Some("YouTube".into()),
                saved_at_unix: 100,
            },
            HistoryEntry {
                url: "https://x.com/two".into(),
                title: Some("Synthwave Clip".into()),
                platform: Some("X / Twitter".into()),
                saved_at_unix: 50,
            },
        ];
        app.open_history_picker();
        let modal = buf_text(&render_at(&mut app, 100, 30));
        assert!(modal.contains("History (2)"));
        assert!(modal.contains("Rust Stream"));

        app.handle_terminal_event(Event::Key(KeyEvent::new(
            KeyCode::Char('s'),
            KeyModifiers::NONE,
        )));
        app.handle_terminal_event(Event::Key(KeyEvent::new(
            KeyCode::Char('y'),
            KeyModifiers::NONE,
        )));
        let filtered = buf_text(&render_at(&mut app, 100, 30));
        assert!(filtered.contains("History (1/2)"));

        app.handle_terminal_event(Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)));
        assert!(app.history_picker.is_none());
        assert_eq!(app.url_input.value(), "https://x.com/two");
    }

    #[test]
    fn watch_clipboard_seeds_then_queues_new_unique_urls() {
        let (mut app, _rx) = make_app();
        app.watch_clipboard = true;
        app.ingest_watched_clipboard("https://youtu.be/stale");
        assert!(app.url_queue.is_empty());

        app.ingest_watched_clipboard("https://youtu.be/new1\nhttps://x.com/user/status/2");
        assert_eq!(app.url_queue.len(), 2);

        app.ingest_watched_clipboard("https://youtu.be/new1");
        assert_eq!(app.url_queue.len(), 2);
    }

    #[test]
    fn presets_chapters_and_smart_error_recovery_render_cleanly() {
        let (mut app, _rx) = make_app();
        app.chapters = vec![
            VideoChapter {
                title: "Opening".into(),
                start_time: 0.0,
                end_time: 30.0,
            },
            VideoChapter {
                title: "Demo".into(),
                start_time: 30.0,
                end_time: 90.0,
            },
        ];
        app.selected_chapters = vec![true, true];
        app.choices = build_playlist_choices();
        app.phase = Phase::Picking { highlight: 0 };

        let pick_text = buf_text(&render_at(&mut app, 120, 34));
        assert!(pick_text.contains("[f] Custom"));
        assert!(pick_text.contains("[h] Chapters (2)"));

        // Cycling Preset -> Quick -> Music selects FLAC cleanly.
        app.handle_terminal_event(Event::Key(KeyEvent::new(
            KeyCode::Char('f'),
            KeyModifiers::NONE,
        )));
        assert_eq!(app.preset, PresetMode::Quick);
        app.handle_terminal_event(Event::Key(KeyEvent::new(
            KeyCode::Char('f'),
            KeyModifiers::NONE,
        )));
        assert_eq!(app.preset, PresetMode::Music);
        assert!(matches!(
            app.phase,
            Phase::Picking { highlight } if app.choices[highlight].primary.contains("FLAC")
        ));

        app.open_chapter_picker();
        let ch_text = buf_text(&render_at(&mut app, 100, 30));
        assert!(ch_text.contains("Chapters (2/2)"));
        assert!(ch_text.contains("Opening"));
        app.confirm_chapter_picker();
        assert!(app.split_selected_chapters);

        app.phase = Phase::Error {
            message: "ConnectionResetError(104, 'Connection reset by peer')".into(),
        };
        let err_text = buf_text(&render_at(&mut app, 100, 30));
        assert!(err_text.contains("Retry IPv4"));
    }
}
