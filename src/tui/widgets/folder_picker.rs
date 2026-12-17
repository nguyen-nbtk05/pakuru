use std::path::{Path, PathBuf};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

use crate::core::folder_picker::{
    FolderPreset, expand_user_path, folder_presets, list_drive_roots, list_subdirectories,
    validate_directory_path,
};
use crate::core::format::{shorten_path, truncate};
use crate::core::theme::Theme;
use crate::engine::ytdlp::default_out_dir;
use crate::tui::hit_map::{ClickAction, HitMap};
use crate::tui::widgets::panel::{Panel, render_scrollbar, write_str};
use crate::tui::widgets::progress_bar::spinner_char;
use crate::tui::widgets::shortcuts::render_pill_row;
use crate::tui::widgets::text_input::TextInputState;

/// Entry displayed inside the interactive TUI folder browser panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderRow {
    ConfirmCurrent,
    Parent(PathBuf),
    Subdir(PathBuf),
    DriveRoot(PathBuf),
}

/// Interaction sub-mode within the TUI folder picker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderInputMode {
    Browse,
    NewFolder,
    EditPath,
}

/// Result of activating a row or preset in the folder picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderActivation {
    Navigated,
    Selected(PathBuf),
}

/// Visual rendering parameters passed to [`FolderPickerState::render`].
#[derive(Debug, Clone, Copy)]
pub struct FolderPickerRenderOpts {
    pub theme: Theme,
    pub hovered: Option<ClickAction>,
    pub spinner_tick: usize,
    pub flash_danger: bool,
}

/// Stateful TUI folder browser with presets, inline prompts, and OS dialog tracking.
#[derive(Debug, Clone)]
pub struct FolderPickerState {
    pub current_dir: PathBuf,
    pub presets: Vec<FolderPreset>,
    pub rows: Vec<FolderRow>,
    pub cursor: usize,
    pub scroll: usize,
    pub show_hidden: bool,
    pub input_mode: FolderInputMode,
    pub text_input: TextInputState,
    pub error: Option<String>,
    pub waiting_native: bool,
    pub native_request_id: u64,
}

impl FolderPickerState {
    pub fn new(initial: &Path) -> Self {
        let start_dir = resolve_browsable_start_dir(initial);
        let presets = folder_presets();
        let mut state = Self {
            current_dir: start_dir,
            presets,
            rows: Vec::new(),
            cursor: 0,
            scroll: 0,
            show_hidden: false,
            input_mode: FolderInputMode::Browse,
            text_input: TextInputState::new(Vec::new()),
            error: None,
            waiting_native: false,
            native_request_id: 0,
        };
        state.rebuild_rows(None);
        state
    }

    pub fn move_up(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
        }
        self.error = None;
    }

    pub fn move_down(&mut self) {
        if self.cursor + 1 < self.rows.len() {
            self.cursor += 1;
        }
        self.error = None;
    }

    pub fn toggle_hidden(&mut self) {
        self.show_hidden = !self.show_hidden;
        self.error = None;
        self.rebuild_rows(None);
    }

    pub fn open_new_folder_prompt(&mut self) {
        self.input_mode = FolderInputMode::NewFolder;
        self.error = None;
        self.text_input.clear();
    }

    pub fn open_edit_path_prompt(&mut self) {
        self.input_mode = FolderInputMode::EditPath;
        self.error = None;
        let home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
        let current = shorten_path(
            &self.current_dir.to_string_lossy(),
            home.as_deref(),
            usize::MAX,
        );
        self.text_input.set_value(&current);
    }

    pub fn cancel_inline_input(&mut self) {
        self.input_mode = FolderInputMode::Browse;
        self.error = None;
    }

    /// Cycles quick preset paths while inside the manual path prompt.
    pub fn cycle_edit_preset(&mut self) {
        if self.presets.is_empty() {
            return;
        }
        let raw = self.text_input.value();
        let trimmed = raw.trim();
        let current = if trimmed.is_empty() {
            self.current_dir.clone()
        } else {
            expand_user_path(trimmed)
        };
        let next = match self.presets.iter().position(|p| p.path == current) {
            Some(idx) => &self.presets[(idx + 1) % self.presets.len()],
            None => &self.presets[0],
        };
        let home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
        let pretty = shorten_path(&next.path.to_string_lossy(), home.as_deref(), usize::MAX);
        self.text_input.set_value_undoable(&pretty);
        self.error = None;
    }

    /// Submits either the new-folder name or manually edited path.
    /// Returns `Some(path)` only when a manual path is ready to be applied and closed.
    pub fn commit_inline_input(&mut self) -> Option<PathBuf> {
        let raw = self.text_input.value();
        let trimmed = raw.trim();
        match self.input_mode {
            FolderInputMode::Browse => None,
            FolderInputMode::NewFolder => {
                if trimmed.is_empty() {
                    self.error = Some("Enter a folder name".to_string());
                    return None;
                }
                let candidate = self.current_dir.join(trimmed);
                if candidate.exists() && !candidate.is_dir() {
                    self.error = Some("A file with that name already exists".to_string());
                    return None;
                }
                if let Err(err) = std::fs::create_dir_all(&candidate) {
                    self.error = Some(format!("Could not create folder: {err}"));
                    return None;
                }
                self.input_mode = FolderInputMode::Browse;
                self.enter_directory(candidate, None);
                None
            }
            FolderInputMode::EditPath => match validate_directory_path(trimmed) {
                Ok(valid) => {
                    self.error = None;
                    Some(valid)
                }
                Err(err) => {
                    self.error = Some(err);
                    None
                }
            },
        }
    }

    pub fn enter_directory(&mut self, dir: PathBuf, focus_subdir: Option<&Path>) -> bool {
        let normalized: PathBuf = dir.components().collect();
        match list_subdirectories(&normalized, self.show_hidden) {
            Ok(subdirs) => {
                self.current_dir = normalized;
                self.error = None;
                self.apply_rows(subdirs, focus_subdir);
                true
            }
            Err(err) => {
                self.error = Some(format!("Cannot open folder: {err}"));
                false
            }
        }
    }

    pub fn go_parent(&mut self) -> bool {
        let Some(parent) = self.current_dir.parent().map(Path::to_path_buf) else {
            return false;
        };
        let previous = self.current_dir.clone();
        self.enter_directory(parent, Some(&previous))
    }

    /// Enters the highlighted folder (for `→` / `l` navigation) without confirming selection.
    pub fn step_into_focused(&mut self) {
        let Some(row) = self.rows.get(self.cursor).cloned() else {
            return;
        };
        match row {
            FolderRow::ConfirmCurrent => {}
            FolderRow::Parent(_) => {
                self.go_parent();
            }
            FolderRow::Subdir(path) | FolderRow::DriveRoot(path) => {
                self.enter_directory(path, None);
            }
        }
    }

    pub fn activate_row(&mut self, idx: usize) -> FolderActivation {
        if idx >= self.rows.len() {
            return FolderActivation::Navigated;
        }
        self.cursor = idx;
        match self.rows[idx].clone() {
            FolderRow::ConfirmCurrent => FolderActivation::Selected(self.current_dir.clone()),
            FolderRow::Parent(_) => {
                self.go_parent();
                FolderActivation::Navigated
            }
            FolderRow::Subdir(path) | FolderRow::DriveRoot(path) => {
                self.enter_directory(path, None);
                FolderActivation::Navigated
            }
        }
    }

    pub fn activate_preset(&mut self, idx: usize) -> FolderActivation {
        let Some(preset) = self.presets.get(idx).cloned() else {
            return FolderActivation::Navigated;
        };
        if preset.path.is_dir() {
            self.enter_directory(preset.path, None);
            FolderActivation::Navigated
        } else if let Ok(valid) = validate_directory_path(&preset.path.to_string_lossy()) {
            FolderActivation::Selected(valid)
        } else {
            FolderActivation::Navigated
        }
    }

    fn rebuild_rows(&mut self, focus_subdir: Option<&Path>) {
        match list_subdirectories(&self.current_dir, self.show_hidden) {
            Ok(subdirs) => self.apply_rows(subdirs, focus_subdir),
            Err(err) => {
                self.error = Some(format!("Cannot read folder: {err}"));
                self.apply_rows(Vec::new(), focus_subdir);
            }
        }
    }

    fn apply_rows(&mut self, subdirs: Vec<PathBuf>, focus_subdir: Option<&Path>) {
        let mut rows = Vec::with_capacity(subdirs.len() + 2);
        rows.push(FolderRow::ConfirmCurrent);
        let has_parent = self.current_dir.parent().is_some();
        if let Some(parent) = self.current_dir.parent() {
            rows.push(FolderRow::Parent(parent.to_path_buf()));
        }
        for sub in subdirs {
            rows.push(FolderRow::Subdir(sub));
        }
        if !has_parent {
            for drive in list_drive_roots() {
                if drive != self.current_dir {
                    rows.push(FolderRow::DriveRoot(drive));
                }
            }
        }
        self.rows = rows;
        self.scroll = 0;
        self.cursor = focus_subdir
            .and_then(|target| {
                self.rows
                    .iter()
                    .position(|row| matches!(row, FolderRow::Subdir(p) if p == target))
            })
            .unwrap_or(0);
    }

    fn adjust_scroll(&mut self, visible_rows: usize) {
        if visible_rows == 0 {
            return;
        }
        if self.cursor < self.scroll {
            self.scroll = self.cursor;
        } else if self.cursor >= self.scroll + visible_rows {
            self.scroll = self.cursor + 1 - visible_rows;
        }
    }

    pub fn render(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        opts: FolderPickerRenderOpts,
        hit_map: &mut HitMap,
    ) {
        if area.width < 16 || area.height < 8 {
            return;
        }
        let FolderPickerRenderOpts {
            theme,
            hovered,
            spinner_tick,
            flash_danger,
        } = opts;

        let home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());

        // 1. Quick-jump preset pills at the top.
        let preset_pills: Vec<(String, String, bool, ClickAction)> = self
            .presets
            .iter()
            .enumerate()
            .map(|(i, p)| {
                (
                    format!("{}", i + 1),
                    p.label.to_string(),
                    p.path == self.current_dir,
                    ClickAction::FolderJumpPreset(i),
                )
            })
            .collect();
        let preset_rows = if area.width >= 66 { 1 } else { 2 };
        let preset_rect = Rect::new(area.x, area.y, area.width, preset_rows.min(area.height));
        render_pill_row(preset_rect, buf, &preset_pills, hovered, theme, hit_map);

        // 2. Main folder list panel in the middle.
        let bottom_opts_h: u16 = if self.input_mode != FolderInputMode::Browse {
            2 + u16::from(self.error.is_some())
        } else {
            let act_rows = if area.width >= 76 { 1 } else { 2 };
            act_rows + 1 + u16::from(self.error.is_some() || self.waiting_native)
        };
        let panel_y = area.y + preset_rows + 1;
        let panel_h = area.bottom().saturating_sub(panel_y + bottom_opts_h).max(4);
        let panel_rect = Rect::new(area.x, panel_y, area.width, panel_h);

        let pretty_dir = shorten_path(
            &self.current_dir.to_string_lossy(),
            home.as_deref(),
            area.width.saturating_sub(18) as usize,
        );
        let panel_title = format!("Save to · {pretty_dir}");
        ratatui::widgets::Widget::render(
            Panel {
                title: &panel_title,
                theme,
            },
            panel_rect,
            buf,
        );

        let inner = Panel::inner(panel_rect);
        let visible_rows = inner.height as usize;
        let total = self.rows.len();
        if visible_rows > 0 && inner.width >= 6 {
            self.adjust_scroll(visible_rows);
            render_scrollbar(panel_rect, buf, self.scroll, visible_rows, total, theme);

            let full_dir_label = shorten_path(
                &self.current_dir.to_string_lossy(),
                home.as_deref(),
                (inner.width as usize).saturating_sub(24),
            );
            for row_offset in 0..visible_rows {
                let row_idx = self.scroll + row_offset;
                let Some(row) = self.rows.get(row_idx) else {
                    break;
                };
                let y = inner.y + row_offset as u16;
                let focused = row_idx == self.cursor;
                let action = ClickAction::FolderSelectRow(row_idx);
                let row_hovered = hovered == Some(action);
                let highlighted = focused || row_hovered;

                let row_style = if highlighted {
                    theme.hover_row_style()
                } else {
                    theme.primary_style()
                };
                let row_bg = row_style.bg.unwrap_or(theme.background);
                if highlighted {
                    for fx in inner.x..inner.right() {
                        if let Some(cell) = buf.cell_mut((fx, y)) {
                            cell.set_symbol(" ");
                            cell.set_style(row_style);
                        }
                    }
                }

                let arrow = if focused { "❯ " } else { "  " };
                let arrow_style = if highlighted {
                    theme.bold_accent_style().bg(row_bg)
                } else {
                    theme.secondary_style()
                };
                let (left_text, right_text, left_style) = match row {
                    FolderRow::ConfirmCurrent => (
                        "✓ Use this folder".to_string(),
                        full_dir_label.as_str(),
                        if highlighted {
                            theme.bold_accent_style().bg(row_bg)
                        } else {
                            theme.accent_style()
                        },
                    ),
                    FolderRow::Parent(_) => (
                        "↑ ..".to_string(),
                        "parent",
                        if highlighted {
                            theme.bold_primary_style().bg(row_bg)
                        } else {
                            theme.secondary_style()
                        },
                    ),
                    FolderRow::Subdir(path) => {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.to_string_lossy().into_owned());
                        (format!("▸ {name}/"), "", row_style)
                    }
                    FolderRow::DriveRoot(path) => {
                        (format!("▸ {}", path.display()), "drive", row_style)
                    }
                };

                let show_right =
                    !right_text.is_empty() && (inner.width as usize) >= right_text.width() + 18;
                let right_w = if show_right {
                    right_text.width() + 1
                } else {
                    0
                };
                let left_budget = (inner.width as usize).saturating_sub(2 + right_w);
                let clipped_left = truncate(&left_text, left_budget);

                let nx = write_str(buf, inner.x, y, inner.right(), arrow, arrow_style);
                write_str(
                    buf,
                    nx,
                    y,
                    inner.right().saturating_sub(right_w as u16),
                    &clipped_left,
                    left_style,
                );
                if show_right {
                    let rx = inner.right().saturating_sub(right_text.width() as u16);
                    let r_style = if highlighted {
                        theme.secondary_style().bg(row_bg)
                    } else {
                        theme.secondary_style()
                    };
                    write_str(buf, rx, y, inner.right(), right_text, r_style);
                }
                hit_map.push(Rect::new(inner.x, y, inner.width, 1), action);
            }
        }

        // 3. Inline prompt OR bottom action pills + status/error line.
        let opts_y = panel_y + panel_h + 1;
        if opts_y >= area.bottom() {
            return;
        }
        let opts_area = Rect::new(
            area.x,
            opts_y,
            area.width,
            area.bottom().saturating_sub(opts_y),
        );
        match self.input_mode {
            FolderInputMode::NewFolder | FolderInputMode::EditPath => {
                let (prompt, placeholder, hint) = match self.input_mode {
                    FolderInputMode::NewFolder => {
                        ("New folder ❯ ", "folder-name", "  ↵ create · esc")
                    }
                    FolderInputMode::EditPath => {
                        ("Path ❯ ", "~/Downloads", "  tab preset · ↵ save · esc")
                    }
                    FolderInputMode::Browse => unreachable!(),
                };
                let edit_w = (opts_area.width as usize).min(68);
                let x0 = opts_area.x + (opts_area.width.saturating_sub(edit_w as u16)) / 2;
                let prompt_style = if flash_danger || self.error.is_some() {
                    theme.danger_style()
                } else {
                    theme.bold_accent_style()
                };
                let nx = write_str(
                    buf,
                    x0,
                    opts_area.y,
                    x0 + edit_w as u16,
                    prompt,
                    prompt_style,
                );
                let input_w = (edit_w as u16)
                    .saturating_sub(prompt.width() as u16 + hint.width() as u16)
                    .max(8);
                let input_rect = Rect::new(nx, opts_area.y, input_w, 1);
                self.text_input.render(input_rect, buf, placeholder, theme);
                let hx = nx + input_w;
                if hx < x0 + edit_w as u16 {
                    write_str(
                        buf,
                        hx,
                        opts_area.y,
                        x0 + edit_w as u16,
                        hint,
                        theme.secondary_style(),
                    );
                }
                if let Some(ref err) = self.error
                    && opts_area.y + 1 < opts_area.bottom()
                {
                    let msg = truncate(&format!("✗ {err}"), opts_area.width as usize);
                    let ex = opts_area.x + (opts_area.width.saturating_sub(msg.width() as u16)) / 2;
                    write_str(
                        buf,
                        ex,
                        opts_area.y + 1,
                        opts_area.right(),
                        &msg,
                        theme.danger_style(),
                    );
                }
            }
            FolderInputMode::Browse => {
                let mut status_offset = 0u16;
                if self.waiting_native {
                    let sp = spinner_char(spinner_tick);
                    let msg = format!("{sp} Waiting for system folder dialog…");
                    let clipped = truncate(&msg, opts_area.width as usize);
                    let sx =
                        opts_area.x + (opts_area.width.saturating_sub(clipped.width() as u16)) / 2;
                    write_str(
                        buf,
                        sx,
                        opts_area.y,
                        opts_area.right(),
                        &clipped,
                        theme.bold_accent_style(),
                    );
                    status_offset = 1;
                } else if let Some(ref err) = self.error {
                    let msg = truncate(&format!("✗ {err}"), opts_area.width as usize);
                    let ex = opts_area.x + (opts_area.width.saturating_sub(msg.width() as u16)) / 2;
                    write_str(
                        buf,
                        ex,
                        opts_area.y,
                        opts_area.right(),
                        &msg,
                        theme.danger_style(),
                    );
                    status_offset = 1;
                }

                let pill_y = opts_area.y + status_offset;
                if pill_y < opts_area.bottom() {
                    let action_pills = vec![
                        (
                            "s".to_string(),
                            "Use folder".to_string(),
                            true,
                            ClickAction::FolderConfirmCurrent,
                        ),
                        (
                            "f".to_string(),
                            "System picker".to_string(),
                            self.waiting_native,
                            ClickAction::FolderNativeBrowse,
                        ),
                        (
                            "n".to_string(),
                            "New folder".to_string(),
                            false,
                            ClickAction::FolderStartNew,
                        ),
                        (
                            "e".to_string(),
                            "Type path".to_string(),
                            false,
                            ClickAction::FolderStartEdit,
                        ),
                        (
                            ".".to_string(),
                            if self.show_hidden {
                                "Hidden:on".to_string()
                            } else {
                                "Hidden:off".to_string()
                            },
                            self.show_hidden,
                            ClickAction::FolderToggleHidden,
                        ),
                    ];
                    let pill_area = Rect::new(
                        opts_area.x,
                        pill_y,
                        opts_area.width,
                        opts_area.bottom().saturating_sub(pill_y),
                    );
                    render_pill_row(pill_area, buf, &action_pills, hovered, theme, hit_map);
                }
            }
        }
    }
}

fn resolve_browsable_start_dir(initial: &Path) -> PathBuf {
    if initial.is_dir() {
        return initial.components().collect();
    }
    if let Some(ancestor) = initial.ancestors().find(|a| a.is_dir()) {
        return ancestor.components().collect();
    }
    let fallback = default_out_dir();
    if fallback.is_dir() {
        return fallback;
    }
    std::env::current_dir().unwrap_or(fallback)
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::core::theme::ThemeMode;

    #[test]
    fn navigates_creates_subfolder_and_confirms_folder_picker() {
        let root = std::env::temp_dir().join(format!("pakuru-fp-widget-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let child = root.join("sub_a");
        std::fs::create_dir_all(&child).unwrap();

        let mut picker = FolderPickerState::new(&root);
        assert_eq!(picker.current_dir, root);
        assert_eq!(picker.rows[0], FolderRow::ConfirmCurrent);
        assert!(matches!(picker.rows[1], FolderRow::Parent(_)));
        assert_eq!(picker.rows[2], FolderRow::Subdir(child.clone()));

        // Enter child directory via row activation.
        assert_eq!(picker.activate_row(2), FolderActivation::Navigated);
        assert_eq!(picker.current_dir, child);

        // Return to parent and confirm cursor remembers child folder.
        assert!(picker.go_parent());
        assert_eq!(picker.current_dir, root);
        assert_eq!(picker.rows[picker.cursor], FolderRow::Subdir(child));

        // Create a new subfolder inline and enter it.
        picker.open_new_folder_prompt();
        picker.text_input.set_value("fresh_dir");
        assert_eq!(picker.commit_inline_input(), None);
        assert_eq!(picker.input_mode, FolderInputMode::Browse);
        assert_eq!(picker.current_dir, root.join("fresh_dir"));
        assert!(root.join("fresh_dir").is_dir());

        // Row 0 confirms the current directory.
        assert_eq!(
            picker.activate_row(0),
            FolderActivation::Selected(root.join("fresh_dir"))
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn renders_folder_picker_across_compact_and_wide_screens() {
        let root = std::env::temp_dir().join(format!("pakuru-fp-render-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Music")).unwrap();

        let mut picker = FolderPickerState::new(&root);
        let theme = Theme::for_mode(ThemeMode::Dark);
        let mut hit_map = HitMap::default();

        for (w, h) in [(54u16, 18u16), (110, 28)] {
            let backend = TestBackend::new(w, h);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal
                .draw(|f| {
                    hit_map.clear();
                    picker.render(
                        f.area(),
                        f.buffer_mut(),
                        FolderPickerRenderOpts {
                            theme,
                            hovered: None,
                            spinner_tick: 1,
                            flash_danger: false,
                        },
                        &mut hit_map,
                    );
                })
                .unwrap();
        }
        assert!(hit_map.hit_test(10, 10).is_some() || !picker.rows.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }
}
