//! Chrome dimension constants — SINGLE SOURCE for both the editor chrome
//! spawns (ui.rs tab bar, panel.rs left panel + inspector) and the stage preset
//! math (stage.rs `preset_rect`). They must agree or the shrunk miniature
//! misaligns with the chrome around it.

use bevy::prelude::Color;

/// Horizontal SETTINGS/KIT tab bar height, docked at the top of the left column.
pub const TAB_BAR_HEIGHT: f32 = 64.0;
/// Left column width (tab bar on top, content panel below), docked at the
/// window's left edge.
pub const LEFT_PANEL_WIDTH: f32 = 480.0;
/// Right inspector panel width, docked at the window's right edge.
pub const INSPECTOR_WIDTH: f32 = 240.0;
pub const COMPACT_BREAKPOINT: f32 = 1_100.0;
pub const COMPACT_LEFT_PANEL_WIDTH: f32 = 360.0;
pub const COMPACT_INSPECTOR_WIDTH: f32 = 200.0;
/// Footer chrome height reserved at the window's bottom edge; `preset_rect`
/// keeps the stage preview above it so the footer never overlaps the preview.
pub const FOOTER_HEIGHT: f32 = 48.0;

pub fn left_panel_width(window_width: f32) -> f32 {
    if window_width <= COMPACT_BREAKPOINT {
        COMPACT_LEFT_PANEL_WIDTH
    } else {
        LEFT_PANEL_WIDTH
    }
}

pub fn inspector_width(window_width: f32) -> f32 {
    if window_width <= COMPACT_BREAKPOINT {
        COMPACT_INSPECTOR_WIDTH
    } else {
        INSPECTOR_WIDTH
    }
}

// Performance Console palette shared with the player-facing shell.
pub const PANEL_BG: Color = Color::srgb(0.051, 0.059, 0.071); // #0d0f12
pub const CARD_BG: Color = Color::srgb(0.090, 0.102, 0.125); // #171a20
pub const CARD_BORDER: Color = Color::srgb(0.267, 0.267, 0.267); // #444444
pub const ACCENT: Color = Color::srgb(1.0, 0.68, 0.1); // #ffad1a focus amber
pub const ROW_SELECTED_BG: Color = Color::srgb(0.18, 0.13, 0.055);
pub const CHIP_BG: Color = Color::srgb(0.12, 0.125, 0.14);
pub const CHIP_BORDER: Color = Color::srgb(0.267, 0.267, 0.267);
pub const TEXT_MUTED: Color = Color::srgb(0.722, 0.741, 0.780); // #b8bdc7
pub const DIRTY: Color = Color::srgb(1.0, 0.68, 0.1); // amber
pub const OK: Color = Color::srgb(0.0, 0.831, 0.667); // status teal
pub const ERR: Color = Color::srgb(0.86, 0.34, 0.34); // red
pub const WARN_TINT: Color = Color::srgb(0.19, 0.12, 0.10); // unbound row bg
