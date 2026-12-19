use std::collections::HashSet;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

use crate::core::format::{format_duration, truncate};
use crate::core::platforms::extract_canonical_media_key;
use crate::core::theme::Theme;
use crate::engine::ytdlp::PlaylistInfo;
use crate::tui::hit_map::{ClickAction, HitMap};
use crate::tui::widgets::panel::{Panel, render_scrollbar, write_str};

/// Stateful multi-select playlist picker with scroll offset and keyboard/mouse toggles.
#[derive(Debug, Clone)]
pub struct PlaylistPickerState {
    pub playlist: PlaylistInfo,
    pub selected: Vec<bool>,
    pub already_downloaded: Vec<bool>,
    pub cursor: usize,
    pub scroll: usize,
    pub hybrid_single_available: bool,
    pub warning: Option<String>,
}

impl PlaylistPickerState {
    #[cfg(test)]
    pub fn new(playlist: PlaylistInfo, hybrid_single_available: bool) -> Self {
        Self::new_with_downloaded(playlist, hybrid_single_available, &HashSet::new())
    }

    pub fn new_with_downloaded(
        playlist: PlaylistInfo,
        hybrid_single_available: bool,
        downloaded_keys: &HashSet<String>,
    ) -> Self {
        let len = playlist.entries.len();
        let already_downloaded: Vec<bool> = playlist
            .entries
            .iter()
            .map(|entry| downloaded_keys.contains(&extract_canonical_media_key(&entry.target_url)))
            .collect();
        let done_count = already_downloaded.iter().filter(|&&d| d).count();
        // Auto-uncheck already downloaded entries when at least one new entry remains.
        let selected = if done_count > 0 && done_count < len {
            already_downloaded.iter().map(|&done| !done).collect()
        } else {
            vec![true; len]
        };
        Self {
            playlist,
            selected,
            already_downloaded,
            cursor: 0,
            scroll: 0,
            hybrid_single_available,
            warning: None,
        }
    }

    pub fn downloaded_count(&self) -> usize {
        self.already_downloaded.iter().filter(|&&d| d).count()
    }

    pub fn skip_downloaded(&mut self) {
        for (slot, &done) in self.selected.iter_mut().zip(&self.already_downloaded) {
            if done {
                *slot = false;
            }
        }
        self.warning = None;
    }

    pub fn selected_count(&self) -> usize {
        self.selected.iter().filter(|&&s| s).count()
    }

    pub fn move_up(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
        }
        self.warning = None;
    }

    pub fn move_down(&mut self) {
        if self.cursor + 1 < self.playlist.entries.len() {
            self.cursor += 1;
        }
        self.warning = None;
    }

    pub fn toggle_current(&mut self) {
        if let Some(slot) = self.selected.get_mut(self.cursor) {
            *slot = !*slot;
            self.warning = None;
        }
    }

    pub fn toggle_index(&mut self, index: usize) {
        if let Some(slot) = self.selected.get_mut(index) {
            self.cursor = index;
            *slot = !*slot;
            self.warning = None;
        }
    }

    pub fn toggle_all(&mut self) {
        let all_selected = self.selected.iter().all(|&s| s);
        let target = !all_selected;
        self.selected.fill(target);
        self.warning = None;
    }

    pub fn selected_indices(&self) -> Vec<usize> {
        self.selected
            .iter()
            .enumerate()
            .filter_map(|(i, &s)| s.then_some(i))
            .collect()
    }

    pub fn adjust_scroll(&mut self, visible_rows: usize) {
        if visible_rows == 0 {
            return;
        }
        if self.cursor < self.scroll {
            self.scroll = self.cursor;
        } else if self.cursor >= self.scroll + visible_rows {
            self.scroll = self.cursor + 1 - visible_rows;
        }
    }

    pub fn render_animated(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        reveal_progress: f64,
        theme: Theme,
        hit_map: &mut HitMap,
    ) {
        if area.width < 12 || area.height < 4 {
            return;
        }

        let selected_count = self.selected_count();
        let total = self.playlist.entries.len();
        let title = format!("Playlist ({selected_count}/{total} selected)");
        let panel = Panel {
            title: &title,
            theme,
        };
        ratatui::widgets::Widget::render(panel, area, buf);

        let inner = Panel::inner(area);
        let visible_rows = inner.height as usize;
        if visible_rows == 0 || inner.width < 8 {
            return;
        }
        self.adjust_scroll(visible_rows);
        render_scrollbar(area, buf, self.scroll, visible_rows, total, theme);

        let shown_rows = ((reveal_progress.clamp(0.0, 1.0) * visible_rows as f64).ceil() as usize)
            .clamp(1, visible_rows);

        for row_offset in 0..shown_rows {
            let entry_idx = self.scroll + row_offset;
            let Some(entry) = self.playlist.entries.get(entry_idx) else {
                break;
            };
            let y = inner.y + row_offset as u16;
            let focused = entry_idx == self.cursor;
            let checked = self.selected[entry_idx];

            let arrow = if focused { "❯ " } else { "  " };
            let box_str = if checked { "[✓] " } else { "[ ] " };
            let num_str = format!("{:>2}. ", entry_idx + 1);
            let done_tag = if self
                .already_downloaded
                .get(entry_idx)
                .copied()
                .unwrap_or(false)
            {
                "✓ "
            } else {
                ""
            };
            let dur = entry
                .duration
                .map(format_duration)
                .filter(|s| !s.is_empty())
                .map(|d| format!(" {d}"))
                .unwrap_or_default();

            let prefix_w = arrow.width() + box_str.width() + num_str.width() + done_tag.width();
            let dur_w = dur.width();
            let title_budget = (inner.width as usize).saturating_sub(prefix_w + dur_w);
            let title_str = truncate(&entry.title, title_budget);

            let row_style = if focused {
                theme.hover_row_style()
            } else if checked {
                theme.primary_style()
            } else {
                theme.secondary_style()
            };

            if focused {
                let fill_bg = row_style;
                for fx in inner.x..inner.right() {
                    if let Some(cell) = buf.cell_mut((fx, y)) {
                        cell.set_symbol(" ");
                        cell.set_style(fill_bg);
                    }
                }
            }

            let arrow_style = if focused {
                theme
                    .bold_accent_style()
                    .bg(row_style.bg.unwrap_or(theme.background))
            } else {
                theme.primary_style()
            };
            let check_style = if checked {
                theme
                    .bold_accent_style()
                    .bg(row_style.bg.unwrap_or(theme.background))
            } else {
                theme
                    .secondary_style()
                    .bg(row_style.bg.unwrap_or(theme.background))
            };
            let meta_style = theme
                .secondary_style()
                .bg(row_style.bg.unwrap_or(theme.background));

            let mut x = inner.x;
            x = write_str(buf, x, y, inner.right(), arrow, arrow_style);
            x = write_str(buf, x, y, inner.right(), box_str, check_style);
            x = write_str(buf, x, y, inner.right(), &num_str, meta_style);
            if !done_tag.is_empty() {
                let done_style = theme
                    .success_style()
                    .bg(row_style.bg.unwrap_or(theme.background));
                x = write_str(buf, x, y, inner.right(), done_tag, done_style);
            }
            write_str(
                buf,
                x,
                y,
                inner.right().saturating_sub(dur_w as u16),
                &title_str,
                row_style,
            );
            if !dur.is_empty() {
                let dur_x = inner.right().saturating_sub(dur_w as u16);
                write_str(buf, dur_x, y, inner.right(), &dur, meta_style);
            }

            hit_map.push(
                Rect::new(inner.x, y, inner.width, 1),
                ClickAction::TogglePlaylistItem(entry_idx),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::ytdlp::PlaylistEntry;

    #[test]
    fn toggles_selection_moves_cursor_and_records_clicks() {
        let info = PlaylistInfo {
            title: "Test Mix".into(),
            uploader: Some("Uploader".into()),
            webpage_url: "https://youtube.com/playlist?list=PL1".into(),
            entries: (1..=5)
                .map(|i| PlaylistEntry {
                    index: i,
                    title: format!("Video {i}"),
                    duration: Some(60.0),
                    uploader: None,
                    target_url: format!("https://youtu.be/v{i}"),
                    playlist_item: None,
                })
                .collect(),
        };

        let mut picker = PlaylistPickerState::new(info, true);
        assert_eq!(picker.selected_count(), 5);

        picker.toggle_current();
        assert_eq!(picker.selected_count(), 4);
        assert_eq!(picker.selected_indices(), vec![1, 2, 3, 4]);

        picker.move_down();
        assert_eq!(picker.cursor, 1);
        picker.toggle_all();
        assert_eq!(picker.selected_count(), 5);
        picker.toggle_all();
        assert_eq!(picker.selected_count(), 0);
        picker.toggle_index(2);
        assert_eq!(picker.selected_indices(), vec![2]);

        let area = Rect::new(0, 0, 50, 5);
        let mut buf = Buffer::empty(area);
        let mut hit_map = HitMap::default();
        picker.render_animated(
            area,
            &mut buf,
            1.0,
            Theme::for_mode(crate::core::theme::ThemeMode::Auto),
            &mut hit_map,
        );
        assert_eq!(
            hit_map.hit_test(5, 1),
            Some(ClickAction::TogglePlaylistItem(0))
        );
    }

    #[test]
    fn tags_and_auto_skips_already_downloaded_entries() {
        let info = PlaylistInfo {
            title: "Series".into(),
            uploader: None,
            webpage_url: "https://youtube.com/playlist?list=PL2".into(),
            entries: vec![
                PlaylistEntry {
                    index: 1,
                    title: "Ep 1".into(),
                    duration: Some(60.0),
                    uploader: None,
                    target_url: "https://www.youtube.com/watch?v=done1&list=PL2".into(),
                    playlist_item: None,
                },
                PlaylistEntry {
                    index: 2,
                    title: "Ep 2".into(),
                    duration: Some(60.0),
                    uploader: None,
                    target_url: "https://www.youtube.com/watch?v=new2&list=PL2".into(),
                    playlist_item: None,
                },
            ],
        };
        let mut keys = HashSet::new();
        keys.insert("yt:done1".to_string());
        let mut picker = PlaylistPickerState::new_with_downloaded(info, false, &keys);
        assert_eq!(picker.downloaded_count(), 1);
        assert_eq!(picker.already_downloaded, vec![true, false]);
        assert_eq!(picker.selected, vec![false, true]);

        picker.toggle_all();
        assert_eq!(picker.selected, vec![true, true]);
        picker.skip_downloaded();
        assert_eq!(picker.selected, vec![false, true]);
    }
}
