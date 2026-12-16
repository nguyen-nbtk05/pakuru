use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::widgets::Widget;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::core::theme::Theme;

/// Bordered panel with a title embedded into the top border and explicit surface background.
pub struct Panel<'a> {
    pub title: &'a str,
    pub theme: Theme,
}

impl Panel<'_> {
    /// Inner content rectangle (excluding borders and the 2-column horizontal padding).
    pub fn inner(area: Rect) -> Rect {
        Rect {
            x: area.x.saturating_add(3),
            y: area.y.saturating_add(1),
            width: area.width.saturating_sub(6),
            height: area.height.saturating_sub(2),
        }
    }

    pub fn render_with_styles(
        self,
        area: Rect,
        buf: &mut Buffer,
        border_style: Style,
        title_style: Style,
    ) {
        if area.width < 4 || area.height < 2 {
            return;
        }

        let bg_style = self.theme.surface_style();

        // Fill the entire panel surface first so forced themes own every cell.
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_symbol(" ");
                    cell.set_style(bg_style);
                }
            }
        }

        // Top border: `╭─ <title> ────╮`
        let top_y = area.y;
        let mut x = area.x;
        x = write_str(buf, x, top_y, area.right(), "╭─ ", border_style);
        x = write_str(
            buf,
            x,
            top_y,
            area.right().saturating_sub(1),
            self.title,
            title_style,
        );
        if x < area.right().saturating_sub(1) {
            x = write_str(
                buf,
                x,
                top_y,
                area.right().saturating_sub(1),
                " ",
                border_style,
            );
        }
        while x < area.right().saturating_sub(1) {
            x = write_str(
                buf,
                x,
                top_y,
                area.right().saturating_sub(1),
                "─",
                border_style,
            );
        }
        write_str(
            buf,
            area.right() - 1,
            top_y,
            area.right(),
            "╮",
            border_style,
        );

        // Side borders
        for y in (area.y + 1)..(area.bottom() - 1) {
            write_str(buf, area.x, y, area.right(), "│", border_style);
            write_str(buf, area.right() - 1, y, area.right(), "│", border_style);
        }

        // Bottom border: `╰────────╯`
        let bot_y = area.bottom() - 1;
        write_str(buf, area.x, bot_y, area.right(), "╰", border_style);
        for bx in (area.x + 1)..(area.right() - 1) {
            write_str(buf, bx, bot_y, area.right(), "─", border_style);
        }
        write_str(
            buf,
            area.right() - 1,
            bot_y,
            area.right(),
            "╯",
            border_style,
        );
    }
}

impl Widget for Panel<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let border_style = self.theme.secondary_style();
        let title_style = self.theme.bold_accent_style();
        self.render_with_styles(area, buf, border_style, title_style);
    }
}

/// Draws a thin accent scrollbar track along the right border of a panel when rows overflow.
pub fn render_scrollbar(
    panel_area: Rect,
    buf: &mut Buffer,
    scroll: usize,
    visible: usize,
    total: usize,
    theme: Theme,
) {
    if total <= visible || visible == 0 || panel_area.height < 4 || panel_area.width < 2 {
        return;
    }
    let track_h = panel_area.height.saturating_sub(2) as usize;
    let thumb_h = ((visible * track_h) / total).max(1).min(track_h);
    let max_scroll = total.saturating_sub(visible);
    let max_offset = track_h.saturating_sub(thumb_h);
    let scaled = scroll.min(max_scroll) * max_offset;
    let offset = scaled.checked_div(max_scroll).unwrap_or(0);

    let x = panel_area.right() - 1;
    let y0 = panel_area.y + 1;
    for i in 0..track_h {
        let (sym, style) = if i >= offset && i < offset + thumb_h {
            ("┃", theme.accent_style())
        } else {
            ("│", theme.secondary_style())
        };
        write_str(buf, x, y0 + i as u16, panel_area.right(), sym, style);
    }
}

pub(crate) fn write_str(
    buf: &mut Buffer,
    mut x: u16,
    y: u16,
    max_x: u16,
    text: &str,
    style: Style,
) -> u16 {
    for ch in text.chars() {
        let w = ch.width().unwrap_or(0) as u16;
        if w == 0 {
            continue;
        }
        if x + w > max_x {
            break;
        }
        if let Some(cell) = buf.cell_mut((x, y)) {
            let mut s = [0u8; 4];
            cell.set_symbol(ch.encode_utf8(&mut s));
            cell.set_style(style);
        }
        // Clear trailing cell for double-width glyphs so old characters never bleed through.
        if w > 1 {
            for extra in 1..w {
                if let Some(cell) = buf.cell_mut((x + extra, y)) {
                    cell.set_symbol(" ");
                    cell.set_style(style);
                }
            }
        }
        x += w;
    }
    x
}

pub(crate) fn title_tail_width(width: u16, title: &str) -> usize {
    let inner = width.saturating_sub(2) as usize;
    inner.saturating_sub(title.width() + 3)
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::style::Color;

    use super::*;
    use crate::core::theme::ThemeMode;

    fn render_panel_buffer(mode: ThemeMode) -> Buffer {
        let backend = TestBackend::new(20, 4);
        let mut terminal = Terminal::new(backend).unwrap();
        let theme = Theme::for_mode(mode);
        terminal
            .draw(|f| {
                let area = f.area();
                f.render_widget(
                    Panel {
                        title: "Download",
                        theme,
                    },
                    area,
                );
                let inner = Panel::inner(area);
                write_str(
                    f.buffer_mut(),
                    inner.x,
                    inner.y,
                    inner.right(),
                    "item",
                    theme.primary_style(),
                );
            })
            .unwrap();
        terminal.backend().buffer().clone()
    }

    #[test]
    fn forced_themes_paint_native_border_cells_with_theme_background() {
        let light = render_panel_buffer(ThemeMode::Light);
        for y in 0..4 {
            for x in 0..20 {
                assert_eq!(light[(x, y)].bg, Color::Rgb(255, 255, 255));
            }
        }

        let dark = render_panel_buffer(ThemeMode::Dark);
        for y in 0..4 {
            for x in 0..20 {
                assert_eq!(dark[(x, y)].bg, Color::Rgb(24, 24, 27));
            }
        }

        let auto = render_panel_buffer(ThemeMode::Auto);
        for y in 0..4 {
            for x in 0..20 {
                assert_eq!(auto[(x, y)].bg, Color::Reset);
            }
        }
    }
}
