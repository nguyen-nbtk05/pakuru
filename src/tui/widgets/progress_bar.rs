use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use unicode_width::UnicodeWidthChar;

use crate::core::theme::Theme;

/// Fractional horizontal block glyphs (`0/8`..`8/8`) and Braille spinner.
pub const SPINNER_FRAMES: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
const EIGHTHS: [char; 9] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉', '█'];

pub fn spinner_char(tick: usize) -> char {
    SPINNER_FRAMES[tick % SPINNER_FRAMES.len()]
}

/// Renders an 8-step fractional progress bar (`▏▎▍▌▋▊▉█`) with brand accent styling.
pub fn render_progress_bar(
    area: Rect,
    buf: &mut Buffer,
    percent: f64,
    bar_width: usize,
    theme: Theme,
) {
    let clamped = percent.clamp(0.0, 1.0);
    let total_eighths = (clamped * (bar_width * 8) as f64).round() as usize;
    let full_cells = total_eighths / 8;
    let partial = total_eighths % 8;
    let pct_str = format!(" {:>3}%", (clamped * 100.0).round() as u32);

    let y = area.y;
    if y >= area.bottom() {
        return;
    }

    let filled_style = Style::default().fg(theme.accent).bg(theme.background);
    let tip_style = Style::default()
        .fg(theme.accent_bright)
        .bg(theme.accent_soft);
    let empty_style = Style::default().fg(theme.accent_soft).bg(theme.background);

    let mut x = area.x;
    for i in 0..bar_width {
        if x >= area.right() {
            break;
        }
        let (ch, style) = if i < full_cells {
            if partial == 0 && i + 1 == full_cells && full_cells < bar_width {
                (
                    '█',
                    Style::default()
                        .fg(theme.accent_bright)
                        .bg(theme.background),
                )
            } else {
                ('█', filled_style)
            }
        } else if i == full_cells && partial > 0 {
            (EIGHTHS[partial], tip_style)
        } else {
            ('─', empty_style)
        };
        write_cell_char(buf, x, y, ch, style);
        x += 1;
    }

    for ch in pct_str.chars() {
        if x >= area.right() {
            break;
        }
        write_cell_char(buf, x, y, ch, theme.bold_primary_style());
        x += ch.width().unwrap_or(1) as u16;
    }
}

/// Renders an animated shimmer wave across the bar for indeterminate / processing phases.
pub fn render_shimmer_progress_bar(
    area: Rect,
    buf: &mut Buffer,
    bar_width: usize,
    phase_t: f64,
    theme: Theme,
) {
    let y = area.y;
    if y >= area.bottom() || bar_width == 0 {
        return;
    }

    // Triangle-wave ping-pong position across [0, bar_width - 1].
    let cycle = phase_t.rem_euclid(2.0);
    let norm = if cycle <= 1.0 { cycle } else { 2.0 - cycle };
    let center = norm * (bar_width.saturating_sub(1)) as f64;
    let half_span = 4.5f64;

    for (x, i) in (area.x..).zip(0..bar_width) {
        if x >= area.right() {
            break;
        }
        let dist = ((i as f64) - center).abs();
        let (ch, color) = if dist <= 1.2 {
            ('▓', theme.accent_bright)
        } else if dist <= 2.6 {
            ('▒', theme.accent)
        } else if dist <= half_span {
            ('░', theme.accent_mid)
        } else {
            ('─', theme.accent_soft)
        };
        let style = Style::default().fg(color).bg(theme.background);
        write_cell_char(buf, x, y, ch, style);
    }
}

fn write_cell_char(buf: &mut Buffer, x: u16, y: u16, ch: char, style: Style) {
    if let Some(cell) = buf.cell_mut((x, y)) {
        let mut s = [0u8; 4];
        cell.set_symbol(ch.encode_utf8(&mut s));
        cell.set_style(style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::theme::ThemeMode;

    #[test]
    fn renders_fractional_eighths_and_shimmer_wave() {
        let theme = Theme::for_mode(ThemeMode::Dark);
        let area = Rect::new(0, 0, 20, 1);
        let mut buf = Buffer::empty(area);

        // 25% of 10 cells = 2.5 cells -> 2 full '█' + 1 half '▌' + 7 '─' + "  25%"
        render_progress_bar(area, &mut buf, 0.25, 10, theme);
        assert_eq!(buf[(0, 0)].symbol(), "█");
        assert_eq!(buf[(1, 0)].symbol(), "█");
        assert_eq!(buf[(2, 0)].symbol(), "▌");
        assert_eq!(buf[(2, 0)].fg, theme.accent_bright);
        assert_eq!(buf[(3, 0)].symbol(), "─");
        let row: String = (0..15).map(|x| buf[(x, 0)].symbol()).collect();
        assert!(row.ends_with("  25%"));

        let mut shimmer_buf = Buffer::empty(Rect::new(0, 0, 12, 1));
        render_shimmer_progress_bar(Rect::new(0, 0, 12, 1), &mut shimmer_buf, 12, 0.5, theme);
        let has_peak = (0..12).any(|x| shimmer_buf[(x, 0)].symbol() == "▓");
        assert!(has_peak);
    }
}
