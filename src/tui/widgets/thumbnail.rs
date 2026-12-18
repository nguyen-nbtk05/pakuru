use std::fmt;
use std::time::Duration;

use anyhow::{Result, anyhow};
use futures_util::StreamExt;
use image::DynamicImage;
use image::imageops::FilterType;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::widgets::StatefulWidget;
use ratatui_image::picker::cap_parser::QueryStdioOptions;
use ratatui_image::picker::{Capability, Picker, ProtocolType};
use ratatui_image::protocol::StatefulProtocol;
use ratatui_image::{Resize, StatefulImage};
use tokio_util::sync::CancellationToken;
use unicode_width::UnicodeWidthStr;

use crate::core::theme::{Theme, rgb_is_light, set_detected_terminal_light};
use crate::tui::widgets::panel::write_str;
use crate::tui::widgets::progress_bar::spinner_char;

const MAX_THUMBNAIL_BYTES: usize = 5 * 1024 * 1024;
const MAX_DECODED_WIDTH: u32 = 1280;
const MAX_DECODED_HEIGHT: u32 = 720;
const QUERY_TIMEOUT_MS: i32 = 400;

/// Wrapper around `ratatui_image::protocol::StatefulProtocol` that implements `Debug`.
pub struct ReadyThumbnail {
    pub protocol: StatefulProtocol,
}

impl fmt::Debug for ReadyThumbnail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReadyThumbnail").finish_non_exhaustive()
    }
}

/// Lifecycle state for the active video's preview thumbnail.
#[derive(Debug, Default)]
pub enum ThumbnailState {
    #[default]
    None,
    Loading,
    Ready(Box<ReadyThumbnail>),
    Failed,
}

/// Queries the host terminal for native pixel-graphics capabilities (Kitty, Sixel, iTerm2).
///
/// Must be called on a real TTY **before** entering raw mode or spawning an event reader.
/// Returns `Some(Picker)` only when the terminal supports a native bitmap protocol (e.g.
/// Windows Terminal Sixel, Ghostty, Kitty, WezTerm, Konsole, Foot, iTerm2); returns `None` on
/// text-only terminals (such as Ptyxis, GNOME Terminal, Alacritty, or legacy conhost) so the UI
/// falls back cleanly to a structured `Video` card instead of pixelated half-block mosaics.
pub fn detect_graphics_picker() -> Option<Picker> {
    let options = QueryStdioOptions {
        timeout_ms: QUERY_TIMEOUT_MS,
        terminal_background_color_osc: true,
        ..Default::default()
    };
    let picker = Picker::from_query_stdio_with_options(options).ok()?;
    for cap in picker.capabilities() {
        if let Capability::Background(r, g, b) = *cap {
            set_detected_terminal_light(rgb_is_light(r, g, b));
            break;
        }
    }
    has_native_graphics(&picker).then_some(picker)
}

/// Returns `true` when `picker` resolved to a real bitmap protocol rather than half-blocks.
pub fn has_native_graphics(picker: &Picker) -> bool {
    matches!(
        picker.protocol_type(),
        ProtocolType::Kitty | ProtocolType::Sixel | ProtocolType::Iterm2
    )
}

/// Decodes raw image bytes into a bounded-size `DynamicImage` ready for protocol encoding.
pub fn decode_thumbnail_bytes(bytes: &[u8]) -> Result<DynamicImage> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| anyhow!("Could not decode thumbnail image: {e}"))?;
    if img.width() == 0 || img.height() == 0 {
        return Err(anyhow!("Thumbnail image has zero dimensions."));
    }
    if img.width() > MAX_DECODED_WIDTH || img.height() > MAX_DECODED_HEIGHT {
        Ok(img.resize(MAX_DECODED_WIDTH, MAX_DECODED_HEIGHT, FilterType::Triangle))
    } else {
        Ok(img)
    }
}

/// Fetches and encodes a thumbnail into a native terminal graphics protocol asynchronously.
pub async fn fetch_thumbnail(
    url: String,
    picker: Picker,
    cancel: CancellationToken,
) -> Option<ReadyThumbnail> {
    let client = reqwest::Client::builder()
        .user_agent("pakuru")
        .timeout(Duration::from_secs(8))
        .build()
        .ok()?;

    let response = tokio::select! {
        _ = cancel.cancelled() => return None,
        res = client.get(&url).send() => res.ok()?,
    };
    if !response.status().is_success() {
        return None;
    }

    if let Some(len) = response.content_length()
        && len as usize > MAX_THUMBNAIL_BYTES
    {
        return None;
    }

    let mut bytes = Vec::with_capacity(
        response
            .content_length()
            .map(|n| (n as usize).min(256 * 1024))
            .unwrap_or(32 * 1024),
    );
    let mut stream = response.bytes_stream();
    while let Some(chunk_res) = tokio::select! {
        _ = cancel.cancelled() => return None,
        next = stream.next() => next,
    } {
        let chunk = chunk_res.ok()?;
        if bytes.len() + chunk.len() > MAX_THUMBNAIL_BYTES {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }

    if bytes.is_empty() || cancel.is_cancelled() {
        return None;
    }

    let protocol = tokio::task::spawn_blocking(move || {
        let dyn_img = decode_thumbnail_bytes(&bytes).ok()?;
        Some(picker.new_resize_protocol(dyn_img))
    })
    .await
    .ok()??;

    if cancel.is_cancelled() {
        return None;
    }
    Some(ReadyThumbnail { protocol })
}

/// Renders an HD native-protocol thumbnail centered inside `area`, preserving aspect ratio.
pub fn render_thumbnail(area: Rect, buf: &mut Buffer, thumb: &mut ReadyThumbnail, theme: Theme) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    // Clear letterboxing region with theme surface background.
    let bg_style = theme.surface_style();
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            if let Some(cell) = buf.cell_mut((x, y)) {
                cell.set_symbol(" ");
                cell.set_style(bg_style);
            }
        }
    }

    let resize = Resize::Scale(Some(FilterType::Triangle));
    let fitted = thumb.protocol.size_for(resize.clone(), area.into());
    let target_w = fitted.width.min(area.width).max(1);
    let target_h = fitted.height.min(area.height).max(1);
    let x = area.x + area.width.saturating_sub(target_w) / 2;
    let y = area.y + area.height.saturating_sub(target_h) / 2;
    let target = Rect::new(x, y, target_w, target_h);

    StatefulImage::new()
        .resize(resize)
        .render(target, buf, &mut thumb.protocol);
}

/// Renders a quiet dithered shimmer skeleton while the HD preview thumbnail is downloading.
pub fn render_thumbnail_loading(
    area: Rect,
    buf: &mut Buffer,
    spinner_tick: usize,
    shimmer_phase: f64,
    theme: Theme,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let wave_pos = ((shimmer_phase * 0.55) % 1.0) * (area.width as f64 + area.height as f64);
    for dy in 0..area.height {
        for dx in 0..area.width {
            let dist = ((dx as f64 + dy as f64 * 1.5) - wave_pos).abs();
            let sym = if dist < 2.2 {
                "▚"
            } else if (dx + dy) % 2 == 0 {
                "·"
            } else {
                " "
            };
            let style = if dist < 2.2 {
                Style::default().fg(theme.accent_soft).bg(theme.background)
            } else {
                theme.decor_style()
            };
            if let Some(cell) = buf.cell_mut((area.x + dx, area.y + dy)) {
                cell.set_symbol(sym);
                cell.set_style(style);
            }
        }
    }

    let mid_y = area.y + area.height / 2;
    let sp = spinner_char(spinner_tick);
    let label = format!(" {sp} preview… ");
    if area.width as usize >= label.width() {
        let lx = area.x + (area.width.saturating_sub(label.width() as u16)) / 2;
        let mut sp_buf = [0u8; 4];
        let sp_str = sp.encode_utf8(&mut sp_buf);
        let nx = write_str(buf, lx, mid_y, area.right(), " ", theme.surface_style());
        let nx = write_str(
            buf,
            nx,
            mid_y,
            area.right(),
            sp_str,
            theme.bold_accent_style(),
        );
        write_str(
            buf,
            nx,
            mid_y,
            area.right(),
            " preview… ",
            theme.secondary_style(),
        );
    }
}

#[cfg(test)]
mod tests {
    use image::{ImageBuffer, Rgb};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::core::theme::ThemeMode;

    #[test]
    fn treats_halfblocks_as_non_native_and_bitmap_protocols_as_native() {
        let mut picker = Picker::halfblocks();
        assert!(!has_native_graphics(&picker));

        picker.set_protocol_type(ProtocolType::Sixel);
        assert!(has_native_graphics(&picker));

        picker.set_protocol_type(ProtocolType::Kitty);
        assert!(has_native_graphics(&picker));

        picker.set_protocol_type(ProtocolType::Iterm2);
        assert!(has_native_graphics(&picker));
    }

    #[test]
    fn decodes_in_memory_png_and_renders_via_stateful_protocol() {
        let img_buf: ImageBuffer<Rgb<u8>, Vec<u8>> =
            ImageBuffer::from_fn(16, 9, |x, y| Rgb([(x * 15) as u8, (y * 25) as u8, 200]));
        let mut encoded = Vec::new();
        DynamicImage::ImageRgb8(img_buf)
            .write_to(
                &mut std::io::Cursor::new(&mut encoded),
                image::ImageFormat::Png,
            )
            .unwrap();

        let decoded = decode_thumbnail_bytes(&encoded).unwrap();
        assert_eq!(decoded.width(), 16);
        assert_eq!(decoded.height(), 9);

        let mut picker = Picker::halfblocks();
        picker.set_protocol_type(ProtocolType::Sixel);
        let mut ready = ReadyThumbnail {
            protocol: picker.new_resize_protocol(decoded),
        };
        let scaled = ready.protocol.size_for(
            Resize::Scale(Some(FilterType::Triangle)),
            Rect::new(0, 0, 24, 8).into(),
        );
        assert!(scaled.width >= 12);
        assert!(scaled.height >= 4);

        let backend = TestBackend::new(30, 10);
        let mut terminal = Terminal::new(backend).unwrap();
        let theme = Theme::for_mode(ThemeMode::Dark);
        terminal
            .draw(|f| {
                render_thumbnail(Rect::new(0, 0, 24, 8), f.buffer_mut(), &mut ready, theme);
            })
            .unwrap();
    }

    #[test]
    fn renders_loading_placeholder_without_panicking() {
        let backend = TestBackend::new(30, 8);
        let mut terminal = Terminal::new(backend).unwrap();
        let theme = Theme::for_mode(ThemeMode::Auto);
        terminal
            .draw(|f| {
                render_thumbnail_loading(Rect::new(0, 0, 20, 6), f.buffer_mut(), 3, 0.4, theme);
            })
            .unwrap();
    }
}
