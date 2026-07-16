use bevy::prelude::Resource;

use crate::{
    effective_midi_sources,
    profiles::{KeyboardProfile, MidiProfile},
    SystemVerb, BINDABLE_CHANNELS,
};

/// Independent keyboard, MIDI-gameplay, and throne-navigation readiness.
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct InputReadiness {
    /// Keyboard navigation is always available through profile fallbacks.
    pub keyboard_ready: bool,
    /// Readiness of the configured MIDI profile for gameplay.
    pub midi_gameplay: MidiGameplay,
    /// Readiness of the configured MIDI profile for throne navigation.
    pub throne: ThroneStatus,
}

/// MIDI gameplay capability in exact assessment precedence order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiGameplay {
    /// The connected device has at least one configured gameplay lane.
    Ready,
    /// The connected device has no configured gameplay lanes.
    NoProfileLanes,
    /// The configured device is not the connected device.
    DeviceUnavailable,
    /// The profile does not configure a MIDI device.
    NoDevice,
}

/// MIDI throne-navigation capability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThroneStatus {
    /// Every required throne verb has an effective assignment.
    Ready,
    /// The listed throne verbs have no usable assignment.
    Incomplete {
        /// Missing verbs in stable [`THRONE_VERBS`] order.
        missing: Vec<SystemVerb>,
    },
    /// No configured MIDI device is currently connected.
    NoMidi,
}

/// Required throne-navigation verbs in stable display and assessment order.
pub const THRONE_VERBS: [SystemVerb; 7] = [
    SystemVerb::NavigateUp,
    SystemVerb::NavigateDown,
    SystemVerb::NavigateLeft,
    SystemVerb::NavigateRight,
    SystemVerb::Confirm,
    SystemVerb::Back,
    SystemVerb::OpenSystemMenu,
];

/// Assess independent input capabilities without mutating profiles or gating play.
pub fn assess_input_readiness(
    _keyboard: &KeyboardProfile,
    midi: &MidiProfile,
    connected_port: Option<&str>,
) -> InputReadiness {
    let Some(configured_port) = midi.port.as_deref().filter(|port| !port.is_empty()) else {
        return InputReadiness {
            keyboard_ready: true,
            midi_gameplay: MidiGameplay::NoDevice,
            throne: ThroneStatus::NoMidi,
        };
    };

    if connected_port != Some(configured_port) {
        return InputReadiness {
            keyboard_ready: true,
            midi_gameplay: MidiGameplay::DeviceUnavailable,
            throne: ThroneStatus::NoMidi,
        };
    }

    let has_gameplay_lanes = BINDABLE_CHANNELS
        .iter()
        .any(|channel| midi.map.get(channel).is_some_and(|notes| !notes.is_empty()));
    let missing = THRONE_VERBS
        .into_iter()
        .filter(|verb| {
            let sources = effective_midi_sources(midi, *verb);
            if *verb == SystemVerb::OpenSystemMenu {
                !sources
                    .into_iter()
                    .any(|note| midi.note_owner(note).is_none())
            } else {
                sources.is_empty()
            }
        })
        .collect::<Vec<_>>();

    InputReadiness {
        keyboard_ready: true,
        midi_gameplay: if has_gameplay_lanes {
            MidiGameplay::Ready
        } else {
            MidiGameplay::NoProfileLanes
        },
        throne: if missing.is_empty() {
            ThroneStatus::Ready
        } else {
            ThroneStatus::Incomplete { missing }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::{KeyboardProfile, MidiProfile};
    use dtx_core::EChannel;

    #[test]
    fn midi_gameplay_classification_has_the_required_precedence() {
        let keyboard = KeyboardProfile::default();
        let mut no_configured_device = MidiProfile::default();
        no_configured_device.port = None;

        let mut empty_configured_device = MidiProfile::default();
        empty_configured_device.port = Some(String::new());

        let mut unavailable_device = MidiProfile::default();
        unavailable_device.port = Some("TD-17".into());

        let mut no_profile_lanes = unavailable_device.clone();
        no_profile_lanes.map.clear();

        let mut ready = no_profile_lanes.clone();
        ready.map.insert(EChannel::Snare, vec![38]);

        let cases = [
            (no_configured_device, Some("TD-17"), MidiGameplay::NoDevice),
            (empty_configured_device, Some(""), MidiGameplay::NoDevice),
            (
                unavailable_device.clone(),
                None,
                MidiGameplay::DeviceUnavailable,
            ),
            (
                unavailable_device,
                Some("TD-07"),
                MidiGameplay::DeviceUnavailable,
            ),
            (
                no_profile_lanes,
                Some("TD-17"),
                MidiGameplay::NoProfileLanes,
            ),
            (ready, Some("TD-17"), MidiGameplay::Ready),
        ];

        for (midi, connected_port, expected) in cases {
            let readiness = assess_input_readiness(&keyboard, &midi, connected_port);
            assert!(readiness.keyboard_ready);
            assert_eq!(readiness.midi_gameplay, expected);
        }
    }

    #[test]
    fn throne_reports_all_seven_missing_verbs_in_stable_order() {
        let keyboard = KeyboardProfile::default();
        let mut midi = MidiProfile::default();
        midi.port = Some("TD-17".into());
        midi.system.clear();

        let readiness = assess_input_readiness(&keyboard, &midi, Some("TD-17"));

        assert_eq!(
            readiness.throne,
            ThroneStatus::Incomplete {
                missing: THRONE_VERBS.to_vec(),
            },
        );
    }

    #[test]
    fn connected_complete_throne_is_ready() {
        let keyboard = KeyboardProfile::default();
        let mut midi = MidiProfile::default();
        midi.port = Some("TD-17".into());
        midi.system.clear();
        for (index, verb) in THRONE_VERBS.into_iter().enumerate() {
            midi.system.insert(verb, vec![70 + index as u8]);
        }

        assert_eq!(
            assess_input_readiness(&keyboard, &midi, Some("TD-17")).throne,
            ThroneStatus::Ready,
        );
    }

    #[test]
    fn lane_sharing_counts_as_assigned_for_menu_verbs() {
        let keyboard = KeyboardProfile::default();
        let mut midi = MidiProfile::default();
        midi.port = Some("TD-17".into());
        midi.system.clear();
        let lane_note = midi.map[&EChannel::Snare][0];
        for verb in THRONE_VERBS {
            let note = if verb.allows_lane_sharing() {
                lane_note
            } else {
                37
            };
            midi.system.insert(verb, vec![note]);
        }

        assert_eq!(
            assess_input_readiness(&keyboard, &midi, Some("TD-17")).throne,
            ThroneStatus::Ready,
        );
    }

    #[test]
    fn lane_owned_open_system_menu_note_remains_missing() {
        let keyboard = KeyboardProfile::default();
        let mut midi = MidiProfile::default();
        midi.port = Some("TD-17".into());
        midi.system.clear();
        for (index, verb) in THRONE_VERBS.into_iter().enumerate() {
            midi.system.insert(verb, vec![70 + index as u8]);
        }
        let lane_note = midi.map[&EChannel::Snare][0];
        midi.system
            .insert(SystemVerb::OpenSystemMenu, vec![lane_note]);

        assert_eq!(
            assess_input_readiness(&keyboard, &midi, Some("TD-17")).throne,
            ThroneStatus::Incomplete {
                missing: vec![SystemVerb::OpenSystemMenu],
            },
        );
    }
}
