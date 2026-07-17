use std::path::{Path, PathBuf};

use bevy::prelude::*;
use dtx_config::Config;
use dtx_input::{
    profiles::{
        save_keyboard_registry, save_midi_registry, KeyboardProfile, MidiProfile, ProfileRegistry,
    },
    resolver::{active_keyboard_profile, active_midi_profile, compose_bindings},
    ActiveInputIdentity, ActiveInputProfiles, BindResolver, LiveBindings,
};
use dtx_ui::AccessibilityPolicy;
use game_shell::PromptSourcePreference;

use crate::{
    draft::{
        validate_settings_draft_with_paths, DomainValidationError, SettingsDomain, SettingsDraft,
    },
    session::{RegistryAccess, SettingsAccess, SettingsStorage},
};

/// Persistence boundary used by Settings transactions and deterministic tests.
pub trait SettingsPersistence {
    fn save_config(&mut self, path: &Path, value: &Config) -> Result<(), String>;
    fn save_keyboard(
        &mut self,
        path: &Path,
        value: &ProfileRegistry<KeyboardProfile>,
    ) -> Result<(), String>;
    fn save_midi(
        &mut self,
        path: &Path,
        value: &ProfileRegistry<MidiProfile>,
    ) -> Result<(), String>;
}

/// Production persistence adapter. Each delegated helper atomically replaces
/// its own file, so one domain cannot leave a partially written file.
#[derive(Debug, Default, Clone, Copy)]
pub struct DiskSettingsPersistence;

impl SettingsPersistence for DiskSettingsPersistence {
    fn save_config(&mut self, path: &Path, value: &Config) -> Result<(), String> {
        dtx_config::save(path, value).map_err(|error| error.to_string())
    }

    fn save_keyboard(
        &mut self,
        path: &Path,
        value: &ProfileRegistry<KeyboardProfile>,
    ) -> Result<(), String> {
        save_keyboard_registry(path, value).map_err(|error| error.to_string())
    }

    fn save_midi(
        &mut self,
        path: &Path,
        value: &ProfileRegistry<MidiProfile>,
    ) -> Result<(), String> {
        save_midi_registry(path, value).map_err(|error| error.to_string())
    }
}

/// One dirty domain that could not be atomically replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainWriteFailure {
    pub domain: SettingsDomain,
    pub path: PathBuf,
    pub message: String,
}

/// Truthful outcome of one Apply request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyReport {
    ValidationFailed(Vec<DomainValidationError>),
    Written {
        saved: Vec<SettingsDomain>,
        failed: Vec<DomainWriteFailure>,
    },
}

impl ApplyReport {
    pub fn saved(&self) -> &[SettingsDomain] {
        match self {
            Self::ValidationFailed(_) => &[],
            Self::Written { saved, .. } => saved,
        }
    }

    pub fn failures(&self) -> &[DomainWriteFailure] {
        match self {
            Self::ValidationFailed(_) => &[],
            Self::Written { failed, .. } => failed,
        }
    }

    pub fn is_complete(&self) -> bool {
        matches!(self, Self::Written { failed, .. } if failed.is_empty())
    }
}

/// Validate every draft before the first write, then independently persist
/// dirty domains in stable enum order. Successful domains fold immediately;
/// failed domains remain dirty for a narrow retry.
pub fn apply_settings(
    draft: &mut SettingsDraft,
    access: &SettingsAccess,
    storage: &SettingsStorage,
    persistence: &mut impl SettingsPersistence,
) -> ApplyReport {
    if let Err(errors) = validate_settings_draft_with_paths(
        draft,
        &storage.keyboard_registry,
        &storage.midi_registry,
    ) {
        return ApplyReport::ValidationFailed(errors);
    }

    let dirty = draft.dirty_domains();
    let mut saved = Vec::with_capacity(dirty.len());
    let mut failed = Vec::new();

    for domain in dirty {
        let result = match domain {
            SettingsDomain::Config => persistence
                .save_config(&storage.config, &draft.config.draft)
                .map_err(|message| (storage.config.clone(), message)),
            SettingsDomain::KeyboardRegistry => match &access.keyboard {
                RegistryAccess::Writable => persistence
                    .save_keyboard(&storage.keyboard_registry, &draft.keyboard_registry.draft)
                    .map_err(|message| (storage.keyboard_registry.clone(), message)),
                RegistryAccess::ReadOnly { path, reason } => Err((path.clone(), reason.clone())),
            },
            SettingsDomain::MidiRegistry => match &access.midi {
                RegistryAccess::Writable => persistence
                    .save_midi(&storage.midi_registry, &draft.midi_registry.draft)
                    .map_err(|message| (storage.midi_registry.clone(), message)),
                RegistryAccess::ReadOnly { path, reason } => Err((path.clone(), reason.clone())),
            },
        };

        match result {
            Ok(()) => {
                match domain {
                    SettingsDomain::Config => draft.config.entry = draft.config.draft.clone(),
                    SettingsDomain::KeyboardRegistry => {
                        draft.keyboard_registry.entry = draft.keyboard_registry.draft.clone();
                    }
                    SettingsDomain::MidiRegistry => {
                        draft.midi_registry.entry = draft.midi_registry.draft.clone();
                    }
                }
                saved.push(domain);
            }
            Err((path, message)) => failed.push(DomainWriteFailure {
                domain,
                path,
                message,
            }),
        }
    }

    ApplyReport::Written { saved, failed }
}

/// Rebuild committed runtime resources only from successfully persisted entry
/// snapshots. Failed drafts cannot leak into routing or presentation policy.
#[allow(clippy::too_many_arguments)]
pub fn sync_committed_runtime(
    draft: &SettingsDraft,
    policy: &mut AccessibilityPolicy,
    prompt: &mut PromptSourcePreference,
    profiles: &mut ActiveInputProfiles,
    identity: &mut ActiveInputIdentity,
    resolver: &mut BindResolver,
    live: &mut LiveBindings,
) {
    sync_available_committed_runtime(
        draft,
        Some(policy),
        Some(prompt),
        Some(profiles),
        Some(identity),
        Some(resolver),
        Some(live),
    );
}

fn sync_committed_input(
    draft: &SettingsDraft,
    profiles: &mut ActiveInputProfiles,
    identity: &mut ActiveInputIdentity,
    resolver: &mut BindResolver,
    live: &mut LiveBindings,
) {
    let keyboard = active_keyboard_profile(&draft.keyboard_registry.entry);
    let midi = active_midi_profile(&draft.midi_registry.entry);
    let configured_midi_port = midi.port.clone();
    let connected_midi_port = identity.connected_midi_port.take().filter(|connected| {
        configured_midi_port.as_deref().is_some_and(|configured| {
            dtx_input::midi::configured_port_matches(configured, connected)
        })
    });

    *profiles = ActiveInputProfiles { keyboard, midi };
    *identity = ActiveInputIdentity {
        keyboard_profile: draft.keyboard_registry.entry.active.clone(),
        midi_profile: draft.midi_registry.entry.active.clone(),
        configured_midi_port,
        connected_midi_port,
    };
    *resolver = BindResolver::from_profiles(&profiles.keyboard, &profiles.midi);
    live.0 = compose_bindings(&profiles.keyboard, &profiles.midi);
}

#[allow(clippy::too_many_arguments)]
fn sync_available_committed_runtime(
    draft: &SettingsDraft,
    policy: Option<&mut AccessibilityPolicy>,
    prompt: Option<&mut PromptSourcePreference>,
    profiles: Option<&mut ActiveInputProfiles>,
    identity: Option<&mut ActiveInputIdentity>,
    resolver: Option<&mut BindResolver>,
    live: Option<&mut LiveBindings>,
) {
    if let Some(policy) = policy {
        *policy = AccessibilityPolicy::from(&draft.config.entry.accessibility);
    }
    if let Some(prompt) = prompt {
        *prompt = PromptSourcePreference::from(draft.config.entry.accessibility.prompt_source);
    }
    if let (Some(profiles), Some(identity), Some(resolver), Some(live)) =
        (profiles, identity, resolver, live)
    {
        sync_committed_input(draft, profiles, identity, resolver, live);
    }
}

/// Requests persistence of every currently dirty Settings domain.
#[derive(Message, Debug, Clone, Copy)]
pub struct ApplySettings;

/// Player-presentable result of the latest Apply request.
#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub struct SettingsSaveStatus {
    pub validation: Vec<DomainValidationError>,
    pub failures: Vec<DomainWriteFailure>,
    pub last_apply_complete: bool,
}

pub fn unsaved_domains_copy(draft: &SettingsDraft) -> String {
    format!("{} unsaved domains", draft.dirty_count())
}

pub fn save_status_copy(draft: &SettingsDraft, status: &SettingsSaveStatus) -> String {
    let mut copy = unsaved_domains_copy(draft);
    for error in &status.validation {
        copy.push_str(&format!("\n{:?}: {}", error.domain, error.message));
    }
    for failure in &status.failures {
        copy.push_str(&format!(
            "\n{:?} at {}: {}",
            failure.domain,
            failure.path.display(),
            failure.message
        ));
    }
    copy
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_settings_messages(
    mut requests: MessageReader<ApplySettings>,
    mut draft: Option<ResMut<SettingsDraft>>,
    access: Option<Res<SettingsAccess>>,
    storage: Res<SettingsStorage>,
    mut status: ResMut<SettingsSaveStatus>,
    mut policy: Option<ResMut<AccessibilityPolicy>>,
    mut prompt: Option<ResMut<PromptSourcePreference>>,
    mut profiles: Option<ResMut<ActiveInputProfiles>>,
    mut identity: Option<ResMut<ActiveInputIdentity>>,
    mut resolver: Option<ResMut<BindResolver>>,
    mut live: Option<ResMut<LiveBindings>>,
    mut previews: Option<MessageWriter<crate::rows::PreviewChanged>>,
) {
    if requests.read().count() == 0 {
        return;
    }
    let (Some(draft), Some(access)) = (draft.as_deref_mut(), access.as_deref()) else {
        return;
    };
    let mut persistence = DiskSettingsPersistence;
    let report = apply_settings(draft, access, &storage, &mut persistence);
    *status = match &report {
        ApplyReport::ValidationFailed(validation) => SettingsSaveStatus {
            validation: validation.clone(),
            failures: Vec::new(),
            last_apply_complete: false,
        },
        ApplyReport::Written { failed, .. } => SettingsSaveStatus {
            validation: Vec::new(),
            failures: failed.clone(),
            last_apply_complete: report.is_complete(),
        },
    };

    sync_available_committed_runtime(
        draft,
        policy.as_deref_mut(),
        prompt.as_deref_mut(),
        profiles.as_deref_mut(),
        identity.as_deref_mut(),
        resolver.as_deref_mut(),
        live.as_deref_mut(),
    );
    if let Some(previews) = previews.as_mut() {
        previews.write_batch(crate::rows::restore_entry_previews(draft));
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf};

    use bevy::input::keyboard::KeyCode;
    use dtx_config::{Config, PromptSourceMode};
    use dtx_input::{
        profiles::{
            keyboard_registry, midi_registry, KeyboardProfile, MidiProfile, ProfileRegistry,
        },
        ActiveInputIdentity, ActiveInputProfiles, BindResolver, LiveBindings, SystemVerb,
    };
    use dtx_ui::AccessibilityPolicy;
    use game_shell::{InputSource, PromptSourcePreference};

    use super::*;
    use crate::{
        draft::{SettingsDomain, SettingsDraft},
        session::{RegistryAccess, SettingsAccess, SettingsStorage},
    };

    #[derive(Default)]
    struct RecordingPersistence {
        calls: Vec<SettingsDomain>,
        failures: Vec<SettingsDomain>,
    }

    impl RecordingPersistence {
        fn failing(domain: SettingsDomain) -> Self {
            Self {
                calls: Vec::new(),
                failures: vec![domain],
            }
        }

        fn clear_failures_and_calls(&mut self) {
            self.calls.clear();
            self.failures.clear();
        }

        fn record(&mut self, domain: SettingsDomain) -> Result<(), String> {
            self.calls.push(domain);
            if self.failures.contains(&domain) {
                Err(format!("recorded {domain:?} failure"))
            } else {
                Ok(())
            }
        }
    }

    impl SettingsPersistence for RecordingPersistence {
        fn save_config(&mut self, _path: &std::path::Path, _value: &Config) -> Result<(), String> {
            self.record(SettingsDomain::Config)
        }

        fn save_keyboard(
            &mut self,
            _path: &std::path::Path,
            _value: &ProfileRegistry<KeyboardProfile>,
        ) -> Result<(), String> {
            self.record(SettingsDomain::KeyboardRegistry)
        }

        fn save_midi(
            &mut self,
            _path: &std::path::Path,
            _value: &ProfileRegistry<MidiProfile>,
        ) -> Result<(), String> {
            self.record(SettingsDomain::MidiRegistry)
        }
    }

    fn paths(name: &str) -> SettingsStorage {
        let root = std::env::temp_dir()
            .join("dtxmaniars-settings-persistence-tests")
            .join(std::process::id().to_string())
            .join(name);
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("fixture directory creates");
        SettingsStorage {
            config: root.join("config.toml"),
            keyboard_registry: root.join("keyboard-profiles.toml"),
            midi_registry: root.join("midi-profiles.toml"),
            legacy_bindings: root.join("bindings.toml"),
        }
    }

    fn writable_access() -> SettingsAccess {
        SettingsAccess {
            keyboard: RegistryAccess::Writable,
            midi: RegistryAccess::Writable,
        }
    }

    fn fixture_draft() -> SettingsDraft {
        SettingsDraft::from_entries(Config::default(), keyboard_registry(), midi_registry())
    }

    fn three_dirty_domains() -> SettingsDraft {
        let mut draft = fixture_draft();
        draft.config.draft.audio.master_volume = 0.25;

        let mut keyboard = KeyboardProfile::default();
        keyboard.add_system_key(SystemVerb::Confirm, KeyCode::KeyQ);
        draft
            .keyboard_registry
            .draft
            .profiles
            .insert("Custom keyboard".into(), keyboard);
        draft.keyboard_registry.draft.active = "Custom keyboard".into();

        let midi = MidiProfile {
            port: Some("Roland TD-17".into()),
            velocity_threshold: 42,
            ..Default::default()
        };
        draft
            .midi_registry
            .draft
            .profiles
            .insert("Custom MIDI".into(), midi);
        draft.midi_registry.draft.active = "Custom MIDI".into();
        draft
    }

    #[test]
    fn validation_failure_calls_no_writer() {
        let mut draft = fixture_draft();
        draft.keyboard_registry.draft.active = "missing".into();
        let mut io = RecordingPersistence::default();

        assert!(matches!(
            apply_settings(
                &mut draft,
                &writable_access(),
                &paths("validation"),
                &mut io
            ),
            ApplyReport::ValidationFailed(_)
        ));
        assert!(io.calls.is_empty());
    }

    #[test]
    fn partial_success_cleans_only_successes_and_retry_is_narrow() {
        let mut draft = three_dirty_domains();
        let storage = paths("partial-retry");
        let mut io = RecordingPersistence::failing(SettingsDomain::KeyboardRegistry);

        let first = apply_settings(&mut draft, &writable_access(), &storage, &mut io);

        assert_eq!(
            first.saved(),
            &[SettingsDomain::Config, SettingsDomain::MidiRegistry]
        );
        assert_eq!(
            draft.dirty_domains(),
            vec![SettingsDomain::KeyboardRegistry]
        );
        assert_eq!(
            io.calls,
            vec![
                SettingsDomain::Config,
                SettingsDomain::KeyboardRegistry,
                SettingsDomain::MidiRegistry,
            ]
        );

        io.clear_failures_and_calls();
        assert!(apply_settings(&mut draft, &writable_access(), &storage, &mut io).is_complete());
        assert_eq!(io.calls, vec![SettingsDomain::KeyboardRegistry]);
        assert_eq!(draft.dirty_count(), 0);
    }

    #[test]
    fn dirty_read_only_registry_fails_without_io() {
        let mut draft = fixture_draft();
        draft
            .keyboard_registry
            .draft
            .profiles
            .insert("Custom keyboard".into(), KeyboardProfile::default());
        let storage = paths("read-only");
        let access = SettingsAccess {
            keyboard: RegistryAccess::ReadOnly {
                path: storage.keyboard_registry.clone(),
                reason: "startup parse failed".into(),
            },
            midi: RegistryAccess::Writable,
        };
        let mut io = RecordingPersistence::default();

        let report = apply_settings(&mut draft, &access, &storage, &mut io);

        assert!(io.calls.is_empty());
        assert!(!report.is_complete());
        assert_eq!(
            draft.dirty_domains(),
            vec![SettingsDomain::KeyboardRegistry]
        );
        assert!(matches!(
            report.failures(),
            [failure]
                if failure.domain == SettingsDomain::KeyboardRegistry
                    && failure.path == storage.keyboard_registry
                    && failure.message.contains("startup parse failed")
        ));
    }

    #[test]
    fn disk_partial_failure_persists_successes_and_never_reports_complete() {
        let mut draft = three_dirty_domains();
        let wanted_config = draft.config.draft.clone();
        let wanted_midi = draft.midi_registry.draft.clone();
        let storage = paths("disk-partial");
        fs::write(&storage.keyboard_registry, "old keyboard contents")
            .expect("old keyboard fixture writes");
        let blocked = storage
            .keyboard_registry
            .parent()
            .expect("fixture has parent")
            .join("blocked");
        fs::write(&blocked, "not a directory").expect("blocker writes");
        let storage = SettingsStorage {
            keyboard_registry: blocked.join("keyboard-profiles.toml"),
            ..storage
        };
        let mut io = DiskSettingsPersistence;

        let report = apply_settings(&mut draft, &writable_access(), &storage, &mut io);

        assert!(!report.is_complete());
        assert_eq!(dtx_config::load(&storage.config), wanted_config);
        assert!(matches!(
            dtx_input::profiles::load_midi_registry(
                &storage.midi_registry,
                &storage.legacy_bindings,
            ),
            dtx_input::profiles::RegistryStartup::Ready(value) if value == wanted_midi
        ));
        assert!(!storage.keyboard_registry.exists());
        assert_eq!(draft.config.entry, wanted_config);
        assert_eq!(draft.midi_registry.entry, wanted_midi);
        assert_eq!(
            draft.dirty_domains(),
            vec![SettingsDomain::KeyboardRegistry]
        );
        assert!(report.failures().iter().any(|failure| {
            failure.domain == SettingsDomain::KeyboardRegistry
                && failure.path == storage.keyboard_registry
                && !failure.message.is_empty()
        }));
    }

    #[test]
    fn mixed_result_runtime_uses_entries_only() {
        let mut draft = three_dirty_domains();
        draft.config.entry.accessibility.prompt_source = PromptSourceMode::Keyboard;
        draft.config.draft.accessibility.prompt_source = PromptSourceMode::MidiKit;
        let storage = paths("runtime-entry-only");
        let mut io = RecordingPersistence::failing(SettingsDomain::Config);
        let report = apply_settings(&mut draft, &writable_access(), &storage, &mut io);
        assert!(!report.is_complete());

        let mut policy = AccessibilityPolicy::default();
        let mut prompt = PromptSourcePreference::Automatic;
        let mut profiles = ActiveInputProfiles::default();
        let mut identity = ActiveInputIdentity {
            connected_midi_port: Some("Roland TD-17 MIDI 1".into()),
            ..Default::default()
        };
        let mut resolver = BindResolver::default();
        let mut live = LiveBindings::default();

        sync_committed_runtime(
            &draft,
            &mut policy,
            &mut prompt,
            &mut profiles,
            &mut identity,
            &mut resolver,
            &mut live,
        );

        assert_eq!(
            prompt,
            PromptSourcePreference::Always(InputSource::Keyboard)
        );
        assert_eq!(identity.keyboard_profile, "Custom keyboard");
        assert_eq!(identity.midi_profile, "Custom MIDI");
        assert_eq!(
            identity.configured_midi_port.as_deref(),
            Some("Roland TD-17")
        );
        assert_eq!(
            identity.connected_midi_port.as_deref(),
            Some("Roland TD-17 MIDI 1")
        );
        assert!(resolver
            .system_for_key(KeyCode::KeyQ)
            .any(|verb| verb == SystemVerb::Confirm));
        assert_eq!(live.0.midi.velocity_threshold, 42);
    }

    #[test]
    fn dirty_status_copy_counts_domains() {
        let mut draft = fixture_draft();
        draft.config.draft.audio.master_volume = 0.25;
        draft.config.draft.audio.bgm_volume = 0.5;
        draft
            .midi_registry
            .draft
            .profiles
            .insert("Custom MIDI".into(), MidiProfile::default());

        assert_eq!(unsaved_domains_copy(&draft), "2 unsaved domains");
    }

    #[test]
    fn save_status_copy_names_failed_domain_path_and_error() {
        let draft = fixture_draft();
        let status = SettingsSaveStatus {
            failures: vec![DomainWriteFailure {
                domain: SettingsDomain::MidiRegistry,
                path: PathBuf::from("/readonly/midi-profiles.toml"),
                message: "permission denied".into(),
            }],
            ..Default::default()
        };

        let copy = save_status_copy(&draft, &status);

        assert!(copy.starts_with("0 unsaved domains"));
        assert!(copy.contains("MidiRegistry"));
        assert!(copy.contains("/readonly/midi-profiles.toml"));
        assert!(copy.contains("permission denied"));
    }

    #[test]
    fn apply_message_syncs_runtime_after_mixed_disk_result() {
        let mut draft = three_dirty_domains();
        draft.config.entry.accessibility.prompt_source = PromptSourceMode::Keyboard;
        draft.config.draft.accessibility.prompt_source = PromptSourceMode::MidiKit;
        let storage = paths("message-mixed-runtime");
        let blocked = storage
            .config
            .parent()
            .expect("fixture has parent")
            .join("blocked");
        fs::write(&blocked, "not a directory").expect("blocker writes");
        let storage = SettingsStorage {
            config: blocked.join("config.toml"),
            ..storage
        };

        let mut app = App::new();
        app.add_message::<ApplySettings>()
            .add_message::<crate::rows::PreviewChanged>()
            .insert_resource(draft)
            .insert_resource(writable_access())
            .insert_resource(storage.clone())
            .init_resource::<SettingsSaveStatus>()
            .init_resource::<AccessibilityPolicy>()
            .insert_resource(PromptSourcePreference::Automatic)
            .init_resource::<ActiveInputProfiles>()
            .insert_resource(ActiveInputIdentity {
                connected_midi_port: Some("Roland TD-17 MIDI 1".into()),
                ..Default::default()
            })
            .init_resource::<BindResolver>()
            .init_resource::<LiveBindings>()
            .add_systems(Update, apply_settings_messages);
        app.world_mut().write_message(ApplySettings);

        app.update();

        let status = app.world().resource::<SettingsSaveStatus>();
        assert!(!status.last_apply_complete);
        assert!(status.failures.iter().any(|failure| {
            failure.domain == SettingsDomain::Config && failure.path == storage.config
        }));
        assert_eq!(
            *app.world().resource::<PromptSourcePreference>(),
            PromptSourcePreference::Always(InputSource::Keyboard)
        );
        let identity = app.world().resource::<ActiveInputIdentity>();
        assert_eq!(identity.keyboard_profile, "Custom keyboard");
        assert_eq!(identity.midi_profile, "Custom MIDI");
        assert_eq!(
            identity.connected_midi_port.as_deref(),
            Some("Roland TD-17 MIDI 1")
        );
        assert_eq!(
            app.world().resource::<SettingsDraft>().dirty_domains(),
            vec![SettingsDomain::Config]
        );
        let entry = &app.world().resource::<SettingsDraft>().config.entry;
        let previews = app
            .world()
            .resource::<Messages<crate::rows::PreviewChanged>>();
        assert_eq!(previews.iter_current_update_messages().count(), 5);
        assert!(previews
            .iter_current_update_messages()
            .all(|preview| &preview.config == entry));
    }

    #[test]
    fn validation_failure_syncs_available_policy_without_other_runtime_resources() {
        let mut draft = fixture_draft();
        draft.config.entry.accessibility.text_scale = dtx_config::TextScale::XLarge;
        draft.config.draft.audio.master_volume = f32::NAN;
        let mut app = App::new();
        app.add_message::<ApplySettings>()
            .insert_resource(draft)
            .insert_resource(writable_access())
            .insert_resource(paths("validation-policy-only"))
            .init_resource::<SettingsSaveStatus>()
            .init_resource::<AccessibilityPolicy>()
            .add_systems(Update, apply_settings_messages);
        app.world_mut().write_message(ApplySettings);

        app.update();

        assert_eq!(
            app.world().resource::<AccessibilityPolicy>().text_scale(),
            dtx_config::TextScale::XLarge
        );
        assert!(
            !app.world()
                .resource::<SettingsSaveStatus>()
                .last_apply_complete
        );
    }

    #[test]
    fn validation_failure_syncs_available_prompt_without_other_runtime_resources() {
        let mut draft = fixture_draft();
        draft.config.entry.accessibility.prompt_source = PromptSourceMode::Keyboard;
        draft.config.draft.accessibility.prompt_source = PromptSourceMode::MidiKit;
        draft.config.draft.audio.master_volume = f32::NAN;
        let mut app = App::new();
        app.add_message::<ApplySettings>()
            .insert_resource(draft)
            .insert_resource(writable_access())
            .insert_resource(paths("validation-prompt-only"))
            .init_resource::<SettingsSaveStatus>()
            .insert_resource(PromptSourcePreference::Automatic)
            .add_systems(Update, apply_settings_messages);
        app.world_mut().write_message(ApplySettings);

        app.update();

        assert_eq!(
            *app.world().resource::<PromptSourcePreference>(),
            PromptSourcePreference::Always(InputSource::Keyboard)
        );
    }

    #[test]
    fn complete_input_quartet_syncs_without_policy_or_prompt_resources() {
        let draft = three_dirty_domains();
        let mut app = App::new();
        app.add_message::<ApplySettings>()
            .insert_resource(draft)
            .insert_resource(writable_access())
            .insert_resource(paths("input-quartet-only"))
            .init_resource::<SettingsSaveStatus>()
            .init_resource::<ActiveInputProfiles>()
            .init_resource::<ActiveInputIdentity>()
            .init_resource::<BindResolver>()
            .init_resource::<LiveBindings>()
            .add_systems(Update, apply_settings_messages);
        app.world_mut().write_message(ApplySettings);

        app.update();

        let identity = app.world().resource::<ActiveInputIdentity>();
        assert_eq!(identity.keyboard_profile, "Custom keyboard");
        assert_eq!(identity.midi_profile, "Custom MIDI");
        assert_eq!(
            app.world()
                .resource::<ActiveInputProfiles>()
                .midi
                .velocity_threshold,
            42
        );
        assert!(app
            .world()
            .resource::<BindResolver>()
            .system_for_key(KeyCode::KeyQ)
            .any(|verb| verb == SystemVerb::Confirm));
        assert_eq!(
            app.world()
                .resource::<LiveBindings>()
                .0
                .midi
                .velocity_threshold,
            42
        );
    }

    #[test]
    fn incomplete_input_quartet_does_not_publish_a_torn_snapshot() {
        let draft = three_dirty_domains();
        let initial_threshold = ActiveInputProfiles::default().midi.velocity_threshold;
        let mut app = App::new();
        app.add_message::<ApplySettings>()
            .insert_resource(draft)
            .insert_resource(writable_access())
            .insert_resource(paths("incomplete-input-quartet"))
            .init_resource::<SettingsSaveStatus>()
            .init_resource::<ActiveInputProfiles>()
            .insert_resource(ActiveInputIdentity {
                keyboard_profile: "sentinel keyboard".into(),
                midi_profile: "sentinel MIDI".into(),
                ..Default::default()
            })
            .init_resource::<BindResolver>()
            .add_systems(Update, apply_settings_messages);
        app.world_mut().write_message(ApplySettings);

        app.update();

        let identity = app.world().resource::<ActiveInputIdentity>();
        assert_eq!(identity.keyboard_profile, "sentinel keyboard");
        assert_eq!(identity.midi_profile, "sentinel MIDI");
        assert_eq!(
            app.world()
                .resource::<ActiveInputProfiles>()
                .midi
                .velocity_threshold,
            initial_threshold
        );
        assert!(!app
            .world()
            .resource::<BindResolver>()
            .system_for_key(KeyCode::KeyQ)
            .any(|verb| verb == SystemVerb::Confirm));
        assert!(
            app.world()
                .resource::<SettingsSaveStatus>()
                .last_apply_complete
        );
    }
}
