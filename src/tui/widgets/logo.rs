use std::sync::LazyLock;
use std::time::{Duration, Instant};

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::widgets::Widget;

use crate::core::theme::Theme;

pub const LARGE_LOGO_COLS: u16 = 65;
pub const LARGE_LOGO_ROWS: u16 = 5;
pub const COMPACT_LOGO_COLS: u16 = 23;
pub const COMPACT_LOGO_ROWS: u16 = 3;

/// 64x8 half-row foreground matrix matching `assets/logo-*.png` (260x60).
/// `#` = solid foreground, `%` = checkerboard accent (`▚`), shadow offset (+1 col, +1 half-row).
const FG_HALF_ROWS: [&str; 8] = [
    "########    #######   ###   ###  ###   ###  ########   ###   ###",
    "#########  #########  ###  ####  ###   ###  #########  ###   ###",
    "###   ###  ###   ###  ### ####   ###   ###  ###   ###  ###   ###",
    "###   ###  ###   ###  #######    ###   ###  ###   ###  ###   ###",
    "######%%%  ######%%%  #####      ###   %%%  ########   ###   %%%",
    "#####%%%   ######%%%  ### %%%    ###   %%%  ######%%%  ###   %%%",
    "###        ###   %%%  ###  %%%   #########  ###   %%%  #########",
    "###        ###   ###  ###   ###  #########  ###   ###  #########",
];

const COMPACT_ART: [&str; 3] = [
    "█▀▄ █▀█ █ ▀ █ █ █▀▄ █ █",
    "█▀  █▀▓ █▀▄ █ ▓ █▀▓ █ ▓",
    "▀   ▀ ▀ ▀ ▓ ▀▀▀ ▀ ▀ ▀▀▀",
];

const INTRO_MS: f64 = 900.0;
const INTRO_SPREAD_MS: f64 = 550.0;
const SWEEP_MS: f64 = 1000.0;
const SWEEP_EVERY: Duration = Duration::from_secs(7);
const FRAME_INTERVAL: Duration = Duration::from_millis(33);
const TILT: f64 = 2.0;

/// Exact RGB color palette matching `assets/logo-light.png` and `assets/logo-dark.png`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogoPalette {
    pub solid: Color,
    pub checker: Color,
    pub shadow: Color,
    pub shimmer: Color,
    pub shimmer_checker: Color,
    pub surface_bg: Color,
}

impl LogoPalette {
    pub const fn light(surface_bg: Color) -> Self {
        Self {
            solid: Color::Rgb(12, 124, 136),            // #0c7c88
            checker: Color::Rgb(84, 152, 160),          // #5498a0
            shadow: Color::Rgb(204, 229, 232),          // #cce5e8
            shimmer: Color::Rgb(34, 184, 200),          // #22b8c8
            shimmer_checker: Color::Rgb(122, 198, 206), // #7ac6ce
            surface_bg,
        }
    }

    pub const fn dark(surface_bg: Color) -> Self {
        Self {
            solid: Color::Rgb(126, 228, 232),           // #7ee4e8
            checker: Color::Rgb(108, 164, 170),         // #6ca4aa
            shadow: Color::Rgb(63, 82, 86),             // #3f5256
            shimmer: Color::Rgb(208, 248, 250),         // #d0f8fa
            shimmer_checker: Color::Rgb(166, 214, 218), // #a6d6da
            surface_bg,
        }
    }

    pub fn for_theme(theme: Theme) -> Self {
        if theme.accent == Theme::light().accent {
            Self::light(theme.background)
        } else {
            Self::dark(theme.background)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PixelTone {
    Empty,
    Solid,
    Checker,
    Shadow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LogoCell {
    top: PixelTone,
    bot: PixelTone,
}

static LARGE_CELLS: LazyLock<[[LogoCell; LARGE_LOGO_COLS as usize]; LARGE_LOGO_ROWS as usize]> =
    LazyLock::new(build_large_cells);

fn build_large_cells() -> [[LogoCell; LARGE_LOGO_COLS as usize]; LARGE_LOGO_ROWS as usize] {
    const W: usize = LARGE_LOGO_COLS as usize;
    const H_HALF: usize = (LARGE_LOGO_ROWS as usize) * 2;

    let mut fg = [[PixelTone::Empty; W]; H_HALF];
    let mut shadow = [[false; W]; H_HALF];

    for (y, line) in FG_HALF_ROWS.iter().enumerate() {
        for (x, ch) in line.chars().enumerate() {
            let tone = match ch {
                '#' => PixelTone::Solid,
                '%' => PixelTone::Checker,
                _ => continue,
            };
            fg[y][x] = tone;
            shadow[y + 1][x + 1] = true;
        }
    }

    let mut out = [[LogoCell {
        top: PixelTone::Empty,
        bot: PixelTone::Empty,
    }; W]; LARGE_LOGO_ROWS as usize];

    for (tr, row_out) in out.iter_mut().enumerate() {
        let hy0 = tr * 2;
        let hy1 = hy0 + 1;
        for (tc, cell_out) in row_out.iter_mut().enumerate() {
            let resolve = |hy: usize| -> PixelTone {
                if fg[hy][tc] != PixelTone::Empty {
                    fg[hy][tc]
                } else if shadow[hy][tc] {
                    PixelTone::Shadow
                } else {
                    PixelTone::Empty
                }
            };
            *cell_out = LogoCell {
                top: resolve(hy0),
                bot: resolve(hy1),
            };
        }
    }

    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LogoPhase {
    Intro,
    Idle,
    Sweep,
}

/// Returns `(cols, rows)` for the terminal logo based on available viewport width.
pub fn logo_dimensions(available_cols: u16) -> (u16, u16) {
    if available_cols >= LARGE_LOGO_COLS {
        (LARGE_LOGO_COLS, LARGE_LOGO_ROWS)
    } else {
        (COMPACT_LOGO_COLS, COMPACT_LOGO_ROWS)
    }
}

/// Animated block-art `PAKURU` logo with flicker intro and periodic diagonal shimmer.
#[derive(Debug, Clone)]
pub struct LogoAnimator {
    animated: bool,
    phase: LogoPhase,
    phase_started: Instant,
    last_sweep_ended: Option<Instant>,
    delays: [[f64; LARGE_LOGO_COLS as usize]; LARGE_LOGO_ROWS as usize],
}

impl LogoAnimator {
    pub fn new(animated: bool) -> Self {
        let mut delays = [[0.0; LARGE_LOGO_COLS as usize]; LARGE_LOGO_ROWS as usize];
        for row in &mut delays {
            for cell in row {
                *cell = fastrand::f64() * INTRO_SPREAD_MS;
            }
        }
        Self {
            animated,
            phase: if animated {
                LogoPhase::Intro
            } else {
                LogoPhase::Idle
            },
            phase_started: Instant::now(),
            last_sweep_ended: None,
            delays,
        }
    }

    /// Triggers an immediate diagonal shimmer sweep (used when hovering over the logo).
    pub fn trigger_sweep(&mut self, now: Instant) {
        if !self.animated || self.phase != LogoPhase::Idle {
            return;
        }
        if let Some(ended) = self.last_sweep_ended
            && now.saturating_duration_since(ended) < Duration::from_millis(1500)
        {
            return;
        }
        self.phase = LogoPhase::Sweep;
        self.phase_started = now;
    }

    /// Advances animation state against `now` and returns the next wakeup interval.
    pub fn advance(&mut self, now: Instant) -> Duration {
        if !self.animated {
            return Duration::from_secs(60);
        }

        let elapsed = now.saturating_duration_since(self.phase_started);
        match self.phase {
            LogoPhase::Intro => {
                if elapsed.as_secs_f64() * 1000.0 >= INTRO_MS {
                    self.phase = LogoPhase::Idle;
                    self.phase_started = now;
                    SWEEP_EVERY
                } else {
                    FRAME_INTERVAL
                }
            }
            LogoPhase::Sweep => {
                if elapsed.as_secs_f64() * 1000.0 >= SWEEP_MS {
                    self.phase = LogoPhase::Idle;
                    self.phase_started = now;
                    self.last_sweep_ended = Some(now);
                    SWEEP_EVERY
                } else {
                    FRAME_INTERVAL
                }
            }
            LogoPhase::Idle => {
                if elapsed >= SWEEP_EVERY {
                    self.phase = LogoPhase::Sweep;
                    self.phase_started = now;
                    FRAME_INTERVAL
                } else {
                    SWEEP_EVERY.saturating_sub(elapsed)
                }
            }
        }
    }

    pub fn elapsed_ms(&self, now: Instant) -> f64 {
        now.saturating_duration_since(self.phase_started)
            .as_secs_f64()
            * 1000.0
    }
}

pub struct LogoWidget<'a> {
    pub animator: &'a LogoAnimator,
    pub now: Instant,
    pub theme: Theme,
}

impl Widget for LogoWidget<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let elapsed_ms = self.animator.elapsed_ms(self.now);
        let palette = LogoPalette::for_theme(self.theme);
        let use_large = area.width >= LARGE_LOGO_COLS && area.height >= LARGE_LOGO_ROWS;

        if use_large {
            let cols = LARGE_LOGO_COLS as usize;
            let rows = LARGE_LOGO_ROWS as usize;
            for (row_idx, row_cells) in LARGE_CELLS.iter().enumerate() {
                let y = area.y + row_idx as u16;
                if y >= area.bottom() {
                    break;
                }
                for (col_idx, cell_spec) in row_cells.iter().enumerate() {
                    let x = area.x + col_idx as u16;
                    if x >= area.right() {
                        break;
                    }
                    let delay = self.animator.delays[row_idx][col_idx];
                    let anim = resolve_anim_phase(
                        self.animator.phase,
                        row_idx,
                        col_idx,
                        rows,
                        cols,
                        4.2,
                        elapsed_ms,
                        delay,
                    );
                    let (glyph, style) = large_cell_at(*cell_spec, anim, palette);
                    write_cell(buf, x, y, glyph, style);
                }
            }
        } else {
            let cols = COMPACT_LOGO_COLS as usize;
            let rows = COMPACT_LOGO_ROWS as usize;
            for (row_idx, line) in COMPACT_ART.iter().enumerate() {
                let y = area.y + row_idx as u16;
                if y >= area.bottom() {
                    break;
                }
                for (col_idx, ch) in line.chars().enumerate() {
                    let x = area.x + col_idx as u16;
                    if x >= area.right() {
                        break;
                    }
                    let delay = self.animator.delays[row_idx][col_idx];
                    let anim = resolve_anim_phase(
                        self.animator.phase,
                        row_idx,
                        col_idx,
                        rows,
                        cols,
                        2.4,
                        elapsed_ms,
                        delay,
                    );
                    let (glyph, style) = compact_cell_at(ch, anim, palette);
                    write_cell(buf, x, y, glyph, style);
                }
            }
        }
    }
}

fn write_cell(buf: &mut Buffer, x: u16, y: u16, glyph: char, style: Style) {
    if let Some(cell) = buf.cell_mut((x, y)) {
        let mut s = [0u8; 4];
        cell.set_symbol(glyph.encode_utf8(&mut s));
        cell.set_style(style);
    }
}

fn ease(t: f64) -> f64 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CellPhase {
    Hidden,
    DimLow,
    DimMid,
    Normal { shimmer: bool },
}

#[allow(clippy::too_many_arguments)]
fn resolve_anim_phase(
    phase: LogoPhase,
    row: usize,
    col: usize,
    rows: usize,
    cols: usize,
    half: f64,
    t_ms: f64,
    delay_ms: f64,
) -> CellPhase {
    match phase {
        LogoPhase::Idle => CellPhase::Normal { shimmer: false },
        LogoPhase::Intro => {
            let dt = t_ms - delay_ms;
            if dt < 0.0 {
                CellPhase::Hidden
            } else if dt < 110.0 {
                CellPhase::DimLow
            } else if dt < 220.0 {
                CellPhase::DimMid
            } else {
                CellPhase::Normal { shimmer: false }
            }
        }
        LogoPhase::Sweep => {
            let p_min = -TILT * (rows as f64) - half;
            let p_max = (cols as f64) + half;
            let p = p_min + ease(t_ms / SWEEP_MS) * (p_max - p_min);
            let d = ((col as f64) - ((rows - 1 - row) as f64) * TILT - p).abs();
            CellPhase::Normal {
                shimmer: d <= half && 1.0 - d / half > 0.35,
            }
        }
    }
}

fn is_fg_tone(tone: PixelTone) -> bool {
    matches!(tone, PixelTone::Solid | PixelTone::Checker)
}

fn tone_color(tone: PixelTone, palette: LogoPalette, shimmer: bool) -> Color {
    match tone {
        PixelTone::Empty => palette.surface_bg,
        PixelTone::Solid => {
            if shimmer {
                palette.shimmer
            } else {
                palette.solid
            }
        }
        PixelTone::Checker => {
            if shimmer {
                palette.shimmer_checker
            } else {
                palette.checker
            }
        }
        PixelTone::Shadow => palette.shadow,
    }
}

fn large_cell_at(spec: LogoCell, anim: CellPhase, palette: LogoPalette) -> (char, Style) {
    let empty_style = Style::default().bg(palette.surface_bg);
    if spec.top == PixelTone::Empty && spec.bot == PixelTone::Empty {
        return (' ', empty_style);
    }

    let top_fg = is_fg_tone(spec.top);
    let bot_fg = is_fg_tone(spec.bot);
    let has_fg = top_fg || bot_fg;

    match anim {
        CellPhase::Hidden => (' ', empty_style),
        CellPhase::DimLow | CellPhase::DimMid => {
            if !has_fg {
                return (' ', empty_style);
            }
            let dim_color = if anim == CellPhase::DimLow {
                palette.shadow
            } else {
                palette.checker
            };
            let glyph = match (top_fg, bot_fg) {
                (true, true) => {
                    if anim == CellPhase::DimLow {
                        '░'
                    } else {
                        '▒'
                    }
                }
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            };
            (glyph, Style::default().fg(dim_color).bg(palette.surface_bg))
        }
        CellPhase::Normal { shimmer } => match (spec.top, spec.bot) {
            (PixelTone::Empty, PixelTone::Empty) => (' ', empty_style),
            (PixelTone::Checker, PixelTone::Checker) => (
                '▚',
                Style::default()
                    .fg(tone_color(PixelTone::Checker, palette, shimmer))
                    .bg(palette.surface_bg),
            ),
            (a, b) if a == b => (
                '█',
                Style::default()
                    .fg(tone_color(a, palette, shimmer))
                    .bg(palette.surface_bg),
            ),
            (a, PixelTone::Empty) => (
                '▀',
                Style::default()
                    .fg(tone_color(a, palette, shimmer))
                    .bg(palette.surface_bg),
            ),
            (PixelTone::Empty, b) => (
                '▄',
                Style::default()
                    .fg(tone_color(b, palette, shimmer))
                    .bg(palette.surface_bg),
            ),
            (PixelTone::Shadow, b) => (
                '▄',
                Style::default()
                    .fg(tone_color(b, palette, shimmer))
                    .bg(palette.shadow),
            ),
            (a, b) => (
                '▀',
                Style::default()
                    .fg(tone_color(a, palette, shimmer))
                    .bg(tone_color(b, palette, shimmer)),
            ),
        },
    }
}

fn compact_cell_at(ch: char, anim: CellPhase, palette: LogoPalette) -> (char, Style) {
    let empty_style = Style::default().bg(palette.surface_bg);
    if ch == ' ' {
        return (' ', empty_style);
    }

    let tone = if ch == '▓' {
        PixelTone::Checker
    } else {
        PixelTone::Solid
    };

    match anim {
        CellPhase::Hidden => (' ', empty_style),
        CellPhase::DimLow => {
            let g = if matches!(ch, '▀' | '▄') {
                ch
            } else {
                '░'
            };
            (
                g,
                Style::default().fg(palette.shadow).bg(palette.surface_bg),
            )
        }
        CellPhase::DimMid => {
            let g = if matches!(ch, '▀' | '▄') {
                ch
            } else {
                '▒'
            };
            (
                g,
                Style::default().fg(palette.checker).bg(palette.surface_bg),
            )
        }
        CellPhase::Normal { shimmer } => (
            ch,
            Style::default()
                .fg(tone_color(tone, palette, shimmer))
                .bg(palette.surface_bg),
        ),
    }
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::core::theme::ThemeMode;

    #[test]
    fn renders_pakuru_logo_with_png_palette_drop_shadow_checkerboard_and_compact_fallback() {
        assert_eq!(logo_dimensions(80), (65, 5));
        assert_eq!(logo_dimensions(40), (23, 3));

        let backend = TestBackend::new(65, 5);
        let mut terminal = Terminal::new(backend).unwrap();
        let animator = LogoAnimator::new(false);
        let now = Instant::now();
        let light_theme = Theme::for_mode(ThemeMode::Light);
        let light_palette = LogoPalette::light(light_theme.background);

        terminal
            .draw(|f| {
                f.render_widget(
                    LogoWidget {
                        animator: &animator,
                        now,
                        theme: light_theme,
                    },
                    f.area(),
                );
            })
            .unwrap();

        let buf = terminal.backend().buffer();
        let row4: String = (0..65).map(|x| buf[(x, 4)].symbol()).collect();
        assert_eq!(
            row4,
            " ▀▀▀        ▀▀▀   ▀▀▀  ▀▀▀   ▀▀▀  ▀▀▀▀▀▀▀▀▀  ▀▀▀   ▀▀▀  ▀▀▀▀▀▀▀▀▀"
        );
        // Solid letters, drop shadow, and checkerboard accents use exact light PNG RGB colors.
        assert_eq!(buf[(0, 0)].fg, light_palette.solid);
        assert_eq!(buf[(42, 0)].fg, light_palette.shadow);
        assert_eq!(buf[(1, 4)].fg, light_palette.shadow);
        // `P` bowl hole fills with shadow (`█`), `K` casts (`▀`), and `R` keeps checker (`▄`).
        assert_eq!(buf[(3, 1)].symbol(), "█");
        assert_eq!(buf[(3, 1)].fg, light_palette.shadow);
        assert_eq!(buf[(29, 1)].symbol(), "▀");
        assert_eq!(buf[(29, 1)].fg, light_palette.solid);
        assert_eq!(buf[(29, 1)].bg, light_palette.shadow);
        assert_eq!(buf[(52, 2)].symbol(), "▄");
        assert_eq!(buf[(52, 2)].fg, light_palette.checker);
        assert_eq!(buf[(52, 2)].bg, light_palette.shadow);
        // Checkerboard accent cell in first `U` right stem uses checkerboard RGB and `▚`.
        assert_eq!(buf[(39, 2)].symbol(), "▚");
        assert_eq!(buf[(39, 2)].fg, light_palette.checker);

        // Dark mode uses the dark PNG aqua/slate RGB colors.
        let dark_theme = Theme::for_mode(ThemeMode::Dark);
        let dark_palette = LogoPalette::dark(dark_theme.background);
        terminal
            .draw(|f| {
                f.render_widget(
                    LogoWidget {
                        animator: &animator,
                        now,
                        theme: dark_theme,
                    },
                    f.area(),
                );
            })
            .unwrap();
        let dbuf = terminal.backend().buffer();
        assert_eq!(dbuf[(0, 0)].fg, dark_palette.solid);
        assert_eq!(dbuf[(1, 4)].fg, dark_palette.shadow);
        assert_eq!(dbuf[(39, 2)].fg, dark_palette.checker);

        // Compact fallback on narrow terminal
        let compact_backend = TestBackend::new(23, 3);
        let mut compact_term = Terminal::new(compact_backend).unwrap();
        compact_term
            .draw(|f| {
                f.render_widget(
                    LogoWidget {
                        animator: &animator,
                        now,
                        theme: Theme::for_mode(ThemeMode::Auto),
                    },
                    f.area(),
                );
            })
            .unwrap();
        let cbuf = compact_term.backend().buffer();
        let crow0: String = (0..23).map(|x| cbuf[(x, 0)].symbol()).collect();
        assert_eq!(crow0, COMPACT_ART[0]);
    }

    #[test]
    fn tints_sweep_without_shifting_shadows_and_triggers_hover_sweep() {
        let palette = LogoPalette::dark(Color::Rgb(24, 24, 27));
        let solid_cell = LARGE_CELLS[0][0];
        let checker_cell = LARGE_CELLS[2][39];
        let shadow_cell = LARGE_CELLS[4][1];

        let (g_solid, s_solid) =
            large_cell_at(solid_cell, CellPhase::Normal { shimmer: true }, palette);
        assert_eq!(g_solid, '█');
        assert_eq!(s_solid.fg, Some(palette.shimmer));

        let (g_check, s_check) =
            large_cell_at(checker_cell, CellPhase::Normal { shimmer: true }, palette);
        assert_eq!(g_check, '▚');
        assert_eq!(s_check.fg, Some(palette.shimmer_checker));

        let (g_shadow, s_shadow) =
            large_cell_at(shadow_cell, CellPhase::Normal { shimmer: true }, palette);
        assert_eq!(g_shadow, '▀');
        assert_eq!(s_shadow.fg, Some(palette.shadow));

        let (g_hidden_shadow, _) = large_cell_at(shadow_cell, CellPhase::DimLow, palette);
        assert_eq!(g_hidden_shadow, ' ');

        let mut anim = LogoAnimator::new(true);
        let t0 = anim.phase_started;
        // Finish Intro -> Idle, then verify hover triggers Sweep.
        anim.advance(t0 + Duration::from_millis(1000));
        assert_eq!(anim.phase, LogoPhase::Idle);
        anim.trigger_sweep(t0 + Duration::from_millis(1100));
        assert_eq!(anim.phase, LogoPhase::Sweep);
    }
}
