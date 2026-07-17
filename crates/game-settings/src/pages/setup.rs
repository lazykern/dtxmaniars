use crate::{
    model::{
        PreviewEffect, RowAvailability, RowId, SettingsPage, SettingsRow, SettingsRowKind,
        SettingsRowSource, SettingsTarget,
    },
    pages::PageContext,
    session::RegistryAccess,
};
use dtx_input::{MidiGameplay, ThroneStatus};

pub fn rows(context: &PageContext<'_>) -> Vec<SettingsRow> {
    let midi = context.draft.active_midi_draft().unwrap_or_default();
    let configured_port = midi.port.as_deref().filter(|port| !port.is_empty());
    let actual_port = context.identity.connected_midi_port.as_deref();
    let port_description = match (configured_port, actual_port) {
        (Some(configured), Some(actual))
            if dtx_input::midi::configured_port_matches(configured, actual) =>
        {
            format!("Configured port {configured} is connected as {actual}.")
        }
        (Some(configured), Some(actual)) => format!(
            "Configured port {configured} is not connected; actual connected port: {actual}."
        ),
        (Some(configured), None) => format!("Configured port {configured} is not connected."),
        (None, Some(actual)) => {
            format!("No draft port is configured; actual connected port: {actual}.")
        }
        (None, None) => "No draft port is configured and no MIDI port is connected.".into(),
    };
    let library_value = context.song_db.map_or_else(
        || "No song database loaded".into(),
        |db| format!("{} charts", db.len()),
    );
    let library_description = context.song_db.map_or_else(
        || "Library status is unavailable.".into(),
        |db| match &db.scan_root {
            Some(root) => format!(
                "Root: {} · latest scan loaded {}, skipped {}, problems {}",
                root.display(),
                db.latest_scan.loaded,
                db.latest_scan.skipped(),
                db.latest_scan.problems.len()
            ),
            None => "No library root has been scanned.".into(),
        },
    );
    let mut rows = vec![
        status(
            RowId("setup.keyboard"),
            "Keyboard",
            if context.readiness.keyboard_ready {
                "Ready"
            } else {
                "Unavailable"
            },
            "Keyboard navigation capability.",
        ),
        status(
            RowId("setup.midi-gameplay"),
            "MIDI gameplay",
            midi_gameplay_value(context.readiness.midi_gameplay),
            "MIDI gameplay capability; no device never gates Play.",
        ),
        status(
            RowId("setup.throne"),
            "Throne navigation",
            &throne_value(&context.readiness.throne),
            "MIDI throne navigation capability.",
        ),
        status(
            RowId("setup.keyboard-profile"),
            "Keyboard profile",
            &context.draft.keyboard_registry.draft.active,
            "Selected draft keyboard profile.",
        ),
        status(
            RowId("setup.midi-profile"),
            "MIDI profile",
            &context.draft.midi_registry.draft.active,
            "Selected draft MIDI profile.",
        ),
        status(
            RowId("setup.midi-port"),
            "MIDI port",
            configured_port.unwrap_or("None"),
            &port_description,
        ),
        status(
            RowId("setup.input-offset"),
            "Input offset",
            &format!(
                "{:+} ms",
                context.draft.config.draft.gameplay.input_offset_ms
            ),
            "Current draft timing offset.",
        ),
        status(
            RowId("setup.library"),
            "Library",
            &library_value,
            &library_description,
        ),
        link(
            RowId("setup.complete-controls"),
            "Manage controls",
            SettingsTarget::row(SettingsPage::Controls, "controls.profile"),
        ),
        link(
            RowId("setup.complete-throne"),
            "Complete throne navigation",
            SettingsTarget::row(SettingsPage::Kit, "kit.throne.navigate-up"),
        ),
        link(
            RowId("setup.calibrate-latency"),
            "Calibrate input latency",
            SettingsTarget::row(SettingsPage::Gameplay, "gameplay.input-offset"),
        ),
        link(
            RowId("setup.manage-library"),
            "Manage library",
            SettingsTarget::row(SettingsPage::Library, "library.directory"),
        ),
    ];
    for (id, label, access) in [
        (
            "setup.warning.keyboard-registry",
            "Keyboard registry warning",
            &context.access.keyboard,
        ),
        (
            "setup.warning.midi-registry",
            "MIDI registry warning",
            &context.access.midi,
        ),
    ] {
        if let RegistryAccess::ReadOnly { path, reason } = access {
            rows.push(status(
                RowId(id),
                label,
                "Read only",
                &format!("{}: {reason}", path.display()),
            ));
        }
    }
    rows
}
fn midi_gameplay_value(value: MidiGameplay) -> &'static str {
    match value {
        MidiGameplay::Ready => "Ready",
        MidiGameplay::NoProfileLanes => "No gameplay lane bindings",
        MidiGameplay::DeviceUnavailable => "Configured device unavailable",
        MidiGameplay::NoDevice => "No device configured",
    }
}
fn throne_value(value: &ThroneStatus) -> String {
    match value {
        ThroneStatus::Ready => "Ready".into(),
        ThroneStatus::NoMidi => "No connected MIDI device".into(),
        ThroneStatus::Incomplete { missing } => format!(
            "Missing: {}",
            missing
                .iter()
                .map(|verb| verb.label())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}
fn status(id: RowId, label: &str, value: &str, description: &str) -> SettingsRow {
    let mut row = SettingsRow::status(id, label);
    row.value = value.into();
    row.description = description.into();
    row
}
fn link(id: RowId, label: &str, target: SettingsTarget) -> SettingsRow {
    SettingsRow {
        id,
        label: label.into(),
        value: String::new(),
        description: "Open the owning Settings page.".into(),
        keywords: vec!["setup", "recovery"],
        kind: SettingsRowKind::Link,
        availability: RowAvailability::Enabled,
        source: SettingsRowSource::Navigation(target),
        preview_effect: PreviewEffect::None,
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        draft::SettingsDraft,
        model::{RowId, SettingsPage, SettingsRowSource, SettingsTarget},
        pages::PageContext,
        session::{RegistryAccess, SettingsAccess},
    };
    use dtx_config::Config;
    use dtx_input::{
        profiles::{keyboard_registry, midi_registry},
        ActiveInputIdentity, InputReadiness, LastMidiHit,
    };
    use dtx_library::SongDb;

    fn value<'a>(rows: &'a [crate::model::SettingsRow], id: &'static str) -> &'a str {
        rows.iter()
            .find(|row| row.id == RowId(id))
            .map(|row| row.value.as_str())
            .expect("stable Setup row")
    }

    fn description<'a>(rows: &'a [crate::model::SettingsRow], id: &'static str) -> &'a str {
        rows.iter()
            .find(|row| row.id == RowId(id))
            .map(|row| row.description.as_str())
            .expect("stable Setup row")
    }

    #[test]
    fn setup_is_capability_only_and_links_to_owners_with_empty_songdb() {
        let draft =
            SettingsDraft::from_entries(Config::default(), keyboard_registry(), midi_registry());
        let access = SettingsAccess {
            keyboard: RegistryAccess::Writable,
            midi: RegistryAccess::Writable,
        };
        let readiness = InputReadiness::default();
        let identity = ActiveInputIdentity::default();
        let last = LastMidiHit::default();
        let db = SongDb::default();
        let context = PageContext {
            draft: &draft,
            access: &access,
            readiness: &readiness,
            identity: &identity,
            midi_connected: false,
            last_midi_hit: &last,
            song_db: Some(&db),
            ports: &[],
            guided: None,
        };
        let rows = super::rows(&context);
        assert_eq!(
            rows.iter()
                .find(|row| row.id == RowId("setup.keyboard"))
                .map(|row| row.value.as_str()),
            Some("Ready")
        );
        let target = |id| {
            rows.iter()
                .find(|row| row.id == RowId(id))
                .and_then(|row| match row.source {
                    SettingsRowSource::Navigation(target) => Some(target),
                    _ => None,
                })
        };
        assert_eq!(
            target("setup.complete-controls"),
            Some(SettingsTarget::row(
                SettingsPage::Controls,
                "controls.profile"
            ))
        );
        assert_eq!(
            target("setup.complete-throne"),
            Some(SettingsTarget::row(
                SettingsPage::Kit,
                "kit.throne.navigate-up"
            ))
        );
        assert_eq!(
            target("setup.calibrate-latency"),
            Some(SettingsTarget::row(
                SettingsPage::Gameplay,
                "gameplay.input-offset"
            ))
        );
        assert_eq!(
            target("setup.manage-library"),
            Some(SettingsTarget::row(
                SettingsPage::Library,
                "library.directory"
            ))
        );
        assert!(rows.iter().all(|row| row.id != RowId("setup.play-gate")));
        let library = rows
            .iter()
            .find(|row| row.id == RowId("setup.library"))
            .expect("library");
        assert!(library.value.contains('0'));
    }

    #[test]
    fn setup_preserves_every_readiness_outcome_and_never_adds_a_play_gate() {
        use dtx_input::{MidiGameplay, SystemVerb, ThroneStatus};

        let draft =
            SettingsDraft::from_entries(Config::default(), keyboard_registry(), midi_registry());
        let access = SettingsAccess {
            keyboard: RegistryAccess::Writable,
            midi: RegistryAccess::Writable,
        };
        let identity = ActiveInputIdentity::default();
        let last = LastMidiHit::default();
        for (midi_gameplay, expected) in [
            (MidiGameplay::Ready, "Ready"),
            (MidiGameplay::NoProfileLanes, "No gameplay lane bindings"),
            (
                MidiGameplay::DeviceUnavailable,
                "Configured device unavailable",
            ),
            (MidiGameplay::NoDevice, "No device configured"),
        ] {
            let readiness = InputReadiness {
                keyboard_ready: true,
                midi_gameplay,
                throne: ThroneStatus::Ready,
            };
            let rows = super::rows(&PageContext::without_library(
                &draft, &access, &readiness, &identity, false, &last,
            ));
            assert_eq!(value(&rows, "setup.midi-gameplay"), expected);
            assert!(rows.iter().all(|row| row.id != RowId("setup.play-gate")));
        }

        for (throne, expected) in [
            (ThroneStatus::Ready, "Ready".to_owned()),
            (ThroneStatus::NoMidi, "No connected MIDI device".to_owned()),
            (
                ThroneStatus::Incomplete {
                    missing: vec![SystemVerb::Confirm, SystemVerb::Back],
                },
                "Missing: Confirm, Back".to_owned(),
            ),
        ] {
            let readiness = InputReadiness {
                keyboard_ready: false,
                midi_gameplay: MidiGameplay::NoDevice,
                throne,
            };
            let rows = super::rows(&PageContext::without_library(
                &draft, &access, &readiness, &identity, false, &last,
            ));
            assert_eq!(value(&rows, "setup.keyboard"), "Unavailable");
            assert_eq!(value(&rows, "setup.throne"), expected);
        }
    }

    #[test]
    fn setup_reports_registry_paths_port_connection_and_latest_library_scan() {
        use std::path::PathBuf;

        let mut draft =
            SettingsDraft::from_entries(Config::default(), keyboard_registry(), midi_registry());
        super::super::kit::apply_midi_profile_action(
            &mut draft,
            super::super::kit::MidiProfileAction::Duplicate,
        )
        .expect("editable MIDI profile");
        let active = draft.midi_registry.draft.active.clone();
        draft
            .midi_registry
            .draft
            .profiles
            .get_mut(&active)
            .expect("user profile")
            .port = Some("Stage Interface".into());
        let access = SettingsAccess {
            keyboard: RegistryAccess::ReadOnly {
                path: PathBuf::from("/config/keyboard-profiles.toml"),
                reason: "permission denied".into(),
            },
            midi: RegistryAccess::ReadOnly {
                path: PathBuf::from("/config/midi-profiles.toml"),
                reason: "invalid registry".into(),
            },
        };
        let readiness = InputReadiness::default();
        let mut identity = ActiveInputIdentity::default();
        let last = LastMidiHit::default();
        let db = SongDb {
            songs: vec![dtx_library::SongInfo {
                path: PathBuf::from("/songs/example.dtx"),
                title: "Example".into(),
                artist: "Artist".into(),
                bpm: Some(120.0),
                dlevel: Some(50),
                bgm_path: None,
                preview_path: None,
                preview_is_loopable: false,
                preimage_path: None,
            }],
            scan_root: Some(PathBuf::from("/songs")),
            latest_scan: dtx_library::ScanReport {
                discovered: 4,
                loaded: 3,
                ..Default::default()
            },
            ..Default::default()
        };
        let disconnected = super::rows(&PageContext {
            draft: &draft,
            access: &access,
            readiness: &readiness,
            identity: &identity,
            midi_connected: false,
            last_midi_hit: &last,
            song_db: Some(&db),
            ports: &[],
            guided: None,
        });
        assert_eq!(value(&disconnected, "setup.midi-port"), "Stage Interface");
        assert_eq!(
            description(&disconnected, "setup.midi-port"),
            "Configured port Stage Interface is not connected."
        );
        assert_eq!(value(&disconnected, "setup.library"), "1 charts");
        let library = description(&disconnected, "setup.library");
        assert!(library.contains("Root: /songs"));
        assert!(library.contains("loaded 3, skipped 1, problems 0"));
        assert!(
            description(&disconnected, "setup.warning.keyboard-registry")
                .contains("/config/keyboard-profiles.toml: permission denied")
        );
        assert!(description(&disconnected, "setup.warning.midi-registry")
            .contains("/config/midi-profiles.toml: invalid registry"));

        identity.connected_midi_port = Some("Stage Interface".into());
        let connected = super::rows(&PageContext {
            midi_connected: true,
            ..PageContext {
                draft: &draft,
                access: &access,
                readiness: &readiness,
                identity: &identity,
                midi_connected: false,
                last_midi_hit: &last,
                song_db: Some(&db),
                ports: &[],
                guided: None,
            }
        });
        assert_eq!(
            description(&connected, "setup.midi-port"),
            "Configured port Stage Interface is connected as Stage Interface."
        );
    }

    #[test]
    fn setup_names_draft_configured_and_actual_connected_ports_truthfully() {
        let mut draft =
            SettingsDraft::from_entries(Config::default(), keyboard_registry(), midi_registry());
        super::super::kit::apply_midi_profile_action(
            &mut draft,
            super::super::kit::MidiProfileAction::Duplicate,
        )
        .expect("editable MIDI profile");
        let active = draft.midi_registry.draft.active.clone();
        draft
            .midi_registry
            .draft
            .profiles
            .get_mut(&active)
            .expect("profile")
            .port = Some("Draft B".into());
        let access = SettingsAccess {
            keyboard: RegistryAccess::Writable,
            midi: RegistryAccess::Writable,
        };
        let readiness = InputReadiness::default();
        let mut identity = ActiveInputIdentity {
            connected_midi_port: Some("Committed A".into()),
            ..Default::default()
        };
        let last = LastMidiHit::default();

        let rows = super::rows(&PageContext::without_library(
            &draft, &access, &readiness, &identity, true, &last,
        ));
        assert_eq!(value(&rows, "setup.midi-port"), "Draft B");
        let copy = description(&rows, "setup.midi-port");
        assert!(copy.contains("Draft B") && copy.contains("Committed A"));
        assert!(!copy.contains("is connected"));

        identity.connected_midi_port = Some("Draft B".into());
        let rows = super::rows(&PageContext::without_library(
            &draft, &access, &readiness, &identity, false, &last,
        ));
        assert!(description(&rows, "setup.midi-port").contains("is connected"));
    }
}
