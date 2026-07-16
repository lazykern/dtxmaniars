use bevy::prelude::{DetectChanges, Res, ResMut, Resource};
use dtx_core::EChannel;

use crate::{
    effective_midi_sources,
    profiles::{KeyboardProfile, MidiProfile},
    ActiveInputIdentity, ActiveInputProfiles, SystemVerb, BINDABLE_CHANNELS,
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

impl Default for InputReadiness {
    fn default() -> Self {
        assess_input_readiness(&KeyboardProfile::default(), &MidiProfile::default(), None)
    }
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

/// One required throne verb and its configured MIDI-note status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThroneRequirement {
    /// Required throne-navigation verb.
    pub verb: SystemVerb,
    /// Configured MIDI notes for the verb.
    pub sources: Vec<u8>,
    /// Whether the binding is usable.
    pub status: RequirementStatus,
}

/// Usability of one throne requirement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequirementStatus {
    /// At least one configured source is usable.
    Ready,
    /// The verb has no configured source.
    Missing,
    /// A live-system source collides with the listed owners.
    Conflict {
        /// Owners preventing the source from being used.
        owners: Vec<BindingOwner>,
    },
}

/// A lane or system verb owning a MIDI note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingOwner {
    /// Gameplay lane owner.
    Lane(EChannel),
    /// System-verb owner.
    System(SystemVerb),
}

/// Result of striking a note during a guided throne test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuidedHitOutcome {
    /// The selected requirement owns the struck note.
    Expected {
        /// Requirement satisfied by the note.
        verb: SystemVerb,
    },
    /// The note is bound, but not to the selected requirement.
    OtherOwners {
        /// Deduplicated lane and system owners.
        owners: Vec<BindingOwner>,
    },
    /// The note has no lane or system owner.
    Unbound,
}

/// Error returned when a guided throne rebind is not permitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ThroneBindError {
    /// A gameplay lane owns the requested live-system note.
    #[error("{0:?} owns this note")]
    LaneOwned(EChannel),
    /// The requested verb is not one of the throne requirements.
    #[error("{0:?} is not a throne requirement")]
    NotRequired(SystemVerb),
}

fn lane_owners(profile: &MidiProfile, note: u8) -> Vec<BindingOwner> {
    BINDABLE_CHANNELS
        .into_iter()
        .filter(|channel| {
            profile
                .map
                .get(channel)
                .is_some_and(|notes| notes.contains(&note))
        })
        .map(BindingOwner::Lane)
        .collect()
}

/// Report every throne requirement in stable [`THRONE_VERBS`] order.
pub fn throne_requirements(profile: &MidiProfile) -> Vec<ThroneRequirement> {
    THRONE_VERBS
        .into_iter()
        .map(|verb| {
            let sources = profile.system.get(&verb).cloned().unwrap_or_default();
            let status = if sources.is_empty() {
                RequirementStatus::Missing
            } else if verb.allows_lane_sharing() {
                RequirementStatus::Ready
            } else {
                let mut owners = Vec::new();
                let mut has_usable_source = false;
                for note in &sources {
                    let note_owners = lane_owners(profile, *note);
                    if note_owners.is_empty() {
                        has_usable_source = true;
                    } else {
                        for owner in note_owners {
                            if !owners.contains(&owner) {
                                owners.push(owner);
                            }
                        }
                    }
                }
                if has_usable_source {
                    RequirementStatus::Ready
                } else {
                    RequirementStatus::Conflict { owners }
                }
            };
            ThroneRequirement {
                verb,
                sources,
                status,
            }
        })
        .collect()
}

/// Classify one struck note against the selected throne requirement.
///
/// This reports binding resolution, not whether a raw MIDI event would pass
/// the live pump's NoteOn and velocity-threshold acceptance rules.
pub fn test_throne_note(profile: &MidiProfile, expected: SystemVerb, note: u8) -> GuidedHitOutcome {
    let expected_owns_note = profile
        .system
        .get(&expected)
        .is_some_and(|notes| notes.contains(&note));
    let expected_is_usable = expected.allows_lane_sharing() || profile.note_owner(note).is_none();
    if expected_owns_note && expected_is_usable {
        return GuidedHitOutcome::Expected { verb: expected };
    }

    let mut owners = lane_owners(profile, note);
    for verb in crate::SYSTEM_VERBS {
        if profile
            .system
            .get(&verb)
            .is_some_and(|notes| notes.contains(&note))
        {
            let owner = BindingOwner::System(verb);
            if !owners.contains(&owner) {
                owners.push(owner);
            }
        }
    }

    if owners.is_empty() {
        GuidedHitOutcome::Unbound
    } else {
        GuidedHitOutcome::OtherOwners { owners }
    }
}

/// Remove only the selected throne verb's configured entry.
pub fn clear_throne_binding(profile: &mut MidiProfile, verb: SystemVerb) {
    profile.system.remove(&verb);
}

/// Replace one throne verb's binding with a validated MIDI note.
pub fn rebind_throne_note(
    profile: &mut MidiProfile,
    verb: SystemVerb,
    note: u8,
) -> Result<(), ThroneBindError> {
    if !THRONE_VERBS.contains(&verb) {
        return Err(ThroneBindError::NotRequired(verb));
    }
    if !verb.allows_lane_sharing() {
        if let Some(owner) = profile.note_owner(note) {
            return Err(ThroneBindError::LaneOwned(owner));
        }
    }

    profile.system.remove(&verb);
    profile.bind_system_note(verb, note);
    Ok(())
}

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

    if !connected_port
        .is_some_and(|actual| crate::midi::configured_port_matches(configured_port, actual))
    {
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

/// Refresh readiness when committed profiles or live connection identity changes.
pub fn refresh_input_readiness(
    profiles: Res<ActiveInputProfiles>,
    identity: Res<ActiveInputIdentity>,
    mut readiness: ResMut<InputReadiness>,
) {
    if !profiles.is_changed() && !identity.is_changed() {
        return;
    }

    let next = assess_input_readiness(
        &profiles.keyboard,
        &profiles.midi,
        identity.connected_midi_port.as_deref(),
    );
    if *readiness != next {
        *readiness = next;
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
        let no_configured_device = MidiProfile {
            port: None,
            ..Default::default()
        };

        let empty_configured_device = MidiProfile {
            port: Some(String::new()),
            ..Default::default()
        };

        let unavailable_device = MidiProfile {
            port: Some("TD-17".into()),
            ..Default::default()
        };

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
    fn fuzzy_connected_names_are_runtime_ready() {
        let keyboard = KeyboardProfile::default();
        let midi = MidiProfile {
            port: Some("TD-17".into()),
            ..Default::default()
        };

        assert_eq!(
            assess_input_readiness(&keyboard, &midi, Some("Roland TD-17 MIDI")).midi_gameplay,
            MidiGameplay::Ready,
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn changed_alsa_address_is_runtime_ready() {
        let keyboard = KeyboardProfile::default();
        let midi = MidiProfile {
            port: Some("MEDELI DD510:MEDELI DD510 MIDI 1 24:0".into()),
            ..Default::default()
        };

        assert_eq!(
            assess_input_readiness(
                &keyboard,
                &midi,
                Some("MEDELI DD510:MEDELI DD510 MIDI 1 32:0"),
            )
            .midi_gameplay,
            MidiGameplay::Ready,
        );
    }

    #[test]
    fn throne_reports_all_seven_missing_verbs_in_stable_order() {
        let keyboard = KeyboardProfile::default();
        let mut midi = MidiProfile {
            port: Some("TD-17".into()),
            ..Default::default()
        };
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
        let mut midi = MidiProfile {
            port: Some("TD-17".into()),
            ..Default::default()
        };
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
        let mut midi = MidiProfile {
            port: Some("TD-17".into()),
            ..Default::default()
        };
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
        let mut midi = MidiProfile {
            port: Some("TD-17".into()),
            ..Default::default()
        };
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

    #[test]
    fn guided_report_names_lane_conflict_for_open_system_menu() {
        let mut midi = MidiProfile::default();
        midi.system.insert(SystemVerb::OpenSystemMenu, vec![38]);

        let row = throne_requirements(&midi)
            .into_iter()
            .find(|row| row.verb == SystemVerb::OpenSystemMenu)
            .expect("required row");

        assert_eq!(
            row.status,
            RequirementStatus::Conflict {
                owners: vec![BindingOwner::Lane(EChannel::Snare)],
            },
        );
    }

    #[test]
    fn live_system_requirement_is_ready_when_any_source_is_lane_free() {
        let mut midi = MidiProfile::default();
        midi.system.insert(SystemVerb::OpenSystemMenu, vec![38, 70]);

        let row = throne_requirements(&midi)
            .into_iter()
            .find(|row| row.verb == SystemVerb::OpenSystemMenu)
            .expect("required row");

        assert_eq!(row.status, RequirementStatus::Ready);
    }

    #[test]
    fn clear_then_rebind_changes_only_the_requested_verb() {
        let mut midi = MidiProfile::default();
        let back_before = midi.system.get(&SystemVerb::Back).cloned();

        clear_throne_binding(&mut midi, SystemVerb::Confirm);
        rebind_throne_note(&mut midi, SystemVerb::Confirm, 44).expect("menu note may bind");

        assert_eq!(midi.system[&SystemVerb::Confirm], vec![44]);
        assert_eq!(midi.system.get(&SystemVerb::Back).cloned(), back_before);
    }

    #[test]
    fn live_system_rebind_refuses_lane_owned_note() {
        let mut midi = MidiProfile::default();

        assert_eq!(
            rebind_throne_note(&mut midi, SystemVerb::OpenSystemMenu, 38),
            Err(ThroneBindError::LaneOwned(EChannel::Snare)),
        );
    }

    #[test]
    fn throne_note_test_distinguishes_expected_other_owners_and_unbound() {
        let mut midi = MidiProfile::default();
        midi.system.insert(SystemVerb::Confirm, vec![70]);
        midi.system.insert(SystemVerb::Back, vec![70]);

        assert_eq!(
            test_throne_note(&midi, SystemVerb::Confirm, 70),
            GuidedHitOutcome::Expected {
                verb: SystemVerb::Confirm,
            },
        );
        assert_eq!(
            test_throne_note(&midi, SystemVerb::NavigateUp, 70),
            GuidedHitOutcome::OtherOwners {
                owners: vec![
                    BindingOwner::System(SystemVerb::Confirm),
                    BindingOwner::System(SystemVerb::Back),
                ],
            },
        );
        assert_eq!(
            test_throne_note(&midi, SystemVerb::NavigateUp, 127),
            GuidedHitOutcome::Unbound,
        );
    }

    #[test]
    fn expected_hit_requires_a_runtime_usable_binding() {
        let mut midi = MidiProfile::default();
        midi.system.clear();
        midi.system.insert(SystemVerb::OpenSystemMenu, vec![38, 70]);

        assert_eq!(
            test_throne_note(&midi, SystemVerb::OpenSystemMenu, 38),
            GuidedHitOutcome::OtherOwners {
                owners: vec![
                    BindingOwner::Lane(EChannel::Snare),
                    BindingOwner::System(SystemVerb::OpenSystemMenu),
                ],
            },
        );
        assert_eq!(
            test_throne_note(&midi, SystemVerb::OpenSystemMenu, 70),
            GuidedHitOutcome::Expected {
                verb: SystemVerb::OpenSystemMenu,
            },
        );

        midi.system.insert(SystemVerb::Confirm, vec![38]);
        assert_eq!(
            test_throne_note(&midi, SystemVerb::Confirm, 38),
            GuidedHitOutcome::Expected {
                verb: SystemVerb::Confirm,
            },
        );
    }

    #[test]
    fn rebind_rejects_a_non_throne_verb_without_mutating_it() {
        let mut midi = MidiProfile::default();
        midi.system.insert(SystemVerb::Pause, vec![70]);

        assert_eq!(
            rebind_throne_note(&mut midi, SystemVerb::Pause, 71),
            Err(ThroneBindError::NotRequired(SystemVerb::Pause)),
        );
        assert_eq!(midi.system[&SystemVerb::Pause], vec![70]);
    }

    #[test]
    fn throne_requirement_reports_follow_stable_verb_order() {
        let midi = MidiProfile::default();

        let verbs = throne_requirements(&midi)
            .into_iter()
            .map(|row| row.verb)
            .collect::<Vec<_>>();

        assert_eq!(verbs, THRONE_VERBS);
    }

    #[test]
    fn guided_owner_reports_are_deduplicated() {
        let mut midi = MidiProfile::default();
        midi.map.insert(EChannel::Snare, vec![60, 60]);
        midi.system.insert(SystemVerb::Back, vec![60, 60]);

        assert_eq!(
            test_throne_note(&midi, SystemVerb::Confirm, 60),
            GuidedHitOutcome::OtherOwners {
                owners: vec![
                    BindingOwner::Lane(EChannel::Snare),
                    BindingOwner::System(SystemVerb::Back),
                ],
            },
        );
    }

    #[test]
    fn guided_reports_include_every_lane_owner_in_stable_order() {
        let mut midi = MidiProfile::default();
        midi.map.insert(EChannel::HiHatClose, vec![60, 60]);
        midi.map.insert(EChannel::Snare, vec![60]);
        midi.system.insert(SystemVerb::Confirm, vec![60]);
        midi.system.insert(SystemVerb::Back, vec![60]);
        midi.system.insert(SystemVerb::OpenSystemMenu, vec![60]);

        let open_menu = throne_requirements(&midi)
            .into_iter()
            .find(|row| row.verb == SystemVerb::OpenSystemMenu)
            .expect("required row");
        assert_eq!(
            open_menu.status,
            RequirementStatus::Conflict {
                owners: vec![
                    BindingOwner::Lane(EChannel::HiHatClose),
                    BindingOwner::Lane(EChannel::Snare),
                ],
            },
        );
        assert_eq!(
            test_throne_note(&midi, SystemVerb::NavigateUp, 60),
            GuidedHitOutcome::OtherOwners {
                owners: vec![
                    BindingOwner::Lane(EChannel::HiHatClose),
                    BindingOwner::Lane(EChannel::Snare),
                    BindingOwner::System(SystemVerb::Confirm),
                    BindingOwner::System(SystemVerb::Back),
                    BindingOwner::System(SystemVerb::OpenSystemMenu),
                ],
            },
        );
    }

    #[test]
    fn menu_verbs_may_share_notes_and_other_system_owners_remain() {
        let mut midi = MidiProfile::default();
        midi.system.insert(SystemVerb::Back, vec![38]);

        rebind_throne_note(&mut midi, SystemVerb::Confirm, 38)
            .expect("menu verbs may share lane and system notes");

        let confirm = throne_requirements(&midi)
            .into_iter()
            .find(|row| row.verb == SystemVerb::Confirm)
            .expect("required row");
        assert_eq!(confirm.status, RequirementStatus::Ready);
        assert_eq!(midi.system[&SystemVerb::Back], vec![38]);
        assert_eq!(
            test_throne_note(&midi, SystemVerb::NavigateUp, 38),
            GuidedHitOutcome::OtherOwners {
                owners: vec![
                    BindingOwner::Lane(EChannel::Snare),
                    BindingOwner::System(SystemVerb::Confirm),
                    BindingOwner::System(SystemVerb::Back),
                ],
            },
        );
    }
}
