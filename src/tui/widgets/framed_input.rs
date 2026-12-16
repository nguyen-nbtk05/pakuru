use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::core::theme::Theme;
use crate::tui::widgets::panel::{title_tail_width, write_str};

pub fn frame_button_width(label: &str) -> u16 {
    (label.width() + 4) as u16
}

pub struct InputFrameOpts<'a> {
    pub button: Option<&'a str>,
    pub button_dim: bool,
    pub button_hovered: bool,
    pub border_override: Option<Style>,
    pub accent_title: bool,
}

/// Renders the single-line framed input with an embedded title and forged half-block button.
/// Returns `(input_rect, button_rect)`.
pub fn render_framed_input(
    area: Rect,
    buf: &mut Buffer,
    title: &str,
    opts: InputFrameOpts<'_>,
    theme: Theme,
) -> (Rect, Option<Rect>) {
    let button = opts.button;
    let button_dim = opts.button_dim;
    let button_w = button.map(frame_button_width).unwrap_or(0);
    let frame_w = area.width.saturating_sub(button_w);
    if frame_w < 6 || area.height < 3 {
        return (Rect::default(), None);
    }

    let border_style = opts.border_override.unwrap_or_else(|| {
        if opts.accent_title {
            theme.accent_style()
        } else {
            theme.secondary_style()
        }
    });
    let title_style = if let Some(style) = opts.border_override {
        style
    } else if opts.accent_title {
        theme.bold_accent_style()
    } else {
        theme.primary_style()
    };
    let bg_style = theme.surface_style();

    for y in area.y..(area.y + 3) {
        for x in area.x..area.right() {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_symbol(" ");
                cell.set_style(bg_style);
            }
        }
    }

    // Top row: `╭─ <title> ────` (+ `─` if button, else `╮`)
    let tail = title_tail_width(frame_w, title);
    let mut x = write_str(buf, area.x, area.y, area.x + frame_w, "╭─ ", border_style);
    x = write_str(buf, x, area.y, area.x + frame_w, title, title_style);
    if x < area.x + frame_w {
        x = write_str(buf, x, area.y, area.x + frame_w, " ", border_style);
    }
    for _ in 0..tail {
        if x >= area.x + frame_w {
            break;
        }
        x = write_str(buf, x, area.y, area.x + frame_w, "─", border_style);
    }
    let end_top = if button.is_some() { "─" } else { "╮" };
    while x < area.x + frame_w {
        let sym = if x + 1 == area.x + frame_w {
            end_top
        } else {
            "─"
        };
        x = write_str(buf, x, area.y, area.x + frame_w, sym, border_style);
    }

    // Middle row: `│ ❯ ...`
    let mid_y = area.y + 1;
    write_str(buf, area.x, mid_y, area.x + frame_w, "│ ", border_style);
    write_str(
        buf,
        area.x + 2,
        mid_y,
        area.x + frame_w,
        "❯ ",
        theme.bold_accent_style(),
    );
    if button.is_none() && frame_w >= 2 {
        write_str(
            buf,
            area.x + frame_w - 1,
            mid_y,
            area.x + frame_w,
            "│",
            border_style,
        );
    }

    // Bottom row: `╰──────` (+ `─` if button, else `╯`)
    let bot_y = area.y + 2;
    let mut bx = write_str(buf, area.x, bot_y, area.x + frame_w, "╰", border_style);
    let end_bot = if button.is_some() { "─" } else { "╯" };
    while bx < area.x + frame_w {
        let sym = if bx + 1 == area.x + frame_w {
            end_bot
        } else {
            "─"
        };
        bx = write_str(buf, bx, bot_y, area.x + frame_w, sym, border_style);
    }

    // Optional forged button on the right
    let button_rect = if let Some(label) = button {
        let bx0 = area.x + frame_w;
        let fill_color = if button_dim {
            theme.accent_soft
        } else if opts.button_hovered {
            theme.accent_bright
        } else {
            theme.accent
        };

        let cap_style = Style::default()
            .fg(fill_color)
            .bg(theme.background)
            .add_modifier(Modifier::BOLD);

        let label_style = if button_dim {
            Style::default().fg(theme.accent_mid).bg(fill_color)
        } else {
            Style::default()
                .fg(theme.accent_fg)
                .bg(fill_color)
                .add_modifier(Modifier::BOLD)
        };

        let top_cap = "▄".repeat(button_w as usize);
        let bot_cap = "▀".repeat(button_w as usize);
        let mid_label = format!("  {label}  ");
        write_str(buf, bx0, area.y, bx0 + button_w, &top_cap, cap_style);
        write_str(buf, bx0, mid_y, bx0 + button_w, &mid_label, label_style);
        write_str(buf, bx0, bot_y, bx0 + button_w, &bot_cap, cap_style);

        Some(Rect::new(bx0, area.y, button_w, 3))
    } else {
        None
    };

    let input_width = if button.is_some() {
        frame_w.saturating_sub(5)
    } else {
        frame_w.saturating_sub(6)
    };
    let input_rect = Rect::new(area.x + 4, mid_y, input_width, 1);
    (input_rect, button_rect)
}

/// Renders truncated single-line text within an input frame (used during probing).
pub fn render_static_input_text(rect: Rect, buf: &mut Buffer, text: &str, style: Style) {
    let mut x = rect.x;
    for ch in text.chars() {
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
            cell.set_style(style);
        }
        x += w;
    }
}
