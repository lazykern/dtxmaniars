use std::path::PathBuf;

use bevy::prelude::Resource;
use dtx_input::profiles::{
    keyboard_registry, load_keyboard_registry, load_midi_registry, midi_registry, KeyboardProfile,
    MidiProfile, ProfileRegistry, RegistryStartup,
};

use crate::draft::SettingsDraft;

/// Established paths used to load and later persist the three domains.
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct SettingsStorage {
    pub config: PathBuf,
    pub keyboard_registry: PathBuf,
    pub midi_registry: PathBuf,
    pub legacy_bindings: PathBuf,
}

impl Default for SettingsStorage {
    fn default() -> Self {
        Self {
            config: dtx_config::default_path(),
            keyboard_registry: dtx_input::resolver::keyboard_registry_path(),
            midi_registry: dtx_input::resolver::midi_registry_path(),
            legacy_bindings: dtx_input::default_bindings_path(),
        }
    }
}

/// Whether a registry may be mutated during this Settings visit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryAccess {
    Writable,
    ReadOnly { path: PathBuf, reason: String },
}

/// Independent access policy for keyboard and MIDI registries.
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct SettingsAccess {
    pub keyboard: RegistryAccess,
    pub midi: RegistryAccess,
}

/// Persistent, player-presentable recovery notice for this Settings visit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsBanner {
    pub path: PathBuf,
    pub message: String,
}

/// Installed banner collection for the active Settings visit.
#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub struct SettingsBanners(pub Vec<SettingsBanner>);

pub struct LoadedSettingsSession {
    pub draft: SettingsDraft,
    pub access: SettingsAccess,
    pub banners: Vec<SettingsBanner>,
}

fn keyboard_startup(
    startup: RegistryStartup<ProfileRegistry<KeyboardProfile>>,
    path: &std::path::Path,
) -> (
    ProfileRegistry<KeyboardProfile>,
    RegistryAccess,
    Option<SettingsBanner>,
) {
    match startup {
        RegistryStartup::Ready(registry) => (registry, RegistryAccess::Writable, None),
        RegistryStartup::LegacySession {
            registry,
            write_error,
        } => {
            let message = write_error.to_string();
            (
                registry,
                RegistryAccess::ReadOnly {
                    path: path.to_path_buf(),
                    reason: message.clone(),
                },
                Some(SettingsBanner {
                    path: path.to_path_buf(),
                    message,
                }),
            )
        }
        RegistryStartup::ReadOnlyBuiltins(error) => {
            let source_path = error.path().to_path_buf();
            let message = error.to_string();
            (
                keyboard_registry(),
                RegistryAccess::ReadOnly {
                    path: source_path.clone(),
                    reason: message.clone(),
                },
                Some(SettingsBanner {
                    path: source_path,
                    message,
                }),
            )
        }
    }
}

fn midi_startup(
    startup: RegistryStartup<ProfileRegistry<MidiProfile>>,
    path: &std::path::Path,
) -> (
    ProfileRegistry<MidiProfile>,
    RegistryAccess,
    Option<SettingsBanner>,
) {
    match startup {
        RegistryStartup::Ready(registry) => (registry, RegistryAccess::Writable, None),
        RegistryStartup::LegacySession {
            registry,
            write_error,
        } => {
            let message = write_error.to_string();
            (
                registry,
                RegistryAccess::ReadOnly {
                    path: path.to_path_buf(),
                    reason: message.clone(),
                },
                Some(SettingsBanner {
                    path: path.to_path_buf(),
                    message,
                }),
            )
        }
        RegistryStartup::ReadOnlyBuiltins(error) => {
            let source_path = error.path().to_path_buf();
            let message = error.to_string();
            (
                midi_registry(),
                RegistryAccess::ReadOnly {
                    path: source_path.clone(),
                    reason: message.clone(),
                },
                Some(SettingsBanner {
                    path: source_path,
                    message,
                }),
            )
        }
    }
}

/// Load the exact three Settings domains while isolating registry failures.
pub fn load_settings_session(storage: &SettingsStorage) -> LoadedSettingsSession {
    let config = dtx_config::load_with_report(&storage.config);
    let keyboard = load_keyboard_registry(&storage.keyboard_registry, &storage.legacy_bindings);
    let midi = load_midi_registry(&storage.midi_registry, &storage.legacy_bindings);
    let (keyboard, keyboard_access, keyboard_banner) =
        keyboard_startup(keyboard, &storage.keyboard_registry);
    let (midi, midi_access, midi_banner) = midi_startup(midi, &storage.midi_registry);
    let mut banners = Vec::new();
    if let Some(message) = config.warning {
        banners.push(SettingsBanner {
            path: storage.config.clone(),
            message,
        });
    }
    banners.extend(keyboard_banner);
    banners.extend(midi_banner);

    LoadedSettingsSession {
        draft: SettingsDraft::from_entries(config.config, keyboard, midi),
        access: SettingsAccess {
            keyboard: keyboard_access,
            midi: midi_access,
        },
        banners,
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use bevy::prelude::*;
    use dtx_input::{
        profiles::{keyboard_registry, midi_registry, KeyboardProfile},
        KeyCode, SystemVerb,
    };

    use super::*;

    fn fixture_root(name: &str) -> PathBuf {
        std::env::temp_dir()
            .join("dtxmaniars-settings-session-tests")
            .join(std::process::id().to_string())
            .join(name)
    }

    fn fixture_paths(name: &str) -> SettingsStorage {
        let root = fixture_root(name);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("fixture directory creates");
        SettingsStorage {
            config: root.join("config.toml"),
            keyboard_registry: root.join("keyboard-profiles.toml"),
            midi_registry: root.join("midi-profiles.toml"),
            legacy_bindings: root.join("bindings.toml"),
        }
    }

    #[test]
    fn malformed_keyboard_registry_uses_builtins_read_only() {
        let paths = fixture_paths("malformed-keyboard");
        fs::write(&paths.keyboard_registry, "version = ???").expect("fixture writes");

        let loaded = load_settings_session(&paths);

        assert_eq!(loaded.draft.keyboard_registry.entry, keyboard_registry());
        assert!(matches!(
            &loaded.access.keyboard,
            RegistryAccess::ReadOnly { path, .. } if path == &paths.keyboard_registry
        ));
        assert_eq!(loaded.access.midi, RegistryAccess::Writable);
        assert!(loaded.banners.iter().any(|banner| {
            banner.path == paths.keyboard_registry && banner.message.contains("parse")
        }));
    }

    #[test]
    fn malformed_midi_registry_disables_only_midi_mutation() {
        let paths = fixture_paths("malformed-midi");
        fs::write(&paths.midi_registry, "version = ???").expect("fixture writes");

        let loaded = load_settings_session(&paths);

        assert_eq!(loaded.draft.midi_registry.entry, midi_registry());
        assert_eq!(loaded.access.keyboard, RegistryAccess::Writable);
        assert!(matches!(
            &loaded.access.midi,
            RegistryAccess::ReadOnly { path, .. } if path == &paths.midi_registry
        ));
    }

    #[test]
    fn semantic_invalid_config_recovers_cleanly_without_blocking_input_edits() {
        for (name, invalid) in [
            ("nan", {
                let mut config = dtx_config::Config::default();
                config.gameplay.scroll_speed = f32::NAN;
                config
            }),
            ("out-of-range", {
                let mut config = dtx_config::Config::default();
                config.audio.master_volume = 1.5;
                config
            }),
        ] {
            let paths = fixture_paths(&format!("semantic-invalid-config-{name}"));
            dtx_config::save(&paths.config, &invalid)
                .expect("semantic-invalid fixture still serializes");

            let mut loaded = load_settings_session(&paths);

            assert_eq!(loaded.draft.config.entry, dtx_config::Config::default());
            assert_eq!(loaded.draft.config.draft, loaded.draft.config.entry);
            assert_eq!(loaded.draft.dirty_count(), 0);
            assert!(loaded.banners.iter().any(|banner| {
                banner.path == paths.config
                    && banner.message.contains("invalid")
                    && banner.message.contains("using defaults")
            }));

            loaded.draft.keyboard_registry.draft.active = "Draft".into();
            let mut profile = KeyboardProfile::default();
            profile.add_system_key(SystemVerb::Confirm, KeyCode::KeyQ);
            loaded
                .draft
                .keyboard_registry
                .draft
                .profiles
                .insert("Draft".into(), profile);

            assert_eq!(
                loaded.draft.dirty_domains(),
                vec![crate::draft::SettingsDomain::KeyboardRegistry]
            );
            assert_eq!(
                crate::draft::validate_settings_draft_with_paths(
                    &loaded.draft,
                    &paths.keyboard_registry,
                    &paths.midi_registry,
                ),
                Ok(())
            );
        }
    }

    #[test]
    fn malformed_legacy_source_reports_legacy_path_for_both_registries() {
        let paths = fixture_paths("malformed-legacy");
        fs::write(&paths.legacy_bindings, "version = [[[").expect("fixture writes");

        let loaded = load_settings_session(&paths);

        assert!(matches!(
            &loaded.access.keyboard,
            RegistryAccess::ReadOnly { path, .. } if path == &paths.legacy_bindings
        ));
        assert!(matches!(
            &loaded.access.midi,
            RegistryAccess::ReadOnly { path, .. } if path == &paths.legacy_bindings
        ));
        assert_eq!(
            loaded
                .banners
                .iter()
                .filter(|banner| banner.path == paths.legacy_bindings)
                .count(),
            2
        );
        assert!(!loaded.banners.iter().any(|banner| {
            banner.path == paths.keyboard_registry || banner.path == paths.midi_registry
        }));
    }

    #[test]
    fn legacy_migration_write_failure_is_read_only() {
        let paths = fixture_paths("legacy-write-failure");
        dtx_input::save_bindings(&paths.legacy_bindings, &dtx_input::InputBindings::default())
            .expect("legacy writes");
        let blocked = paths
            .config
            .parent()
            .expect("fixture parent")
            .join("blocked");
        fs::write(&blocked, "not a directory").expect("blocker writes");
        let paths = SettingsStorage {
            keyboard_registry: blocked.join("keyboard-profiles.toml"),
            midi_registry: paths.midi_registry,
            ..paths
        };

        let loaded = load_settings_session(&paths);

        assert!(matches!(
            &loaded.access.keyboard,
            RegistryAccess::ReadOnly { path, .. } if path == &paths.keyboard_registry
        ));
        assert!(loaded
            .banners
            .iter()
            .any(|banner| banner.path == paths.keyboard_registry));
    }

    #[test]
    fn entering_settings_installs_a_fresh_session_without_song_or_midi_resources() {
        let paths = fixture_paths("enter");
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Title)
            .init_resource::<game_shell::NavContextStack>()
            .add_message::<game_shell::NavAction>()
            .add_message::<game_shell::TransitionRequest>()
            .insert_resource(paths)
            .add_plugins(crate::GameSettingsPlugin);
        *app.world_mut()
            .resource_mut::<crate::persistence::SettingsSaveStatus>() =
            crate::persistence::SettingsSaveStatus {
                failures: vec![crate::persistence::DomainWriteFailure {
                    domain: crate::draft::SettingsDomain::Config,
                    path: PathBuf::from("stale-config.toml"),
                    message: "stale write failure".into(),
                }],
                last_apply_complete: true,
                ..Default::default()
            };
        app.world_mut()
            .resource_mut::<NextState<game_shell::AppState>>()
            .set(game_shell::AppState::Settings);

        app.update();

        assert!(app
            .world()
            .get_resource::<crate::draft::SettingsDraft>()
            .is_some());
        assert!(app.world().get_resource::<SettingsAccess>().is_some());
        assert!(app.world().get_resource::<SettingsBanners>().is_some());
        assert_eq!(
            *app.world()
                .resource::<crate::persistence::SettingsSaveStatus>(),
            crate::persistence::SettingsSaveStatus::default()
        );
        assert!(app.world().get_resource::<dtx_library::SongDb>().is_none());
        assert!(app
            .world()
            .get_resource::<dtx_input::MidiConnected>()
            .is_none());
    }

    #[test]
    fn entering_settings_resets_only_settings_owned_overlays_and_raw_input() {
        let paths = fixture_paths("enter-overlay-reset");
        let mut stack = game_shell::NavContextStack::default();
        stack.push(game_shell::NavContext::Home);
        stack.push(game_shell::NavContext::ModalDialog);
        stack.push(game_shell::NavContext::BindingCapture);
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Title)
            .insert_resource(stack)
            .insert_resource(dtx_input::RawInputOwned(true))
            .add_message::<game_shell::NavAction>()
            .add_message::<game_shell::TransitionRequest>()
            .insert_resource(paths)
            .add_plugins(crate::GameSettingsPlugin);
        app.world_mut()
            .resource_mut::<NextState<game_shell::AppState>>()
            .set(game_shell::AppState::Settings);

        app.update();

        assert_eq!(
            *app.world().resource::<dtx_input::RawInputOwned>(),
            dtx_input::RawInputOwned(false)
        );
        assert_eq!(
            *app.world().resource::<crate::state::SettingsState>(),
            crate::state::SettingsState::default()
        );
        assert!(app
            .world()
            .get_resource::<crate::draft::SettingsDraft>()
            .is_some());
        assert!(app.world().get_resource::<SettingsAccess>().is_some());
        assert!(app.world().get_resource::<SettingsBanners>().is_some());

        let mut stack = app
            .world_mut()
            .resource_mut::<game_shell::NavContextStack>();
        stack.pop(game_shell::NavContext::SettingsTabs);
        stack.pop(game_shell::NavContext::SettingsRows);
        stack.pop(game_shell::NavContext::SettingsEdit);
        assert_eq!(stack.top(), Some(game_shell::NavContext::Home));
        stack.pop(game_shell::NavContext::Home);
        assert_eq!(
            stack.top(),
            None,
            "Settings overlays must not remain hidden"
        );
    }
}
