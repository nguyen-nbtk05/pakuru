use std::time::Instant;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::widgets::{Sparkline, Widget};
use unicode_width::UnicodeWidthStr;

use super::{AppState, Phase};
use crate::core::format::{
    format_bytes, format_count, format_duration, format_eta, format_speed, format_upload_date,
    shorten_path, truncate, wrap_text,
};
use crate::core::options::{
    ContainerMode, CookieBrowser, ErrorKind, SponsorBlockMode, classify_ytdlp_error,
};
use crate::core::platforms::{detect_platform, is_probably_url};
use crate::core::theme::Theme;
use crate::engine::shrink::is_shrinkable_video;
use crate::engine::ytdlp::{ChoiceKind, DownloadChoice, DownloadProgress};
use crate::tui::hit_map::{ClickAction, HitMap};
use crate::tui::widgets::chrome::{
    BreadcrumbStep, ChromeOpts, render_backdrop, render_outer_chrome, render_phase_breadcrumb,
};
use crate::tui::widgets::folder_picker::{FolderInputMode, FolderPickerRenderOpts};
use crate::tui::widgets::framed_input::{
    InputFrameOpts, frame_button_width, render_framed_input, render_static_input_text,
};
use crate::tui::widgets::logo::{LogoWidget, logo_dimensions};
use crate::tui::widgets::panel::{Panel, render_scrollbar, write_str};
use crate::tui::widgets::progress_bar::{
    render_progress_bar, render_shimmer_progress_bar, spinner_char,
};
use crate::tui::widgets::shortcuts::{
    ShortcutItem, count_pill_rows, render_pill_row, render_shortcuts,
};
use crate::tui::widgets::thumbnail::{ThumbnailState, render_thumbnail, render_thumbnail_loading};

const PAKURU_BUTTON: &str = "Pakuru";
const DONE_LABEL: &str = "↵ Pakuru another";
const TAGLINE: &str = "Grab any video or audio · No ads · No bloat";
const SUBTITLE: &str = "Supports YouTube · X · Instagram · TikTok · and 1,800+ sites";
const PLACEHOLDER: &str = "https://youtube.com/watch?v=…";

#[derive(Debug, Clone, Copy)]
struct PickingMetrics {
    two_col: bool,
    panel_w: u16,
    left_w: u16,
    thumb_box_h: u16,
    panel_h: u16,
    save_h: u16,
    save_gap: u16,
    left_h: u16,
    main_h: u16,
    opts_h: u16,
}

fn responsive_widths(columns: u16) -> (u16, u16) {
    let max_box = (64 + columns.saturating_sub(96) / 3).min(86);
    let max_content = (86 + (columns.saturating_sub(96) * 2) / 3).min(132);
    let box_width = columns.saturating_sub(6).clamp(14, max_box);
    let content_width = columns.saturating_sub(4).clamp(10, max_content);
    (box_width, content_width)
}

fn downloading_bar_width(columns: u16, avail_width: u16) -> u16 {
    let target = (50 + columns.saturating_sub(96) / 2).min(80);
    target
        .min(avail_width.saturating_sub(4))
        .max(16.min(avail_width))
}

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

        let hints = self.build_hints();
        let leading_msg = match &self.phase {
            Phase::Probing { status } => Some(status.as_str()),
            _ => None,
        };
        let hint_rows = if hints.is_empty() {
            0
        } else {
            count_shortcut_rows(area.width.saturating_sub(4).max(1), &hints, leading_msg).min(2)
        };

        let home_dir = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
        let out_dir_str = self.out_dir.to_string_lossy().into_owned();
        let chrome = render_outer_chrome(
            area,
            buf,
            ChromeOpts {
                out_dir_display: &out_dir_str,
                home_dir: home_dir.as_deref(),
                update_available: self.available_update.as_deref(),
                bottom_rows: hint_rows,
                hovered: self.hovered_action,
                theme,
            },
            &mut self.hit_map,
        );

        // Pinned bottom shortcut bar
        if !hints.is_empty() && chrome.bottom_bar.height > 0 {
            let leading_status = match &self.phase {
                Phase::Probing { status } => Some((self.spinner_tick, status.as_str())),
                _ => None,
            };
            render_shortcuts(
                chrome.bottom_bar,
                buf,
                &hints,
                leading_status,
                self.hovered_action,
                theme,
                &mut self.hit_map,
            );
        }

        let ws = chrome.workspace;
        if ws.width < 8 || ws.height < 4 {
            return;
        }

        let columns = ws.width;
        let (box_width, content_width) = responsive_widths(columns);

        let compact_header = matches!(
            self.phase,
            Phase::PlaylistPicking(_) | Phase::Picking { .. } | Phase::Downloading { .. }
        );
        let history_modal_compact =
            matches!(self.phase, Phase::Input { .. }) && self.history_picker.is_some();
        let (logo_w, logo_rows) = logo_dimensions(columns);
        let header_height = if compact_header {
            if ws.height >= 10 { 2 } else { 0 }
        } else if history_modal_compact {
            0
        } else {
            logo_rows + 4 // logo + gap + tagline + subtitle + gap
        };

        let body_height = self.compute_body_height(ws, box_width, content_width, header_height);
        let total_height = header_height.saturating_add(body_height);
        let start_y = ws.y + ws.height.saturating_sub(total_height) / 2;

        // Subtle peripheral pixel-dither corners & dot-grid strictly outside main content.
        let safe_w = match &self.phase {
            Phase::Downloading { .. } => (downloading_bar_width(columns, columns) + 2).min(columns),
            Phase::PlaylistPicking(_) | Phase::Picking { .. } => content_width.min(columns),
            _ => {
                let button_w = frame_button_width(PAKURU_BUTTON);
                logo_w
                    .max(box_width + button_w)
                    .max(TAGLINE.width() as u16 + 4)
                    .min(columns)
            }
        };
        let safe_x = ws.x + ws.width.saturating_sub(safe_w) / 2;
        let content_safe_rect = Rect::new(safe_x, start_y, safe_w, total_height.min(ws.height));
        render_backdrop(ws, content_safe_rect, buf, theme);

        let mut y = start_y;

        // 1. Header (Hero logo on Home/Probing/Done/Error, compact breadcrumb otherwise)
        let show_hero = !compact_header && !history_modal_compact;
        if compact_header {
            if header_height > 0 && y < ws.bottom() {
                let step = match &self.phase {
                    Phase::PlaylistPicking(_) => BreadcrumbStep::Playlist,
                    Phase::Picking { .. } => BreadcrumbStep::Picking,
                    Phase::Downloading { .. } => BreadcrumbStep::Downloading,
                    _ => BreadcrumbStep::Picking,
                };
                let has_playlist = matches!(self.phase, Phase::PlaylistPicking(_))
                    || !self.pending_entries.is_empty()
                    || self.playlist_backup.is_some();
                render_phase_breadcrumb(
                    Rect::new(ws.x, y, ws.width, 1),
                    buf,
                    step,
                    has_playlist,
                    theme,
                    &mut self.hit_map,
                );
                y = y.saturating_add(header_height);
            }
        } else if show_hero {
            // Hero Logo
            let logo_x = ws.x + (columns.saturating_sub(logo_w)) / 2;
            let logo_rect = Rect::new(
                logo_x,
                y,
                logo_w,
                logo_rows.min(ws.bottom().saturating_sub(y)),
            );
            LogoWidget {
                animator: &self.logo,
                now,
                theme,
            }
            .render(logo_rect, buf);
            self.hit_map.push(
                Rect::new(
                    logo_x.saturating_sub(1).max(ws.x),
                    y,
                    (logo_w + 2).min(columns),
                    logo_rect.height,
                ),
                ClickAction::GoHome,
            );
            y = y.saturating_add(logo_rows + 1);

            // Tagline + subtitle
            if y < ws.bottom() {
                if columns as usize >= TAGLINE.width() + 4 {
                    let full_w = TAGLINE.width() as u16 + 4;
                    let x0 = ws.x + (columns.saturating_sub(full_w)) / 2;
                    let x1 = write_str(buf, x0, y, ws.right(), "✦ ", theme.accent_style());
                    let x2 = write_str(buf, x1, y, ws.right(), TAGLINE, theme.primary_style());
                    write_str(buf, x2, y, ws.right(), " ✦", theme.accent_style());
                } else {
                    let line = truncate(TAGLINE, columns as usize);
                    let x = ws.x + (columns.saturating_sub(line.width() as u16)) / 2;
                    write_str(buf, x, y, ws.right(), &line, theme.primary_style());
                }
                y += 1;
            }
            if y < ws.bottom() {
                let line = truncate(SUBTITLE, columns as usize);
                let x = ws.x + (columns.saturating_sub(line.width() as u16)) / 2;
                write_str(buf, x, y, ws.right(), &line, theme.secondary_style());
                y += 2; // subtitle + 1 gap row
            }
        }

        // 2. Body
        let body_area = Rect::new(
            ws.x,
            y,
            columns,
            body_height.min(ws.bottom().saturating_sub(y)),
        );
        self.render_body(body_area, buf, box_width, content_width, theme, now);
    }

    fn has_thumbnail_slot(&self) -> bool {
        self.pending_entries.is_empty()
            && self.pending_queue.is_empty()
            && matches!(
                self.thumbnail,
                ThumbnailState::Loading | ThumbnailState::Ready(_)
            )
    }

    fn compute_picking_metrics(
        &self,
        avail_width: u16,
        max_body_h: u16,
        content_width: u16,
        highlight: usize,
    ) -> PickingMetrics {
        let cw = content_width.min(avail_width);
        let pills = self.build_picking_pills(highlight);
        let pill_rows = count_pill_rows(cw, &pills).clamp(1, 2);
        let opts_h = if self.clip_editing {
            2 + u16::from(self.clip_error.is_some())
        } else {
            pill_rows + 1
        };
        let avail_main_h = max_body_h.saturating_sub(opts_h).max(4);
        let has_thumb = self.has_thumbnail_slot();
        let title = self.info_title();
        let extra_meta_lines = u16::from(self.picking_extra_meta_line().is_some());
        let save_h = 3;
        let save_gap = u16::from(avail_main_h > 4 + save_h);
        let save_block_h = save_h + save_gap;
        let max_panel_h = avail_main_h.saturating_sub(save_block_h).max(4);

        if cw >= 58 {
            let panel_w = ((cw * 52) / 100).clamp(36, 62).min(cw.saturating_sub(20));
            let left_w = cw.saturating_sub(panel_w + 3).max(12);
            let title_lines = wrap_text(&title, left_w as usize).len().clamp(1, 3) as u16;
            let text_h = title_lines + 1 + extra_meta_lines;
            let max_thumb_space = avail_main_h.saturating_sub(text_h + 1);
            let thumb_box_h = if has_thumb && left_w >= 18 && max_thumb_space >= 6 {
                let inner_w = left_w.saturating_sub(4);
                let ideal_rows = ((inner_w as f64) * 9.0 / 32.0).round() as u16;
                ideal_rows
                    .saturating_add(2)
                    .clamp(6, 18)
                    .min(max_thumb_space)
            } else {
                0
            };
            let panel_h = (self.choices.len() as u16 + 2).min(max_panel_h).max(4);
            let right_h = (panel_h + save_block_h).min(avail_main_h);
            let left_h = if thumb_box_h > 0 {
                thumb_box_h + 1 + text_h
            } else {
                let card_inner_w = left_w.saturating_sub(6).max(8) as usize;
                let card_title_lines = wrap_text(&title, card_inner_w).len().clamp(1, 3) as u16;
                let card_inner_h = card_title_lines + 2 + extra_meta_lines;
                (card_inner_h + 2).max(right_h).min(avail_main_h).max(5)
            };
            let main_h = left_h.max(right_h);
            PickingMetrics {
                two_col: true,
                panel_w,
                left_w,
                thumb_box_h,
                panel_h,
                save_h,
                save_gap,
                left_h,
                main_h,
                opts_h,
            }
        } else {
            let title_lines = wrap_text(&title, cw as usize).len().clamp(1, 2) as u16;
            let panel_h = (self.choices.len() as u16 + 2)
                .min(max_panel_h.saturating_sub(title_lines + 2).max(4))
                .max(4);
            let thumb_space = avail_main_h.saturating_sub(title_lines + 2 + panel_h + save_block_h);
            let thumb_box_h = if has_thumb && cw >= 22 && thumb_space >= 6 {
                thumb_space.min(10)
            } else {
                0
            };
            let thumb_block = if thumb_box_h > 0 { thumb_box_h + 1 } else { 0 };
            let main_h = thumb_block + title_lines + 2 + panel_h + save_block_h;
            PickingMetrics {
                two_col: false,
                panel_w: cw,
                left_w: cw,
                thumb_box_h,
                panel_h,
                save_h,
                save_gap,
                left_h: thumb_block + title_lines + 2,
                main_h,
                opts_h,
            }
        }
    }

    fn compute_body_height(
        &self,
        ws: Rect,
        _box_width: u16,
        content_width: u16,
        header_height: u16,
    ) -> u16 {
        match &self.phase {
            Phase::Input { warning } => {
                if self.history_picker.is_some() {
                    return ws.height.saturating_sub(2).clamp(6, 18);
                }
                let has_sub = warning.is_some()
                    || self.toast.is_some()
                    || self.watch_clipboard
                    || !self.url_queue.is_empty()
                    || self.available_update.is_some()
                    || (self.clipboard_url.is_some() && self.url_input.is_empty())
                    || (self.clipboard_url.as_deref() == Some(self.url_input.value().as_str())
                        && self.clipboard_url.is_some());
                if has_sub { 4 } else { 3 }
            }
            Phase::Probing { .. } => 3,
            Phase::PlaylistPicking(picker) => {
                let max_panel = ws.height.saturating_sub(header_height + 4).clamp(4, 32);
                let panel_h = (picker.playlist.entries.len() as u16 + 2)
                    .min(max_panel)
                    .max(4);
                let warn_h = u16::from(picker.warning.is_some());
                2 + panel_h + warn_h
            }
            Phase::Picking { highlight } => {
                if let Some(ref cp) = self.chapter_picker {
                    return (cp.chapters.len() as u16 + 2)
                        .min(ws.height.saturating_sub(header_height + 2).max(5))
                        .max(5);
                }
                if let Some(ref fp) = self.folder_picker {
                    let cw = content_width.min(ws.width);
                    let preset_rows = if cw >= 66 { 1 } else { 2 };
                    let act_rows = if fp.input_mode != FolderInputMode::Browse {
                        2 + u16::from(fp.error.is_some())
                    } else {
                        let base = if cw >= 76 { 1 } else { 2 };
                        base + 1 + u16::from(fp.error.is_some() || fp.waiting_native)
                    };
                    let overhead = preset_rows + 1 + act_rows;
                    let max_panel = ws
                        .height
                        .saturating_sub(header_height + overhead)
                        .clamp(5, 24);
                    let panel_h = (fp.rows.len() as u16 + 2).clamp(5, max_panel);
                    return overhead + panel_h;
                }
                let m = self.compute_picking_metrics(
                    ws.width,
                    ws.height.saturating_sub(header_height),
                    content_width,
                    *highlight,
                );
                m.main_h + m.opts_h
            }
            Phase::Downloading { .. } => {
                if ws.height >= header_height + 16 && ws.width >= 34 {
                    13
                } else if ws.height >= header_height + 11 && ws.width >= 34 {
                    11
                } else {
                    5
                }
            }
            Phase::Done { .. } => {
                if self.toast.is_some() {
                    9
                } else {
                    8
                }
            }
            Phase::Error { message } => {
                let err_w = ws.width.saturating_sub(6).clamp(10, 72) as usize;
                let err_lines = wrap_text(&format!("✗ {message}"), err_w).len().max(1) as u16;
                let toast = self.toast.as_ref().map(|(m, e, _)| (m.as_str(), *e));
                let tip_h = error_tip(message, self.cookies_browser, toast, err_w)
                    .map(|(lines, _)| 1 + lines.len() as u16)
                    .unwrap_or(0);
                let has_pills = !error_recovery_pills(message, self.cookies_browser).is_empty();
                err_lines + tip_h + if has_pills { 2 } else { 0 }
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

        if matches!(self.phase, Phase::Input { .. })
            && let Some(mut hp) = self.history_picker.take()
        {
            let mw = content_width.min(area.width).min(86);
            let mx = area.x + (area.width.saturating_sub(mw)) / 2;
            hp.render(
                Rect::new(mx, area.y, mw, area.height),
                buf,
                self.hovered_action,
                theme,
                &mut self.hit_map,
            );
            self.history_picker = Some(hp);
            return;
        }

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
                let default_title = if self.url_queue.is_empty() {
                    "Paste a link".to_string()
                } else {
                    format!("Paste next link ({} queued)", self.url_queue.len())
                };
                let title_str = live_title.as_deref().unwrap_or(&default_title);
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
                    } else if !self.url_queue.is_empty() {
                        let preview = self
                            .url_queue
                            .iter()
                            .take(3)
                            .map(|u| detect_platform(u).label.into_owned())
                            .collect::<Vec<_>>()
                            .join(", ");
                        let suffix = if self.url_queue.len() > 3 {
                            ", …"
                        } else {
                            ""
                        };
                        (
                            Some(format!(
                                "Queue ({}): {preview}{suffix} · alt+↵ add · ↵ start",
                                self.url_queue.len()
                            )),
                            theme.accent_style(),
                        )
                    } else if self.watch_clipboard {
                        (
                            Some("◉ Watching clipboard — copy links to queue".to_string()),
                            theme.accent_style(),
                        )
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
                    } else if let Some(ref ver) = self.available_update {
                        (
                            Some(format!(
                                "↑ {ver} available — run `pakuru --update` to upgrade"
                            )),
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
                if let Some(mut cp) = self.chapter_picker.take() {
                    let mw = cw.min(82);
                    let mx = area.x + (area.width.saturating_sub(mw)) / 2;
                    cp.render(
                        Rect::new(mx, area.y, mw, area.height),
                        buf,
                        self.hovered_action,
                        theme,
                        &mut self.hit_map,
                    );
                    self.chapter_picker = Some(cp);
                    return;
                }
                if let Some(mut fp) = self.folder_picker.take() {
                    let render_opts = FolderPickerRenderOpts {
                        theme,
                        hovered: self.hovered_action,
                        spinner_tick: self.spinner_tick,
                        flash_danger,
                    };
                    fp.render(
                        Rect::new(cx, area.y, cw, area.height),
                        buf,
                        render_opts,
                        &mut self.hit_map,
                    );
                    self.folder_picker = Some(fp);
                    return;
                }
                let title = self.info_title();
                let meta = self.picking_meta_line();
                let extra_meta = self.picking_extra_meta_line();
                let metrics =
                    self.compute_picking_metrics(area.width, area.height, content_width, hl);
                let avail_main_h = area.height.saturating_sub(metrics.opts_h).max(4);
                let panel_h = metrics.panel_h.min(avail_main_h);

                let main_bottom = if metrics.two_col {
                    let panel_w = metrics.panel_w;
                    let left_w = metrics.left_w;

                    let left_bottom = if metrics.thumb_box_h > 0 {
                        let thumb_h = metrics.thumb_box_h.min(avail_main_h);
                        let thumb_rect = Rect::new(cx, area.y, left_w, thumb_h);
                        render_preview_panel(
                            thumb_rect,
                            buf,
                            &mut self.thumbnail,
                            self.spinner_tick,
                            shimmer_phase,
                            theme,
                        );
                        let mut ly = area.y + thumb_h + 1;
                        let wrapped = wrap_text(&title, left_w as usize);
                        for line in wrapped.into_iter().take(3) {
                            if ly >= area.y + avail_main_h {
                                break;
                            }
                            write_str(buf, cx, ly, cx + left_w, &line, theme.bold_primary_style());
                            ly += 1;
                        }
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
                        if let Some(ref extra) = extra_meta
                            && ly < area.y + avail_main_h
                        {
                            let extra_clipped = truncate(extra, left_w as usize);
                            write_str(
                                buf,
                                cx,
                                ly,
                                cx + left_w,
                                &extra_clipped,
                                theme.secondary_style(),
                            );
                            ly += 1;
                        }
                        ly
                    } else {
                        let right_h =
                            (panel_h + metrics.save_gap + metrics.save_h).min(avail_main_h);
                        let card_h = metrics.left_h.max(right_h).min(avail_main_h).max(5);
                        let card_rect = Rect::new(cx, area.y, left_w, card_h);
                        let card_title = if !self.pending_queue.is_empty() {
                            "Batch"
                        } else if !self.pending_entries.is_empty() {
                            "Playlist"
                        } else {
                            "Video"
                        };
                        Panel {
                            title: card_title,
                            theme,
                        }
                        .render(card_rect, buf);
                        let inner = Panel::inner(card_rect);
                        let title_lines: Vec<String> = wrap_text(&title, inner.width as usize)
                            .into_iter()
                            .take(3)
                            .collect();
                        let extra_h = u16::from(extra_meta.is_some());
                        let gap_h =
                            u16::from((title_lines.len() as u16 + 2 + extra_h) <= inner.height);
                        let content_h = title_lines.len() as u16 + gap_h + 1 + extra_h;
                        let mut ly = inner.y + inner.height.saturating_sub(content_h) / 2;
                        for line in title_lines {
                            if ly >= inner.bottom() {
                                break;
                            }
                            write_str(
                                buf,
                                inner.x,
                                ly,
                                inner.right(),
                                &line,
                                theme.bold_primary_style(),
                            );
                            ly += 1;
                        }
                        ly = ly.saturating_add(gap_h);
                        if ly < inner.bottom() {
                            let meta_clipped = truncate(&meta, inner.width as usize);
                            write_str(
                                buf,
                                inner.x,
                                ly,
                                inner.right(),
                                &meta_clipped,
                                theme.secondary_style(),
                            );
                            ly += 1;
                        }
                        if let Some(ref extra) = extra_meta
                            && ly < inner.bottom()
                        {
                            let extra_clipped = truncate(extra, inner.width as usize);
                            write_str(
                                buf,
                                inner.x,
                                ly,
                                inner.right(),
                                &extra_clipped,
                                theme.secondary_style(),
                            );
                        }
                        area.y + card_h
                    };

                    let panel_rect = Rect::new(cx + cw - panel_w, area.y, panel_w, panel_h);
                    render_choice_panel(
                        panel_rect,
                        buf,
                        &self.choices,
                        hl,
                        self.container,
                        reveal,
                        theme,
                        &mut self.hit_map,
                    );
                    let save_y = area.y + panel_h + metrics.save_gap;
                    let save_bottom = if save_y + 3 <= area.y + avail_main_h {
                        let save_h = metrics
                            .save_h
                            .min((area.y + avail_main_h).saturating_sub(save_y));
                        let save_rect = Rect::new(cx + cw - panel_w, save_y, panel_w, save_h);
                        self.render_save_to_panel(save_rect, buf, theme, flash_danger);
                        save_y + save_h
                    } else {
                        area.y + panel_h
                    };
                    left_bottom.max(save_bottom)
                } else {
                    let mut ly = area.y;
                    if metrics.thumb_box_h > 0 && ly + metrics.thumb_box_h < area.y + avail_main_h {
                        let thumb_w = cw.min(34);
                        let tx = cx + (cw.saturating_sub(thumb_w)) / 2;
                        render_preview_panel(
                            Rect::new(tx, ly, thumb_w, metrics.thumb_box_h),
                            buf,
                            &mut self.thumbnail,
                            self.spinner_tick,
                            shimmer_phase,
                            theme,
                        );
                        ly += metrics.thumb_box_h + 1;
                    }
                    for line in wrap_text(&title, cw as usize).into_iter().take(2) {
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
                            self.container,
                            reveal,
                            theme,
                            &mut self.hit_map,
                        );
                        ly += avail_h;
                        let save_y = ly + metrics.save_gap;
                        if save_y + 3 <= area.y + avail_main_h {
                            let save_h = metrics
                                .save_h
                                .min((area.y + avail_main_h).saturating_sub(save_y));
                            self.render_save_to_panel(
                                Rect::new(cx, save_y, cw, save_h),
                                buf,
                                theme,
                                flash_danger,
                            );
                            save_y + save_h
                        } else {
                            ly
                        }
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
                    format!("{prefix}{} · {}", truncate(video_title, 48), choice.primary)
                };
                let header_clipped = truncate(&header, area.width as usize);
                let hx = area.x + (area.width.saturating_sub(header_clipped.width() as u16)) / 2;
                write_str(
                    buf,
                    hx,
                    area.y,
                    area.right(),
                    &header_clipped,
                    theme.bold_primary_style(),
                );

                let row1 = area.y + 2;
                let row3 = area.y + 4;
                if row1 >= area.bottom() {
                    return;
                }

                let bar_total_w = downloading_bar_width(area.width, area.width);
                let bar_cells = bar_total_w.saturating_sub(5) as usize;
                let bar_x = area.x + (area.width.saturating_sub(bar_total_w)) / 2;
                let sp = spinner_char(self.spinner_tick);
                let current_speed = progress.as_ref().and_then(|p| p.speed);
                let is_processing = *processing;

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
                } else if is_processing {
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

                // Live network speed sparkline panel beneath the progress section.
                let spark_y = area.y + 6;
                let spark_h = if area.height >= 13 { 7 } else { 5 };
                if spark_y + spark_h <= area.bottom() && bar_total_w >= 26 {
                    render_speed_sparkline_panel(
                        Rect::new(bar_x, spark_y, bar_total_w, spark_h),
                        buf,
                        &self.speed_samples,
                        current_speed,
                        self.peak_speed,
                        is_processing,
                        theme,
                    );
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

                // Quick actions row: [o] Open folder · ([p] Play) · [c] Copy · (shrink / retry)
                let actions_y = area.y + 3;
                if actions_y < area.bottom() {
                    let shrink_path = (is_single && is_shrinkable_video(&filepaths[0]))
                        .then_some(filepaths[0].as_path());
                    render_done_actions(
                        Rect::new(area.x, actions_y, area.width, 1),
                        buf,
                        is_single,
                        shrink_path,
                        self.failed_items.len(),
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
                if toast_y < area.bottom() {
                    if let Some((ref tmsg, is_err, _)) = self.toast {
                        let clipped = truncate(tmsg, area.width as usize);
                        let tx = area.x + (area.width.saturating_sub(clipped.width() as u16)) / 2;
                        let st = if is_err {
                            theme.danger_style()
                        } else {
                            theme.success_style()
                        };
                        write_str(buf, tx, toast_y, area.right(), &clipped, st);
                    } else if !self.failed_items.is_empty() {
                        let msg = format!(
                            "✗ {} item(s) failed — press r to retry",
                            self.failed_items.len()
                        );
                        let clipped = truncate(&msg, area.width as usize);
                        let tx = area.x + (area.width.saturating_sub(clipped.width() as u16)) / 2;
                        write_str(
                            buf,
                            tx,
                            toast_y,
                            area.right(),
                            &clipped,
                            theme.danger_style(),
                        );
                    }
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
                let mut next_y = area.y + err_count + 1;
                if let Some((tip_lines, tone)) =
                    error_tip(message, self.cookies_browser, toast, err_w)
                {
                    let style = match tone {
                        TipTone::Secondary => theme.secondary_style(),
                        TipTone::Accent => theme.bold_accent_style(),
                        TipTone::Danger => theme.danger_style(),
                    };
                    for (i, line) in tip_lines.into_iter().enumerate() {
                        let ly = next_y + i as u16;
                        if ly >= area.bottom() {
                            break;
                        }
                        let lx = area.x + (area.width.saturating_sub(line.width() as u16)) / 2;
                        write_str(buf, lx, ly, area.right(), &line, style);
                    }
                    next_y += 1;
                }
                let recovery_pills = error_recovery_pills(message, self.cookies_browser);
                if !recovery_pills.is_empty() && next_y + 1 < area.bottom() {
                    render_pill_row(
                        Rect::new(area.x, next_y + 1, area.width, 1),
                        buf,
                        &recovery_pills,
                        self.hovered_action,
                        theme,
                        &mut self.hit_map,
                    );
                }
            }
        }
    }

    fn build_picking_pills(&self, highlight: usize) -> Vec<(String, String, bool, ClickAction)> {
        let is_video = self
            .choices
            .get(highlight)
            .is_some_and(|c| c.kind == ChoiceKind::Video);
        let subs_text = if is_video {
            self.subtitles.short_label().into_owned()
        } else {
            "n/a".to_string()
        };
        let is_batch = !self.pending_entries.is_empty() || !self.pending_queue.is_empty();

        let mut pills: Vec<(String, String, bool, ClickAction)> = Vec::new();
        pills.push((
            "f".to_string(),
            self.preset.pill_label().to_string(),
            self.preset != crate::core::options::PresetMode::Custom,
            ClickAction::CyclePreset,
        ));
        if let Some(browser) = self.cookies_browser {
            pills.push((
                "^b".to_string(),
                browser.login_label().to_string(),
                true,
                ClickAction::CycleCookies,
            ));
        }
        if is_video {
            pills.push((
                "c".to_string(),
                self.container.display_label().to_string(),
                self.container != ContainerMode::Mp4,
                ClickAction::CycleContainer,
            ));
        }
        pills.push((
            "s".to_string(),
            format!("Subs:{subs_text}"),
            is_video && self.subtitles.ytdlp_langs().is_some(),
            ClickAction::CycleSubtitles,
        ));
        if !is_batch {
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
            if self.chapters.len() >= 2 {
                let ch_label = if self.split_selected_chapters {
                    format!(
                        "Chapters ({}/{})",
                        self.selected_chapter_count(),
                        self.chapters.len()
                    )
                } else {
                    format!("Chapters ({})", self.chapters.len())
                };
                pills.push((
                    "h".to_string(),
                    ch_label,
                    self.split_selected_chapters,
                    ClickAction::OpenChapterPicker,
                ));
            }
        }
        pills.push((
            "b".to_string(),
            self.sponsorblock.pill_label().into_owned(),
            self.sponsorblock != SponsorBlockMode::Off,
            ClickAction::CycleSponsorBlock,
        ));
        pills.push((
            "m".to_string(),
            if self.embed_tags {
                "Tags:on".to_string()
            } else {
                "Tags:off".to_string()
            },
            self.embed_tags,
            ClickAction::ToggleEmbedTags,
        ));
        if is_batch {
            pills.push((
                "p".to_string(),
                if self.playlist_subfolder {
                    "Folder:sub".to_string()
                } else {
                    "Folder:flat".to_string()
                },
                self.playlist_subfolder,
                ClickAction::TogglePlaylistSubfolder,
            ));
        }
        pills.push((
            "n".to_string(),
            self.filename_template.pill_label().into_owned(),
            !matches!(
                self.filename_template,
                crate::core::options::FilenameTemplate::Title
            ),
            ClickAction::CycleFilenameTemplate,
        ));
        pills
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

        let pills = self.build_picking_pills(highlight);
        render_pill_row(
            area,
            buf,
            &pills,
            self.hovered_action,
            theme,
            &mut self.hit_map,
        );
    }

    fn render_save_to_panel(&mut self, area: Rect, buf: &mut Buffer, theme: Theme, _flash: bool) {
        if area.width < 8 || area.height < 3 {
            return;
        }
        Panel {
            title: "Save to",
            theme,
        }
        .render(area, buf);
        self.hit_map.push(area, ClickAction::EditOutDir);

        let inner = Panel::inner(area);
        if inner.width == 0 || inner.height == 0 {
            return;
        }

        let hovered = self.hovered_action == Some(ClickAction::EditOutDir);
        let row_style = if hovered {
            theme.hover_row_style()
        } else {
            theme.primary_style()
        };
        let row_bg = row_style.bg.unwrap_or(theme.background);
        if hovered {
            for fx in inner.x..inner.right() {
                if let Some(cell) = buf.cell_mut((fx, inner.y)) {
                    cell.set_symbol(" ");
                    cell.set_style(row_style);
                }
            }
        }

        let (key_part, label_part) = if inner.width >= 26 {
            ("[d]", " choose")
        } else if inner.width >= 16 {
            ("[d]", "")
        } else {
            ("", "")
        };
        let hint_w = key_part.width() + label_part.width();
        let right_w = if hint_w == 0 { 0 } else { hint_w + 2 };

        let home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
        let path_budget = (inner.width as usize).saturating_sub(right_w);
        let path_text = shorten_path(
            &self.out_dir.to_string_lossy(),
            home.as_deref(),
            path_budget,
        );
        write_str(
            buf,
            inner.x,
            inner.y,
            inner.right().saturating_sub(right_w as u16),
            &path_text,
            row_style,
        );

        if hint_w > 0 {
            let hx = inner.right().saturating_sub(hint_w as u16);
            let key_style = if hovered {
                theme.bold_accent_style().bg(row_bg)
            } else {
                theme.accent_style()
            };
            let label_style = if hovered {
                theme.bold_primary_style().bg(row_bg)
            } else {
                theme.secondary_style()
            };
            let lx = write_str(buf, hx, inner.y, inner.right(), key_part, key_style);
            if !label_part.is_empty() {
                write_str(buf, lx, inner.y, inner.right(), label_part, label_style);
            }
        }
    }

    fn info_title(&self) -> String {
        if !self.pending_queue.is_empty() {
            format!("Batch Queue ({} links)", self.pending_queue.len())
        } else if !self.pending_entries.is_empty() {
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
        if !self.pending_queue.is_empty() {
            return "▸ Sequential batch download".to_string();
        }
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

    fn picking_extra_meta_line(&self) -> Option<String> {
        if !self.pending_queue.is_empty() {
            let hosts: Vec<String> = self
                .pending_queue
                .iter()
                .take(3)
                .map(|u| detect_platform(u).label.into_owned())
                .collect();
            let mut summary = hosts.join(" · ");
            if self.pending_queue.len() > 3 {
                summary.push_str(&format!(" · +{}", self.pending_queue.len() - 3));
            }
            return Some(summary);
        }
        if !self.pending_entries.is_empty() {
            return None;
        }
        let info = self.video_info.as_ref()?;
        let mut parts = Vec::new();
        if let Some(views) = info.view_count.filter(|&v| v > 0) {
            parts.push(format!("{} views", format_count(views)));
        }
        if let Some(date) = info.upload_date.as_deref().and_then(format_upload_date) {
            parts.push(date);
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join(" · "))
        }
    }

    fn build_hints(&self) -> Vec<ShortcutItem<'static>> {
        let theme_label = self.theme_mode.footer_label();
        let mut items: Vec<ShortcutItem<'static>> = match &self.phase {
            Phase::Input { .. } => {
                if self.history_picker.is_some() {
                    vec![
                        ShortcutItem {
                            key: "↑↓",
                            label: "Move",
                            action: None,
                        },
                        ShortcutItem {
                            key: "↵",
                            label: "Pakuru",
                            action: Some(ClickAction::Confirm),
                        },
                        ShortcutItem {
                            key: "tab",
                            label: "Edit",
                            action: None,
                        },
                        ShortcutItem {
                            key: "del",
                            label: "Remove",
                            action: None,
                        },
                        ShortcutItem {
                            key: "esc",
                            label: "Close",
                            action: Some(ClickAction::BackOrCancel),
                        },
                        ShortcutItem {
                            key: "^c",
                            label: "Quit",
                            action: Some(ClickAction::Quit),
                        },
                    ]
                } else {
                    let mut v = vec![
                        ShortcutItem {
                            key: "↵",
                            label: "Pakuru",
                            action: Some(ClickAction::Confirm),
                        },
                        ShortcutItem {
                            key: "alt+↵",
                            label: "Queue",
                            action: Some(ClickAction::QueueUrl),
                        },
                        ShortcutItem {
                            key: "alt+w",
                            label: if self.watch_clipboard {
                                "Watch:on"
                            } else {
                                "Watch"
                            },
                            action: Some(ClickAction::ToggleWatchClipboard),
                        },
                    ];
                    if !self.url_queue.is_empty() {
                        v.push(ShortcutItem {
                            key: "⌫",
                            label: "Pop",
                            action: Some(ClickAction::ClearQueue),
                        });
                    }
                    if !self.history_entries.is_empty() || self.url_input.has_history() {
                        v.push(ShortcutItem {
                            key: "^h",
                            label: "History",
                            action: Some(ClickAction::OpenHistory),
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
                if picker.downloaded_count() > 0 {
                    v.push(ShortcutItem {
                        key: "u",
                        label: "Skip done",
                        action: Some(ClickAction::PlaylistSkipDownloaded),
                    });
                }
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
            Phase::Picking { .. } => {
                if self.chapter_picker.is_some() {
                    vec![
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
                            action: Some(ClickAction::ChapterSelectAll),
                        },
                        ShortcutItem {
                            key: "↵",
                            label: "Use",
                            action: Some(ClickAction::Confirm),
                        },
                        ShortcutItem {
                            key: "esc",
                            label: "Back",
                            action: Some(ClickAction::BackOrCancel),
                        },
                    ]
                } else if let Some(ref fp) = self.folder_picker {
                    if fp.input_mode != FolderInputMode::Browse {
                        vec![
                            ShortcutItem {
                                key: "↵",
                                label: "Save",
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
                        ]
                    } else {
                        vec![
                            ShortcutItem {
                                key: "↑↓",
                                label: "Move",
                                action: None,
                            },
                            ShortcutItem {
                                key: "↵",
                                label: "Open/Use",
                                action: Some(ClickAction::Confirm),
                            },
                            ShortcutItem {
                                key: "←",
                                label: "Up",
                                action: None,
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
                        ]
                    }
                } else {
                    vec![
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
                    ]
                }
            }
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

#[allow(clippy::too_many_arguments)]
fn render_done_actions(
    area: Rect,
    buf: &mut Buffer,
    is_single: bool,
    shrink_path: Option<&std::path::Path>,
    failed_count: usize,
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
    if let Some(path) = shrink_path {
        let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        if size > 10 * 1024 * 1024 {
            pills.push((
                "z".to_string(),
                "10MB".to_string(),
                false,
                ClickAction::ShrinkVideo(10),
            ));
        }
        if size > 25 * 1024 * 1024 {
            pills.push((
                "x".to_string(),
                "25MB".to_string(),
                false,
                ClickAction::ShrinkVideo(25),
            ));
        }
    }
    if failed_count > 0 {
        pills.push((
            "r".to_string(),
            format!("Retry ({failed_count})"),
            true,
            ClickAction::RetryFailed,
        ));
    }
    render_pill_row(area, buf, &pills, hovered, theme, hit_map);
}

#[allow(clippy::too_many_arguments)]
fn render_choice_panel(
    area: Rect,
    buf: &mut Buffer,
    choices: &[DownloadChoice],
    highlight: usize,
    container: ContainerMode,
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
        let primary_label = choice.display_primary(container);
        let left_text = format!("{prefix}{primary_label}");
        let show_right =
            !choice.meta.is_empty() && (inner.width as usize) >= choice.meta.width() + 14;
        let right_text = if show_right { choice.meta.as_str() } else { "" };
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

        if !right_text.is_empty() {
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

fn render_preview_panel(
    area: Rect,
    buf: &mut Buffer,
    thumb: &mut ThumbnailState,
    spinner_tick: usize,
    shimmer_phase: f64,
    theme: Theme,
) {
    Panel {
        title: "Preview",
        theme,
    }
    .render(area, buf);

    let inner = Rect::new(
        area.x.saturating_add(2),
        area.y.saturating_add(1),
        area.width.saturating_sub(4),
        area.height.saturating_sub(2),
    );
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    match thumb {
        ThumbnailState::Ready(img) => render_thumbnail(inner, buf, img, theme),
        ThumbnailState::Loading => {
            render_thumbnail_loading(inner, buf, spinner_tick, shimmer_phase, theme);
        }
        ThumbnailState::None | ThumbnailState::Failed => {}
    }
}

fn render_speed_sparkline_panel(
    area: Rect,
    buf: &mut Buffer,
    samples: &std::collections::VecDeque<u64>,
    current_speed: Option<f64>,
    peak_speed: f64,
    processing: bool,
    theme: Theme,
) {
    Panel {
        title: "Speed",
        theme,
    }
    .render(area, buf);

    // Embed live speed & peak summary on the right side of the top panel border.
    let summary = if processing {
        if peak_speed > 0.0 {
            format!("peak {}", format_speed(peak_speed))
        } else {
            "processing…".to_string()
        }
    } else {
        let cur = current_speed
            .filter(|&s| s.is_finite() && s > 0.0)
            .map(format_speed)
            .filter(|s| !s.is_empty());
        let peak = (peak_speed > 0.0)
            .then(|| format_speed(peak_speed))
            .filter(|s| !s.is_empty());
        match (cur, peak) {
            (Some(c), Some(p)) if p != c => format!("{c} · peak {p}"),
            (Some(c), _) => c,
            (None, Some(p)) => format!("peak {p}"),
            (None, None) => "waiting…".to_string(),
        }
    };

    let min_right_x = area.x.saturating_add(12);
    let avail_right = area.right().saturating_sub(min_right_x + 3) as usize;
    if avail_right >= 4 {
        let clipped = truncate(&summary, avail_right);
        let label = format!(" {clipped} ");
        let rx = area
            .right()
            .saturating_sub(label.width() as u16 + 2)
            .max(min_right_x);
        write_str(
            buf,
            rx,
            area.y,
            area.right().saturating_sub(1),
            &label,
            theme.secondary_style(),
        );
    }

    let inner = Panel::inner(area);
    if inner.width == 0 || inner.height == 0 {
        return;
    }

    let width = inner.width as usize;
    let has_nonzero = samples.iter().any(|&v| v > 0);
    if !has_nonzero {
        let base_y = inner.bottom().saturating_sub(1);
        for x in inner.x..inner.right() {
            if let Some(cell) = buf.cell_mut((x, base_y)) {
                cell.set_symbol("▁");
                cell.set_style(theme.decor_style());
            }
        }
        return;
    }

    let mut window = vec![0u64; width];
    let take = samples.len().min(width);
    let skip = samples.len().saturating_sub(take);
    let dst_start = width - take;
    for (i, &val) in samples.iter().skip(skip).enumerate() {
        window[dst_start + i] = val;
    }

    let max_val = window.iter().copied().max().unwrap_or(1).max(1);
    Sparkline::default()
        .data(&window)
        .max(max_val)
        .style(Style::default().fg(theme.accent).bg(theme.background))
        .render(inner, buf);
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

fn error_recovery_pills(
    message: &str,
    cookies_browser: Option<CookieBrowser>,
) -> Vec<(String, String, bool, ClickAction)> {
    let mut pills = Vec::new();
    match classify_ytdlp_error(message) {
        ErrorKind::NetworkReset => {
            pills.push((
                "r".to_string(),
                "Retry IPv4".to_string(),
                true,
                ClickAction::RetryIpv4,
            ));
        }
        ErrorKind::AuthRequired if cookies_browser.is_some() => {
            pills.push((
                "x".to_string(),
                "Retry w/o login".to_string(),
                false,
                ClickAction::RetryWithoutCookies,
            ));
        }
        ErrorKind::OutdatedExtractor => {
            pills.push((
                "u".to_string(),
                "Update yt-dlp".to_string(),
                true,
                ClickAction::UpdateYtDlp,
            ));
        }
        _ => {}
    }
    pills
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
    match classify_ytdlp_error(message) {
        ErrorKind::CookieLocked => {
            let tip = "Browser cookie DB is locked — close browser or press ^b for Firefox";
            return Some((wrap_text(tip, max_w), TipTone::Secondary));
        }
        ErrorKind::NetworkReset => {
            let tip = "Connection reset by peer — try IPv4 (-4) or a VPN/WARP if blocked";
            return Some((wrap_text(tip, max_w), TipTone::Secondary));
        }
        ErrorKind::OutdatedExtractor => {
            let tip = "Site extractor may be outdated — press u to update yt-dlp";
            return Some((wrap_text(tip, max_w), TipTone::Secondary));
        }
        ErrorKind::AuthRequired => {
            if let Some(browser) = cookies_browser {
                let tip = format!(
                    "Using {} login — press ^b to switch browser, or x to retry without it",
                    browser.display_label()
                );
                return Some((wrap_text(&tip, max_w), TipTone::Secondary));
            }
            let tip =
                "Need sign-in? Press ^b for browser login (private / 18+ / bot-checked links)";
            return Some((wrap_text(tip, max_w), TipTone::Secondary));
        }
        ErrorKind::Unknown => {}
    }
    cookies_browser.map(|browser| {
        let tip = format!(
            "Using {} login — press ^b to switch browser or turn off",
            browser.display_label()
        );
        (wrap_text(&tip, max_w), TipTone::Secondary)
    })
}
