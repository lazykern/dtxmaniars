//! Pure row construction for each Settings category.

use dtx_input::{InputReadiness, MidiGameplay, ThroneStatus};

use crate::model::{RowId, SettingsPage, SettingsRow};

/// Build the rows currently backed by real application data.
pub fn rows(page: SettingsPage, readiness: &InputReadiness) -> Vec<SettingsRow> {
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
    fn non_setup_pages_are_truthfully_empty_in_pr5() {
        let readiness = InputReadiness::default();

        for page in SettingsPage::ALL
            .into_iter()
            .filter(|page| *page != SettingsPage::Setup)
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
