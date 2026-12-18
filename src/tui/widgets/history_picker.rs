use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::core::format::truncate;
use crate::core::history::HistoryEntry;
use crate::core::theme::Theme;
use crate::tui::hit_map::{ClickAction, HitMap};
use crate::tui::widgets::panel::{Panel, render_scrollbar, write_str};
use crate::tui::widgets::text_input::TextInputState;

/// Searchable modal overlay for browsing, filtering, recalling, and removing URL history.
#[derive(Debug, Clone)]
pub struct HistoryPickerState {
    pub entries: Vec<HistoryEntry>,
    pub filtered: Vec<usize>,
    pub search_input: TextInputState,
    pub cursor: usize,
    pub scroll: usize,
}

impl HistoryPickerState {
    pub fn new(entries: Vec<HistoryEntry>) -> Self {
        let filtered = (0..entries.len()).collect();
        Self {
            entries,
            filtered,
            search_input: TextInputState::new(Vec::new()),
            cursor: 0,
            scroll: 0,
        }
    }

    pub fn refilter(&mut self) {
        let query = self.search_input.value();
        self.filtered = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(idx, entry)| entry.matches_query(&query).then_some(idx))
            .collect();
        if self.filtered.is_empty() {
            self.cursor = 0;
            self.scroll = 0;
        } else {
            self.cursor = self.cursor.min(self.filtered.len() - 1);
            if self.cursor < self.scroll {
                self.scroll = self.cursor;
            }
        }
    }

    pub fn move_up(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
        }
    }

    pub fn move_down(&mut self) {
        if self.cursor + 1 < self.filtered.len() {
            self.cursor += 1;
        }
    }

    pub fn selected_entry(&self) -> Option<&HistoryEntry> {
        let &raw_idx = self.filtered.get(self.cursor)?;
        self.entries.get(raw_idx)
    }

    pub fn entry_at_filtered_row(&self, filtered_idx: usize) -> Option<&HistoryEntry> {
        let &raw_idx = self.filtered.get(filtered_idx)?;
        self.entries.get(raw_idx)
    }

    pub fn remove_selected(&mut self) -> Option<String> {
        let &raw_idx = self.filtered.get(self.cursor)?;
        let removed = self.entries.remove(raw_idx);
        self.refilter();
        Some(removed.url)
    }

    pub fn adjust_scroll(&mut self, visible_rows: usize) {
        if visible_rows == 0 || self.filtered.is_empty() {
            self.scroll = 0;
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
        hovered: Option<ClickAction>,
        theme: Theme,
        hit_map: &mut HitMap,
    ) {
        if area.width < 16 || area.height < 6 {
            return;
        }

        let matched = self.filtered.len();
        let total = self.entries.len();
        let title = if self.search_input.is_empty() {
            format!("History ({total})")
        } else {
            format!("History ({matched}/{total})")
        };
        ratatui::widgets::Widget::render(
            Panel {
                title: &title,
                theme,
            },
            area,
            buf,
        );

        let inner = Panel::inner(area);
        if inner.width < 10 || inner.height < 3 {
            return;
        }

        // Row 0: Search bar
        let prompt = "Search ❯ ";
        let sx = write_str(
            buf,
            inner.x,
            inner.y,
            inner.right(),
            prompt,
            theme.bold_accent_style(),
        );
        let search_rect = Rect::new(sx, inner.y, inner.right().saturating_sub(sx), 1);
        self.search_input
            .render(search_rect, buf, "Filter by title, site, or URL…", theme);

        // Row 1: Subtle horizontal divider
        let div_y = inner.y + 1;
        let div = "─".repeat(inner.width as usize);
        write_str(
            buf,
            inner.x,
            div_y,
            inner.right(),
            &div,
            theme.frame_border_style(),
        );

        let list_y = inner.y + 2;
        let visible_rows = inner.bottom().saturating_sub(list_y) as usize;
        if visible_rows == 0 {
            return;
        }
        self.adjust_scroll(visible_rows);

        if self.filtered.is_empty() {
            let empty_msg = if self.entries.is_empty() {
                "No download history yet."
            } else {
                "No matching history items."
            };
            let clipped = truncate(empty_msg, inner.width as usize);
            write_str(
                buf,
                inner.x,
                list_y,
                inner.right(),
                &clipped,
                theme.secondary_style(),
            );
            return;
        }

        if self.filtered.len() > visible_rows {
            let panel_top = list_y.saturating_sub(1);
            let panel_h = (visible_rows as u16 + 2).min(area.bottom().saturating_sub(panel_top));
            let list_panel_area = Rect::new(area.x, panel_top, area.width, panel_h);
            render_scrollbar(
                list_panel_area,
                buf,
                self.scroll,
                visible_rows,
                self.filtered.len(),
                theme,
            );
        }

        for row_offset in 0..visible_rows {
            let f_idx = self.scroll + row_offset;
            let Some(&raw_idx) = self.filtered.get(f_idx) else {
                break;
            };
            let Some(entry) = self.entries.get(raw_idx) else {
                break;
            };
            let y = list_y + row_offset as u16;
            let focused = f_idx == self.cursor;
            let is_hovered = hovered == Some(ClickAction::HistorySelectRow(f_idx));
            let row_style = if focused || is_hovered {
                theme.hover_row_style()
            } else {
                theme.primary_style()
            };
            let row_bg = row_style.bg.unwrap_or(theme.background);

            if focused || is_hovered {
                for fx in inner.x..inner.right() {
                    if let Some(cell) = buf.cell_mut((fx, y)) {
                        cell.set_symbol(" ");
                        cell.set_style(row_style);
                    }
                }
            }

            let arrow = if focused { "❯ " } else { "  " };
            let arrow_style = if focused {
                theme.bold_accent_style().bg(row_bg)
            } else {
                theme.secondary_style()
            };
            let plat = entry.display_platform();
            let plat_badge = format!("[{plat}] ");
            let badge_style = theme.accent_style().bg(row_bg);

            let mut x = write_str(buf, inner.x, y, inner.right(), arrow, arrow_style);
            x = write_str(buf, x, y, inner.right(), &plat_badge, badge_style);

            let remain = inner.right().saturating_sub(x) as usize;
            let text = match entry.title.as_deref() {
                Some(t) if !t.is_empty() => format!("{t} · {}", entry.url),
                _ => entry.url.clone(),
            };
            let clipped = truncate(&text, remain);
            write_str(buf, x, y, inner.right(), &clipped, row_style);

            hit_map.push(
                Rect::new(inner.x, y, inner.width, 1),
                ClickAction::HistorySelectRow(f_idx),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_navigates_and_removes_entries() {
        let entries = vec![
            HistoryEntry {
                url: "https://youtu.be/abc".into(),
                title: Some("Rust TUI Talk".into()),
                platform: Some("YouTube".into()),
                saved_at_unix: 20,
            },
            HistoryEntry {
                url: "https://x.com/user/status/1".into(),
                title: Some("Pixel Art".into()),
                platform: Some("X / Twitter".into()),
                saved_at_unix: 10,
            },
        ];
        let mut picker = HistoryPickerState::new(entries);
        assert_eq!(picker.filtered, vec![0, 1]);

        picker.search_input.set_value("pixel");
        picker.refilter();
        assert_eq!(picker.filtered, vec![1]);
        assert_eq!(
            picker.selected_entry().map(|e| e.url.as_str()),
            Some("https://x.com/user/status/1")
        );

        let removed = picker.remove_selected();
        assert_eq!(removed.as_deref(), Some("https://x.com/user/status/1"));
        assert_eq!(picker.entries.len(), 1);
    }
}
