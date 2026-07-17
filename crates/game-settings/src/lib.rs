//! Chart-independent application Settings composition.

use bevy::prelude::*;
use game_shell::{despawn_stage, AppState};

pub mod capture;
pub mod draft;
pub mod exit;
pub mod kit;
pub mod model;
pub mod navigation;
pub mod pages;
pub mod persistence;
pub mod rows;
pub mod search;
pub mod session;
pub mod state;
pub mod ui;

/// Marker for entities owned by the Settings screen lifecycle.
#[derive(Component)]
pub struct SettingsEntity;

/// Registers the Settings state lifecycle without requiring chart or device
/// resources.
pub struct GameSettingsPlugin;

impl Plugin for GameSettingsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<state::SettingsState>()
            .init_resource::<model::SettingsDeepLink>()
            .init_resource::<model::SettingsDraftProfiles>()
            .init_resource::<model::AvailableMidiPorts>()
            .init_resource::<rows::SettingsEditSnapshot>()
            .init_resource::<session::SettingsStorage>()
            .init_resource::<persistence::SettingsSaveStatus>()
            .add_message::<persistence::ApplySettings>()
            .add_message::<rows::PreviewChanged>()
            .add_plugins(navigation::plugin)
            .add_plugins(pages::controls::plugin)
            .add_plugins(kit::plugin)
            .add_plugins(capture::plugin)
            .add_plugins(search::plugin)
            .add_plugins(exit::plugin)
            .add_plugins(ui::plugin)
            .add_systems(
                Update,
                (
                    persistence::apply_settings_messages.after(exit::handle_exit_choices),
                    pages::controls::refresh_draft_profiles
                        .after(navigation::consume_settings_navigation)
                        .after(persistence::apply_settings_messages),
                    rows::apply_preview_messages
                        .in_set(rows::SettingsPreviewApplySet)
                        .after(navigation::consume_settings_navigation)
                        .after(persistence::apply_settings_messages)
                        .before(game_shell::PromptSourceSyncSet)
                        .before(dtx_ui::widget::nav_legend::PromptBarUpdateSet)
                        .before(dtx_ui::SemanticTypographyUpdate),
                ),
            )
            .add_systems(
                OnEnter(AppState::Settings),
                (state::enter_settings, ui::spawn_settings_shell).chain(),
            )
            .add_systems(
                OnExit(AppState::Settings),
                (
                    search::cleanup_search,
                    capture::cleanup_capture,
                    pages::controls::cleanup_profile_workflow,
                    kit::cleanup_kit,
                    exit::cleanup_exit,
                    navigation::clear_settings_contexts,
                    despawn_stage::<SettingsEntity>,
                ),
            );
    }
}

#[cfg(test)]
mod tests {
    use bevy::prelude::*;

    use super::*;

    #[test]
    fn plugin_builds_without_songdb_or_midi() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<game_shell::NavContextStack>()
            .add_message::<game_shell::NavAction>()
            .add_message::<game_shell::TransitionRequest>()
            .add_plugins(GameSettingsPlugin);

        app.update();

        assert!(app.world().get_resource::<state::SettingsState>().is_some());
        assert!(app
            .world()
            .get_resource::<model::SettingsDeepLink>()
            .is_some());
        assert!(app.world().get_resource::<dtx_library::SongDb>().is_none());
        assert!(app
            .world()
            .get_resource::<dtx_input::MidiConnected>()
            .is_none());
        assert!(app
            .world()
            .get_resource::<dtx_input::ActiveInputProfiles>()
            .is_none());
        assert!(app
            .world()
            .get_resource::<dtx_input::InputReadiness>()
            .is_none());
    }

    #[test]
    fn settings_entities_are_removed_on_exit() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<game_shell::NavContextStack>()
            .add_message::<game_shell::NavAction>()
            .add_message::<game_shell::TransitionRequest>()
            .add_plugins(GameSettingsPlugin);
        app.update();
        let entity = app.world_mut().spawn(SettingsEntity).id();

        app.world_mut()
            .resource_mut::<NextState<game_shell::AppState>>()
            .set(game_shell::AppState::Title);
        app.update();

        assert!(app.world().get_entity(entity).is_err());
        assert_eq!(
            app.world_mut()
                .query_filtered::<Entity, With<dtx_ui::widget::nav_legend::PromptProfileOverride>>()
                .iter(app.world())
                .count(),
            0
        );
    }
}
