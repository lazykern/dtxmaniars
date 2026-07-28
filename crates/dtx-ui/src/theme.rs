//! Hardcoded dark theme tokens (ADR-0014 v1).

use bevy::prelude::*;
use bevy::text::FontSource;

use crate::typography::InteractionTone;

/// Design resolution baseline.
pub const REF_WIDTH: f32 = 1280.0;
pub const REF_HEIGHT: f32 = 720.0;

/// Screen transition duration (osu-style OutQuint).
pub const SCREEN_TRANSITION_MS: f32 = 300.0;

/// Theme color + typography tokens.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub bg_top: Color,
    pub bg_bottom: Color,
    pub panel_bg: Color,
    pub accent: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub judgment_perfect: Color,
    pub judgment_great: Color,
    pub judgment_good: Color,
    pub judgment_ok: Color,
    pub judgment_miss: Color,
    pub gauge_fill: Color,
    pub gauge_track: Color,
    pub selection_highlight: Color,
    pub stage_bg: Color,
    pub stage_panel_bg: Color,
    pub stage_panel_border: Color,
    pub select_yellow: Color,
    pub clear_green: Color,
    pub skill_bar_fill: Color,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            // Performance Console: black surfaces recede, amber is the one
            // interaction cursor, and teal is reserved for healthy state.
            bg_top: Color::srgb(0.020, 0.020, 0.020),    // #050505
            bg_bottom: Color::srgb(0.051, 0.059, 0.071), // #0d0f12
            panel_bg: Color::srgba(0.090, 0.102, 0.125, 0.92), // #171a20eb
            accent: Color::srgb(1.0, 0.68, 0.1), // #ffad1a focus amber
            text_primary: Color::srgb(1.0, 1.0, 1.0),
            text_secondary: Color::srgb(0.722, 0.741, 0.780), // #b8bdc7
            judgment_perfect: Color::srgb(1.0, 0.843, 0.0), // gold
            judgment_great: Color::srgb(0.298, 0.851, 0.392),
            judgment_good: Color::srgb(0.392, 0.584, 0.929),
            judgment_ok: Color::srgb(0.75, 0.45, 0.95), // Ok/Poor purple (was score-panel local)
            judgment_miss: Color::srgb(0.937, 0.267, 0.267),
            gauge_fill: Color::srgb(0.298, 0.851, 0.392),
            gauge_track: Color::srgba(0.0, 0.0, 0.0, 0.5),
            selection_highlight: Color::srgba(1.0, 0.68, 0.1, 0.16),
            stage_bg: Color::srgb(0.02, 0.02, 0.02), // #050505
            stage_panel_bg: Color::srgba(0.051, 0.051, 0.051, 0.93), // #0d0d0dee
            stage_panel_border: Color::srgb(0.267, 0.267, 0.267), // #444444
            select_yellow: Color::srgb(1.0, 0.68, 0.1), // #ffad1a amber (UI utility; distinct from judgment gold)
            clear_green: Color::srgb(0.0, 0.831, 0.667), // #00d4aa status teal
            skill_bar_fill: Color::srgb(1.0, 0.8, 0.0),
        }
    }
}

/// Bevy resource wrapping the active theme.
#[derive(Resource, Debug, Clone, Copy, Default)]
pub struct ThemeResource(pub Theme);

impl Theme {
    pub fn interaction_color(&self, tone: InteractionTone) -> Color {
        match tone {
            InteractionTone::Focus | InteractionTone::Selected => self.accent,
            InteractionTone::Error | InteractionTone::Destructive => self.judgment_miss,
            InteractionTone::Success => self.clear_green,
            InteractionTone::Disabled => self.text_secondary,
        }
    }

    pub fn judgment_color(&self, label: &str) -> Color {
        match label.to_uppercase().as_str() {
            "PERFECT" | "PG" => self.judgment_perfect,
            "GREAT" | "GR" => self.judgment_great,
            "GOOD" | "GO" => self.judgment_good,
            "POOR" | "OK" | "PO" => self.judgment_ok,
            "MISS" => self.judgment_miss,
            _ => self.text_primary,
        }
    }

    pub fn gradient_background_bundle(&self) -> (Node, BackgroundColor) {
        (
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(self.bg_bottom),
        )
    }

    pub fn font(size: f32) -> TextFont {
        TextFont {
            font: FontSource::SansSerif,
            font_size: FontSize::Px(size),
            ..default()
        }
    }

    pub fn title_font() -> TextFont {
        Self::font(48.0)
    }

    pub fn body_font() -> TextFont {
        Self::font(16.0)
    }

    pub fn hud_font() -> TextFont {
        Self::font(32.0)
    }

    pub fn label_font() -> TextFont {
        Self::font(18.0)
    }

    /// BASIC / ADVANCED / EXTREME / MASTER colors; >=3 clamps to MASTER.
    pub fn difficulty_color(&self, difficulty: u8) -> Color {
        match difficulty {
            0 => Color::srgb(0.0, 0.533, 1.0),   // #0088ff BASIC
            1 => Color::srgb(1.0, 0.8, 0.0),     // #ffcc00 ADVANCED
            2 => Color::srgb(1.0, 0.267, 0.267), // #ff4444 EXTREME
            _ => Color::srgb(0.9, 0.2, 0.85),    // #e633d9 MASTER+ (magenta; distinct from LC lane purple)
        }
    }

    /// Density-graph display lanes (LC HH LP SD HT BD LT FT CY), GITADORA order
    /// (matches gameplay-drums lanes.rs / dtx-layout classic(): HT before BD).
    pub fn lane_colors(&self) -> [Color; 9] {
        [
            Color::srgb(0.8, 0.2, 1.0),     // LC purple
            Color::srgb(0.0, 0.667, 1.0),   // HH blue
            Color::srgb(1.0, 0.4, 0.8),     // LP pink
            Color::srgb(1.0, 0.8, 0.0),     // SD yellow
            Color::srgb(0.0, 0.8, 0.4),     // HT green
            Color::srgb(0.6, 0.6, 0.65),    // BD gray
            Color::srgb(1.0, 0.267, 0.267), // LT red
            Color::srgb(1.0, 0.533, 0.0),   // FT orange
            Color::srgb(0.0, 0.867, 0.867), // CY cyan
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_default_has_accent() {
        let t = Theme::default();
        assert!(t.accent.to_srgba().green > 0.5);
    }

    #[test]
    fn judgment_color_maps_ok_and_poor() {
        let t = Theme::default();
        assert_eq!(t.judgment_color("POOR"), t.judgment_ok);
        assert_eq!(t.judgment_color("OK"), t.judgment_ok);
        assert_ne!(t.judgment_ok, t.text_primary);
    }

    #[test]
    fn judgment_colors_distinct() {
        let t = Theme::default();
        assert_ne!(t.judgment_perfect, t.judgment_miss);
    }

    #[test]
    fn stage_palette_black_bg_amber_select() {
        let t = Theme::default();
        assert!(t.stage_bg.to_srgba().red < 0.05);
        let y = t.select_yellow.to_srgba();
        assert!(y.red > 0.9 && y.green > 0.5 && y.blue < 0.2);
        // UI-utility amber must not read as judgment gold.
        assert_ne!(t.select_yellow, t.judgment_perfect);
    }

    #[test]
    fn master_difficulty_is_distinct_from_lc_lane_purple() {
        let t = Theme::default();
        assert_ne!(t.difficulty_color(3), t.lane_colors()[0]);
    }

    #[test]
    fn difficulty_colors_distinct() {
        let t = Theme::default();
        let all = [
            t.difficulty_color(0),
            t.difficulty_color(1),
            t.difficulty_color(2),
            t.difficulty_color(3),
        ];
        for i in 0..4 {
            for j in (i + 1)..4 {
                assert_ne!(all[i], all[j]);
            }
        }
        // out-of-range clamps to MASTER color
        assert_eq!(t.difficulty_color(9), t.difficulty_color(3));
    }

    #[test]
    fn lane_colors_cover_nine_display_lanes() {
        let t = Theme::default();
        assert_eq!(t.lane_colors().len(), 9);
    }
}
