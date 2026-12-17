use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthStr;

use crate::core::format::shorten_path;
use crate::core::theme::Theme;
use crate::tui::hit_map::{ClickAction, HitMap};
use crate::tui::widgets::panel::write_str;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Layout areas carved out inside the outer rounded viewport frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChromeLayout {
    pub workspace: Rect,
    pub bottom_bar: Rect,
}

/// Active step highlighted in the compact phase breadcrumb header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreadcrumbStep {
    Playlist,
    Picking,
    Downloading,
}

/// Rendering parameters for the outer viewport frame chrome.
#[derive(Debug, Clone, Copy)]
pub struct ChromeOpts<'a> {
    pub out_dir_display: &'a str,
    pub home_dir: Option<&'a str>,
    pub update_available: Option<&'a str>,
    pub bottom_rows: u16,
    pub hovered: Option<ClickAction>,
    pub theme: Theme,
}

/// Renders the outer thin rounded frame with:
/// - Top bar left: `◈ PAKURU vX.Y.Z` (+ optional `· ↑ vX.Y.Z` badge, clickable)
/// - Top bar right: output directory only (e.g. `~/Downloads`)
/// - Optional pinned bottom shortcut bar separated by a hairline `├───┤`
pub fn render_outer_chrome(
    area: Rect,
    buf: &mut Buffer,
    opts: ChromeOpts<'_>,
    hit_map: &mut HitMap,
) -> ChromeLayout {
    let ChromeOpts {
        out_dir_display,
        home_dir,
        update_available,
        bottom_rows,
        hovered,
        theme,
    } = opts;
    // Graceful fallback on extremely tiny viewports where a frame would crush content.
    if area.width < 22 || area.height < 10 {
        let bh = bottom_rows.min(area.height.saturating_sub(2));
        let ws_h = area.height.saturating_sub(bh);
        return ChromeLayout {
            workspace: Rect::new(area.x, area.y, area.width, ws_h),
            bottom_bar: Rect::new(area.x, area.y + ws_h, area.width, bh),
        };
    }

    let border_style = theme.frame_border_style();
    let right_edge = area.right() - 1;
    let bot_edge = area.bottom() - 1;

    // Reserve bottom bar inside the frame: separator (1) + hint rows + bottom border (1).
    let clamped_bottom_rows = if bottom_rows > 0 && area.height >= 8 + bottom_rows {
        bottom_rows.min(2)
    } else {
        0
    };
    let sep_y = if clamped_bottom_rows > 0 {
        Some(bot_edge.saturating_sub(clamped_bottom_rows + 1))
    } else {
        None
    };

    // --- Top border: `╭─ ◈ PAKURU v0.1.0 ─────────── ~/Downloads ─╮` ---
    let top_y = area.y;
    let mut x = write_str(buf, area.x, top_y, area.right(), "╭─ ", border_style);

    let brand_x0 = x;
    let brand_hovered = hovered == Some(ClickAction::GoHome);
    let icon_style = theme.bold_accent_style();
    let name_style = if brand_hovered {
        theme.bold_accent_style()
    } else {
        theme.bold_primary_style()
    };
    let version_str = format!(" v{APP_VERSION}");

    let brand_limit = right_edge.saturating_sub(1);
    x = write_str(buf, x, top_y, brand_limit, "◈ ", icon_style);
    x = write_str(buf, x, top_y, brand_limit, "PAKURU", name_style);
    if x + version_str.width() as u16 <= brand_limit {
        x = write_str(
            buf,
            x,
            top_y,
            brand_limit,
            &version_str,
            theme.secondary_style(),
        );
    }
    let brand_x1 = x;
    hit_map.push(
        Rect::new(brand_x0, top_y, brand_x1.saturating_sub(brand_x0), 1),
        ClickAction::GoHome,
    );

    if let Some(ver) = update_available {
        let badge = format!("↑ {ver}");
        let sep = " · ";
        let needed = (sep.width() + badge.width()) as u16;
        if x + needed + 18 <= brand_limit {
            x = write_str(buf, x, top_y, brand_limit, sep, border_style);
            let badge_x0 = x;
            let badge_style = if hovered == Some(ClickAction::UpdateNotice) {
                theme.pill_style(true, true)
            } else {
                theme.bold_accent_style()
            };
            x = write_str(buf, x, top_y, brand_limit, &badge, badge_style);
            hit_map.push(
                Rect::new(badge_x0, top_y, x.saturating_sub(badge_x0), 1),
                ClickAction::UpdateNotice,
            );
        }
    }

    if x < brand_limit {
        x = write_str(buf, x, top_y, brand_limit, " ", border_style);
    }

    // Right side of top border: ONLY the save folder path (shortened cleanly).
    let remaining_for_right = right_edge.saturating_sub(x).saturating_sub(5);
    let right_segment = if remaining_for_right >= 6 {
        let max_dir_w = (remaining_for_right as usize).min(36);
        let dir_label = shorten_path(out_dir_display, home_dir, max_dir_w);
        if !dir_label.is_empty() && dir_label.width() as u16 <= remaining_for_right {
            Some(dir_label)
        } else {
            None
        }
    } else {
        None
    };

    let fill_end = match &right_segment {
        Some(dir) => right_edge.saturating_sub(dir.width() as u16 + 3),
        None => right_edge,
    };

    while x < fill_end {
        x = write_str(buf, x, top_y, fill_end, "─", border_style);
    }

    if let Some(dir) = right_segment {
        let rx = write_str(buf, fill_end, top_y, right_edge, " ", border_style);
        let rx = write_str(buf, rx, top_y, right_edge, &dir, theme.secondary_style());
        let rx = write_str(buf, rx, top_y, right_edge, " ", border_style);
        let mut cx = rx;
        while cx < right_edge {
            cx = write_str(buf, cx, top_y, right_edge, "─", border_style);
        }
    }
    write_str(buf, right_edge, top_y, area.right(), "╮", border_style);

    // --- Side borders ---
    for y in (area.y + 1)..bot_edge {
        if sep_y == Some(y) {
            write_str(buf, area.x, y, area.right(), "├", border_style);
            for bx in (area.x + 1)..right_edge {
                write_str(buf, bx, y, right_edge, "─", border_style);
            }
            write_str(buf, right_edge, y, area.right(), "┤", border_style);
        } else {
            write_str(buf, area.x, y, area.right(), "│", border_style);
            write_str(buf, right_edge, y, area.right(), "│", border_style);
        }
    }

    // --- Bottom border: `╰────────────────────────╯` ---
    write_str(buf, area.x, bot_edge, area.right(), "╰", border_style);
    for bx in (area.x + 1)..right_edge {
        write_str(buf, bx, bot_edge, right_edge, "─", border_style);
    }
    write_str(buf, right_edge, bot_edge, area.right(), "╯", border_style);

    let ws_bottom = sep_y.unwrap_or(bot_edge);
    let workspace = Rect::new(
        area.x + 1,
        area.y + 1,
        area.width.saturating_sub(2),
        ws_bottom.saturating_sub(area.y + 1),
    );
    let bottom_bar = match sep_y {
        Some(sy) => Rect::new(
            area.x + 2,
            sy + 1,
            area.width.saturating_sub(4),
            clamped_bottom_rows,
        ),
        None => Rect::new(area.x + 2, bot_edge, 0, 0),
    };

    ChromeLayout {
        workspace,
        bottom_bar,
    }
}

/// Renders quiet pixel-dither corner accents and a sparse peripheral dot-grid
/// outside `content_safe_rect` when the workspace has comfortable room.
pub fn render_backdrop(workspace: Rect, content_safe_rect: Rect, buf: &mut Buffer, theme: Theme) {
    if workspace.width < 56 || workspace.height < 14 {
        return;
    }

    let decor_style = theme.decor_style();
    let dither_style = ratatui::style::Style::default()
        .fg(theme.accent_soft)
        .bg(theme.background);

    // Expand safe zone slightly so decorative glyphs never hug content text or borders.
    let safe_x0 = content_safe_rect.x.saturating_sub(3);
    let safe_x1 = content_safe_rect.right().saturating_add(3);
    let safe_y0 = content_safe_rect.y.saturating_sub(1);
    let safe_y1 = content_safe_rect.bottom().saturating_add(1);
    let in_safe = |x: u16, y: u16| x >= safe_x0 && x < safe_x1 && y >= safe_y0 && y < safe_y1;

    // 1. Subtle uniform peripheral dot-grid in outer margin rings on spacious terminals.
    if workspace.width >= 76 && workspace.height >= 18 {
        let min_x = workspace.x + 3;
        let max_x = workspace.right().saturating_sub(4);
        let gy0 = workspace.y + 2;
        let gy1 = workspace.bottom().saturating_sub(2);

        if max_x >= min_x && gy1 > gy0 {
            let span = max_x - min_x;
            let start_x = min_x + (span % 4) / 2;
            for y in (gy0..gy1).step_by(2) {
                let mut x = start_x;
                while x <= max_x {
                    if !in_safe(x, y)
                        && let Some(cell) = buf.cell_mut((x, y))
                    {
                        cell.set_symbol("·");
                        cell.set_style(decor_style);
                    }
                    x += 4;
                }
            }
        }
    }

    // 2. Signature pixel-dither corner accents inspired by the PAKURU logo checkerboard.
    let x_l = workspace.x + 1;
    let x_r = workspace.right().saturating_sub(2);
    let y_t = workspace.y;
    let y_b = workspace.bottom().saturating_sub(1);

    let corner_cells: [(u16, u16, &str, bool); 16] = [
        // Top-left
        (x_l, y_t, "▚", true),
        (x_l + 2, y_t, "·", false),
        (x_l + 4, y_t, "·", false),
        (x_l, y_t + 1, "·", false),
        // Top-right
        (x_r, y_t, "▚", true),
        (x_r.saturating_sub(2), y_t, "·", false),
        (x_r.saturating_sub(4), y_t, "·", false),
        (x_r, y_t + 1, "·", false),
        // Bottom-left
        (x_l, y_b, "▚", true),
        (x_l + 2, y_b, "·", false),
        (x_l + 4, y_b, "·", false),
        (x_l, y_b.saturating_sub(1), "·", false),
        // Bottom-right
        (x_r, y_b, "▚", true),
        (x_r.saturating_sub(2), y_b, "·", false),
        (x_r.saturating_sub(4), y_b, "·", false),
        (x_r, y_b.saturating_sub(1), "·", false),
    ];

    for (cx, cy, sym, is_dither) in corner_cells {
        if cx >= workspace.x
            && cx < workspace.right()
            && cy >= workspace.y
            && cy < workspace.bottom()
            && !in_safe(cx, cy)
            && let Some(cell) = buf.cell_mut((cx, cy))
        {
            cell.set_symbol(sym);
            cell.set_style(if is_dither { dither_style } else { decor_style });
        }
    }
}

/// Renders a compact single-row phase breadcrumb (`Paste › ● Pick format › Download`).
pub fn render_phase_breadcrumb(
    area: Rect,
    buf: &mut Buffer,
    active: BreadcrumbStep,
    has_playlist: bool,
    theme: Theme,
    hit_map: &mut HitMap,
) {
    if area.width < 12 || area.height == 0 {
        return;
    }

    let steps: Vec<(&str, bool, Option<ClickAction>)> = if has_playlist {
        vec![
            ("Paste", false, Some(ClickAction::GoHome)),
            ("Playlist", active == BreadcrumbStep::Playlist, None),
            ("Pick format", active == BreadcrumbStep::Picking, None),
            ("Download", active == BreadcrumbStep::Downloading, None),
        ]
    } else {
        vec![
            ("Paste", false, Some(ClickAction::GoHome)),
            ("Pick format", active == BreadcrumbStep::Picking, None),
            ("Download", active == BreadcrumbStep::Downloading, None),
        ]
    };

    const SEP: &str = "  ›  ";
    let sep_w = SEP.width();
    let total_w: usize = steps
        .iter()
        .map(|(label, is_active, _)| label.width() + if *is_active { 2 } else { 0 })
        .sum::<usize>()
        + sep_w * steps.len().saturating_sub(1);

    let mut x = area.x + (area.width.saturating_sub(total_w as u16)) / 2;
    let y = area.y;

    for (i, (label, is_active, action)) in steps.into_iter().enumerate() {
        if i > 0 {
            x = write_str(buf, x, y, area.right(), SEP, theme.frame_border_style());
        }
        let x0 = x;
        if is_active {
            x = write_str(buf, x, y, area.right(), "● ", theme.bold_accent_style());
            x = write_str(buf, x, y, area.right(), label, theme.bold_primary_style());
        } else {
            x = write_str(buf, x, y, area.right(), label, theme.secondary_style());
        }
        if let Some(act) = action {
            hit_map.push(Rect::new(x0, y, x.saturating_sub(x0), 1), act);
        }
    }
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::core::theme::ThemeMode;

    #[test]
    fn renders_outer_frame_with_brand_left_outdir_right_and_bottom_bar() {
        let backend = TestBackend::new(80, 20);
        let mut terminal = Terminal::new(backend).unwrap();
        let theme = Theme::for_mode(ThemeMode::Dark);
        let mut hit_map = HitMap::default();
        let mut layout = ChromeLayout {
            workspace: Rect::default(),
            bottom_bar: Rect::default(),
        };

        terminal
            .draw(|f| {
                layout = render_outer_chrome(
                    f.area(),
                    f.buffer_mut(),
                    ChromeOpts {
                        out_dir_display: "/home/nora/Downloads",
                        home_dir: Some("/home/nora"),
                        update_available: Some("v0.2.1"),
                        bottom_rows: 1,
                        hovered: None,
                        theme,
                    },
                    &mut hit_map,
                );
            })
            .unwrap();

        let buf = terminal.backend().buffer();
        let top_row: String = (0..80).map(|x| buf[(x, 0)].symbol()).collect();
        assert!(top_row.starts_with("╭─ ◈ PAKURU v"));
        assert!(top_row.contains("↑ v0.2.1"));
        assert!(top_row.contains("~/Downloads"));
        assert!(top_row.ends_with("─╮"));
        assert_eq!(buf[(0, 17)].symbol(), "├");
        assert_eq!(buf[(79, 17)].symbol(), "┤");
        assert_eq!(buf[(0, 19)].symbol(), "╰");
        assert_eq!(buf[(79, 19)].symbol(), "╯");
        assert_eq!(layout.workspace, Rect::new(1, 1, 78, 16));
        assert_eq!(layout.bottom_bar, Rect::new(2, 18, 76, 1));
        assert_eq!(hit_map.hit_test(5, 0), Some(ClickAction::GoHome));
        let badge_col = top_row.chars().take_while(|&c| c != '↑').count() as u16;
        assert_eq!(
            hit_map.hit_test(badge_col, 0),
            Some(ClickAction::UpdateNotice)
        );
    }

    #[test]
    fn renders_backdrop_only_outside_safe_content_area() {
        let backend = TestBackend::new(90, 24);
        let mut terminal = Terminal::new(backend).unwrap();
        let theme = Theme::for_mode(ThemeMode::Dark);
        let ws = Rect::new(1, 1, 88, 20);
        let safe = Rect::new(20, 6, 50, 10);

        terminal
            .draw(|f| {
                render_backdrop(ws, safe, f.buffer_mut(), theme);
            })
            .unwrap();

        let buf = terminal.backend().buffer();
        // Corner dither present
        assert_eq!(buf[(2, 1)].symbol(), "▚");
        assert_eq!(buf[(87, 1)].symbol(), "▚");
        // Center safe area untouched
        for y in safe.y..safe.bottom() {
            for x in safe.x..safe.right() {
                assert_eq!(buf[(x, y)].symbol(), " ");
            }
        }
    }
}
