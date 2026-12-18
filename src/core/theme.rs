use std::sync::atomic::{AtomicU8, Ordering};

use ratatui::style::{Color, Modifier, Style};
use serde::{Deserialize, Serialize};

const BG_DETECT_UNKNOWN: u8 = 0;
const BG_DETECT_DARK: u8 = 1;
const BG_DETECT_LIGHT: u8 = 2;

static DETECTED_TERMINAL_LIGHT: AtomicU8 = AtomicU8::new(BG_DETECT_UNKNOWN);

/// Supported terminal color themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Auto,
    Light,
    Dark,
}

impl ThemeMode {
    /// Cycles through `auto -> light -> dark -> auto`.
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::Auto,
        }
    }

    pub fn footer_label(self) -> &'static str {
        match self {
            Self::Auto => "Theme:auto",
            Self::Light => "Theme:light",
            Self::Dark => "Theme:dark",
        }
    }
}

/// Resolved palette for rendering UI widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub mode: ThemeMode,
    pub primary: Color,
    pub gray: Color,
    pub dark: Color,
    pub background: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub accent_mid: Color,
    pub accent_bright: Color,
    pub accent_fg: Color,
    pub hover_bg: Color,
    pub success: Color,
    pub danger: Color,
    pub dim_secondary: bool,
    pub inverse_button: bool,
}

impl Theme {
    pub fn for_mode(mode: ThemeMode) -> Self {
        Self::for_mode_with_auto_light(mode, terminal_prefers_light())
    }

    pub const fn for_mode_with_auto_light(mode: ThemeMode, auto_light: bool) -> Self {
        let light = Self::light();
        let dark = Self::dark();
        match mode {
            ThemeMode::Auto => {
                let brand = if auto_light { light } else { dark };
                Self {
                    mode,
                    // Leaving base text/surface as Reset follows the user's terminal palette.
                    primary: Color::Reset,
                    gray: Color::Reset,
                    dark: Color::Reset,
                    background: Color::Reset,
                    accent: brand.accent,
                    accent_soft: brand.accent_soft,
                    accent_mid: brand.accent_mid,
                    accent_bright: brand.accent_bright,
                    accent_fg: brand.accent_fg,
                    hover_bg: brand.hover_bg,
                    success: brand.success,
                    danger: brand.danger,
                    dim_secondary: true,
                    inverse_button: true,
                }
            }
            ThemeMode::Light => light,
            ThemeMode::Dark => dark,
        }
    }

    pub const fn light() -> Self {
        Self {
            mode: ThemeMode::Light,
            primary: Color::Rgb(24, 24, 27),
            gray: Color::Rgb(82, 82, 91),
            dark: Color::Rgb(255, 255, 255),
            background: Color::Rgb(255, 255, 255),
            accent: Color::Rgb(12, 124, 136),
            accent_soft: Color::Rgb(204, 229, 232),
            accent_mid: Color::Rgb(84, 152, 160),
            accent_bright: Color::Rgb(34, 184, 200),
            accent_fg: Color::Rgb(255, 255, 255),
            hover_bg: Color::Rgb(236, 247, 248),
            success: Color::Rgb(21, 128, 61),
            danger: Color::Rgb(220, 38, 38),
            dim_secondary: false,
            inverse_button: false,
        }
    }

    pub const fn dark() -> Self {
        Self {
            mode: ThemeMode::Dark,
            primary: Color::Rgb(255, 255, 255),
            gray: Color::Rgb(161, 161, 170),
            dark: Color::Rgb(24, 24, 27),
            background: Color::Rgb(24, 24, 27),
            accent: Color::Rgb(126, 228, 232),
            accent_soft: Color::Rgb(63, 82, 86),
            accent_mid: Color::Rgb(108, 164, 170),
            accent_bright: Color::Rgb(208, 248, 250),
            accent_fg: Color::Rgb(24, 24, 27),
            hover_bg: Color::Rgb(38, 52, 56),
            success: Color::Rgb(166, 227, 161),
            danger: Color::Rgb(243, 139, 168),
            dim_secondary: false,
            inverse_button: false,
        }
    }

    pub fn surface_style(self) -> Style {
        Style::default().bg(self.background)
    }

    pub fn primary_style(self) -> Style {
        Style::default().fg(self.primary).bg(self.background)
    }

    pub fn bold_primary_style(self) -> Style {
        self.primary_style().add_modifier(Modifier::BOLD)
    }

    pub fn secondary_style(self) -> Style {
        let style = Style::default().fg(self.gray).bg(self.background);
        if self.dim_secondary {
            style.add_modifier(Modifier::DIM)
        } else {
            style
        }
    }

    pub fn accent_style(self) -> Style {
        Style::default().fg(self.accent).bg(self.background)
    }

    pub fn bold_accent_style(self) -> Style {
        self.accent_style().add_modifier(Modifier::BOLD)
    }

    /// Subtle style for outer workspace border chrome.
    pub fn frame_border_style(self) -> Style {
        match self.mode {
            ThemeMode::Auto => Style::default()
                .fg(self.accent_mid)
                .bg(self.background)
                .add_modifier(Modifier::DIM),
            ThemeMode::Light => Style::default()
                .fg(Color::Rgb(164, 194, 198))
                .bg(self.background),
            ThemeMode::Dark => Style::default()
                .fg(Color::Rgb(68, 84, 88))
                .bg(self.background),
        }
    }

    /// Whisper-quiet style for peripheral pixel-dither & dot-grid background accents.
    pub fn decor_style(self) -> Style {
        match self.mode {
            ThemeMode::Auto => Style::default()
                .fg(self.accent_soft)
                .bg(self.background)
                .add_modifier(Modifier::DIM),
            ThemeMode::Light => Style::default()
                .fg(Color::Rgb(210, 232, 234))
                .bg(self.background),
            ThemeMode::Dark => Style::default()
                .fg(Color::Rgb(46, 58, 62))
                .bg(self.background),
        }
    }

    pub fn success_style(self) -> Style {
        Style::default()
            .fg(self.success)
            .bg(self.background)
            .add_modifier(Modifier::BOLD)
    }

    pub fn danger_style(self) -> Style {
        Style::default()
            .fg(self.danger)
            .bg(self.background)
            .add_modifier(Modifier::BOLD)
    }

    pub fn hover_row_style(self) -> Style {
        if self.mode == ThemeMode::Auto {
            Style::default()
                .fg(self.accent_bright)
                .bg(self.background)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(self.primary)
                .bg(self.hover_bg)
                .add_modifier(Modifier::BOLD)
        }
    }

    pub fn pill_style(self, active: bool, hovered: bool) -> Style {
        if hovered {
            Style::default()
                .fg(self.accent_fg)
                .bg(self.accent_bright)
                .add_modifier(Modifier::BOLD)
        } else if active {
            Style::default()
                .fg(self.accent_fg)
                .bg(self.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            self.secondary_style()
        }
    }
}

/// Records the terminal background brightness measured via OSC 11 at startup.
pub fn set_detected_terminal_light(is_light: bool) {
    let val = if is_light {
        BG_DETECT_LIGHT
    } else {
        BG_DETECT_DARK
    };
    DETECTED_TERMINAL_LIGHT.store(val, Ordering::Relaxed);
}

/// Returns true when an RGB terminal background looks light (`luminance >= 140/255`).
pub const fn rgb_is_light(r: u8, g: u8, b: u8) -> bool {
    let lum = 2126 * (r as u32) + 7152 * (g as u32) + 722 * (b as u32);
    lum >= 1_400_000
}

pub fn terminal_prefers_light() -> bool {
    match DETECTED_TERMINAL_LIGHT.load(Ordering::Relaxed) {
        BG_DETECT_LIGHT => true,
        BG_DETECT_DARK => false,
        _ => std::env::var("COLORFGBG")
            .ok()
            .is_some_and(|val| parse_colorfgbg_is_light(&val)),
    }
}

pub fn parse_colorfgbg_is_light(val: &str) -> bool {
    let Some(bg_str) = val.rsplit(';').next() else {
        return false;
    };
    matches!(bg_str.trim().parse::<u8>(), Ok(7 | 9..=15))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_through_all_theme_modes() {
        assert_eq!(ThemeMode::Auto.next(), ThemeMode::Light);
        assert_eq!(ThemeMode::Light.next(), ThemeMode::Dark);
        assert_eq!(ThemeMode::Dark.next(), ThemeMode::Auto);
        assert_eq!(ThemeMode::Auto.footer_label(), "Theme:auto");
        assert_eq!(ThemeMode::Light.footer_label(), "Theme:light");
        assert_eq!(ThemeMode::Dark.footer_label(), "Theme:dark");
    }

    #[test]
    fn auto_delegates_to_terminal_colors_while_forced_modes_own_surface() {
        let auto = Theme::for_mode_with_auto_light(ThemeMode::Auto, false);
        assert_eq!(auto.primary, Color::Reset);
        assert_eq!(auto.gray, Color::Reset);
        assert_eq!(auto.dark, Color::Reset);
        assert_eq!(auto.background, Color::Reset);
        assert_eq!(auto.accent, Color::Rgb(126, 228, 232));
        assert!(auto.dim_secondary);
        assert!(auto.inverse_button);

        let auto_light = Theme::for_mode_with_auto_light(ThemeMode::Auto, true);
        assert_eq!(auto_light.background, Color::Reset);
        assert_eq!(auto_light.accent, Color::Rgb(12, 124, 136));

        let light = Theme::for_mode(ThemeMode::Light);
        assert_eq!(light.background, Color::Rgb(255, 255, 255));
        assert_eq!(light.primary, Color::Rgb(24, 24, 27));
        assert_eq!(light.gray, Color::Rgb(82, 82, 91));
        assert_eq!(light.accent, Color::Rgb(12, 124, 136));
        assert!(!light.dim_secondary);
        assert!(!light.inverse_button);

        let dark = Theme::for_mode(ThemeMode::Dark);
        assert_eq!(dark.background, Color::Rgb(24, 24, 27));
        assert_eq!(dark.primary, Color::Rgb(255, 255, 255));
        assert_eq!(dark.gray, Color::Rgb(161, 161, 170));
        assert_eq!(dark.accent, Color::Rgb(126, 228, 232));
        assert!(!dark.dim_secondary);
        assert!(!dark.inverse_button);
    }

    #[test]
    fn parses_colorfgbg_for_auto_brand_palette() {
        assert!(parse_colorfgbg_is_light("0;15"));
        assert!(parse_colorfgbg_is_light("0;7"));
        assert!(!parse_colorfgbg_is_light("15;0"));
        assert!(!parse_colorfgbg_is_light("7;8"));
        assert!(!parse_colorfgbg_is_light(""));
    }

    #[test]
    fn classifies_rgb_terminal_backgrounds_by_luminance() {
        assert!(rgb_is_light(255, 255, 255));
        assert!(rgb_is_light(250, 250, 250));
        assert!(rgb_is_light(253, 246, 227));
        assert!(!rgb_is_light(12, 12, 12));
        assert!(!rgb_is_light(1, 36, 86));
        assert!(!rgb_is_light(36, 40, 52));
    }
}
