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
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    use bevy::input::{keyboard::KeyboardInput, ButtonState};
    use bevy::prelude::*;
    use dtx_config::settings::{descriptor, SettingId};
    use dtx_core::EChannel;
    use dtx_input::{
        ActiveInputIdentity, ActiveInputProfiles, BindResolver, InputReadiness, KeyCode,
        LiveBindings, SystemVerb, SystemVerbHit, VerbSource,
    };
    use game_shell::navigation::NavGuard;
    use game_shell::{AppState, EditorSession, NavContext, TransitionRequest};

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

    fn integration_storage(label: &str) -> (PathBuf, session::SettingsStorage) {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "dtxmaniars-settings-{label}-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("create integration storage");
        let storage = session::SettingsStorage {
            config: root.join("config.toml"),
            keyboard_registry: root.join("keyboard-profiles.toml"),
            midi_registry: root.join("midi-profiles.toml"),
            legacy_bindings: root.join("bindings.toml"),
        };
        (root, storage)
    }

    fn raw_key(key_code: KeyCode, logical_key: bevy::input::keyboard::Key) -> KeyboardInput {
        KeyboardInput {
            key_code,
            logical_key,
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        }
    }

    fn type_search(app: &mut App, text: &str) {
        for character in text.chars() {
            app.world_mut().write_message(raw_key(
                KeyCode::Unidentified(bevy::input::keyboard::NativeKeyCode::Unidentified),
                bevy::input::keyboard::Key::Character(character.to_string().into()),
            ));
        }
        app.update();
    }

    fn routed_verb(app: &mut App, verb: SystemVerb, source: VerbSource) {
        if source == VerbSource::Midi {
            // Publish any focus/context change made by the preceding action
            // before bypassing the test-only MIDI entry grace. Forcing the
            // previous top would be reset by the router's same-frame sync.
            app.update();
            let top = app.world().resource::<game_shell::NavContextStack>().top();
            if let Some(top) = top {
                app.world_mut()
                    .resource_mut::<NavGuard>()
                    .force_ready(top, std::time::Instant::now());
            }
        }
        app.world_mut()
            .write_message(SystemVerbHit { verb, source });
        app.update();
    }

    #[test]
    fn integration_tests_transactional_input_workflow_is_atomic_and_chart_independent() {
        let (root, storage) = integration_storage("transactional-input");
        let retry_keyboard_path = storage.keyboard_registry.clone();
        let keyboard_failure_path = root.join("keyboard-write-failure");
        fs::create_dir_all(&keyboard_failure_path).expect("create deterministic failing target");

        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(AppState::Settings)
            .insert_resource(storage)
            .insert_resource(dtx_library::SongDb::default())
            .insert_resource(InputReadiness::default())
            .insert_resource(ActiveInputProfiles::default())
            .insert_resource(ActiveInputIdentity::default())
            .insert_resource(BindResolver::default())
            .insert_resource(LiveBindings::default())
            .insert_resource(EditorSession::default())
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<SystemVerbHit>()
            .add_message::<TransitionRequest>()
            .add_plugins(game_shell::navigation::plugin)
            .add_plugins(GameSettingsPlugin);
        app.update();

        let draft = app.world().resource::<draft::SettingsDraft>();
        assert_eq!(draft.dirty_domains(), []);
        assert!(draft.active_keyboard_draft().is_some());
        assert!(draft.active_midi_draft().is_some());
        assert!(app.world().resource::<InputReadiness>().keyboard_ready);
        assert!(app
            .world()
            .resource::<dtx_library::SongDb>()
            .songs
            .is_empty());

        app.world_mut()
            .write_message(pages::controls::ActivateProfileRow(model::RowId(
                "controls.profile.duplicate",
            )));
        app.update();
        let editable_keyboard = app
            .world()
            .resource::<draft::SettingsDraft>()
            .keyboard_registry
            .draft
            .active
            .clone();
        assert!(app
            .world()
            .resource::<draft::SettingsDraft>()
            .keyboard_registry
            .draft
            .profiles
            .contains_key(&editable_keyboard));

        app.world_mut().write_message(capture::BeginBindingCapture {
            target: rows::BindingTarget::KeyboardSystem(SystemVerb::Confirm),
            row: model::RowId("controls.system.confirm"),
        });
        app.update();
        assert_eq!(
            app.world().resource::<game_shell::NavContextStack>().top(),
            Some(NavContext::BindingCapture)
        );
        app.world_mut().write_message(raw_key(
            KeyCode::KeyQ,
            bevy::input::keyboard::Key::Character("q".into()),
        ));
        app.update();
        assert!(!app
            .world()
            .resource::<capture::BindingCaptureState>()
            .is_open());
        assert_eq!(
            app.world()
                .resource::<draft::SettingsDraft>()
                .dirty_domains(),
            [draft::SettingsDomain::KeyboardRegistry]
        );
        assert!(app
            .world()
            .resource::<draft::SettingsDraft>()
            .draft_resolver()
            .system_for_key(KeyCode::KeyQ)
            .any(|verb| verb == SystemVerb::Confirm));
        assert_eq!(
            app.world()
                .resource::<BindResolver>()
                .system_for_key(KeyCode::KeyQ)
                .count(),
            0
        );

        app.world_mut()
            .write_message(kit::ActivateKitRow(model::RowId("kit.profile.duplicate")));
        app.update();
        type_search(&mut app, "threshold");
        assert!(app.world().resource::<search::SearchState>().open);
        assert!(app.world().resource::<dtx_input::RawInputOwned>().0);
        routed_verb(&mut app, SystemVerb::Confirm, VerbSource::Midi);
        assert!(!app.world().resource::<search::SearchState>().open);
        assert!(!app.world().resource::<dtx_input::RawInputOwned>().0);
        assert_eq!(
            app.world().resource::<state::SettingsState>().page,
            model::SettingsPage::Kit
        );
        assert_eq!(
            app.world().resource::<model::SettingsDeepLink>().0,
            Some(model::SettingsTarget::row(
                model::SettingsPage::Kit,
                "kit.threshold"
            ))
        );
        app.world_mut()
            .write_message(kit::ActivateKitRow(model::RowId("kit.threshold")));
        app.update();
        assert_eq!(
            app.world().resource::<kit::KitWorkflowState>().mode,
            Some(kit::KitWorkflowMode::Threshold)
        );
        let threshold_before = app
            .world()
            .resource::<draft::SettingsDraft>()
            .active_midi_draft()
            .expect("editable MIDI profile")
            .velocity_threshold;
        app.world_mut()
            .write_message(kit::KitModalAction::Adjust(1));
        app.world_mut().write_message(kit::KitModalAction::Confirm);
        app.update();
        assert_eq!(
            app.world()
                .resource::<draft::SettingsDraft>()
                .active_midi_draft()
                .expect("editable MIDI profile")
                .velocity_threshold,
            threshold_before.saturating_add(1)
        );

        // PR6 intentionally has no Audio page yet. Exercise the shared Task 3
        // descriptor/row dispatcher directly so this integration test does not
        // invent a PR7 search target while still crossing the production edit
        // boundary.
        let master_volume = descriptor(SettingId::MasterVolume);
        let master_volume_row = model::SettingsRow {
            id: model::RowId(master_volume.id.key()),
            label: master_volume.label.into(),
            value: (master_volume.value)(
                &app.world().resource::<draft::SettingsDraft>().config.draft,
            ),
            description: master_volume.description.into(),
            keywords: master_volume.keywords.to_vec(),
            kind: model::SettingsRowKind::Slider,
            availability: model::RowAvailability::Enabled,
            source: model::SettingsRowSource::Config(master_volume.id),
            preview_effect: model::PreviewEffect::Volume,
        };
        let committed_master_volume = app
            .world()
            .resource::<draft::SettingsDraft>()
            .config
            .entry
            .audio
            .master_volume;
        assert_eq!(
            rows::dispatch_row_command(
                &master_volume_row,
                rows::RowCommand::Adjust {
                    delta: -1,
                    coarse: false,
                },
                &mut app.world_mut().resource_mut::<draft::SettingsDraft>(),
            ),
            Ok(rows::RowOutcome::Preview(model::PreviewEffect::Volume))
        );
        assert_eq!(
            app.world()
                .resource::<draft::SettingsDraft>()
                .dirty_domains(),
            [
                draft::SettingsDomain::Config,
                draft::SettingsDomain::KeyboardRegistry,
                draft::SettingsDomain::MidiRegistry,
            ]
        );
        let draft = app.world().resource::<draft::SettingsDraft>();
        assert_eq!(
            draft.config.entry.audio.master_volume,
            committed_master_volume
        );
        assert_eq!(
            app.world().resource::<ActiveInputProfiles>().midi,
            dtx_input::resolver::active_midi_profile(&draft.midi_registry.entry)
        );
        assert_eq!(
            app.world()
                .resource::<BindResolver>()
                .system_for_key(KeyCode::KeyQ)
                .count(),
            0
        );

        app.world_mut()
            .resource_mut::<session::SettingsStorage>()
            .keyboard_registry = keyboard_failure_path;
        routed_verb(&mut app, SystemVerb::Back, VerbSource::Midi);
        routed_verb(&mut app, SystemVerb::Back, VerbSource::Midi);
        assert!(app.world().resource::<exit::DirtyExitModal>().open);
        routed_verb(&mut app, SystemVerb::NavigateUp, VerbSource::Midi);
        assert_eq!(app.world().resource::<exit::DirtyExitModal>().selected, 2);
        routed_verb(&mut app, SystemVerb::Confirm, VerbSource::Midi);
        assert_eq!(
            app.world()
                .resource::<draft::SettingsDraft>()
                .dirty_domains(),
            [draft::SettingsDomain::KeyboardRegistry]
        );
        assert_eq!(
            app.world()
                .resource::<persistence::SettingsSaveStatus>()
                .failures[0]
                .domain,
            draft::SettingsDomain::KeyboardRegistry
        );
        assert!(app.world().resource::<exit::DirtyExitModal>().open);
        assert!(!app.world().resource::<exit::DirtyExitModal>().apply_waiting);
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Settings
        );

        app.world_mut()
            .resource_mut::<session::SettingsStorage>()
            .keyboard_registry = retry_keyboard_path;
        app.world_mut().write_message(persistence::ApplySettings);
        app.update();
        assert_eq!(
            app.world()
                .resource::<draft::SettingsDraft>()
                .dirty_domains(),
            []
        );
        assert!(app
            .world()
            .resource::<BindResolver>()
            .system_for_key(KeyCode::KeyQ)
            .any(|verb| verb == SystemVerb::Confirm));

        routed_verb(&mut app, SystemVerb::Back, VerbSource::Midi);
        assert!(!app.world().resource::<exit::DirtyExitModal>().open);
        {
            let mut draft = app.world_mut().resource_mut::<draft::SettingsDraft>();
            draft.config.draft.audio.master_volume = 0.15;
            let keyboard_name = draft.keyboard_registry.draft.active.clone();
            draft
                .keyboard_registry
                .draft
                .profiles
                .get_mut(&keyboard_name)
                .expect("editable keyboard")
                .add_key(EChannel::Snare, KeyCode::F24);
            let midi_name = draft.midi_registry.draft.active.clone();
            draft
                .midi_registry
                .draft
                .profiles
                .get_mut(&midi_name)
                .expect("editable MIDI")
                .velocity_threshold = threshold_before;
        }
        assert_eq!(
            app.world().resource::<draft::SettingsDraft>().dirty_count(),
            3
        );
        routed_verb(&mut app, SystemVerb::Back, VerbSource::Midi);
        assert!(app.world().resource::<exit::DirtyExitModal>().open);
        routed_verb(&mut app, SystemVerb::NavigateDown, VerbSource::Midi);
        assert_eq!(app.world().resource::<exit::DirtyExitModal>().selected, 1);
        routed_verb(&mut app, SystemVerb::Confirm, VerbSource::Midi);
        assert_eq!(
            app.world().resource::<draft::SettingsDraft>().dirty_count(),
            0
        );
        assert!(!app.world().resource::<exit::DirtyExitModal>().open);
        assert!(app
            .world()
            .resource::<Messages<exit::SettingsExitApproved>>()
            .iter_current_update_messages()
            .any(|approved| approved.0 == exit::SettingsExitTarget::Home));
        assert_eq!(
            app.world()
                .resource::<Messages<TransitionRequest>>()
                .iter_current_update_messages()
                .map(|request| request.0)
                .collect::<Vec<_>>(),
            vec![AppState::Title]
        );
        assert!(!app.world().resource::<EditorSession>().0);
        assert!(app
            .world()
            .resource::<dtx_library::SongDb>()
            .songs
            .is_empty());
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Settings
        );

        fs::remove_dir_all(root).expect("remove integration storage");
    }
}
