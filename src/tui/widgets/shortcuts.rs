use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

use crate::core::theme::Theme;
use crate::tui::hit_map::{ClickAction, HitMap};
use crate::tui::widgets::panel::write_str;
use crate::tui::widgets::progress_bar::spinner_char;

#[derive(Debug, Clone)]
pub struct ShortcutItem<'a> {
    pub key: &'a str,
    pub label: &'a str,
    pub action: Option<ClickAction>,
}

/// Renders centered footer hints (`key label  ·  key label`), wrapping cleanly when narrow.
/// Returns the number of rows rendered.
pub fn render_shortcuts(
    area: Rect,
    buf: &mut Buffer,
    items: &[ShortcutItem<'_>],
    leading_status: Option<(usize, &str)>,
    hovered: Option<ClickAction>,
    theme: Theme,
    hit_map: &mut HitMap,
) -> u16 {
    if area.width == 0 || area.height == 0 {
        return 0;
    }

    #[derive(Clone)]
    enum Token<'a> {
        Leading(usize, &'a str),
        Item(&'a ShortcutItem<'a>),
    }

    impl Token<'_> {
        fn width(&self) -> usize {
            match self {
                Self::Leading(_, msg) => 2 + msg.width(),
                Self::Item(it) => it.key.width() + 1 + it.label.width(),
            }
        }
    }

    let mut tokens: Vec<Token<'_>> = Vec::new();
    if let Some((tick, msg)) = leading_status {
        tokens.push(Token::Leading(tick, msg));
    }
    for item in items {
        tokens.push(Token::Item(item));
    }
    if tokens.is_empty() {
        return 0;
    }

    const SEP: &str = "  ·  ";
    let sep_w = SEP.width();
    let max_w = area.width as usize;

    let mut rows: Vec<Vec<Token<'_>>> = Vec::new();
    let mut current_row: Vec<Token<'_>> = Vec::new();
    let mut current_w = 0usize;

    for token in tokens {
        let tw = token.width();
        let needed = if current_row.is_empty() {
            tw
        } else {
            sep_w + tw
        };
        if !current_row.is_empty() && current_w + needed > max_w {
            rows.push(std::mem::take(&mut current_row));
            current_w = 0;
        }
        if !current_row.is_empty() {
            current_w += sep_w;
        }
        current_w += tw;
        current_row.push(token);
    }
    if !current_row.is_empty() {
        rows.push(current_row);
    }

    let rendered_rows = rows.len().min(area.height as usize);
    for (row_idx, row_tokens) in rows.into_iter().take(rendered_rows).enumerate() {
        let row_w: usize = row_tokens.iter().map(Token::width).sum::<usize>()
            + sep_w * row_tokens.len().saturating_sub(1);
        let start_x = area.x + (area.width.saturating_sub(row_w as u16)) / 2;
        let y = area.y + row_idx as u16;
        let mut x = start_x;

        for (i, token) in row_tokens.into_iter().enumerate() {
            if i > 0 {
                x = write_str(buf, x, y, area.right(), SEP, theme.secondary_style());
            }
            match token {
                Token::Leading(tick, msg) => {
                    let sp = spinner_char(tick);
                    let mut sp_buf = [0u8; 4];
                    let sp_str = sp.encode_utf8(&mut sp_buf);
                    x = write_str(buf, x, y, area.right(), sp_str, theme.bold_accent_style());
                    x = write_str(buf, x, y, area.right(), " ", theme.secondary_style());
                    x = write_str(buf, x, y, area.right(), msg, theme.secondary_style());
                }
                Token::Item(item) => {
                    let is_hovered = item.action.is_some() && item.action == hovered;
                    let key_style = if is_hovered {
                        theme.pill_style(true, true)
                    } else {
                        theme.bold_accent_style()
                    };
                    let label_style = if is_hovered {
                        theme.bold_primary_style()
                    } else {
                        theme.secondary_style()
                    };
                    let item_x0 = x;
                    x = write_str(buf, x, y, area.right(), item.key, key_style);
                    x = write_str(buf, x, y, area.right(), " ", theme.secondary_style());
                    x = write_str(buf, x, y, area.right(), item.label, label_style);
                    if let Some(action) = item.action {
                        hit_map.push(Rect::new(item_x0, y, x.saturating_sub(item_x0), 1), action);
                    }
                }
            }
        }
    }

    rendered_rows as u16
}

const PILL_SEP: &str = "   ";

fn wrap_pill_rows<'a>(
    max_width: u16,
    pills: &'a [(String, String, bool, ClickAction)],
) -> Vec<Vec<&'a (String, String, bool, ClickAction)>> {
    if max_width == 0 || pills.is_empty() {
        return Vec::new();
    }
    let sep_w = PILL_SEP.width();
    let max_w = max_width as usize;

    let mut rows: Vec<Vec<&(String, String, bool, ClickAction)>> = Vec::new();
    let mut cur_row: Vec<&(String, String, bool, ClickAction)> = Vec::new();
    let mut cur_w = 0usize;

    for pill in pills {
        let pw = pill.0.width() + 2 + 1 + pill.1.width();
        let needed = if cur_row.is_empty() { pw } else { sep_w + pw };
        if !cur_row.is_empty() && cur_w + needed > max_w {
            rows.push(std::mem::take(&mut cur_row));
            cur_w = 0;
        }
        if !cur_row.is_empty() {
            cur_w += sep_w;
        }
        cur_w += pw;
        cur_row.push(pill);
    }
    if !cur_row.is_empty() {
        rows.push(cur_row);
    }
    rows
}

/// Counts wrapped rows needed by `render_pill_row` for `max_width`.
pub fn count_pill_rows(max_width: u16, pills: &[(String, String, bool, ClickAction)]) -> u16 {
    wrap_pill_rows(max_width, pills).len() as u16
}

/// Renders centered pill badges (`[k] label`) across one or more rows, recording click regions.
pub fn render_pill_row(
    area: Rect,
    buf: &mut Buffer,
    pills: &[(String, String, bool, ClickAction)],
    hovered: Option<ClickAction>,
    theme: Theme,
    hit_map: &mut HitMap,
) {
    if area.width == 0 || area.height == 0 || pills.is_empty() {
        return;
    }

    let sep_w = PILL_SEP.width();
    let rows = wrap_pill_rows(area.width, pills);

    for (row_idx, row_pills) in rows.into_iter().take(area.height as usize).enumerate() {
        let total_w: usize = row_pills
            .iter()
            .map(|(k, l, _, _)| k.width() + 2 + 1 + l.width())
            .sum::<usize>()
            + sep_w * row_pills.len().saturating_sub(1);
        let mut x = area.x + (area.width.saturating_sub(total_w as u16)) / 2;
        let y = area.y + row_idx as u16;

        for (i, (key, label, active, action)) in row_pills.into_iter().enumerate() {
            if i > 0 {
                x = write_str(buf, x, y, area.right(), PILL_SEP, theme.secondary_style());
            }
            let is_hovered = hovered == Some(*action);
            let key_badge = format!("[{key}]");
            let key_style = if is_hovered {
                theme.pill_style(true, true)
            } else if *active {
                theme.bold_accent_style()
            } else {
                theme.accent_style()
            };
            let label_style = if is_hovered {
                theme.bold_primary_style()
            } else if *active {
                theme.primary_style()
            } else {
                theme.secondary_style()
            };

            let item_x0 = x;
            x = write_str(buf, x, y, area.right(), &key_badge, key_style);
            x = write_str(buf, x, y, area.right(), " ", theme.secondary_style());
            x = write_str(buf, x, y, area.right(), label, label_style);
            hit_map.push(Rect::new(item_x0, y, x.saturating_sub(item_x0), 1), *action);
        }
    }
}
