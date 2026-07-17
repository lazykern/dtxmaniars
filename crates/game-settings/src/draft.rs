use std::path::Path;

use bevy::prelude::Resource;
use dtx_config::{settings::validate_config, Config};
use dtx_input::{
    profiles::{
        keyboard_builtins, midi_builtins, validate_keyboard_bindings, validate_keyboard_registry,
        validate_midi_bindings, validate_midi_registry, KeyboardProfile, MidiProfile,
        ProfileRegistry,
    },
    resolver::{active_keyboard_profile, active_midi_profile},
    BindResolver,
};

use crate::model::RowId;

/// Entry and editable snapshots for one persistence domain.
#[derive(Debug, Clone, PartialEq)]
pub struct Domain<T> {
    pub entry: T,
    pub draft: T,
}

impl<T: Clone> Domain<T> {
    fn new(entry: T) -> Self {
        Self {
            draft: entry.clone(),
            entry,
        }
    }

    fn discard(&mut self) {
        self.draft = self.entry.clone();
    }
}

/// The exact three independently persisted Settings domains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsDomain {
    Config,
    KeyboardRegistry,
    MidiRegistry,
}

/// Complete chart-independent Settings transaction snapshot.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct SettingsDraft {
    pub config: Domain<Config>,
    pub keyboard_registry: Domain<ProfileRegistry<KeyboardProfile>>,
    pub midi_registry: Domain<ProfileRegistry<MidiProfile>>,
}

impl SettingsDraft {
    pub fn from_entries(
        config: Config,
        keyboard_registry: ProfileRegistry<KeyboardProfile>,
        midi_registry: ProfileRegistry<MidiProfile>,
    ) -> Self {
        Self {
            config: Domain::new(config),
            keyboard_registry: Domain::new(keyboard_registry),
            midi_registry: Domain::new(midi_registry),
        }
    }

    pub fn dirty_count(&self) -> usize {
        self.dirty_domains().len()
    }

    pub fn dirty_domains(&self) -> Vec<SettingsDomain> {
        let mut domains = Vec::with_capacity(3);
        if self.config.entry != self.config.draft {
            domains.push(SettingsDomain::Config);
        }
        if self.keyboard_registry.entry != self.keyboard_registry.draft {
            domains.push(SettingsDomain::KeyboardRegistry);
        }
        if self.midi_registry.entry != self.midi_registry.draft {
            domains.push(SettingsDomain::MidiRegistry);
        }
        domains
    }

    pub fn discard_all(&mut self) {
        self.config.discard();
        self.keyboard_registry.discard();
        self.midi_registry.discard();
    }

    pub fn active_keyboard_draft(&self) -> Option<KeyboardProfile> {
        self.keyboard_registry
            .draft
            .profiles
            .get(&self.keyboard_registry.draft.active)
            .cloned()
            .or_else(|| {
                keyboard_builtins()
                    .get(&self.keyboard_registry.draft.active)
                    .cloned()
            })
    }

    pub fn active_midi_draft(&self) -> Option<MidiProfile> {
        self.midi_registry
            .draft
            .profiles
            .get(&self.midi_registry.draft.active)
            .cloned()
            .or_else(|| {
                midi_builtins()
                    .get(&self.midi_registry.draft.active)
                    .cloned()
            })
    }

    /// Build local lookup tables from drafts without changing global routing.
    pub fn draft_resolver(&self) -> BindResolver {
        BindResolver::from_profiles(
            &active_keyboard_profile(&self.keyboard_registry.draft),
            &active_midi_profile(&self.midi_registry.draft),
        )
    }
}

/// Player-presentable validation failure associated with one domain and row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainValidationError {
    pub domain: SettingsDomain,
    pub row: Option<RowId>,
    pub message: String,
}

/// Validate all three drafts without performing any writes.
pub fn validate_settings_draft(value: &SettingsDraft) -> Result<(), Vec<DomainValidationError>> {
    validate_settings_draft_with_paths(
        value,
        &dtx_input::resolver::keyboard_registry_path(),
        &dtx_input::resolver::midi_registry_path(),
    )
}

/// Validate all three drafts against caller-owned registry paths. Apply passes
/// the paths from its storage contract so errors name the files the attempted
/// transaction would use, without making drafts depend on session ownership.
pub fn validate_settings_draft_with_paths(
    value: &SettingsDraft,
    keyboard_path: &Path,
    midi_path: &Path,
) -> Result<(), Vec<DomainValidationError>> {
    let mut errors = Vec::new();

    if let Err(config_errors) = validate_config(&value.config.draft) {
        errors.extend(
            config_errors
                .into_iter()
                .map(|error| DomainValidationError {
                    domain: SettingsDomain::Config,
                    row: Some(RowId(error.id.key())),
                    message: error.message,
                }),
        );
    }

    if let Err(error) = validate_keyboard_registry(keyboard_path, &value.keyboard_registry.draft) {
        errors.push(DomainValidationError {
            domain: SettingsDomain::KeyboardRegistry,
            row: None,
            message: error.to_string(),
        });
    } else if let Err(error) = validate_keyboard_bindings(&value.keyboard_registry.draft) {
        errors.push(DomainValidationError {
            domain: SettingsDomain::KeyboardRegistry,
            row: None,
            message: error.to_string(),
        });
    }

    if let Err(error) = validate_midi_registry(midi_path, &value.midi_registry.draft) {
        errors.push(DomainValidationError {
            domain: SettingsDomain::MidiRegistry,
            row: None,
            message: error.to_string(),
        });
    } else if let Err(error) = validate_midi_bindings(&value.midi_registry.draft) {
        errors.push(DomainValidationError {
            domain: SettingsDomain::MidiRegistry,
            row: None,
            message: error.to_string(),
        });
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use bevy::input::keyboard::KeyCode;
    use dtx_config::Config;
    use dtx_core::EChannel;
    use dtx_input::{
        profiles::{keyboard_registry, midi_registry, KeyboardProfile},
        SystemVerb,
    };

    use super::*;

    #[test]
    fn dirty_count_counts_domains_not_rows() {
        let mut draft =
            SettingsDraft::from_entries(Config::default(), keyboard_registry(), midi_registry());
        draft.config.draft.audio.master_volume = 0.1;
        draft.config.draft.audio.bgm_volume = 0.2;
        draft.keyboard_registry.draft.active = "missing".into();

        assert_eq!(draft.dirty_count(), 2);
        assert_eq!(
            draft.dirty_domains(),
            vec![SettingsDomain::Config, SettingsDomain::KeyboardRegistry]
        );
    }

    #[test]
    fn discard_all_restores_every_domain() {
        let mut draft =
            SettingsDraft::from_entries(Config::default(), keyboard_registry(), midi_registry());
        draft.config.draft.audio.master_volume = 0.1;
        draft.keyboard_registry.draft.active = "missing".into();
        draft.midi_registry.draft.active = "missing".into();

        draft.discard_all();

        assert_eq!(draft.dirty_count(), 0);
        assert_eq!(draft.config.draft, draft.config.entry);
        assert_eq!(draft.keyboard_registry.draft, draft.keyboard_registry.entry);
        assert_eq!(draft.midi_registry.draft, draft.midi_registry.entry);
    }

    #[test]
    fn draft_resolver_sees_unsaved_confirm_key() {
        let mut keyboard = keyboard_registry();
        keyboard.active = "Draft".into();
        let mut profile = KeyboardProfile::default();
        profile.add_system_key(SystemVerb::Confirm, KeyCode::KeyQ);
        keyboard.profiles.insert("Draft".into(), profile);
        let draft = SettingsDraft::from_entries(Config::default(), keyboard, midi_registry());

        let resolver = draft.draft_resolver();

        assert!(resolver
            .system_for_key(KeyCode::KeyQ)
            .any(|verb| verb == SystemVerb::Confirm));
    }

    #[test]
    fn live_system_lane_collision_is_rejected_and_menu_sharing_is_allowed() {
        let mut keyboard = keyboard_registry();
        keyboard.active = "Draft".into();
        let mut profile = KeyboardProfile::default();
        profile.add_key(EChannel::Snare, KeyCode::KeyQ);
        profile.add_system_key(SystemVerb::Pause, KeyCode::KeyQ);
        keyboard.profiles.insert("Draft".into(), profile);
        let colliding =
            SettingsDraft::from_entries(Config::default(), keyboard.clone(), midi_registry());

        let errors = validate_settings_draft(&colliding).expect_err("collision must fail");
        assert!(errors.iter().any(|error| {
            error.domain == SettingsDomain::KeyboardRegistry
                && error.message.contains("KeyQ")
                && error.message.contains("Snare")
        }));

        let profile = keyboard
            .profiles
            .get_mut("Draft")
            .expect("test profile exists");
        profile.system.remove(&SystemVerb::Pause);
        profile.add_system_key(SystemVerb::Confirm, KeyCode::KeyQ);
        let shared_menu = SettingsDraft::from_entries(Config::default(), keyboard, midi_registry());

        assert_eq!(validate_settings_draft(&shared_menu), Ok(()));
        assert_eq!(
            shared_menu.active_keyboard_draft().map(|profile| {
                profile
                    .map
                    .get(&EChannel::Snare)
                    .is_some_and(|keys| keys.contains(&KeyCode::KeyQ))
            }),
            Some(true)
        );
        assert_eq!(
            shared_menu
                .active_midi_draft()
                .map(|profile| profile.port.clone()),
            Some(None)
        );
    }

    #[test]
    fn aggregate_registry_validation_reports_the_supplied_storage_paths() {
        let mut draft =
            SettingsDraft::from_entries(Config::default(), keyboard_registry(), midi_registry());
        draft.keyboard_registry.draft.active = "missing-keyboard".into();
        draft.midi_registry.draft.active = "missing-midi".into();
        let keyboard_path = Path::new("/custom/settings/keyboard.toml");
        let midi_path = Path::new("/custom/settings/midi.toml");

        let errors = validate_settings_draft_with_paths(&draft, keyboard_path, midi_path)
            .expect_err("invalid registries must fail");

        assert!(errors.iter().any(|error| {
            error.domain == SettingsDomain::KeyboardRegistry
                && error.message.contains(&keyboard_path.display().to_string())
        }));
        assert!(errors.iter().any(|error| {
            error.domain == SettingsDomain::MidiRegistry
                && error.message.contains(&midi_path.display().to_string())
        }));
        assert!(!errors.iter().any(|error| {
            error.message.contains(
                &dtx_input::resolver::keyboard_registry_path()
                    .display()
                    .to_string(),
            ) || error.message.contains(
                &dtx_input::resolver::midi_registry_path()
                    .display()
                    .to_string(),
            )
        }));
    }
}
