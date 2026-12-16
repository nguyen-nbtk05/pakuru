use std::time::Instant;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use unicode_width::UnicodeWidthStr;

use super::{AppState, Phase};
use crate::core::format::{
    format_bytes, format_duration, format_eta, format_speed, shorten_path, truncate, wrap_text,
};
use crate::core::options::CookieBrowser;
use crate::core::platforms::{detect_platform, is_probably_url};
use crate::core::theme::Theme;
use crate::engine::ytdlp::{ChoiceKind, DownloadChoice, DownloadProgress};
use crate::tui::hit_map::{ClickAction, HitMap};
use crate::tui::widgets::framed_input::{
    InputFrameOpts, frame_button_width, render_framed_input, render_static_input_text,
};
use crate::tui::widgets::logo::{LogoWidget, logo_dimensions};
use crate::tui::widgets::panel::{Panel, render_scrollbar, write_str};
use crate::tui::widgets::progress_bar::{
    render_progress_bar, render_shimmer_progress_bar, spinner_char,
};
use crate::tui::widgets::shortcuts::{ShortcutItem, render_shortcuts};

const PAKURU_BUTTON: &str = "Pakuru";
const DONE_LABEL: &str = "↵ Pakuru another";
const TAGLINE: &str = "Pakuru any video · Paste · Pakuru · Done!";
const SUBTITLE: &str = "YouTube · X · Instagram · Threads · TikTok · And +1800 more";
const PLACEHOLDER: &str = "https://youtube.com/watch?v=…";

impl AppState {
    pub fn render(&mut self, area: Rect, buf: &mut Buffer, now: Instant) {
        self.hit_map.clear();
        let theme = self.theme();

        // Fill full viewport with surface background.
        let bg_style = theme.surface_style();
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_symbol(" ");
                    cell.set_style(bg_style);
                }
            }
        }

        if area.width < 10 || area.height < 8 {
            return;
        }

        let columns = area.width;
        let box_width = columns.saturating_sub(6).clamp(14, 64);
        let content_width = columns.saturating_sub(4).clamp(10, 78);

        let hints = self.build_hints();
        let hint_rows = {
            let leading_msg = match &self.phase {
                Phase::Probing { status } => Some(status.as_str()),
                _ => None,
            };
            count_shortcut_rows(columns.saturating_sub(2), &hints, leading_msg)
        };

        let (logo_w, logo_rows) = logo_dimensions(columns);
        let header_height = logo_rows + 4; // logo + gap + tagline + subtitle + gap

        let body_height = self.compute_body_height(area, box_width, content_width, header_height);
        let footer_height = if hints.is_empty() { 0 } else { 2 + hint_rows };
        let total_height = header_height
            .saturating_add(body_height)
            .saturating_add(footer_height);

        let mut y = area.y + area.height.saturating_sub(total_height) / 2;

        // 1. Logo
        let logo_x = area.x + (columns.saturating_sub(logo_w)) / 2;
        let logo_rect = Rect::new(logo_x, y, logo_w, logo_rows);
        ratatui::widgets::Widget::render(
            LogoWidget {
                animator: &self.logo,
                now,
                theme,
            },
            logo_rect,
            buf,
        );
        self.hit_map.push(
            Rect::new(
                logo_x.saturating_sub(1),
                y,
                (logo_w + 2).min(columns),
                logo_rows,
            ),
            ClickAction::GoHome,
        );
        y += logo_rows + 1;

        // 2. Tagline (with subtle accent ornaments when space permits) + subtitle
        if y < area.bottom() {
            if columns as usize >= TAGLINE.width() + 4 {
                let full_w = TAGLINE.width() as u16 + 4;
                let x0 = area.x + (columns.saturating_sub(full_w)) / 2;
                let x1 = write_str(buf, x0, y, area.right(), "✦ ", theme.accent_style());
                let x2 = write_str(buf, x1, y, area.right(), TAGLINE, theme.primary_style());
                write_str(buf, x2, y, area.right(), " ✦", theme.accent_style());
            } else {
                let line = truncate(TAGLINE, columns as usize);
                let x = area.x + (columns.saturating_sub(line.width() as u16)) / 2;
                write_str(buf, x, y, area.right(), &line, theme.primary_style());
            }
            y += 1;
        }
        if y < area.bottom() {
            let line = truncate(SUBTITLE, columns as usize);
            let x = area.x + (columns.saturating_sub(line.width() as u16)) / 2;
            write_str(buf, x, y, area.right(), &line, theme.secondary_style());
            y += 2; // subtitle + 1 gap row
        }

        // 3. Body
        let body_area = Rect::new(
            area.x,
            y,
            columns,
            body_height.min(area.bottom().saturating_sub(y)),
        );
        self.render_body(body_area, buf, box_width, content_width, theme, now);
        y = y.saturating_add(body_height);

        // 4. Footer hints
        if !hints.is_empty() {
            y = y.saturating_add(2);
            if y < area.bottom() {
                let shortcuts_area = Rect::new(
                    area.x + 1,
                    y,
                    columns.saturating_sub(2),
                    area.bottom().saturating_sub(y),
                );
                let leading_status = match &self.phase {
                    Phase::Probing { status } => Some((self.spinner_tick, status.as_str())),
                    _ => None,
                };
                render_shortcuts(
                    shortcuts_area,
                    buf,
                    &hints,
                    leading_status,
                    self.hovered_action,
                    theme,
                    &mut self.hit_map,
                );
            }
        }
    }

    fn compute_body_height(
        &self,
        area: Rect,
        _box_width: u16,
        content_width: u16,
        header_height: u16,
    ) -> u16 {
        match &self.phase {
            Phase::Input { warning } => {
                let has_sub = warning.is_some()
                    || self.toast.is_some()
                    || (self.clipboard_url.is_some() && self.url_input.is_empty())
                    || (self.clipboard_url.is_some()
                        && self.clipboard_url.as_deref() == Some(self.url_input.value().as_str()));
                if has_sub { 4 } else { 3 }
            }
            Phase::Probing { .. } => 3,
            Phase::PlaylistPicking(picker) => {
                let max_panel = area.height.saturating_sub(header_height + 8).clamp(4, 12);
                let panel_h = (picker.playlist.entries.len() as u16 + 2)
                    .min(max_panel)
                    .max(4);
                let warn_h = u16::from(picker.warning.is_some());
                2 + panel_h + warn_h
            }
            Phase::Picking { .. } => {
                let extra_opts = if self.clip_editing {
                    2 + u16::from(self.clip_error.is_some())
                } else {
                    2
                };
                let max_panel = area
                    .height
                    .saturating_sub(header_height + 4 + extra_opts)
                    .clamp(4, 10);
                let panel_h = (self.choices.len() as u16 + 2).min(max_panel).max(4);
                let main_h = if content_width >= 52 {
                    let left_w = content_width.saturating_sub(41).max(10) as usize;
                    let title = self.info_title();
                    let title_lines = wrap_text(&title, left_w).len().max(1) as u16;
                    let left_h = 1 + title_lines + 1 + 1;
                    left_h.max(panel_h)
                } else {
                    let title_lines = wrap_text(&self.info_title(), content_width as usize)
                        .len()
                        .max(1) as u16;
                    title_lines + 2 + panel_h
                };
                main_h + extra_opts
            }
            Phase::Downloading { .. } => 5,
            Phase::Done { .. } => {
                if self.toast.is_some() {
                    9
                } else {
                    8
                }
            }
            Phase::Error { message } => {
                let err_w = area.width.saturating_sub(6).clamp(10, 72) as usize;
                let err_lines = wrap_text(&format!("✗ {message}"), err_w).len().max(1) as u16;
                let toast = self.toast.as_ref().map(|(m, e, _)| (m.as_str(), *e));
                let tip_h = error_tip(message, self.cookies_browser, toast, err_w)
                    .map(|(lines, _)| 1 + lines.len() as u16)
                    .unwrap_or(0);
                err_lines + tip_h
            }
        }
    }

    fn render_body(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        box_width: u16,
        content_width: u16,
        theme: Theme,
        now: Instant,
    ) {
        if area.height == 0 {
            return;
        }
        let button_w = frame_button_width(PAKURU_BUTTON);
        let total_input_w = (box_width + button_w).min(area.width);
        let input_x = area.x + (area.width.saturating_sub(total_input_w)) / 2;
        let reveal = self.list_reveal_progress(now);
        let flash_danger = self.is_error_flashing(now);
        let shimmer_phase = self.shimmer_phase(now);
        let done_pulsing = self.is_done_pulsing(now);

        match &mut self.phase {
            Phase::Input { warning } => {
                let frame_rect = Rect::new(input_x, area.y, total_input_w, 3.min(area.height));
                let cur_val = self.url_input.value();
                let live_title = if is_probably_url(&cur_val) {
                    let plat = detect_platform(&cur_val);
                    Some(format!("◈ {}", plat.label))
                } else {
                    None
                };
                let title_str = live_title.as_deref().unwrap_or("Paste a link");
                let (text_rect, btn_rect) = render_framed_input(
                    frame_rect,
                    buf,
                    title_str,
                    InputFrameOpts {
                        button: Some(PAKURU_BUTTON),
                        button_dim: false,
                        button_hovered: self.hovered_action == Some(ClickAction::SubmitUrl),
                        border_override: flash_danger.then(|| theme.danger_style()),
                        accent_title: live_title.is_some(),
                    },
                    theme,
                );
                if let Some(br) = btn_rect {
                    self.hit_map.push(br, ClickAction::SubmitUrl);
                }
                self.url_input.render(text_rect, buf, PLACEHOLDER, theme);

                let sub_y = area.y + 3;
                if sub_y < area.bottom() {
                    let (msg, style) = if let Some(w) = warning {
                        (Some(format!("✗ {w}")), theme.danger_style())
                    } else if let Some((ref tmsg, is_err, _)) = self.toast {
                        let st = if is_err {
                            theme.danger_style()
                        } else {
                            theme.bold_accent_style()
                        };
                        (Some(tmsg.clone()), st)
                    } else if self.clipboard_url.is_some() && self.url_input.is_empty() {
                        (
                            Some("Link in your clipboard — ⇥ to paste it".to_string()),
                            theme.secondary_style(),
                        )
                    } else if self.clipboard_url.is_some()
                        && self.clipboard_url.as_deref() == Some(cur_val.as_str())
                    {
                        (
                            Some("From your clipboard — ↵ to pakuru it".to_string()),
                            theme.accent_style(),
                        )
                    } else {
                        (None, theme.secondary_style())
                    };

                    if let Some(text) = msg {
                        let clipped = truncate(&text, area.width as usize);
                        let x = area.x + (area.width.saturating_sub(clipped.width() as u16)) / 2;
                        write_str(buf, x, sub_y, area.right(), &clipped, style);
                    }
                }
            }
            Phase::Probing { .. } => {
                let frame_rect = Rect::new(input_x, area.y, total_input_w, 3.min(area.height));
                let title = self
                    .platform
                    .as_ref()
                    .map(|p| format!("◈ {}", p.label))
                    .unwrap_or_else(|| "Paste a link".to_string());
                let (text_rect, _) = render_framed_input(
                    frame_rect,
                    buf,
                    &title,
                    InputFrameOpts {
                        button: Some(PAKURU_BUTTON),
                        button_dim: true,
                        button_hovered: false,
                        border_override: None,
                        accent_title: true,
                    },
                    theme,
                );
                let display_url = truncate(&self.url, text_rect.width as usize);
                render_static_input_text(text_rect, buf, &display_url, theme.secondary_style());
            }
            Phase::PlaylistPicking(picker) => {
                let cw = content_width.min(area.width);
                let cx = area.x + (area.width.saturating_sub(cw)) / 2;
                let header = format!(
                    "{} · {} videos",
                    truncate(&picker.playlist.title, cw.saturating_sub(16) as usize),
                    picker.playlist.entries.len()
                );
                let hx = cx + (cw.saturating_sub(header.width() as u16)) / 2;
                write_str(
                    buf,
                    hx,
                    area.y,
                    cx + cw,
                    &header,
                    theme.bold_primary_style(),
                );

                let warn_h = u16::from(picker.warning.is_some());
                let panel_h = area.height.saturating_sub(2 + warn_h).max(4);
                let panel_rect = Rect::new(cx, area.y + 2, cw, panel_h);
                picker.render_animated(panel_rect, buf, reveal, theme, &mut self.hit_map);

                if let Some(ref w) = picker.warning {
                    let wy = area.y + 2 + panel_h;
                    if wy < area.bottom() {
                        let msg = truncate(&format!("✗ {w}"), cw as usize);
                        let wx = cx + (cw.saturating_sub(msg.width() as u16)) / 2;
                        write_str(buf, wx, wy, cx + cw, &msg, theme.danger_style());
                    }
                }
            }
            Phase::Picking { highlight } => {
                let hl = *highlight;
                let cw = content_width.min(area.width);
                let cx = area.x + (area.width.saturating_sub(cw)) / 2;
                let title = if !self.pending_entries.is_empty() {
                    let pl_title = self
                        .playlist_backup
                        .as_ref()
                        .map(|p| p.playlist.title.as_str())
                        .unwrap_or("Playlist");
                    format!("{pl_title} ({} selected)", self.pending_entries.len())
                } else {
                    self.video_info
                        .as_ref()
                        .map(|i| i.title.clone())
                        .unwrap_or_default()
                };
                let meta = self.picking_meta_line();
                let opts_h = if self.clip_editing {
                    2 + u16::from(self.clip_error.is_some())
                } else {
                    2
                };
                let avail_main_h = area.height.saturating_sub(opts_h).max(4);
                let panel_h = (self.choices.len() as u16 + 2).min(avail_main_h).max(4);

                let main_bottom = if cw >= 52 {
                    let panel_w = 40u16.min(cw.saturating_sub(14));
                    let left_w = cw.saturating_sub(panel_w + 3);
                    let wrapped = wrap_text(&title, left_w as usize);
                    let mut ly = area.y + 1;
                    for line in wrapped {
                        if ly >= area.y + avail_main_h {
                            break;
                        }
                        write_str(buf, cx, ly, cx + left_w, &line, theme.bold_primary_style());
                        ly += 1;
                    }
                    ly += 1;
                    if ly < area.y + avail_main_h {
                        let meta_clipped = truncate(&meta, left_w as usize);
                        write_str(
                            buf,
                            cx,
                            ly,
                            cx + left_w,
                            &meta_clipped,
                            theme.secondary_style(),
                        );
                        ly += 1;
                    }

                    let panel_rect = Rect::new(cx + cw - panel_w, area.y, panel_w, panel_h);
                    render_choice_panel(
                        panel_rect,
                        buf,
                        &self.choices,
                        hl,
                        reveal,
                        theme,
                        &mut self.hit_map,
                    );
                    ly.max(area.y + panel_h)
                } else {
                    let mut ly = area.y;
                    for line in wrap_text(&title, cw as usize) {
                        if ly >= area.y + avail_main_h {
                            break;
                        }
                        write_str(buf, cx, ly, cx + cw, &line, theme.bold_primary_style());
                        ly += 1;
                    }
                    if ly < area.y + avail_main_h {
                        let meta_clipped = truncate(&meta, cw as usize);
                        write_str(buf, cx, ly, cx + cw, &meta_clipped, theme.secondary_style());
                        ly += 2;
                    }
                    if ly < area.y + avail_main_h {
                        let avail_h = (area.y + avail_main_h).saturating_sub(ly).min(panel_h);
                        let panel_rect = Rect::new(cx, ly, cw, avail_h);
                        render_choice_panel(
                            panel_rect,
                            buf,
                            &self.choices,
                            hl,
                            reveal,
                            theme,
                            &mut self.hit_map,
                        );
                        ly + avail_h
                    } else {
                        ly
                    }
                };

                let opts_y = main_bottom + 1;
                if opts_y < area.bottom() {
                    self.render_picking_options(
                        Rect::new(cx, opts_y, cw, area.bottom().saturating_sub(opts_y)),
                        buf,
                        hl,
                        theme,
                        flash_danger,
                    );
                }
            }
            Phase::Downloading {
                choice,
                video_index,
                video_total,
                video_title,
                progress,
                processing,
                refreshing,
                status_override,
            } => {
                let prefix = if *video_total > 1 {
                    format!("[{}/{}] ", *video_index + 1, *video_total)
                } else {
                    String::new()
                };
                let header = if video_title.is_empty() {
                    format!("{prefix}{}", choice.primary)
                } else {
                    format!("{prefix}{} · {}", truncate(video_title, 42), choice.primary)
                };
                let header_clipped = truncate(&header, area.width as usize);
                let hx = area.x + (area.width.saturating_sub(header_clipped.width() as u16)) / 2;
                write_str(
                    buf,
                    hx,
                    area.y,
                    area.right(),
                    &header_clipped,
                    theme.secondary_style(),
                );

                let row1 = area.y + 2;
                let row3 = area.y + 4;
                if row1 >= area.bottom() {
                    return;
                }

                let bar_total_w = 35u16.min(area.width);
                let bar_cells = bar_total_w.saturating_sub(5) as usize;
                let bar_x = area.x + (area.width.saturating_sub(bar_total_w)) / 2;
                let sp = spinner_char(self.spinner_tick);

                if let Some(status) = status_override {
                    render_shimmer_progress_bar(
                        Rect::new(bar_x, row1, bar_total_w, 1),
                        buf,
                        bar_total_w as usize,
                        shimmer_phase,
                        theme,
                    );
                    if row3 < area.bottom() {
                        render_spinner_line(area, buf, row3, sp, status, theme);
                    }
                } else if *processing {
                    render_shimmer_progress_bar(
                        Rect::new(bar_x, row1, bar_total_w, 1),
                        buf,
                        bar_total_w as usize,
                        shimmer_phase,
                        theme,
                    );
                    if row3 < area.bottom() {
                        render_spinner_line(area, buf, row3, sp, "processing…", theme);
                    }
                } else if let Some(p) = progress {
                    if p.total_bytes.is_some_and(|t| t > 0.0) {
                        render_progress_bar(
                            Rect::new(bar_x, row1, bar_total_w, 1),
                            buf,
                            self.displayed_progress,
                            bar_cells,
                            theme,
                        );
                        if row3 < area.bottom() {
                            let meta = download_meta(p, choice.kind);
                            let mx = area.x + (area.width.saturating_sub(meta.width() as u16)) / 2;
                            write_str(buf, mx, row3, area.right(), &meta, theme.secondary_style());
                        }
                    } else {
                        render_shimmer_progress_bar(
                            Rect::new(bar_x, row1, bar_total_w, 1),
                            buf,
                            bar_total_w as usize,
                            shimmer_phase,
                            theme,
                        );
                        if row3 < area.bottom() {
                            let meta = indeterminate_meta(p, choice.kind);
                            let mx = area.x + (area.width.saturating_sub(meta.width() as u16)) / 2;
                            write_str(buf, mx, row3, area.right(), &meta, theme.secondary_style());
                        }
                    }
                } else {
                    render_shimmer_progress_bar(
                        Rect::new(bar_x, row1, bar_total_w, 1),
                        buf,
                        bar_total_w as usize,
                        shimmer_phase,
                        theme,
                    );
                    if row3 < area.bottom() {
                        let status = if *refreshing {
                            "link expired — grabbing a fresh one…"
                        } else {
                            "starting download…"
                        };
                        render_spinner_line(area, buf, row3, sp, status, theme);
                    }
                }
            }
            Phase::Done { filepaths } => {
                let is_single = filepaths.len() == 1;
                let (lead, rest, sub) = if filepaths.len() > 1 {
                    let home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
                    let dir_str =
                        shorten_path(&self.out_dir.to_string_lossy(), home.as_deref(), 60);
                    (
                        format!("✓ saved {} files! ", filepaths.len()),
                        "find them in:",
                        dir_str,
                    )
                } else {
                    let home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
                    let path_str = filepaths
                        .first()
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    (
                        "✓ saved! ".to_string(),
                        "find your file in:",
                        shorten_path(&path_str, home.as_deref(), 60),
                    )
                };

                let lead_style = if done_pulsing {
                    Style::default()
                        .fg(theme.accent_bright)
                        .bg(theme.background)
                        .add_modifier(ratatui::style::Modifier::BOLD)
                } else {
                    theme.success_style()
                };
                let full_w = (lead.width() + rest.width()) as u16;
                let lx = area.x + (area.width.saturating_sub(full_w)) / 2;
                let next_x = write_str(buf, lx, area.y, area.right(), &lead, lead_style);
                write_str(
                    buf,
                    next_x,
                    area.y,
                    area.right(),
                    rest,
                    theme.primary_style(),
                );

                let y2 = area.y + 1;
                if y2 < area.bottom() {
                    let sub_clipped = truncate(&sub, area.width as usize);
                    let sx = area.x + (area.width.saturating_sub(sub_clipped.width() as u16)) / 2;
                    write_str(
                        buf,
                        sx,
                        y2,
                        area.right(),
                        &sub_clipped,
                        theme.secondary_style(),
                    );
                }

                // Quick actions row: [o] Open folder · ([p] Play) · [c] Copy path
                let actions_y = area.y + 3;
                if actions_y < area.bottom() {
                    render_done_actions(
                        Rect::new(area.x, actions_y, area.width, 1),
                        buf,
                        is_single,
                        self.hovered_action,
                        theme,
                        &mut self.hit_map,
                    );
                }

                // 3-row rounded button box with paddingX=3
                let btn_y = area.y + 5;
                if btn_y + 2 < area.bottom() {
                    let inner_w = DONE_LABEL.width() as u16 + 6;
                    let box_w = (inner_w + 2).min(area.width);
                    let bx = area.x + (area.width.saturating_sub(box_w)) / 2;
                    let btn_hovered = self.hovered_action == Some(ClickAction::Confirm);
                    let border_style = if btn_hovered {
                        theme.accent_style()
                    } else {
                        theme.secondary_style()
                    };
                    let label_style = if btn_hovered {
                        theme.bold_accent_style()
                    } else {
                        theme.bold_primary_style()
                    };

                    let top_border = format!("╭{}╮", "─".repeat(box_w.saturating_sub(2) as usize));
                    let bot_border = format!("╰{}╯", "─".repeat(box_w.saturating_sub(2) as usize));
                    write_str(buf, bx, btn_y, bx + box_w, &top_border, border_style);
                    write_str(buf, bx, btn_y + 1, bx + box_w, "│", border_style);
                    write_str(
                        buf,
                        bx + 4,
                        btn_y + 1,
                        bx + box_w - 1,
                        DONE_LABEL,
                        label_style,
                    );
                    write_str(
                        buf,
                        bx + box_w - 1,
                        btn_y + 1,
                        bx + box_w,
                        "│",
                        border_style,
                    );
                    write_str(buf, bx, btn_y + 2, bx + box_w, &bot_border, border_style);

                    self.hit_map
                        .push(Rect::new(bx, btn_y, box_w, 3), ClickAction::Confirm);
                }

                let toast_y = area.y + 8;
                if toast_y < area.bottom()
                    && let Some((ref tmsg, is_err, _)) = self.toast
                {
                    let clipped = truncate(tmsg, area.width as usize);
                    let tx = area.x + (area.width.saturating_sub(clipped.width() as u16)) / 2;
                    let st = if is_err {
                        theme.danger_style()
                    } else {
                        theme.success_style()
                    };
                    write_str(buf, tx, toast_y, area.right(), &clipped, st);
                }
            }
            Phase::Error { message } => {
                let err_w = area.width.saturating_sub(6).clamp(10, 72) as usize;
                let err_lines = wrap_text(&format!("✗ {message}"), err_w);
                let err_count = err_lines.len() as u16;
                for (i, line) in err_lines.into_iter().enumerate() {
                    let ly = area.y + i as u16;
                    if ly >= area.bottom() {
                        break;
                    }
                    let lx = area.x + (area.width.saturating_sub(line.width() as u16)) / 2;
                    write_str(buf, lx, ly, area.right(), &line, theme.danger_style());
                }
                let toast = self.toast.as_ref().map(|(m, e, _)| (m.as_str(), *e));
                if let Some((tip_lines, tone)) =
                    error_tip(message, self.cookies_browser, toast, err_w)
                {
                    let style = match tone {
                        TipTone::Secondary => theme.secondary_style(),
                        TipTone::Accent => theme.bold_accent_style(),
                        TipTone::Danger => theme.danger_style(),
                    };
                    let tip_y0 = area.y + err_count + 1;
                    for (i, line) in tip_lines.into_iter().enumerate() {
                        let ly = tip_y0 + i as u16;
                        if ly >= area.bottom() {
                            break;
                        }
                        let lx = area.x + (area.width.saturating_sub(line.width() as u16)) / 2;
                        write_str(buf, lx, ly, area.right(), &line, style);
                    }
                }
            }
        }
    }

    fn render_picking_options(
        &mut self,
        area: Rect,
        buf: &mut Buffer,
        highlight: usize,
        theme: Theme,
        flash_danger: bool,
    ) {
        if area.height == 0 {
            return;
        }
        if self.clip_editing {
            let prompt = "Clip ❯ ";
            let hint = "  ↵ save · esc cancel";
            let max_w = area.width as usize;
            let edit_w = max_w.min(48);
            let x0 = area.x + (area.width.saturating_sub(edit_w as u16)) / 2;
            let prompt_style = if flash_danger || self.clip_error.is_some() {
                theme.danger_style()
            } else {
                theme.bold_accent_style()
            };
            let nx = write_str(buf, x0, area.y, x0 + edit_w as u16, prompt, prompt_style);
            let input_w = (edit_w as u16)
                .saturating_sub(prompt.width() as u16 + hint.width() as u16)
                .max(8);
            let input_rect = Rect::new(nx, area.y, input_w, 1);
            self.clip_input
                .render(input_rect, buf, "01:20-02:45", theme);
            let hx = nx + input_w;
            if hx < x0 + edit_w as u16 {
                write_str(
                    buf,
                    hx,
                    area.y,
                    x0 + edit_w as u16,
                    hint,
                    theme.secondary_style(),
                );
            }
            if let Some(ref err) = self.clip_error
                && area.y + 1 < area.bottom()
            {
                let msg = truncate(&format!("✗ {err}"), area.width as usize);
                let ex = area.x + (area.width.saturating_sub(msg.width() as u16)) / 2;
                write_str(
                    buf,
                    ex,
                    area.y + 1,
                    area.right(),
                    &msg,
                    theme.danger_style(),
                );
            }
            return;
        }

        let is_video = self
            .choices
            .get(highlight)
            .is_some_and(|c| c.kind == ChoiceKind::Video);
        let subs_text = if is_video {
            self.subtitles.short_label().into_owned()
        } else {
            "n/a".to_string()
        };

        let mut pills: Vec<(String, String, bool, ClickAction)> = Vec::new();
        if let Some(browser) = self.cookies_browser {
            pills.push((
                "^b".to_string(),
                browser.login_label().to_string(),
                true,
                ClickAction::CycleCookies,
            ));
        }
        pills.push((
            "s".to_string(),
            format!("Subs:{subs_text}"),
            is_video && self.subtitles.ytdlp_langs().is_some(),
            ClickAction::CycleSubtitles,
        ));
        if self.pending_entries.is_empty() {
            let clip_text = self
                .clip_section
                .as_ref()
                .map(|r| r.display_label())
                .unwrap_or_else(|| "full".to_string());
            pills.push((
                "t".to_string(),
                format!("Clip:{clip_text}"),
                self.clip_section.is_some(),
                ClickAction::EditClipSection,
            ));
        }

        render_pill_row(
            area,
            buf,
            &pills,
            self.hovered_action,
            theme,
            &mut self.hit_map,
        );
    }

    fn info_title(&self) -> String {
        if !self.pending_entries.is_empty() {
            let pl_title = self
                .playlist_backup
                .as_ref()
                .map(|p| p.playlist.title.as_str())
                .unwrap_or("Playlist");
            format!("{pl_title} ({} selected)", self.pending_entries.len())
        } else {
            self.video_info
                .as_ref()
                .map(|i| i.title.clone())
                .unwrap_or_default()
        }
    }

    fn picking_meta_line(&self) -> String {
        let label = self
            .platform
            .as_ref()
            .map(|p| p.label.as_ref())
            .unwrap_or("Video");
        if !self.pending_entries.is_empty() {
            let uploader = self
                .playlist_backup
                .as_ref()
                .and_then(|p| p.playlist.uploader.as_deref());
            match uploader {
                Some(u) if !u.is_empty() => format!("▸ {label} · {u}"),
                _ => format!("▸ {label}"),
            }
        } else {
            let dur = self
                .video_info
                .as_ref()
                .and_then(|i| i.duration)
                .map(format_duration)
                .filter(|s| !s.is_empty());
            let uploader = self
                .video_info
                .as_ref()
                .and_then(|i| i.uploader.as_deref())
                .filter(|u| !u.is_empty());

            let mut out = format!("▸ {label}");
            if let Some(d) = dur {
                out.push_str(" · ");
                out.push_str(&d);
            }
            if let Some(u) = uploader {
                out.push_str(" · ");
                out.push_str(u);
            }
            out
        }
    }

    fn build_hints(&self) -> Vec<ShortcutItem<'static>> {
        let theme_label = self.theme_mode.footer_label();
        let mut items: Vec<ShortcutItem<'static>> = match &self.phase {
            Phase::Input { .. } => {
                let mut v = vec![ShortcutItem {
                    key: "↵",
                    label: "Pakuru",
                    action: Some(ClickAction::Confirm),
                }];
                if self.url_input.has_history() {
                    v.push(ShortcutItem {
                        key: "↑",
                        label: "History",
                        action: None,
                    });
                }
                if let Some(browser) = self.cookies_browser {
                    v.push(ShortcutItem {
                        key: "^b",
                        label: browser.login_label(),
                        action: Some(ClickAction::CycleCookies),
                    });
                }
                v.push(ShortcutItem {
                    key: "^c",
                    label: "Quit",
                    action: Some(ClickAction::Quit),
                });
                v
            }
            Phase::Probing { .. } | Phase::Downloading { .. } => vec![
                ShortcutItem {
                    key: "esc",
                    label: "Cancel",
                    action: Some(ClickAction::BackOrCancel),
                },
                ShortcutItem {
                    key: "^c",
                    label: "Quit",
                    action: Some(ClickAction::Quit),
                },
            ],
            Phase::PlaylistPicking(picker) => {
                let mut v = vec![
                    ShortcutItem {
                        key: "↑↓",
                        label: "Move",
                        action: None,
                    },
                    ShortcutItem {
                        key: "space",
                        label: "Toggle",
                        action: None,
                    },
                    ShortcutItem {
                        key: "a",
                        label: "All",
                        action: Some(ClickAction::PlaylistSelectAll),
                    },
                ];
                if picker.hybrid_single_available {
                    v.push(ShortcutItem {
                        key: "s",
                        label: "1 video",
                        action: Some(ClickAction::PlaylistSingleVideo),
                    });
                }
                v.push(ShortcutItem {
                    key: "↵",
                    label: "Pakuru",
                    action: Some(ClickAction::Confirm),
                });
                v.push(ShortcutItem {
                    key: "esc",
                    label: "Back",
                    action: Some(ClickAction::BackOrCancel),
                });
                v.push(ShortcutItem {
                    key: "^c",
                    label: "Quit",
                    action: Some(ClickAction::Quit),
                });
                v
            }
            Phase::Picking { .. } => vec![
                ShortcutItem {
                    key: "↑↓",
                    label: "Choose",
                    action: None,
                },
                ShortcutItem {
                    key: "↵",
                    label: "Pakuru",
                    action: Some(ClickAction::Confirm),
                },
                ShortcutItem {
                    key: "esc",
                    label: "Back",
                    action: Some(ClickAction::BackOrCancel),
                },
                ShortcutItem {
                    key: "^c",
                    label: "Quit",
                    action: Some(ClickAction::Quit),
                },
            ],
            Phase::Done { .. } => vec![ShortcutItem {
                key: "^c",
                label: "Quit",
                action: Some(ClickAction::Quit),
            }],
            Phase::Error { .. } => vec![
                ShortcutItem {
                    key: "↵",
                    label: "Try again",
                    action: Some(ClickAction::Confirm),
                },
                ShortcutItem {
                    key: "^b",
                    label: self
                        .cookies_browser
                        .map(CookieBrowser::login_label)
                        .unwrap_or("Browser login"),
                    action: Some(ClickAction::CycleCookies),
                },
                ShortcutItem {
                    key: "^c",
                    label: "Quit",
                    action: Some(ClickAction::Quit),
                },
            ],
        };

        items.push(ShortcutItem {
            key: "^t",
            label: theme_label,
            action: Some(ClickAction::CycleTheme),
        });
        items
    }
}

fn render_done_actions(
    area: Rect,
    buf: &mut Buffer,
    is_single: bool,
    hovered: Option<ClickAction>,
    theme: Theme,
    hit_map: &mut HitMap,
) {
    let mut pills = vec![(
        "o".to_string(),
        "Open folder".to_string(),
        false,
        ClickAction::OpenFolder,
    )];
    if is_single {
        pills.push((
            "p".to_string(),
            "Play".to_string(),
            false,
            ClickAction::PlayFile,
        ));
    }
    pills.push((
        "c".to_string(),
        if is_single {
            "Copy path".to_string()
        } else {
            "Copy paths".to_string()
        },
        false,
        ClickAction::CopyPath,
    ));
    render_pill_row(area, buf, &pills, hovered, theme, hit_map);
}

fn render_pill_row(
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
    let sep = "   ";
    let sep_w = sep.width();
    let total_w: usize = pills
        .iter()
        .map(|(k, l, _, _)| k.width() + 2 + 1 + l.width())
        .sum::<usize>()
        + sep_w * pills.len().saturating_sub(1);

    let mut x = area.x + (area.width.saturating_sub(total_w as u16)) / 2;
    let y = area.y;

    for (i, (key, label, active, action)) in pills.iter().enumerate() {
        if i > 0 {
            x = write_str(buf, x, y, area.right(), sep, theme.secondary_style());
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

fn render_choice_panel(
    area: Rect,
    buf: &mut Buffer,
    choices: &[DownloadChoice],
    highlight: usize,
    reveal_progress: f64,
    theme: Theme,
    hit_map: &mut HitMap,
) {
    ratatui::widgets::Widget::render(
        Panel {
            title: "Download",
            theme,
        },
        area,
        buf,
    );
    let inner = Panel::inner(area);
    let visible = inner.height as usize;
    if visible == 0 || inner.width < 6 {
        return;
    }

    let scroll = if highlight >= visible {
        highlight + 1 - visible
    } else {
        0
    };
    render_scrollbar(area, buf, scroll, visible, choices.len(), theme);

    let shown =
        ((reveal_progress.clamp(0.0, 1.0) * visible as f64).ceil() as usize).clamp(1, visible);
    for row_offset in 0..shown {
        let idx = scroll + row_offset;
        let Some(choice) = choices.get(idx) else {
            break;
        };
        let y = inner.y + row_offset as u16;
        if y >= inner.bottom() {
            break;
        }
        let selected = idx == highlight;
        let row_style = if selected {
            theme.hover_row_style()
        } else {
            theme.primary_style()
        };
        let row_bg = row_style.bg.unwrap_or(theme.background);

        if selected {
            for fx in inner.x..inner.right() {
                if let Some(cell) = buf.cell_mut((fx, y)) {
                    cell.set_symbol(" ");
                    cell.set_style(row_style);
                }
            }
        }

        let indicator = if selected { "❯ " } else { "  " };
        let prefix = match choice.kind {
            ChoiceKind::Audio => "♪ ",
            ChoiceKind::Video => "▶ ",
        };
        let left_text = format!("{prefix}{}", choice.primary);
        let right_text = &choice.meta;
        let right_w = if right_text.is_empty() {
            0
        } else {
            right_text.width() + 1
        };
        let left_budget = (inner.width as usize).saturating_sub(2 + right_w);
        let clipped_left = truncate(&left_text, left_budget);

        let ind_style = if selected {
            theme.bold_accent_style().bg(row_bg)
        } else {
            theme.secondary_style()
        };
        let x = write_str(buf, inner.x, y, inner.right(), indicator, ind_style);
        write_str(
            buf,
            x,
            y,
            inner.right().saturating_sub(right_w as u16),
            &clipped_left,
            row_style,
        );

        if !right_text.is_empty() && inner.width as usize > right_text.width() + 4 {
            let rx = inner.right().saturating_sub(right_text.width() as u16);
            let meta_style = if selected {
                theme.accent_style().bg(row_bg)
            } else {
                theme.secondary_style()
            };
            write_str(buf, rx, y, inner.right(), right_text, meta_style);
        }

        hit_map.push(
            Rect::new(inner.x, y, inner.width, 1),
            ClickAction::SelectChoice(idx),
        );
    }
}

fn render_spinner_line(
    area: Rect,
    buf: &mut Buffer,
    y: u16,
    spinner: char,
    msg: &str,
    theme: Theme,
) {
    let full = format!("{spinner} {msg}");
    let clipped = truncate(&full, area.width as usize);
    let x = area.x + (area.width.saturating_sub(clipped.width() as u16)) / 2;
    let mut sp_buf = [0u8; 4];
    let sp_str = spinner.encode_utf8(&mut sp_buf);
    let nx = write_str(buf, x, y, area.right(), sp_str, theme.bold_accent_style());
    let rest = clipped.strip_prefix(spinner).unwrap_or("");
    write_str(buf, nx, y, area.right(), rest, theme.secondary_style());
}

fn count_shortcut_rows(
    avail_width: u16,
    items: &[ShortcutItem<'_>],
    leading_msg: Option<&str>,
) -> u16 {
    if avail_width == 0 {
        return 1;
    }
    let sep_w = 5usize; // "  ·  "
    let max_w = avail_width as usize;
    let mut rows = 0u16;
    let mut current_w = 0usize;
    let mut first_in_row = true;

    let mut push_w = |w: usize| {
        if first_in_row {
            rows += 1;
            current_w = w;
            first_in_row = false;
        } else if current_w + sep_w + w > max_w {
            rows += 1;
            current_w = w;
        } else {
            current_w += sep_w + w;
        }
    };

    if let Some(msg) = leading_msg {
        push_w(2 + msg.width());
    }
    for item in items {
        push_w(item.key.width() + 1 + item.label.width());
    }
    rows.max(1)
}

fn part_label(p: &DownloadProgress, kind: ChoiceKind) -> String {
    if p.total_parts == 2 && kind == ChoiceKind::Video {
        if p.part == 0 {
            "Video [1/2]  ".to_string()
        } else {
            "Audio [2/2]  ".to_string()
        }
    } else if p.total_parts > 1 {
        format!("part {}/{}  ", p.part + 1, p.total_parts)
    } else {
        String::new()
    }
}

fn download_meta(p: &DownloadProgress, kind: ChoiceKind) -> String {
    let speed = p.speed.map(format_speed).unwrap_or_default();
    let eta = p
        .eta
        .map(format_eta)
        .filter(|s| !s.is_empty())
        .map(|e| format!("{e} left"))
        .unwrap_or_default();
    format!("{}{speed:>10}  {eta:<12}", part_label(p, kind))
}

fn indeterminate_meta(p: &DownloadProgress, kind: ChoiceKind) -> String {
    let bytes = format_bytes(p.downloaded_bytes);
    let speed = p.speed.map(format_speed).unwrap_or_default();
    format!("{}{bytes:>8}  {speed:<10}", part_label(p, kind))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TipTone {
    Secondary,
    Accent,
    Danger,
}

fn error_tip(
    message: &str,
    cookies_browser: Option<CookieBrowser>,
    toast: Option<(&str, bool)>,
    max_w: usize,
) -> Option<(Vec<String>, TipTone)> {
    if let Some((tmsg, is_err)) = toast {
        let tone = if is_err {
            TipTone::Danger
        } else {
            TipTone::Accent
        };
        return Some((wrap_text(tmsg, max_w), tone));
    }
    if let Some(browser) = cookies_browser {
        let tip = format!(
            "Using {} login — press ^b to switch browser or turn off",
            browser.display_label()
        );
        return Some((wrap_text(&tip, max_w), TipTone::Secondary));
    }
    is_auth_related_error(message).then(|| {
        let tip = "Need sign-in? Press ^b for browser login (private / 18+ / bot-checked links)";
        (wrap_text(tip, max_w), TipTone::Secondary)
    })
}

fn is_auth_related_error(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    [
        "sign in",
        "signed in",
        "signin",
        "login",
        "logged in",
        "cookie",
        "not a bot",
        "age",
        "18+",
        "private",
        "member",
        "subscriber",
        "confirm you",
        "verify",
        "restricted",
        "unavailable",
        "forbidden",
        "authentication",
        "401",
        "403",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}
