use std::time::Instant;

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

use super::{AppState, Phase};
use crate::tui::hit_map::ClickAction;
use crate::tui::widgets::folder_picker::FolderInputMode;
use crate::tui::widgets::text_input::TextInputAction;

impl AppState {
    pub fn handle_terminal_event(&mut self, event: Event) {
        match event {
            Event::Key(key) if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) => {
                self.handle_key(key)
            }
            Event::Paste(text) => self.handle_paste(&text),
            Event::Mouse(mouse) => self.handle_mouse(mouse),
            _ => {}
        }
    }

    fn handle_paste(&mut self, text: &str) {
        if matches!(self.phase, Phase::Picking { .. }) && self.clip_editing {
            if !matches!(self.clip_input.handle_paste(text), TextInputAction::Ignored) {
                self.clip_error = None;
            }
            return;
        }
        if matches!(self.phase, Phase::Picking { .. })
            && let Some(ref mut fp) = self.folder_picker
        {
            if fp.input_mode != FolderInputMode::Browse
                && !matches!(fp.text_input.handle_paste(text), TextInputAction::Ignored)
            {
                fp.error = None;
            }
            return;
        }
        if !matches!(self.phase, Phase::Input { .. }) {
            return;
        }
        match self.url_input.handle_paste(text) {
            TextInputAction::Submit(val) => self.submit_url(&val),
            TextInputAction::Changed => {
                if let Phase::Input { ref mut warning } = self.phase {
                    *warning = None;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn handle_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C')) {
            self.should_quit = true;
            return;
        }
        if ctrl && matches!(key.code, KeyCode::Char('t') | KeyCode::Char('T')) {
            self.cycle_theme();
            return;
        }
        if ctrl && matches!(key.code, KeyCode::Char('b') | KeyCode::Char('B')) {
            self.cycle_cookies();
            return;
        }

        if matches!(self.phase, Phase::Picking { .. }) && self.clip_editing {
            match key.code {
                KeyCode::Esc => self.cancel_clip_editor(),
                KeyCode::Enter => self.commit_clip_editor(),
                _ => match self.clip_input.handle_key(key) {
                    TextInputAction::Submit(_) => self.commit_clip_editor(),
                    TextInputAction::Changed => self.clip_error = None,
                    TextInputAction::Tab | TextInputAction::Ignored => {}
                },
            }
            return;
        }

        if matches!(self.phase, Phase::Picking { .. }) && self.folder_picker.is_some() {
            let input_mode = self
                .folder_picker
                .as_ref()
                .map(|fp| fp.input_mode)
                .unwrap_or(FolderInputMode::Browse);
            if input_mode != FolderInputMode::Browse {
                match key.code {
                    KeyCode::Esc => {
                        if let Some(ref mut fp) = self.folder_picker {
                            fp.cancel_inline_input();
                        }
                    }
                    KeyCode::Enter => self.commit_folder_picker_inline(),
                    KeyCode::Tab if input_mode == FolderInputMode::EditPath => {
                        if let Some(ref mut fp) = self.folder_picker {
                            fp.cycle_edit_preset();
                        }
                    }
                    _ => {
                        let act = self
                            .folder_picker
                            .as_mut()
                            .map(|fp| fp.text_input.handle_key(key))
                            .unwrap_or(TextInputAction::Ignored);
                        match act {
                            TextInputAction::Submit(_) => self.commit_folder_picker_inline(),
                            TextInputAction::Tab if input_mode == FolderInputMode::EditPath => {
                                if let Some(ref mut fp) = self.folder_picker {
                                    fp.cycle_edit_preset();
                                }
                            }
                            TextInputAction::Changed => {
                                if let Some(ref mut fp) = self.folder_picker {
                                    fp.error = None;
                                }
                            }
                            TextInputAction::Tab | TextInputAction::Ignored => {}
                        }
                    }
                }
                return;
            }

            match key.code {
                KeyCode::Esc => self.cancel_folder_picker(),
                KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('K') => {
                    if let Some(ref mut fp) = self.folder_picker {
                        fp.move_up();
                    }
                }
                KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('J') => {
                    if let Some(ref mut fp) = self.folder_picker {
                        fp.move_down();
                    }
                }
                KeyCode::Left | KeyCode::Char('h') | KeyCode::Char('H') | KeyCode::Backspace => {
                    if let Some(ref mut fp) = self.folder_picker {
                        fp.go_parent();
                    }
                }
                KeyCode::Right | KeyCode::Char('l') | KeyCode::Char('L') => {
                    if let Some(ref mut fp) = self.folder_picker {
                        fp.step_into_focused();
                    }
                }
                KeyCode::Enter => {
                    if let Some(cursor) = self.folder_picker.as_ref().map(|fp| fp.cursor) {
                        self.activate_folder_picker_row(cursor);
                    }
                }
                KeyCode::Char(' ') | KeyCode::Char('s') | KeyCode::Char('S') => {
                    self.confirm_current_folder_picker();
                }
                KeyCode::Char('f') | KeyCode::Char('F') => self.launch_native_folder_picker(),
                KeyCode::Char('n') | KeyCode::Char('N') => {
                    if let Some(ref mut fp) = self.folder_picker {
                        fp.open_new_folder_prompt();
                    }
                }
                KeyCode::Char('e') | KeyCode::Char('E') => {
                    if let Some(ref mut fp) = self.folder_picker {
                        fp.open_edit_path_prompt();
                    }
                }
                KeyCode::Char('.') => {
                    if let Some(ref mut fp) = self.folder_picker {
                        fp.toggle_hidden();
                    }
                }
                KeyCode::Char(c @ '1'..='9') => {
                    let idx = (c as usize) - ('1' as usize);
                    self.activate_folder_picker_preset(idx);
                }
                _ => {}
            }
            return;
        }

        match &mut self.phase {
            Phase::Input { warning } => match self.url_input.handle_key(key) {
                TextInputAction::Submit(val) => self.submit_url(&val),
                TextInputAction::Tab => {
                    if self.url_input.is_empty()
                        && let Some(clipped) = self.clipboard_url.clone()
                    {
                        self.url_input.set_value_undoable(&clipped);
                        *warning = None;
                    }
                }
                TextInputAction::Changed => {
                    *warning = None;
                }
                TextInputAction::Ignored => {}
            },
            Phase::Probing { .. } | Phase::Downloading { .. } => {
                if key.code == KeyCode::Esc {
                    self.cancel_run_keep_url();
                }
            }
            Phase::PlaylistPicking(picker) => match key.code {
                KeyCode::Esc => self.reset_to_input(),
                KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('K') => picker.move_up(),
                KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('J') => picker.move_down(),
                KeyCode::Char(' ') => picker.toggle_current(),
                KeyCode::Char('a') | KeyCode::Char('A') => picker.toggle_all(),
                KeyCode::Char('s') | KeyCode::Char('S') if picker.hybrid_single_available => {
                    self.switch_hybrid_to_single_video();
                }
                KeyCode::Enter => self.confirm_playlist_selection(),
                _ => {}
            },
            Phase::Picking { highlight } => {
                let len = self.choices.len();
                match key.code {
                    KeyCode::Esc => {
                        if let Some(backup) = self.playlist_backup.take() {
                            self.pending_entries.clear();
                            self.choices.clear();
                            self.hovered_action = None;
                            self.list_entered_at = Instant::now();
                            self.phase = Phase::PlaylistPicking(backup);
                        } else {
                            self.reset_to_input();
                        }
                    }
                    KeyCode::Char('s') | KeyCode::Char('S') => self.cycle_subtitles(),
                    KeyCode::Char('t') | KeyCode::Char('T') => self.open_clip_editor(),
                    KeyCode::Char('d') | KeyCode::Char('D') => self.open_folder_picker(),
                    KeyCode::Up | KeyCode::Char('k') | KeyCode::Char('K') if len > 0 => {
                        *highlight = (*highlight + len - 1) % len;
                    }
                    KeyCode::Down | KeyCode::Char('j') | KeyCode::Char('J') if len > 0 => {
                        *highlight = (*highlight + 1) % len;
                    }
                    KeyCode::Char(c @ '1'..='9') => {
                        let idx = (c as usize) - ('1' as usize);
                        if idx < len {
                            self.start_download(idx);
                        }
                    }
                    KeyCode::Enter => {
                        let idx = *highlight;
                        self.start_download(idx);
                    }
                    _ => {}
                }
            }
            Phase::Done { .. } => match key.code {
                KeyCode::Char('o') | KeyCode::Char('O') => self.open_done_folder(),
                KeyCode::Char('p') | KeyCode::Char('P') => self.play_done_file(),
                KeyCode::Char('c') | KeyCode::Char('C') => self.copy_done_paths(),
                KeyCode::Esc | KeyCode::Enter => self.reset_to_input(),
                _ => {}
            },
            Phase::Error { .. } => {
                if matches!(key.code, KeyCode::Esc | KeyCode::Enter) {
                    self.reset_to_input();
                }
            }
        }
    }

    fn handle_mouse(&mut self, mouse: MouseEvent) {
        match mouse.kind {
            MouseEventKind::Moved => {
                let next = self.hit_map.hit_test(mouse.column, mouse.row);
                if next != self.hovered_action {
                    if next == Some(ClickAction::GoHome) {
                        self.logo.trigger_sweep(Instant::now());
                    }
                    if let Some(ClickAction::SelectChoice(idx)) = next
                        && !self.clip_editing
                        && self.folder_picker.is_none()
                        && let Phase::Picking { ref mut highlight } = self.phase
                        && idx < self.choices.len()
                    {
                        *highlight = idx;
                    }
                    if let Some(ClickAction::FolderSelectRow(idx)) = next
                        && let Some(ref mut fp) = self.folder_picker
                        && fp.input_mode == FolderInputMode::Browse
                        && idx < fp.rows.len()
                    {
                        fp.cursor = idx;
                    }
                    if let Some(ClickAction::TogglePlaylistItem(idx)) = next
                        && let Phase::PlaylistPicking(ref mut picker) = self.phase
                        && idx < picker.playlist.entries.len()
                    {
                        picker.cursor = idx;
                        picker.warning = None;
                    }
                    self.hovered_action = next;
                }
            }
            MouseEventKind::ScrollUp => match &mut self.phase {
                Phase::PlaylistPicking(picker) => picker.move_up(),
                Phase::Picking { highlight } if !self.clip_editing => {
                    if let Some(ref mut fp) = self.folder_picker {
                        if fp.input_mode == FolderInputMode::Browse {
                            fp.move_up();
                        }
                    } else if !self.choices.is_empty() {
                        *highlight = highlight.saturating_sub(1);
                    }
                }
                _ => {}
            },
            MouseEventKind::ScrollDown => match &mut self.phase {
                Phase::PlaylistPicking(picker) => picker.move_down(),
                Phase::Picking { highlight } if !self.clip_editing => {
                    if let Some(ref mut fp) = self.folder_picker {
                        if fp.input_mode == FolderInputMode::Browse {
                            fp.move_down();
                        }
                    } else if !self.choices.is_empty() {
                        *highlight = (*highlight + 1).min(self.choices.len() - 1);
                    }
                }
                _ => {}
            },
            MouseEventKind::Down(MouseButton::Left) => {
                let Some(action) = self.hit_map.hit_test(mouse.column, mouse.row) else {
                    return;
                };
                self.dispatch_click(action);
            }
            _ => {}
        }
    }

    pub(crate) fn dispatch_click(&mut self, action: ClickAction) {
        match action {
            ClickAction::GoHome => match self.phase {
                Phase::Probing { .. } | Phase::Downloading { .. } => self.cancel_run_keep_url(),
                Phase::Input { .. } => {}
                _ => self.reset_to_input(),
            },
            ClickAction::SubmitUrl => {
                let val = self.url_input.value();
                self.submit_url(&val);
            }
            ClickAction::SelectChoice(idx) => {
                if matches!(self.phase, Phase::Picking { .. })
                    && !self.clip_editing
                    && self.folder_picker.is_none()
                {
                    self.start_download(idx);
                }
            }
            ClickAction::TogglePlaylistItem(idx) => {
                if let Phase::PlaylistPicking(ref mut picker) = self.phase {
                    picker.toggle_index(idx);
                }
            }
            ClickAction::PlaylistSelectAll => {
                if let Phase::PlaylistPicking(ref mut picker) = self.phase {
                    picker.toggle_all();
                }
            }
            ClickAction::PlaylistSingleVideo => {
                if matches!(
                    self.phase,
                    Phase::PlaylistPicking(ref p) if p.hybrid_single_available
                ) {
                    self.switch_hybrid_to_single_video();
                }
            }
            ClickAction::CycleCookies => self.cycle_cookies(),
            ClickAction::CycleSubtitles => {
                if matches!(self.phase, Phase::Picking { .. }) {
                    self.cycle_subtitles();
                }
            }
            ClickAction::EditClipSection => {
                if matches!(self.phase, Phase::Picking { .. }) {
                    if self.clip_editing {
                        self.cancel_clip_editor();
                    } else {
                        self.open_clip_editor();
                    }
                }
            }
            ClickAction::EditOutDir => {
                if matches!(self.phase, Phase::Picking { .. }) {
                    if self.folder_picker.is_some() {
                        self.cancel_folder_picker();
                    } else {
                        self.open_folder_picker();
                    }
                }
            }
            ClickAction::FolderSelectRow(idx) => {
                if matches!(self.phase, Phase::Picking { .. }) && self.folder_picker.is_some() {
                    self.activate_folder_picker_row(idx);
                }
            }
            ClickAction::FolderJumpPreset(idx) => {
                if matches!(self.phase, Phase::Picking { .. }) && self.folder_picker.is_some() {
                    self.activate_folder_picker_preset(idx);
                }
            }
            ClickAction::FolderConfirmCurrent => {
                if matches!(self.phase, Phase::Picking { .. }) && self.folder_picker.is_some() {
                    self.confirm_current_folder_picker();
                }
            }
            ClickAction::FolderNativeBrowse => {
                if matches!(self.phase, Phase::Picking { .. }) && self.folder_picker.is_some() {
                    self.launch_native_folder_picker();
                }
            }
            ClickAction::FolderStartNew => {
                if let Some(ref mut fp) = self.folder_picker {
                    fp.open_new_folder_prompt();
                }
            }
            ClickAction::FolderStartEdit => {
                if let Some(ref mut fp) = self.folder_picker {
                    fp.open_edit_path_prompt();
                }
            }
            ClickAction::FolderToggleHidden => {
                if let Some(ref mut fp) = self.folder_picker {
                    fp.toggle_hidden();
                }
            }
            ClickAction::OpenFolder => self.open_done_folder(),
            ClickAction::PlayFile => self.play_done_file(),
            ClickAction::CopyPath => self.copy_done_paths(),
            ClickAction::Confirm => match self.phase {
                Phase::Input { .. } => {
                    let val = self.url_input.value();
                    self.submit_url(&val);
                }
                Phase::PlaylistPicking(_) => self.confirm_playlist_selection(),
                Phase::Picking { highlight } => {
                    if self.clip_editing {
                        self.commit_clip_editor();
                    } else if let Some(ref fp) = self.folder_picker {
                        if fp.input_mode != FolderInputMode::Browse {
                            self.commit_folder_picker_inline();
                        } else {
                            let cursor = fp.cursor;
                            self.activate_folder_picker_row(cursor);
                        }
                    } else {
                        self.start_download(highlight);
                    }
                }
                Phase::Done { .. } | Phase::Error { .. } => self.reset_to_input(),
                _ => {}
            },
            ClickAction::BackOrCancel => match self.phase {
                Phase::Probing { .. } | Phase::Downloading { .. } => self.cancel_run_keep_url(),
                Phase::Picking { .. } => {
                    if self.clip_editing {
                        self.cancel_clip_editor();
                    } else if self.folder_picker.is_some() {
                        let inline = self
                            .folder_picker
                            .as_ref()
                            .is_some_and(|fp| fp.input_mode != FolderInputMode::Browse);
                        if inline {
                            if let Some(ref mut fp) = self.folder_picker {
                                fp.cancel_inline_input();
                            }
                        } else {
                            self.cancel_folder_picker();
                        }
                    } else if let Some(backup) = self.playlist_backup.take() {
                        self.pending_entries.clear();
                        self.choices.clear();
                        self.hovered_action = None;
                        self.list_entered_at = Instant::now();
                        self.phase = Phase::PlaylistPicking(backup);
                    } else {
                        self.reset_to_input();
                    }
                }
                Phase::PlaylistPicking(_) | Phase::Done { .. } | Phase::Error { .. } => {
                    self.reset_to_input()
                }
                Phase::Input { .. } => {}
            },
            ClickAction::CycleTheme => self.cycle_theme(),
            ClickAction::UpdateNotice => {
                if let Some(ref ver) = self.available_update {
                    let msg = format!("Update {ver} available — run `pakuru --update`");
                    self.set_toast(msg, false);
                }
            }
            ClickAction::Quit => self.should_quit = true,
        }
    }
}
