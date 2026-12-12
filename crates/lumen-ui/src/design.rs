//! Design tokens extracted from the shipped Swift/CSS visual language.

use lumen_app::ThemeMode;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    pub const fn hex(rgb: u32) -> Self {
        Self {
            r: ((rgb >> 16) & 0xff) as f32 / 255.0,
            g: ((rgb >> 8) & 0xff) as f32 / 255.0,
            b: (rgb & 0xff) as f32 / 255.0,
            a: 1.0,
        }
    }

    pub const fn with_alpha(mut self, alpha: f32) -> Self {
        self.a = alpha;
        self
    }

    pub fn to_css(self) -> String {
        format!(
            "rgba({:.0}, {:.0}, {:.0}, {:.3})",
            self.r * 255.0,
            self.g * 255.0,
            self.b * 255.0,
            self.a
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub sidebar_background: Color,
    pub canvas_background: Color,
    pub well_background: Color,
    pub card_background: Color,
    pub input_background: Color,
    pub nav_active_background: Color,
    pub nav_active_indicator: Color,
    pub amber: Color,
    pub primary_cta_fill: Color,
    pub green: Color,
    pub red: Color,
    pub info_blue: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_tertiary: Color,
    pub card_border: Color,
    pub well_border: Color,
    pub input_border: Color,
    pub hairline: Color,
}

pub const LIGHT: Theme = Theme {
    sidebar_background: Color::hex(0xF5F2ED),
    canvas_background: Color::hex(0xFAF8F5),
    well_background: Color::hex(0xEFECE6),
    card_background: Color::hex(0xFFFFFF),
    input_background: Color::hex(0xFFFFFF),
    nav_active_background: Color::hex(0xEAE4DC),
    nav_active_indicator: Color::hex(0xC47B29),
    amber: Color::hex(0xC47B29),
    primary_cta_fill: Color::hex(0xC47619),
    green: Color::hex(0x2D8A4E),
    red: Color::hex(0xC93B32),
    info_blue: Color::hex(0x256DC0),
    text_primary: Color::hex(0x1C1917),
    text_secondary: Color::hex(0x57534E),
    text_tertiary: Color::hex(0x78716C),
    card_border: Color::rgba(0.1098, 0.0980, 0.0902, 0.085),
    well_border: Color::rgba(0.1098, 0.0980, 0.0902, 0.07),
    input_border: Color::rgba(0.1098, 0.0980, 0.0902, 0.13),
    hairline: Color::rgba(0.1098, 0.0980, 0.0902, 0.08),
};

pub const DARK: Theme = Theme {
    sidebar_background: Color::hex(0x141416),
    canvas_background: Color::hex(0x18181B),
    well_background: Color::hex(0x1D1D21),
    card_background: Color::hex(0x242429),
    input_background: Color::hex(0x2C2C32),
    nav_active_background: Color::hex(0x2B2A30),
    nav_active_indicator: Color::hex(0xE09843),
    amber: Color::hex(0xE09843),
    primary_cta_fill: Color::hex(0xB46511),
    green: Color::hex(0x52C47B),
    red: Color::hex(0xEA6A60),
    info_blue: Color::hex(0x63A8F7),
    text_primary: Color::hex(0xF4F4F6),
    text_secondary: Color::hex(0xB0B0BA),
    text_tertiary: Color::hex(0x84848F),
    card_border: Color::rgba(1.0, 1.0, 1.0, 0.09),
    well_border: Color::rgba(1.0, 1.0, 1.0, 0.07),
    input_border: Color::rgba(1.0, 1.0, 1.0, 0.12),
    hairline: Color::rgba(1.0, 1.0, 1.0, 0.085),
};

pub fn resolve_theme(mode: ThemeMode, system_is_dark: bool) -> Theme {
    match mode {
        ThemeMode::Light => LIGHT,
        ThemeMode::Dark => DARK,
        ThemeMode::System if system_is_dark => DARK,
        ThemeMode::System => LIGHT,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DesignTokens {
    pub spacing_xs: f32,
    pub spacing_sm: f32,
    pub spacing_md: f32,
    pub spacing_lg: f32,
    pub spacing_xl: f32,
    pub corner_sm: f32,
    pub corner_md: f32,
    pub corner_lg: f32,
    pub panel_open_ms: u32,
    pub panel_resize_ms: u32,
    pub selection_ms: u32,
    pub quick_fade_ms: u32,
}

pub const TOKENS: DesignTokens = DesignTokens {
    spacing_xs: 4.0,
    spacing_sm: 8.0,
    spacing_md: 12.0,
    spacing_lg: 16.0,
    spacing_xl: 24.0,
    corner_sm: 6.0,
    corner_md: 8.0,
    corner_lg: 12.0,
    panel_open_ms: 220,
    panel_resize_ms: 200,
    selection_ms: 180,
    quick_fade_ms: 140,
};

impl DesignTokens {
    /// Reduce Motion disables spring/ease animation and keeps transitions instant.
    pub fn animation_ms(self, base_ms: u32, reduce_motion: bool) -> u32 {
        if reduce_motion { 0 } else { base_ms }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_and_dark_tokens_match_the_extracted_palette() {
        assert_eq!(LIGHT.amber, Color::hex(0xC47B29));
        assert_eq!(DARK.amber, Color::hex(0xE09843));
        assert_eq!(LIGHT.canvas_background, Color::hex(0xFAF8F5));
        assert_eq!(DARK.canvas_background, Color::hex(0x18181B));
    }

    #[test]
    fn theme_resolution_respects_system_and_explicit_modes() {
        assert_eq!(resolve_theme(ThemeMode::System, true), DARK);
        assert_eq!(resolve_theme(ThemeMode::System, false), LIGHT);
        assert_eq!(resolve_theme(ThemeMode::Light, true), LIGHT);
        assert_eq!(resolve_theme(ThemeMode::Dark, false), DARK);
    }

    #[test]
    fn reduce_motion_removes_animation_duration() {
        assert_eq!(TOKENS.animation_ms(TOKENS.panel_open_ms, true), 0);
        assert_eq!(TOKENS.animation_ms(TOKENS.panel_open_ms, false), 220);
    }
}
