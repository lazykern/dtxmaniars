//! DTXManiaRS desktop binary entrypoint.

use bevy::log::LogPlugin;
use bevy::prelude::*;
use bevy::window::PresentMode;
use bevy::window::{
    MonitorSelection, Window, WindowMode, WindowPlugin, WindowResizeConstraints,
};
use dtx_assets::DtxAssetsPlugin;
use dtx_input::InputPlugin as DtxInputPlugin;
use dtx_library::SongDbPlugin;
use dtx_scoring::ScoreStore;
use dtx_timing as dtx_timing_plugin;
use dtx_ui::REF_HEIGHT;
use game_menu::GameMenuPlugin;
use game_results::GameResultsPlugin;
use game_settings::GameSettingsPlugin;
use game_shell::{
    AppState, EGameMode, GameShellPlugin, PromptSourcePreference, ScoreStoreResource,
};
use gameplay_drums::DrumsPlugin;

#[cfg(feature = "brp")]
use bevy_brp_extras::BrpExtrasPlugin;

/// Held for the app's lifetime so the OS doesn't sleep during MIDI-only play
/// (idle/power daemons only watch keyboard/mouse activity, not MIDI traffic).
#[derive(Resource)]
struct KeepAwakeGuard(#[allow(dead_code)] keepawake::KeepAwake);

fn main() {
    let windowed = std::env::var("DTXMANIARS_WINDOWED").is_ok();
    let config_report = dtx_config::load_with_report(&dtx_config::default_path());
    let accessibility_policy =
        dtx_ui::AccessibilityPolicy::from(&config_report.config.accessibility);
    let prompt_source_preference =
        PromptSourcePreference::from(config_report.config.accessibility.prompt_source);
    let startup_config_warning = dtx_ui::StartupConfigWarning(config_report.warning);

    let mut app = App::new();
    app.insert_resource(accessibility_policy)
        .insert_resource(prompt_source_preference)
        .insert_resource(startup_config_warning);
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "DTXManiaRS".into(),
                    mode: if windowed {
                        WindowMode::Windowed
                    } else {
                        WindowMode::BorderlessFullscreen(MonitorSelection::Current)
                    },
                    resolution: if windowed {
                        (1280u32, 720u32).into()
                    } else {
                        (1280u32, REF_HEIGHT as u32).into()
                    },
                    // Product UX contract: below this logical size the
                    // five-card preflight and chart-backed editor cannot keep
                    // their player-facing controls readable. DPI scaling is
                    // handled by winit/Bevy above this logical floor.
                    resize_constraints: WindowResizeConstraints {
                        min_width: 1024.0,
                        min_height: 720.0,
                        ..default()
                    },
                    present_mode: if config_report.config.system.vsync {
                        PresentMode::AutoVsync
                    } else {
                        PresentMode::AutoNoVsync
                    },
                    ..default()
                }),
                ..default()
            })
            .set(LogPlugin {
                filter: format!("{},icu_provider=error", bevy::log::DEFAULT_FILTER),
                ..default()
            })
            .set(bevy::asset::AssetPlugin {
                unapproved_path_mode: bevy::asset::UnapprovedPathMode::Allow,
                ..default()
            }),
    )
    .add_plugins(bevy_framepace::FramepacePlugin)
    .add_plugins(dtx_timing_plugin::plugin)
    .add_plugins(dtx_audio::plugin)
    .add_plugins(GameShellPlugin)
    .add_plugins(GameSettingsPlugin)
    .add_plugins(DtxAssetsPlugin)
    .add_plugins(SongDbPlugin)
    .add_plugins(GameMenuPlugin)
    .add_plugins(GameResultsPlugin)
    .add_plugins(DtxInputPlugin)
    .add_plugins(DrumsPlugin)
    .init_resource::<EGameMode>()
    .init_resource::<ScoreStoreResource>()
    .add_systems(
        Startup,
        (
            load_score_store,
            log_boot,
            log_config_summary,
            spawn_ui_camera,
            keep_awake,
        ),
    )
    .add_systems(Update, log_state_transitions);

    #[cfg(feature = "brp")]
    app.add_plugins(BrpExtrasPlugin::default());

    app.run();
}

fn spawn_ui_camera(mut commands: Commands) {
    commands.spawn(Camera2d);
}

fn keep_awake(mut commands: Commands) {
    match keepawake::Builder::default()
        .display(true)
        .idle(true)
        .reason("Playing dtxmaniars")
        .app_name("dtxmaniars")
        .app_reverse_domain("io.github.dtxmaniars")
        .create()
    {
        Ok(awake) => commands.insert_resource(KeepAwakeGuard(awake)),
        Err(e) => warn!("keepawake init failed, system may sleep during play: {e}"),
    }
}

fn load_score_store(mut store: ResMut<ScoreStoreResource>) {
    let mut inner = ScoreStore::with_path(ScoreStore::default_path());
    if let Err(e) = inner.load() {
        warn!("score store load failed: {e}");
    }
    info!(
        "score store: {} entries, {} charts",
        inner.len(),
        inner.chart_count()
    );
    **store = inner;
}

fn log_boot() {
    info!(
        "dtxmaniars v{} — starting (Default AppState: {:?})",
        env!("CARGO_PKG_VERSION"),
        AppState::default()
    );
}

fn log_state_transitions(state: Res<State<AppState>>, mut last: Local<Option<AppState>>) {
    let current = *state.get();
    if last.is_none_or(|s| s != current) {
        info!("AppState: {:?}", current);
        *last = Some(current);
    }
}

fn log_config_summary(policy: Res<dtx_ui::AccessibilityPolicy>) {
    info!(
        "accessibility: text={:.2}x, transition={}ms, background_motion={}",
        policy.text_multiplier(),
        policy.screen_transition_ms(),
        policy.background_motion(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_overlay_survives_composed_navigation_publishers() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            bevy::asset::AssetPlugin::default(),
            bevy::input::InputPlugin,
            bevy::state::app::StatesPlugin,
        ))
        .add_plugins(dtx_audio::plugin)
        .add_plugins(dtx_timing::plugin)
        .add_plugins(GameShellPlugin)
        .add_plugins(GameSettingsPlugin)
        .init_resource::<EGameMode>()
        .add_plugins(DrumsPlugin);
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Title);
        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<game_shell::NavContextStack>().top(),
            Some(game_shell::NavContext::Home)
        );

        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Settings);
        app.update();
        assert_eq!(
            app.world().resource::<game_shell::NavContextStack>().top(),
            Some(game_shell::NavContext::SettingsTabs),
            "Settings must replace the stale transitional Home base"
        );

        app.world_mut()
            .resource_mut::<game_settings::state::SettingsState>()
            .focus = game_settings::state::SettingsFocus::Rows { index: 0 };
        app.world_mut()
            .resource_mut::<game_shell::NavContextStack>()
            .push(game_shell::NavContext::ModalDialog);

        app.update();

        assert_eq!(
            app.world().resource::<game_shell::NavContextStack>().top(),
            Some(game_shell::NavContext::ModalDialog),
            "the transitional drums publisher must yield to Settings ownership"
        );
    }
}
