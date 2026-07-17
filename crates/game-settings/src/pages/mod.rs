//! Pure row construction for each Settings category.

pub mod controls;

use bevy::{ecs::system::SystemParam, prelude::*};
use dtx_input::{ActiveInputIdentity, InputReadiness, LastMidiHit, MidiGameplay, ThroneStatus};

use crate::{
    draft::SettingsDraft,
    model::{RowId, SettingsPage, SettingsRow},
    session::SettingsAccess,
};

/// Complete chart-independent data exposed to page row builders.
pub struct PageContext<'a> {
    pub draft: &'a SettingsDraft,
    pub access: &'a SettingsAccess,
    pub readiness: &'a InputReadiness,
    pub identity: &'a ActiveInputIdentity,
    pub midi_connected: bool,
    pub last_midi_hit: &'a LastMidiHit,
    pub song_db: Option<&'a dtx_library::SongDb>,
    pub ports: &'a [String],
    pub identity_available: bool,
    pub midi_status_available: bool,
    pub last_midi_hit_available: bool,
    pub ports_available: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PageRuntime<'a> {
    pub identity: Option<&'a ActiveInputIdentity>,
    pub midi_connected: Option<&'a dtx_input::MidiConnected>,
    pub last_midi_hit: Option<&'a LastMidiHit>,
    pub song_db: Option<&'a dtx_library::SongDb>,
    pub ports: Option<&'a crate::model::AvailableMidiPorts>,
}

#[derive(SystemParam)]
pub struct PageRuntimeSignals<'w> {
    identity: Option<Res<'w, ActiveInputIdentity>>,
    midi_connected: Option<Res<'w, dtx_input::MidiConnected>>,
    last_midi_hit: Option<Res<'w, LastMidiHit>>,
    song_db: Option<Res<'w, dtx_library::SongDb>>,
    ports: Option<Res<'w, crate::model::AvailableMidiPorts>>,
}

impl PageRuntimeSignals<'_> {
    pub fn view(&self) -> PageRuntime<'_> {
        PageRuntime {
            identity: self.identity.as_deref(),
            midi_connected: self.midi_connected.as_deref(),
            last_midi_hit: self.last_midi_hit.as_deref(),
            song_db: self.song_db.as_deref(),
            ports: self.ports.as_deref(),
        }
    }

    pub fn is_changed(&self) -> bool {
        self.identity
            .as_ref()
            .is_some_and(|value| value.is_changed())
            || self
                .midi_connected
                .as_ref()
                .is_some_and(|value| value.is_changed())
            || self
                .last_midi_hit
                .as_ref()
                .is_some_and(|value| value.is_changed())
            || self
                .song_db
                .as_ref()
                .is_some_and(|value| value.is_changed())
            || self.ports.as_ref().is_some_and(|value| value.is_changed())
    }
}

impl<'a> PageContext<'a> {
    pub fn without_library(
        draft: &'a SettingsDraft,
        access: &'a SettingsAccess,
        readiness: &'a InputReadiness,
        identity: &'a ActiveInputIdentity,
        midi_connected: bool,
        last_midi_hit: &'a LastMidiHit,
    ) -> Self {
        Self {
            draft,
            access,
            readiness,
            identity,
            midi_connected,
            last_midi_hit,
            song_db: None,
            ports: &[],
            identity_available: true,
            midi_status_available: true,
            last_midi_hit_available: true,
            ports_available: false,
        }
    }
}

/// Build rows from the live Settings draft and runtime context.
pub fn rows_with_context(page: SettingsPage, context: &PageContext<'_>) -> Vec<SettingsRow> {
    match page {
        SettingsPage::Controls => controls::rows(context),
        _ => setup_rows(page, context.readiness),
    }
}

/// Build rows from optional live Settings resources, with truthful startup
/// fallbacks for isolated plugin tests.
pub fn runtime_rows(
    page: SettingsPage,
    readiness: &InputReadiness,
    draft: Option<&SettingsDraft>,
    access: Option<&SettingsAccess>,
    runtime: PageRuntime<'_>,
) -> Vec<SettingsRow> {
    if page != SettingsPage::Controls {
        return setup_rows(page, readiness);
    }
    let fallback_draft;
    let draft = if let Some(draft) = draft {
        draft
    } else {
        fallback_draft = SettingsDraft::from_entries(
            dtx_config::Config::default(),
            dtx_input::profiles::keyboard_registry(),
            dtx_input::profiles::midi_registry(),
        );
        &fallback_draft
    };
    let fallback_access;
    let access = if let Some(access) = access {
        access
    } else {
        fallback_access = SettingsAccess {
            keyboard: crate::session::RegistryAccess::Writable,
            midi: crate::session::RegistryAccess::Writable,
        };
        &fallback_access
    };
    let fallback_identity = ActiveInputIdentity::default();
    let identity = runtime.identity.unwrap_or(&fallback_identity);
    let fallback_last = LastMidiHit::default();
    let last = runtime.last_midi_hit.unwrap_or(&fallback_last);
    rows_with_context(
        page,
        &PageContext {
            draft,
            access,
            readiness,
            identity,
            midi_connected: runtime.midi_connected.is_some_and(|connected| connected.0),
            last_midi_hit: last,
            song_db: runtime.song_db,
            ports: runtime.ports.map_or(&[], |ports| ports.0.as_slice()),
            identity_available: runtime.identity.is_some(),
            midi_status_available: runtime.midi_connected.is_some(),
            last_midi_hit_available: runtime.last_midi_hit.is_some(),
            ports_available: runtime.ports.is_some(),
        },
    )
}

/// Build the rows currently backed by real application data.
pub fn rows(page: SettingsPage, readiness: &InputReadiness) -> Vec<SettingsRow> {
    if page == SettingsPage::Controls {
        return runtime_rows(page, readiness, None, None, PageRuntime::default());
    }
    setup_rows(page, readiness)
}

fn setup_rows(page: SettingsPage, readiness: &InputReadiness) -> Vec<SettingsRow> {
    if page != SettingsPage::Setup {
        return Vec::new();
    }

    vec![
        status(
            RowId("setup.keyboard"),
            "Keyboard",
            if readiness.keyboard_ready {
                "Keyboard navigation is ready.".into()
            } else {
                "Keyboard navigation is unavailable.".into()
            },
        ),
        status(
            RowId("setup.midi-gameplay"),
            "MIDI Gameplay",
            midi_gameplay_description(readiness.midi_gameplay).into(),
        ),
        status(
            RowId("setup.throne"),
            "Throne Navigation",
            throne_description(&readiness.throne),
        ),
    ]
}

fn status(id: RowId, label: &'static str, description: String) -> SettingsRow {
    let mut row = SettingsRow::status(id, label);
    row.description = description;
    row
}

fn midi_gameplay_description(status: MidiGameplay) -> &'static str {
    match status {
        MidiGameplay::Ready => "MIDI gameplay is ready.",
        MidiGameplay::NoProfileLanes => "The active MIDI profile has no gameplay lane bindings.",
        MidiGameplay::DeviceUnavailable => "The configured MIDI device is unavailable.",
        MidiGameplay::NoDevice => "No MIDI device is configured.",
    }
}

fn throne_description(status: &ThroneStatus) -> String {
    match status {
        ThroneStatus::Ready => "Throne navigation is ready.".into(),
        ThroneStatus::NoMidi => {
            "No connected MIDI device is available for throne navigation.".into()
        }
        ThroneStatus::Incomplete { missing } if missing.is_empty() => {
            "Throne navigation is incomplete.".into()
        }
        ThroneStatus::Incomplete { missing } => {
            let labels = missing.iter().map(|verb| verb.label()).collect::<Vec<_>>();
            let missing = match labels.as_slice() {
                [only] => (*only).to_owned(),
                [head @ .., last] => format!("{} and {last}", head.join(", ")),
                [] => String::new(),
            };
            format!("Throne navigation is missing {missing}.")
        }
    }
}

#[cfg(test)]
mod tests {
    use dtx_input::{InputReadiness, MidiGameplay, SystemVerb, ThroneStatus};

    use super::*;
    use crate::model::{RowAvailability, RowId, SettingsPage, SettingsRowKind, SettingsRowSource};

    #[test]
    fn setup_has_three_stable_read_only_status_rows() {
        let readiness = InputReadiness {
            keyboard_ready: true,
            midi_gameplay: MidiGameplay::Ready,
            throne: ThroneStatus::Ready,
        };

        let rows = rows(SettingsPage::Setup, &readiness);

        assert_eq!(
            rows.iter().map(|row| row.id).collect::<Vec<_>>(),
            vec![
                RowId("setup.keyboard"),
                RowId("setup.midi-gameplay"),
                RowId("setup.throne"),
            ]
        );
        assert!(rows.iter().all(|row| {
            row.kind == SettingsRowKind::ReadOnlyStatus
                && row.availability
                    == RowAvailability::Disabled {
                        reason: "Status only".into(),
                    }
                && matches!(row.source, SettingsRowSource::RuntimeStatus(_))
        }));
        assert_eq!(
            rows.iter()
                .map(|row| row.label.as_str())
                .collect::<Vec<_>>(),
            vec!["Keyboard", "MIDI Gameplay", "Throne Navigation"]
        );
        assert_eq!(rows[0].description, "Keyboard navigation is ready.");
        assert_eq!(rows[1].description, "MIDI gameplay is ready.");
        assert_eq!(rows[2].description, "Throne navigation is ready.");
    }

    #[test]
    fn setup_status_copy_reflects_unavailable_and_incomplete_input() {
        let readiness = InputReadiness {
            keyboard_ready: false,
            midi_gameplay: MidiGameplay::DeviceUnavailable,
            throne: ThroneStatus::Incomplete {
                missing: vec![SystemVerb::Confirm, SystemVerb::OpenSystemMenu],
            },
        };

        let rows = rows(SettingsPage::Setup, &readiness);

        assert_eq!(rows[0].description, "Keyboard navigation is unavailable.");
        assert_eq!(
            rows[1].description,
            "The configured MIDI device is unavailable."
        );
        assert_eq!(
            rows[2].description,
            "Throne navigation is missing Confirm and Open System Menu."
        );
    }

    #[test]
    fn every_midi_gameplay_status_has_truthful_copy() {
        let cases = [
            (MidiGameplay::Ready, "MIDI gameplay is ready."),
            (
                MidiGameplay::NoProfileLanes,
                "The active MIDI profile has no gameplay lane bindings.",
            ),
            (
                MidiGameplay::DeviceUnavailable,
                "The configured MIDI device is unavailable.",
            ),
            (MidiGameplay::NoDevice, "No MIDI device is configured."),
        ];

        for (status, expected) in cases {
            let readiness = InputReadiness {
                keyboard_ready: true,
                midi_gameplay: status,
                throne: ThroneStatus::Ready,
            };
            assert_eq!(
                rows(SettingsPage::Setup, &readiness)[1].description,
                expected
            );
        }
    }

    #[test]
    fn every_throne_status_has_truthful_copy() {
        let cases = [
            (ThroneStatus::Ready, "Throne navigation is ready."),
            (
                ThroneStatus::Incomplete {
                    missing: vec![SystemVerb::Confirm],
                },
                "Throne navigation is missing Confirm.",
            ),
            (
                ThroneStatus::NoMidi,
                "No connected MIDI device is available for throne navigation.",
            ),
        ];

        for (status, expected) in cases {
            let readiness = InputReadiness {
                keyboard_ready: true,
                midi_gameplay: MidiGameplay::Ready,
                throne: status,
            };
            assert_eq!(
                rows(SettingsPage::Setup, &readiness)[2].description,
                expected
            );
        }
    }

    #[test]
    fn pages_not_implemented_before_tasks_five_and_six_remain_truthfully_empty() {
        let readiness = InputReadiness::default();

        for page in SettingsPage::ALL
            .into_iter()
            .filter(|page| !matches!(page, SettingsPage::Setup | SettingsPage::Controls))
        {
            assert!(
                rows(page, &readiness).is_empty(),
                "{} must be empty",
                page.key()
            );
            assert!(!page.empty_message().is_empty());
        }
    }
}
