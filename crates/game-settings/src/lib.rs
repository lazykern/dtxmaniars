//! Chart-independent application Settings composition.

use bevy::prelude::*;
use game_shell::{despawn_stage, AppState};

pub mod capture;
pub mod draft;
pub mod editor;
pub mod exit;
pub mod kit;
pub mod model;
pub mod navigation;
pub mod pages;
pub mod persistence;
pub mod preview;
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
            .init_resource::<preview::PreviewVolumeState>()
            .add_message::<persistence::ApplySettings>()
            .add_message::<rows::PreviewChanged>()
            .add_plugins(pages::library::plugin)
            .add_plugins(pages::library_import::plugin)
            .add_plugins(navigation::plugin)
            .add_plugins(pages::controls::plugin)
            .add_plugins(kit::plugin)
            .add_plugins(capture::plugin)
            .add_plugins(search::plugin)
            .add_plugins(exit::plugin)
            .add_plugins(editor::plugin)
            .add_plugins(ui::plugin)
            .add_systems(
                Update,
                (
                    persistence::apply_settings_messages.after(exit::handle_exit_choices),
                    pages::controls::refresh_draft_profiles
                        .after(navigation::consume_settings_navigation)
                        .after(persistence::apply_settings_messages),
                    preview::apply_preview_messages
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
        path::{Path, PathBuf},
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
    use game_shell::{
        AppState, CompletedRunContext, EditorReturnTo, EditorSession, NavContext,
        PendingCustomizeTab, RunModifiers, SelectedDifficulty, SelectedSong, TransitionRequest,
    };

    use super::*;

    #[derive(Resource, Debug, Default)]
    struct TransitionHistory(Vec<AppState>);

    #[derive(Resource, Debug, Clone, PartialEq, Eq)]
    struct ChartIsolationSentinel {
        source_path: PathBuf,
        title: String,
    }

    #[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
    struct RunIsolationSentinel {
        autoplay: bool,
        editor_open: bool,
        compact_mode: bool,
        confirmed_difficulty: u8,
        duration_ms: u64,
    }

    fn record_transition_history(
        mut transitions: MessageReader<TransitionRequest>,
        mut history: ResMut<TransitionHistory>,
    ) {
        history
            .0
            .extend(transitions.read().map(|request| request.0));
    }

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

    fn integration_app(storage: session::SettingsStorage, chart_root: &Path) -> App {
        let chart_path = chart_root.join("sentinel-chart.dtx");
        let song_db = dtx_library::SongDb {
            songs: vec![dtx_library::SongInfo {
                path: chart_path.clone(),
                title: "Sentinel chart".into(),
                artist: "Settings isolation".into(),
                bpm: Some(173.0),
                dlevel: Some(88),
                bgm_path: Some(chart_root.join("sentinel.ogg")),
                preview_path: Some(chart_root.join("preview.ogg")),
                preview_is_loopable: true,
                preimage_path: Some(chart_root.join("cover.png")),
            }],
            scan_root: Some(chart_root.to_path_buf()),
            latest_scan: dtx_library::ScanReport {
                directories: 1,
                discovered: 1,
                loaded: 1,
                ..Default::default()
            },
            ..Default::default()
        };
        let chart_sentinel = ChartIsolationSentinel {
            source_path: chart_path,
            title: "Active sentinel chart".into(),
        };
        let run_sentinel = RunIsolationSentinel {
            autoplay: true,
            editor_open: true,
            compact_mode: true,
            confirmed_difficulty: 4,
            duration_ms: 123_456,
        };
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(AppState::Settings)
            .insert_resource(storage)
            .insert_resource(song_db)
            .insert_resource(InputReadiness::default())
            .insert_resource(ActiveInputProfiles::default())
            .insert_resource(ActiveInputIdentity::default())
            .insert_resource(BindResolver::default())
            .insert_resource(LiveBindings::default())
            .insert_resource(dtx_ui::AccessibilityPolicy::default())
            .insert_resource(EditorSession(true))
            .init_resource::<EditorReturnTo>()
            .init_resource::<PendingCustomizeTab>()
            .init_resource::<SelectedSong>()
            .insert_resource(SelectedDifficulty(4))
            .insert_resource(CompletedRunContext::normal(
                0.75,
                RunModifiers { no_fail: true },
            ))
            .insert_resource(chart_sentinel)
            .insert_resource(run_sentinel)
            .init_resource::<TransitionHistory>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<SystemVerbHit>()
            .add_message::<TransitionRequest>()
            .add_plugins(game_shell::navigation::plugin)
            .add_plugins(GameSettingsPlugin)
            .add_systems(Last, record_transition_history);
        app.update();
        app
    }

    fn assert_chart_and_run_sentinels(app: &App, chart_root: &Path) {
        let songs = &app.world().resource::<dtx_library::SongDb>();
        assert_eq!(songs.scan_root.as_deref(), Some(chart_root));
        assert_eq!(songs.songs.len(), 1);
        assert_eq!(songs.songs[0].path, chart_root.join("sentinel-chart.dtx"));
        assert_eq!(
            *app.world().resource::<SelectedDifficulty>(),
            SelectedDifficulty(4)
        );
        assert_eq!(
            *app.world().resource::<CompletedRunContext>(),
            CompletedRunContext::normal(0.75, RunModifiers { no_fail: true })
        );
        assert!(app.world().resource::<EditorSession>().0);
        assert_eq!(
            app.world().resource::<ChartIsolationSentinel>(),
            &ChartIsolationSentinel {
                source_path: chart_root.join("sentinel-chart.dtx"),
                title: "Active sentinel chart".into(),
            }
        );
        assert_eq!(
            *app.world().resource::<RunIsolationSentinel>(),
            RunIsolationSentinel {
                autoplay: true,
                editor_open: true,
                compact_mode: true,
                confirmed_difficulty: 4,
                duration_ms: 123_456,
            }
        );
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::Settings
        );
    }

    fn current_approvals(app: &App) -> Vec<exit::SettingsExitTarget> {
        app.world()
            .resource::<Messages<exit::SettingsExitApproved>>()
            .iter_current_update_messages()
            .map(|approved| approved.0)
            .collect()
    }

    fn current_transitions(app: &App) -> Vec<AppState> {
        app.world().resource::<TransitionHistory>().0.clone()
    }

    fn dirty_all_domains_for_exit(app: &mut App) {
        let mut draft = app.world_mut().resource_mut::<draft::SettingsDraft>();
        draft.config.draft.accessibility.reduce_motion =
            !draft.config.entry.accessibility.reduce_motion;
        let keyboard_name = draft.keyboard_registry.draft.active.clone();
        draft
            .keyboard_registry
            .draft
            .profiles
            .get_mut(&keyboard_name)
            .expect("editable keyboard")
            .add_key(EChannel::Snare, KeyCode::F24);
        let midi_name = draft.midi_registry.draft.active.clone();
        let midi = draft
            .midi_registry
            .draft
            .profiles
            .get_mut(&midi_name)
            .expect("editable MIDI");
        midi.velocity_threshold = if midi.velocity_threshold == 127 {
            126
        } else {
            midi.velocity_threshold + 1
        };
        assert_eq!(draft.dirty_count(), 3);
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

    fn focus_full_layout_action(app: &mut App) {
        let readiness = app.world().resource::<InputReadiness>();
        let draft = app.world().resource::<draft::SettingsDraft>();
        let access = app.world().resource::<session::SettingsAccess>();
        let db = app.world().resource::<dtx_library::SongDb>();
        let rows = pages::runtime_rows(
            model::SettingsPage::Visuals,
            readiness,
            Some(draft),
            Some(access),
            pages::PageRuntime {
                song_db: Some(db),
                ..Default::default()
            },
        );
        let index = rows
            .iter()
            .position(|row| row.id == editor::FULL_LAYOUT_ROW_ID)
            .expect("full layout action");
        *app.world_mut().resource_mut::<state::SettingsState>() = state::SettingsState {
            page: model::SettingsPage::Visuals,
            focus: state::SettingsFocus::Rows { index },
        };
        app.update();
    }

    #[test]
    fn full_plugin_editor_action_routes_keyboard_and_midi_through_dirty_approval() {
        for source in [VerbSource::Keyboard, VerbSource::Midi] {
            let (root, storage) = integration_storage(match source {
                VerbSource::Keyboard => "editor-keyboard",
                VerbSource::Midi => "editor-midi",
            });
            let chart = root.join("sentinel-chart.dtx");
            fs::write(&chart, "#TITLE:Sentinel\n").expect("create chart");
            let mut app = integration_app(storage, &root);
            app.world_mut().resource_mut::<EditorSession>().0 = false;
            focus_full_layout_action(&mut app);

            if source == VerbSource::Midi {
                app.world_mut()
                    .resource_mut::<draft::SettingsDraft>()
                    .config
                    .draft
                    .audio
                    .master_volume = 0.25;
            }
            routed_verb(&mut app, SystemVerb::Confirm, source);

            if source == VerbSource::Midi {
                assert!(app.world().resource::<exit::DirtyExitModal>().open);
                assert_eq!(
                    app.world().resource::<exit::PendingSettingsExit>().0,
                    Some(exit::SettingsExitTarget::FullLayoutEditor)
                );
                assert_eq!(current_transitions(&app), []);
                app.world_mut()
                    .write_message(exit::DirtyExitChoice::DiscardChanges);
                app.update();
            }

            assert_eq!(current_transitions(&app), [AppState::SongLoading]);
            assert_eq!(
                app.world().resource::<PendingCustomizeTab>().0,
                Some(game_shell::CustomizeTab::Widgets)
            );
            assert!(app.world().resource::<EditorSession>().0);
            assert_eq!(
                *app.world().resource::<EditorReturnTo>(),
                EditorReturnTo::Settings
            );
            assert_eq!(
                app.world().resource::<SelectedSong>().0.as_deref(),
                Some(chart.as_path())
            );
            fs::remove_dir_all(root).expect("remove integration storage");
        }
    }

    #[test]
    fn integration_tests_transactional_input_workflow_is_atomic_and_chart_independent() {
        let (root, storage) = integration_storage("transactional-input");
        let retry_keyboard_path = storage.keyboard_registry.clone();
        let keyboard_failure_path = root.join("keyboard-write-failure");
        fs::create_dir_all(&keyboard_failure_path).expect("create deterministic failing target");

        let mut app = integration_app(storage.clone(), &root);

        let draft = app.world().resource::<draft::SettingsDraft>();
        assert_eq!(draft.dirty_domains(), []);
        assert!(draft.active_keyboard_draft().is_some());
        assert!(draft.active_midi_draft().is_some());
        assert!(app.world().resource::<InputReadiness>().keyboard_ready);
        assert_chart_and_run_sentinels(&app, &root);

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

        // PR6 intentionally has no later config pages yet. Exercise the shared Task 3
        // descriptor/row dispatcher directly so this integration test does not
        // invent a PR7 search target while still crossing the production edit
        // boundary.
        let reduce_motion = descriptor(SettingId::ReduceMotion);
        let reduce_motion_row = model::SettingsRow {
            id: model::RowId(reduce_motion.id.key()),
            label: reduce_motion.label.into(),
            value: (reduce_motion.value)(
                &app.world().resource::<draft::SettingsDraft>().config.draft,
            ),
            description: reduce_motion.description.into(),
            keywords: reduce_motion.keywords.to_vec(),
            kind: model::SettingsRowKind::Toggle,
            availability: model::RowAvailability::Enabled,
            source: model::SettingsRowSource::Config(reduce_motion.id),
            preview_effect: model::PreviewEffect::Accessibility,
        };
        let committed_reduce_motion = app
            .world()
            .resource::<draft::SettingsDraft>()
            .config
            .entry
            .accessibility
            .reduce_motion;
        assert_eq!(
            rows::dispatch_row_command(
                &reduce_motion_row,
                rows::RowCommand::Adjust {
                    delta: 1,
                    coarse: false,
                },
                &mut app.world_mut().resource_mut::<draft::SettingsDraft>(),
            ),
            Ok(rows::RowOutcome::Preview(
                model::PreviewEffect::Accessibility
            ))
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
            draft.config.entry.accessibility.reduce_motion,
            committed_reduce_motion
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
        assert_ne!(
            *app.world().resource::<dtx_ui::AccessibilityPolicy>(),
            dtx_ui::AccessibilityPolicy::from(&draft.config.draft.accessibility)
        );
        assert!(!retry_keyboard_path.exists());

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
        assert!(current_approvals(&app).is_empty());
        assert!(current_transitions(&app).is_empty());
        assert_chart_and_run_sentinels(&app, &root);
        {
            let draft = app.world().resource::<draft::SettingsDraft>();
            assert_eq!(dtx_config::load(&storage.config), draft.config.entry);
            assert_eq!(draft.config.entry, draft.config.draft);
            assert_eq!(
                *app.world().resource::<dtx_ui::AccessibilityPolicy>(),
                dtx_ui::AccessibilityPolicy::from(&draft.config.entry.accessibility)
            );
            assert_eq!(draft.midi_registry.entry, draft.midi_registry.draft);
            assert_eq!(
                app.world().resource::<ActiveInputProfiles>().midi,
                dtx_input::resolver::active_midi_profile(&draft.midi_registry.entry)
            );
            assert_eq!(
                app.world().resource::<ActiveInputProfiles>().keyboard,
                dtx_input::resolver::active_keyboard_profile(&draft.keyboard_registry.entry)
            );
            match dtx_input::profiles::load_midi_registry(
                &storage.midi_registry,
                &storage.legacy_bindings,
            ) {
                dtx_input::profiles::RegistryStartup::Ready(registry) => {
                    assert_eq!(registry, draft.midi_registry.entry);
                }
                _ => panic!("saved MIDI registry must reload as ready"),
            }
        }
        assert!(storage.config.is_file());
        assert!(storage.midi_registry.is_file());
        assert!(!retry_keyboard_path.exists());
        assert_eq!(
            app.world()
                .resource::<BindResolver>()
                .system_for_key(KeyCode::KeyQ)
                .count(),
            0
        );

        app.world_mut()
            .resource_mut::<session::SettingsStorage>()
            .keyboard_registry = retry_keyboard_path;
        routed_verb(&mut app, SystemVerb::Confirm, VerbSource::Midi);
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
        assert!(!app.world().resource::<exit::DirtyExitModal>().open);
        assert_eq!(
            current_approvals(&app),
            vec![exit::SettingsExitTarget::Home]
        );
        assert_eq!(current_transitions(&app), vec![AppState::Title]);
        assert_chart_and_run_sentinels(&app, &root);
        match dtx_input::profiles::load_keyboard_registry(
            &storage.keyboard_registry,
            &storage.legacy_bindings,
        ) {
            dtx_input::profiles::RegistryStartup::Ready(registry) => assert_eq!(
                registry,
                app.world()
                    .resource::<draft::SettingsDraft>()
                    .keyboard_registry
                    .entry
            ),
            _ => panic!("retried keyboard registry must reload as ready"),
        }

        // Approval is terminal for this app session. Start a real fresh entry
        // before exercising Keep and Discard so no post-approval input is sent.
        drop(app);
        let mut exit_app = integration_app(storage.clone(), &root);
        dirty_all_domains_for_exit(&mut exit_app);
        routed_verb(&mut exit_app, SystemVerb::Back, VerbSource::Midi);
        assert!(exit_app.world().resource::<exit::DirtyExitModal>().open);
        routed_verb(&mut exit_app, SystemVerb::Back, VerbSource::Midi);
        assert_eq!(
            exit_app
                .world()
                .resource::<draft::SettingsDraft>()
                .dirty_count(),
            3
        );
        assert!(!exit_app.world().resource::<exit::DirtyExitModal>().open);
        assert!(current_approvals(&exit_app).is_empty());
        assert!(current_transitions(&exit_app).is_empty());
        assert_chart_and_run_sentinels(&exit_app, &root);

        routed_verb(&mut exit_app, SystemVerb::Back, VerbSource::Midi);
        assert!(exit_app.world().resource::<exit::DirtyExitModal>().open);
        routed_verb(&mut exit_app, SystemVerb::NavigateDown, VerbSource::Midi);
        assert_eq!(
            exit_app.world().resource::<exit::DirtyExitModal>().selected,
            1
        );
        routed_verb(&mut exit_app, SystemVerb::Confirm, VerbSource::Midi);
        assert_eq!(
            exit_app
                .world()
                .resource::<draft::SettingsDraft>()
                .dirty_count(),
            0
        );
        assert!(!exit_app.world().resource::<exit::DirtyExitModal>().open);
        assert_eq!(
            current_approvals(&exit_app),
            vec![exit::SettingsExitTarget::Home]
        );
        assert_eq!(current_transitions(&exit_app), vec![AppState::Title]);
        assert_chart_and_run_sentinels(&exit_app, &root);

        drop(exit_app);
        fs::remove_dir_all(root).expect("remove integration storage");
    }
}
