use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

use crate::core::format::truncate;
use crate::core::theme::Theme;
use crate::engine::ytdlp::VideoChapter;
use crate::tui::hit_map::{ClickAction, HitMap};
use crate::tui::widgets::panel::{Panel, render_scrollbar, write_str};

/// Multi-select modal overlay allowing users to pick individual video chapters to download.
#[derive(Debug, Clone)]
pub struct ChapterPickerState {
    pub chapters: Vec<VideoChapter>,
    pub selected: Vec<bool>,
    pub cursor: usize,
    pub scroll: usize,
}

impl ChapterPickerState {
    pub fn new(chapters: Vec<VideoChapter>, selected: Vec<bool>) -> Self {
        let len = chapters.len();
        let normalized_sel = if selected.len() == len {
            selected
        } else {
            vec![true; len]
        };
        Self {
            chapters,
            selected: normalized_sel,
            cursor: 0,
            scroll: 0,
        }
    }

    pub fn selected_count(&self) -> usize {
        self.selected.iter().filter(|&&s| s).count()
    }

    pub fn move_up(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
        }
    }

    pub fn move_down(&mut self) {
        if self.cursor + 1 < self.chapters.len() {
            self.cursor += 1;
        }
    }

    pub fn toggle_current(&mut self) {
        if let Some(slot) = self.selected.get_mut(self.cursor) {
            *slot = !*slot;
        }
    }

    pub fn toggle_index(&mut self, idx: usize) {
        if let Some(slot) = self.selected.get_mut(idx) {
            self.cursor = idx;
            *slot = !*slot;
        }
    }

    pub fn toggle_all(&mut self) {
        let all_on = self.selected.iter().all(|&s| s);
        self.selected.fill(!all_on);
    }

    pub fn adjust_scroll(&mut self, visible_rows: usize) {
        if visible_rows == 0 || self.chapters.is_empty() {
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
        if area.width < 16 || area.height < 5 {
            return;
        }
        let title = format!(
            "Chapters ({}/{})",
            self.selected_count(),
            self.chapters.len()
        );
        ratatui::widgets::Widget::render(
            Panel {
                title: &title,
                theme,
            },
            area,
            buf,
        );
        let inner = Panel::inner(area);
        let visible_rows = inner.height as usize;
        if inner.width < 10 || visible_rows == 0 {
            return;
        }
        self.adjust_scroll(visible_rows);
        render_scrollbar(
            area,
            buf,
            self.scroll,
            visible_rows,
            self.chapters.len(),
            theme,
        );

        for row_offset in 0..visible_rows {
            let idx = self.scroll + row_offset;
            let Some(chapter) = self.chapters.get(idx) else {
                break;
            };
            let y = inner.y + row_offset as u16;
            let focused = idx == self.cursor;
            let is_hovered = hovered == Some(ClickAction::ToggleChapterItem(idx));
            let checked = self.selected.get(idx).copied().unwrap_or(false);

            let row_style = if focused || is_hovered {
                theme.hover_row_style()
            } else if checked {
                theme.primary_style()
            } else {
                theme.secondary_style()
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
            let box_str = if checked { "[✓] " } else { "[ ] " };
            let num_str = format!("{:>2}. ", idx + 1);
            let range_str = format!(" {}", chapter.display_range());
            let range_w = range_str.width();

            let arrow_style = if focused {
                theme.bold_accent_style().bg(row_bg)
            } else {
                theme.secondary_style()
            };
            let check_style = if checked {
                theme.bold_accent_style().bg(row_bg)
            } else {
                theme.secondary_style().bg(row_bg)
            };
            let meta_style = theme.secondary_style().bg(row_bg);

            let mut x = write_str(buf, inner.x, y, inner.right(), arrow, arrow_style);
            x = write_str(buf, x, y, inner.right(), box_str, check_style);
            x = write_str(buf, x, y, inner.right(), &num_str, meta_style);

            let title_budget = inner
                .right()
                .saturating_sub(x)
                .saturating_sub(range_w as u16) as usize;
            let clipped = truncate(&chapter.title, title_budget);
            write_str(
                buf,
                x,
                y,
                inner.right().saturating_sub(range_w as u16),
                &clipped,
                row_style,
            );
            let rx = inner.right().saturating_sub(range_w as u16);
            write_str(buf, rx, y, inner.right(), &range_str, meta_style);

            hit_map.push(
                Rect::new(inner.x, y, inner.width, 1),
                ClickAction::ToggleChapterItem(idx),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_chapters_and_handles_all() {
        let chapters = vec![
            VideoChapter {
                title: "Intro".into(),
                start_time: 0.0,
                end_time: 40.0,
            },
            VideoChapter {
                title: "Main".into(),
                start_time: 40.0,
                end_time: 180.0,
            },
        ];
        let mut picker = ChapterPickerState::new(chapters, vec![true, true]);
        assert_eq!(picker.selected_count(), 2);
        picker.toggle_current();
        assert_eq!(picker.selected, vec![false, true]);
        picker.toggle_all();
        assert_eq!(picker.selected, vec![true, true]);
        picker.toggle_all();
        assert_eq!(picker.selected_count(), 0);
    }
}
