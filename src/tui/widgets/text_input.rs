use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use unicode_width::UnicodeWidthChar;

use crate::core::platforms::is_probably_url;
use crate::core::theme::Theme;

/// Result of handling an input event inside `TextInputState`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextInputAction {
    Ignored,
    Changed,
    Tab,
    Submit(String),
}

/// Single-line Unicode-aware readline editor with history recall, selection, and paste auto-submit.
#[derive(Debug, Clone, PartialEq, Eq)]
struct EditSnapshot {
    chars: Vec<char>,
    cursor: usize,
    anchor: Option<usize>,
}

const MAX_UNDO_HISTORY: usize = 64;

#[derive(Debug, Clone)]
pub struct TextInputState {
    chars: Vec<char>,
    cursor: usize,
    anchor: Option<usize>,
    history: Vec<String>,
    history_pos: Option<usize>,
    draft: String,
    scroll_idx: usize,
    undo_stack: Vec<EditSnapshot>,
    redo_stack: Vec<EditSnapshot>,
}

impl TextInputState {
    pub fn new(history: Vec<String>) -> Self {
        Self {
            chars: Vec::new(),
            cursor: 0,
            anchor: None,
            history,
            history_pos: None,
            draft: String::new(),
            scroll_idx: 0,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn value(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    pub fn has_history(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn set_value(&mut self, text: &str) {
        self.chars = text.chars().collect();
        self.cursor = self.chars.len();
        self.anchor = None;
        self.history_pos = None;
        self.scroll_idx = 0;
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    /// Replaces the text while recording the prior state for `Ctrl+Z` undo.
    pub fn set_value_undoable(&mut self, text: &str) {
        if self.value() == text {
            return;
        }
        self.push_undo_snapshot();
        self.chars = text.chars().collect();
        self.cursor = self.chars.len();
        self.anchor = None;
        self.history_pos = None;
        self.scroll_idx = 0;
    }

    pub fn set_history(&mut self, history: Vec<String>) {
        self.history = history;
        self.history_pos = None;
    }

    pub fn clear(&mut self) {
        self.chars.clear();
        self.cursor = 0;
        self.anchor = None;
        self.history_pos = None;
        self.draft.clear();
        self.scroll_idx = 0;
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    fn snapshot(&self) -> EditSnapshot {
        EditSnapshot {
            chars: self.chars.clone(),
            cursor: self.cursor,
            anchor: self.anchor,
        }
    }

    fn push_undo_snapshot(&mut self) {
        let snap = self.snapshot();
        if self.undo_stack.last() != Some(&snap) {
            if self.undo_stack.len() >= MAX_UNDO_HISTORY {
                self.undo_stack.remove(0);
            }
            self.undo_stack.push(snap);
        }
        self.redo_stack.clear();
    }

    fn restore_snapshot(&mut self, snap: EditSnapshot) {
        self.chars = snap.chars;
        self.cursor = snap.cursor.min(self.chars.len());
        self.anchor = snap.anchor.map(|a| a.min(self.chars.len()));
        self.history_pos = None;
        self.scroll_idx = 0;
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        let current = self.snapshot();
        self.redo_stack.push(current);
        self.restore_snapshot(prev);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let current = self.snapshot();
        self.undo_stack.push(current);
        self.restore_snapshot(next);
        true
    }

    fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        if anchor == self.cursor {
            None
        } else {
            Some((anchor.min(self.cursor), anchor.max(self.cursor)))
        }
    }

    fn place(&mut self, pos: usize, selecting: bool) {
        if selecting {
            if self.anchor.is_none() {
                self.anchor = Some(self.cursor);
            }
        } else {
            self.anchor = None;
        }
        self.cursor = pos.min(self.chars.len());
    }

    fn remove_range(&mut self, start: usize, end: usize) {
        let start = start.min(self.chars.len());
        let end = end.min(self.chars.len());
        if start < end {
            self.push_undo_snapshot();
            self.chars.drain(start..end);
        }
        self.cursor = start;
        self.anchor = None;
        self.history_pos = None;
    }

    fn recall(&mut self, text: &str) {
        self.chars = text.chars().collect();
        self.cursor = self.chars.len();
        self.anchor = None;
    }

    fn is_word_char(ch: char) -> bool {
        ch.is_alphanumeric() || ch == '_'
    }

    fn word_left(&self, from: usize) -> usize {
        let mut i = from.min(self.chars.len());
        while i > 0 && !Self::is_word_char(self.chars[i - 1]) {
            i -= 1;
        }
        while i > 0 && Self::is_word_char(self.chars[i - 1]) {
            i -= 1;
        }
        i
    }

    fn word_right(&self, from: usize) -> usize {
        let mut i = from.min(self.chars.len());
        while i < self.chars.len() && !Self::is_word_char(self.chars[i]) {
            i += 1;
        }
        while i < self.chars.len() && Self::is_word_char(self.chars[i]) {
            i += 1;
        }
        i
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> TextInputAction {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);

        match key.code {
            KeyCode::Enter => return TextInputAction::Submit(self.value()),
            KeyCode::Tab => return TextInputAction::Tab,
            KeyCode::PageUp | KeyCode::PageDown => return TextInputAction::Ignored,
            KeyCode::Esc => {
                self.anchor = None;
                return TextInputAction::Ignored;
            }
            KeyCode::Up => {
                if self.history.is_empty() {
                    return TextInputAction::Ignored;
                }
                if self.history_pos.is_none() {
                    self.draft = self.value();
                }
                let next = match self.history_pos {
                    None => 0,
                    Some(pos) => (pos + 1).min(self.history.len() - 1),
                };
                if Some(next) == self.history_pos {
                    return TextInputAction::Ignored;
                }
                self.history_pos = Some(next);
                let recalled = self.history[next].clone();
                self.recall(&recalled);
                return TextInputAction::Changed;
            }
            KeyCode::Down => {
                let Some(pos) = self.history_pos else {
                    return TextInputAction::Ignored;
                };
                if pos == 0 {
                    self.history_pos = None;
                    let draft = self.draft.clone();
                    self.recall(&draft);
                } else {
                    let next = pos - 1;
                    self.history_pos = Some(next);
                    let recalled = self.history[next].clone();
                    self.recall(&recalled);
                }
                return TextInputAction::Changed;
            }
            KeyCode::Home => {
                self.place(0, false);
                return TextInputAction::Changed;
            }
            KeyCode::End => {
                self.place(self.chars.len(), false);
                return TextInputAction::Changed;
            }
            KeyCode::Left => {
                if let Some((start, _)) = self.selection()
                    && !shift
                {
                    self.place(start, false);
                    return TextInputAction::Changed;
                }
                let target = if alt || ctrl {
                    self.word_left(self.cursor)
                } else {
                    self.cursor.saturating_sub(1)
                };
                self.place(target, shift);
                return TextInputAction::Changed;
            }
            KeyCode::Right => {
                if let Some((_, end)) = self.selection()
                    && !shift
                {
                    self.place(end, false);
                    return TextInputAction::Changed;
                }
                let target = if alt || ctrl {
                    self.word_right(self.cursor)
                } else {
                    (self.cursor + 1).min(self.chars.len())
                };
                self.place(target, shift);
                return TextInputAction::Changed;
            }
            KeyCode::Backspace => {
                if let Some((start, end)) = self.selection() {
                    self.remove_range(start, end);
                } else if alt {
                    let start = self.word_left(self.cursor);
                    self.remove_range(start, self.cursor);
                } else {
                    let start = self.cursor.saturating_sub(1);
                    self.remove_range(start, self.cursor);
                }
                return TextInputAction::Changed;
            }
            KeyCode::Delete => {
                if let Some((start, end)) = self.selection() {
                    self.remove_range(start, end);
                } else if alt {
                    let end = self.word_right(self.cursor);
                    self.remove_range(self.cursor, end);
                } else {
                    let end = (self.cursor + 1).min(self.chars.len());
                    self.remove_range(self.cursor, end);
                }
                return TextInputAction::Changed;
            }
            KeyCode::Char(c) if ctrl && !alt => {
                match c.to_ascii_lowercase() {
                    'a' => self.place(0, false),
                    'e' => self.place(self.chars.len(), false),
                    'u' => {
                        let end = self.selection().map(|(_, e)| e).unwrap_or(self.cursor);
                        self.remove_range(0, end);
                    }
                    'k' => {
                        let start = self.selection().map(|(s, _)| s).unwrap_or(self.cursor);
                        self.remove_range(start, self.chars.len());
                    }
                    'w' => {
                        let (base, end) = match self.selection() {
                            Some((s, e)) => (s, e),
                            None => (self.cursor, self.cursor),
                        };
                        let start = self.word_left(base);
                        self.remove_range(start, end);
                    }
                    'z' if shift => {
                        if !self.redo() {
                            return TextInputAction::Ignored;
                        }
                    }
                    'z' => {
                        if !self.undo() {
                            return TextInputAction::Ignored;
                        }
                    }
                    'y' => {
                        if !self.redo() {
                            return TextInputAction::Ignored;
                        }
                    }
                    _ => return TextInputAction::Ignored,
                }
                return TextInputAction::Changed;
            }
            KeyCode::Char(c) if alt && !ctrl => {
                match c.to_ascii_lowercase() {
                    'b' => {
                        let target = self.word_left(self.cursor);
                        self.place(target, false);
                    }
                    'f' => {
                        let target = self.word_right(self.cursor);
                        self.place(target, false);
                    }
                    _ => return TextInputAction::Ignored,
                }
                return TextInputAction::Changed;
            }
            KeyCode::Char(c) if !ctrl && !alt => {
                if c.is_control() {
                    return TextInputAction::Ignored;
                }
                self.insert_text(&c.to_string(), false);
                return TextInputAction::Changed;
            }
            _ => {}
        }

        TextInputAction::Ignored
    }

    pub fn handle_paste(&mut self, pasted: &str) -> TextInputAction {
        let was_empty = self.chars.is_empty();
        let clean: String = pasted.chars().filter(|c| !c.is_control()).collect();
        if clean.is_empty() {
            return TextInputAction::Ignored;
        }
        let clean_len = clean.chars().count();
        self.insert_text(&clean, true);
        let value = self.value();
        if clean_len > 1 && was_empty && is_probably_url(value.trim()) {
            TextInputAction::Submit(value)
        } else {
            TextInputAction::Changed
        }
    }

    fn insert_text(&mut self, text: &str, _is_paste: bool) {
        self.push_undo_snapshot();
        let (start, end) = self.selection().unwrap_or((self.cursor, self.cursor));
        let inserted: Vec<char> = text.chars().collect();
        let count = inserted.len();
        self.chars.splice(start..end, inserted);
        self.cursor = start + count;
        self.anchor = None;
        self.history_pos = None;
    }

    pub fn render(&mut self, rect: Rect, buf: &mut Buffer, placeholder: &str, theme: Theme) {
        if rect.width == 0 || rect.height == 0 {
            return;
        }

        let span = rect.width as usize;
        if self.chars.is_empty() {
            // Inverse cursor block on column 0, followed by dimmed placeholder.
            if let Some(cell) = buf.cell_mut((rect.x, rect.y)) {
                cell.set_symbol(" ");
                cell.set_style(theme.primary_style().add_modifier(Modifier::REVERSED));
            }
            let mut x = rect.x + 1;
            for ch in placeholder.chars() {
                let w = ch.width().unwrap_or(0) as u16;
                if w == 0 {
                    continue;
                }
                if x + w > rect.right() {
                    break;
                }
                if let Some(cell) = buf.cell_mut((x, rect.y)) {
                    let mut s = [0u8; 4];
                    cell.set_symbol(ch.encode_utf8(&mut s));
                    cell.set_style(theme.secondary_style());
                }
                x += w;
            }
            return;
        }

        self.adjust_scroll(span);
        let selection = self.selection();
        let mut x = rect.x;
        let mut idx = self.scroll_idx;

        while x < rect.right() && idx <= self.chars.len() {
            let ch = self.chars.get(idx).copied().unwrap_or(' ');
            let w = ch.width().unwrap_or(1).max(1) as u16;
            if x + w > rect.right() {
                break;
            }

            let is_selected = selection.is_some_and(|(s, e)| idx >= s && idx < e);
            let at_cursor = selection.is_none() && idx == self.cursor;
            let mut style = theme.primary_style();
            if is_selected || at_cursor {
                style = style.add_modifier(Modifier::REVERSED);
            }

            if let Some(cell) = buf.cell_mut((x, rect.y)) {
                let mut s = [0u8; 4];
                cell.set_symbol(ch.encode_utf8(&mut s));
                cell.set_style(style);
            }
            if w > 1 {
                for extra in 1..w {
                    if let Some(cell) = buf.cell_mut((x + extra, rect.y)) {
                        cell.set_symbol(" ");
                        cell.set_style(style);
                    }
                }
            }

            x += w;
            idx += 1;
        }
    }

    fn adjust_scroll(&mut self, span: usize) {
        let len = self.chars.len();
        self.scroll_idx = self.scroll_idx.min(len);
        if self.cursor < self.scroll_idx {
            self.scroll_idx = self.cursor;
        }

        // Advance scroll_idx until the display width from scroll_idx..=cursor fits in `span`.
        while self.scroll_idx < self.cursor {
            let used: usize = (self.scroll_idx..=self.cursor)
                .map(|i| {
                    self.chars
                        .get(i)
                        .and_then(|c| c.width())
                        .unwrap_or(1)
                        .max(1)
                })
                .sum();
            if used <= span {
                break;
            }
            self.scroll_idx += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    fn alt(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::ALT)
    }

    fn shift(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::SHIFT)
    }

    #[test]
    fn handles_unicode_editing_word_jumps_and_readline_shortcuts() {
        let mut input = TextInputState::new(vec![]);
        for ch in "hello tiếng việt".chars() {
            input.handle_key(key(KeyCode::Char(ch)));
        }
        assert_eq!(input.value(), "hello tiếng việt");

        // Jump left by word and delete "việt"
        input.handle_key(alt(KeyCode::Char('b')));
        assert_eq!(input.cursor, "hello tiếng ".chars().count());
        input.handle_key(ctrl('k'));
        assert_eq!(input.value(), "hello tiếng ");

        // Ctrl+w deletes previous word
        input.handle_key(ctrl('w'));
        assert_eq!(input.value(), "hello ");

        // Ctrl+a / Ctrl+u
        input.handle_key(ctrl('e'));
        input.handle_key(ctrl('u'));
        assert_eq!(input.value(), "");
    }

    #[test]
    fn handles_shift_selection_and_replacement() {
        let mut input = TextInputState::new(vec![]);
        input.set_value("abcdef");
        input.handle_key(shift(KeyCode::Left));
        input.handle_key(shift(KeyCode::Left));
        input.handle_key(shift(KeyCode::Left));
        input.handle_key(key(KeyCode::Char('X')));
        assert_eq!(input.value(), "abcX");
    }

    #[test]
    fn recalls_history_and_restores_unsaved_draft() {
        let mut input = TextInputState::new(vec![
            "https://newest.example".into(),
            "https://older.example".into(),
        ]);
        input.set_value("https://draft");

        input.handle_key(key(KeyCode::Up));
        assert_eq!(input.value(), "https://newest.example");

        input.handle_key(key(KeyCode::Up));
        assert_eq!(input.value(), "https://older.example");

        input.handle_key(key(KeyCode::Down));
        assert_eq!(input.value(), "https://newest.example");

        input.handle_key(key(KeyCode::Down));
        assert_eq!(input.value(), "https://draft");
    }

    #[test]
    fn auto_submits_when_pasting_url_into_empty_field() {
        let mut input = TextInputState::new(vec![]);
        let act = input.handle_paste("https://youtu.be/dQw4w9WgXcQ\n");
        assert_eq!(
            act,
            TextInputAction::Submit("https://youtu.be/dQw4w9WgXcQ".into())
        );

        let mut non_empty = TextInputState::new(vec![]);
        non_empty.set_value("prefix ");
        let act2 = non_empty.handle_paste("https://youtu.be/dQw4w9WgXcQ");
        assert_eq!(act2, TextInputAction::Changed);
    }

    #[test]
    fn scrolls_horizontally_for_long_unicode_strings() {
        let mut input = TextInputState::new(vec![]);
        input.set_value("https://example.com/tieng-viet-rat-dai-luon-nha");
        let rect = Rect::new(0, 0, 16, 1);
        let mut buf = Buffer::empty(rect);
        input.render(
            rect,
            &mut buf,
            "placeholder",
            Theme::for_mode(crate::core::theme::ThemeMode::Auto),
        );
        assert!(input.scroll_idx > 0);
    }

    #[test]
    fn ctrl_z_undoes_paste_edits_and_supports_redo() {
        let mut input = TextInputState::new(vec![]);
        input.handle_key(key(KeyCode::Char('a')));
        input.handle_paste("https://youtu.be/dQw4w9WgXcQ");
        assert_eq!(input.value(), "ahttps://youtu.be/dQw4w9WgXcQ");

        let ctrl_z = KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL);
        let ctrl_y = KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL);
        assert_eq!(input.handle_key(ctrl_z), TextInputAction::Changed);
        assert_eq!(input.value(), "a");

        assert_eq!(input.handle_key(ctrl_y), TextInputAction::Changed);
        assert_eq!(input.value(), "ahttps://youtu.be/dQw4w9WgXcQ");

        input.set_value_undoable("https://example.com/tab-pasted");
        assert_eq!(input.handle_key(ctrl_z), TextInputAction::Changed);
        assert_eq!(input.value(), "ahttps://youtu.be/dQw4w9WgXcQ");

        let ctrl_u = KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL);
        input.handle_key(ctrl_u);
        assert_eq!(input.value(), "");
        assert_eq!(input.handle_key(ctrl_z), TextInputAction::Changed);
        assert_eq!(input.value(), "ahttps://youtu.be/dQw4w9WgXcQ");
    }
}
