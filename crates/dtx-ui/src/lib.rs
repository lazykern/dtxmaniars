//! dtx-ui — Bevy UI widgets, theme, transitions (ADR-0014).
//!
//! osu-inspired UX redesign. Game mechanics stay BocuD-ported; visuals are new.

pub mod accessibility;
pub mod core_sub_acts;
pub mod easing;
pub mod motion;
pub mod parallax;
pub mod perf_common;
pub mod reference_layout;
pub mod theme;
pub mod transition;
pub mod tween;
pub mod typography;
pub mod widget;

use bevy::asset::Handle;
use bevy::prelude::*;
use bevy::text::Font;

pub use accessibility::{
    danger_effect, entrance_effect, hit_effect, AccessibilityPolicy, DangerEffect, EntranceEffect,
    FlashDecision, HitEffect, MotionDecision, StartupConfigWarning,
};
pub use reference_layout::{fit_overlay, repair_runtime_rect, FitDecision, SafeArea, Size};
pub use theme::{Theme, ThemeResource, REF_HEIGHT, REF_WIDTH, SCREEN_TRANSITION_MS};
pub use transition::{FadePhase, ScreenFade, TransitionOverlay};
pub use typography::{
    AccessibleText, InteractionTone, SemanticText, SpacingRole, StateMarker, Typography,
    TypographyRole,
};
pub use widget::action_button::{
    reduce_activation, ActionButton, ActionButtonState, ActivationSource, DialogAction,
};
pub use widget::modal_dialog::ModalDialog;
pub use widget::notification::{Notification, NotificationQueue, NotificationTone};

/// Legacy alias — ADR-0014 uses 300ms OutQuint (not 1500ms BocuD snapshot).
pub const SCREEN_FADE_MS: u32 = 300;
pub const LOAD_HOLD_MS: u32 = 0;
pub const INPUT_LATENCY_MS: u32 = 16;

pub const DEFAULT_FONT_PATH: &str = "fonts/FiraMono-subset.ttf";
pub const DEFAULT_LABEL_PT: f32 = 18.0;
pub const DEFAULT_HUD_PT: f32 = 36.0;
pub const DEFAULT_TITLE_PT: f32 = 48.0;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct SemanticTypographyUpdate;

pub fn load_font_handle(asset_server: &AssetServer, path: &str) -> Handle<Font> {
    let owned: String = if path.is_empty() {
        DEFAULT_FONT_PATH.to_string()
    } else {
        path.to_string()
    };
    asset_server.load(owned)
}

pub fn default_text_font(size_pt: f32) -> TextFont {
    TextFont {
        font_size: pt_to_px(size_pt).into(),
        ..default()
    }
}

pub fn pt_to_px(pt: f32) -> f32 {
    (pt * 1.333).round()
}

pub fn load_texture_handle(asset_server: &AssetServer, path: &str) -> Handle<bevy::image::Image> {
    asset_server.load(path.to_string())
}

pub fn stage_label_color(state: &str) -> Color {
    let theme = Theme::default();
    match state {
        "Title" | "SongSelect" | "Performance" | "Result" | "Config" => theme.text_primary,
        _ => theme.text_secondary,
    }
}

pub fn absolute_label(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    text: impl Into<String>,
    font_size_pt: f32,
    color: Color,
) -> (Node, Text, TextFont, TextColor) {
    (
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(x),
            top: Val::Px(y),
            width: Val::Px(w),
            height: Val::Px(h),
            ..default()
        },
        Text::new(text),
        default_text_font(font_size_pt),
        TextColor(color),
    )
}

pub fn plugin(app: &mut App) {
    app.init_resource::<AccessibilityPolicy>()
        .init_resource::<StartupConfigWarning>()
        .init_resource::<Typography>()
        .init_resource::<NotificationQueue>()
        .init_resource::<ThemeResource>()
        .init_resource::<widget::density_graph::DensityData>()
        .init_resource::<widget::difficulty_grid::DifficultyGridData>()
        .init_resource::<widget::play_history::PlayHistoryData>()
        .init_resource::<widget::song_wheel::WheelSpring>()
        .add_plugins((
            transition::plugin,
            bevy_tweening::TweeningPlugin,
            widget::controls::ControlsPlugin,
        ))
        .add_message::<dtx_audio::PreviewSwapEvent>()
        .add_systems(Startup, enqueue_startup_config_warning)
        .add_systems(
            Update,
            (
                widget::nav_legend::refresh_prompt_bars
                    .in_set(widget::nav_legend::PromptBarUpdateSet)
                    .before(SemanticTypographyUpdate),
                typography::apply_semantic_typography.in_set(SemanticTypographyUpdate),
                age_notifications,
                present_notifications,
                widget::album_art::album_art_tween_system,
                widget::album_art::apply_album_art_opacity,
                parallax::parallax_info_tween_system,
            )
                .chain(),
        )
        .add_systems(
            Update,
            (
                motion::enter_choreo_system,
                motion::beat_pulse_system,
                widget::density_graph::density_graph_system,
            ),
        );
}

fn age_notifications(time: Res<Time>, mut notifications: ResMut<NotificationQueue>) {
    let delta_ms = time.delta().as_millis().try_into().unwrap_or(u64::MAX);
    let changed = notifications.bypass_change_detection().tick(delta_ms);
    if changed {
        notifications.set_changed();
    }
}

fn enqueue_startup_config_warning(
    mut warning: ResMut<StartupConfigWarning>,
    mut notifications: ResMut<NotificationQueue>,
) {
    if let Some(message) = warning.0.take() {
        notifications.push(Notification::warning(message));
    }
}

fn present_notifications(
    notifications: Res<NotificationQueue>,
    theme: Res<ThemeResource>,
    typography: Res<Typography>,
    policy: Res<AccessibilityPolicy>,
    mut commands: Commands,
    visible: Query<Entity, With<widget::notification::GlobalNotificationRoot>>,
) {
    if !notifications.is_changed() {
        return;
    }
    for entity in &visible {
        commands.entity(entity).despawn();
    }

    let theme = theme.0;
    for (index, notification) in notifications.iter().enumerate() {
        let accent = match notification.tone {
            NotificationTone::Info => theme.accent,
            NotificationTone::Success => theme.clear_green,
            NotificationTone::Warning => theme.select_yellow,
            NotificationTone::Error => theme.judgment_miss,
        };
        commands.spawn((
            widget::notification::GlobalNotificationRoot,
            Text::new(format!(
                "[{}] {}",
                notification.tone.marker(),
                notification.message
            )),
            typography.font(TypographyRole::Label, *policy),
            SemanticText(TypographyRole::Label),
            TextColor(theme.text_primary),
            BackgroundColor(Color::srgba(0.02, 0.02, 0.02, 0.94)),
            BorderColor::all(accent),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(20.0),
                right: Val::Percent(20.0),
                top: Val::Px(56.0 + index as f32 * 44.0),
                min_height: Val::Px(36.0),
                padding: UiRect::axes(Val::Px(12.0), Val::Px(7.0)),
                border: UiRect::left(Val::Px(3.0)),
                ..default()
            },
            GlobalZIndex(10_000),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::app::App;

    #[test]
    fn plugin_builds_with_theme_and_tweening() {
        let mut app = App::new();
        app.add_plugins(plugin);
        assert!(app.world().get_resource::<ThemeResource>().is_some());
        assert!(app.world().get_resource::<AccessibilityPolicy>().is_some());
        assert!(app.world().get_resource::<StartupConfigWarning>().is_some());
        assert!(app.world().get_resource::<ScreenFade>().is_some());
    }

    #[test]
    fn screen_fade_ms_is_300() {
        assert_eq!(SCREEN_FADE_MS, 300);
    }

    #[test]
    fn pt_to_px_18pt() {
        assert!((pt_to_px(18.0) - 24.0).abs() < 0.01);
    }

    #[test]
    fn startup_warning_is_presented_by_global_notification_ui() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .insert_resource(AccessibilityPolicy::from(
                &dtx_config::AccessibilityConfig {
                    text_scale: dtx_config::TextScale::XLarge,
                    ..Default::default()
                },
            ))
            .insert_resource(StartupConfigWarning(Some(
                "Recovered invalid config".into(),
            )))
            .add_plugins(plugin);

        app.update();

        let (text, font) = app
            .world_mut()
            .query_filtered::<
                (&Text, &TextFont),
                With<widget::notification::GlobalNotificationRoot>,
            >()
            .iter(app.world())
            .next()
            .expect("global warning text");
        assert!(text.0.contains("WARNING"));
        assert!(text.0.contains("Recovered invalid config"));
        assert_eq!(font.font_size, bevy::text::FontSize::Px(24.0));
    }
}
