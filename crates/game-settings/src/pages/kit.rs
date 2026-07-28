use bevy::prelude::*;
use dtx_core::EChannel;
use dtx_input::readiness::{throne_requirements, BindingOwner, RequirementStatus};
use dtx_input::{
    profiles::{midi_builtins, reduce_registry, MidiProfile, RegistryAction},
    SystemVerb, BINDABLE_CHANNELS, SYSTEM_VERBS,
};
use dtx_persistence::{suggest_copy_name, validate_profile_name};

use crate::{
    model::{
        PreviewEffect, RowAvailability, RowId, SettingsRow, SettingsRowKind, SettingsRowSource,
    },
    pages::PageContext,
    session::RegistryAccess,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MidiProfileAction {
    Select(String),
    Create { name: String },
    Rename { name: String },
    Duplicate,
    Delete { confirmed: bool },
}

pub fn apply_midi_profile_action(
    draft: &mut crate::draft::SettingsDraft,
    action: MidiProfileAction,
) -> Result<String, String> {
    let builtins = midi_builtins();
    let registry = &draft.midi_registry.draft;
    let update = match action {
        MidiProfileAction::Select(name) => {
            reduce_registry(registry, &builtins, RegistryAction::Select(name))
        }
        MidiProfileAction::Create { name } => {
            let name = validate_profile_name(
                &name,
                builtins.keys().map(String::as_str),
                registry.profiles.keys().map(String::as_str),
                None,
            )
            .map_err(|error| error.to_string())?;
            reduce_registry(
                registry,
                &builtins,
                RegistryAction::SaveAs {
                    name,
                    value: MidiProfile::default(),
                },
            )
        }
        MidiProfileAction::Rename { name } => {
            let name = validate_profile_name(
                &name,
                builtins.keys().map(String::as_str),
                registry.profiles.keys().map(String::as_str),
                Some(registry.active.as_str()),
            )
            .map_err(|error| error.to_string())?;
            reduce_registry(registry, &builtins, RegistryAction::Rename(name))
        }
        MidiProfileAction::Duplicate => {
            let profile = draft
                .active_midi_draft()
                .ok_or_else(|| format!("profile not found: {}", registry.active))?;
            let suggestion = suggest_copy_name(
                &registry.active,
                builtins
                    .keys()
                    .chain(registry.profiles.keys())
                    .map(String::as_str),
            );
            let name = validate_profile_name(
                &suggestion,
                builtins.keys().map(String::as_str),
                registry.profiles.keys().map(String::as_str),
                None,
            )
            .map_err(|error| error.to_string())?;
            reduce_registry(
                registry,
                &builtins,
                RegistryAction::SaveAs {
                    name,
                    value: profile,
                },
            )
        }
        MidiProfileAction::Delete { confirmed: false } => {
            return Err("confirmation is required before deleting the active profile".into());
        }
        MidiProfileAction::Delete { confirmed: true } => {
            reduce_registry(registry, &builtins, RegistryAction::Delete)
        }
    }
    .map_err(|error| error.to_string())?;
    let active = update.active.clone();
    draft.midi_registry.draft = update;
    Ok(active)
}

pub fn rows(context: &PageContext<'_>) -> Vec<SettingsRow> {
    let midi = context.draft.active_midi_draft().unwrap_or_default();
    let writable = availability(&context.access.midi);
    let builtin = midi_builtins().contains_key(&context.draft.midi_registry.draft.active);
    let bindings = if builtin && writable == RowAvailability::Enabled {
        RowAvailability::Disabled {
            reason: "Duplicate this built-in profile before editing MIDI bindings".into(),
        }
    } else {
        writable.clone()
    };
    let configured = midi.port.as_deref().filter(|port| !port.is_empty());
    let no_device = configured.is_none();
    let connected = configured
        .zip(context.identity.connected_midi_port.as_deref())
        .is_some_and(|(configured, actual)| {
            dtx_input::midi::configured_port_matches(configured, actual)
        });
    let mut rows = vec![status(
        RowId(if no_device {
            "kit.status.no-device"
        } else {
            "kit.status"
        }),
        "MIDI readiness",
        if no_device {
            "No MIDI device is configured. Draft editing remains available.".into()
        } else if connected {
            "The configured MIDI device is connected.".into()
        } else {
            "The configured MIDI device is unavailable. Draft editing remains available.".into()
        },
    )];

    let choices = port_choices(context.ports, configured);
    rows.push(action_row(
        RowId("kit.port"),
        "MIDI input port",
        configured.map_or_else(|| "None".into(), display_port_name),
        format!(
            "Available: {}",
            choices
                .iter()
                .map(|choice| display_port_name(choice))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        "kit.port",
        bindings.clone(),
    ));
    rows.push(action_row(
        RowId("kit.profile.select"),
        "Select MIDI profile",
        context.draft.midi_registry.draft.active.clone(),
        "Choose a built-in or user MIDI profile.".into(),
        "kit.profile.select",
        writable.clone(),
    ));
    for (id, label, enabled) in [
        ("kit.profile.create", "Create MIDI profile", true),
        ("kit.profile.rename", "Rename MIDI profile", !builtin),
        ("kit.profile.duplicate", "Duplicate MIDI profile", true),
        ("kit.profile.delete", "Delete MIDI profile", !builtin),
    ] {
        let availability = if enabled {
            writable.clone()
        } else {
            RowAvailability::Disabled {
                reason: "Built-in profiles must be duplicated before mutation".into(),
            }
        };
        rows.push(action_row(
            RowId(id),
            label,
            String::new(),
            "Manage the selected MIDI profile.".into(),
            id,
            availability,
        ));
    }
    rows.push(action_row(
        RowId("kit.threshold"),
        "Velocity threshold",
        midi.velocity_threshold.to_string(),
        "Accepted range 0–127; hits at or below this value are ignored.".into(),
        "kit.threshold",
        bindings.clone(),
    ));
    rows.push(live_hit_row(&midi, context.last_midi_hit));
    for lane in BINDABLE_CHANNELS {
        rows.push(binding_row(
            midi_lane_id(lane),
            super::controls::lane_label(lane),
            format_notes(midi.map.get(&lane).map(Vec::as_slice).unwrap_or(&[])),
            bindings.clone(),
            SettingsRowSource::MidiBinding {
                lane: Some(lane),
                verb: None,
            },
            "Capture or clear this MIDI lane binding.",
        ));
    }
    for verb in SYSTEM_VERBS {
        rows.push(binding_row(
            midi_system_id(verb),
            verb.label(),
            format_notes(midi.system.get(&verb).map(Vec::as_slice).unwrap_or(&[])),
            bindings.clone(),
            SettingsRowSource::MidiBinding {
                lane: None,
                verb: Some(verb),
            },
            if verb.allows_lane_sharing() {
                "Menu binding; sharing with gameplay lanes is allowed."
            } else {
                "Live-system binding; lane-owned notes are refused."
            },
        ));
    }
    for requirement in throne_requirements(&midi) {
        let value = match &requirement.status {
            RequirementStatus::Ready => format_notes(&requirement.sources),
            RequirementStatus::Missing => "Missing".into(),
            RequirementStatus::Conflict { owners } => {
                format!("Conflict: {}", format_owners(owners))
            }
        };
        let mut description = if requirement.verb == SystemVerb::OpenSystemMenu {
            "Guided test: strike a spare lane-free note for Open System Menu."
        } else {
            "Guided test: strike the note assigned to this throne action."
        }
        .to_owned();
        if let Some(guided) = context.guided {
            if guided.expected == Some(requirement.verb) {
                description.push_str(" This is the current guided target.");
            }
            if let Some(outcome) = &guided.last_outcome {
                description.push_str(&format!(" Last result: {}.", guided_outcome(outcome)));
            }
        }
        rows.push(binding_row(
            throne_id(requirement.verb),
            requirement.verb.label(),
            value,
            bindings.clone(),
            SettingsRowSource::MidiBinding {
                lane: None,
                verb: Some(requirement.verb),
            },
            &description,
        ));
    }
    rows
}

fn guided_outcome(outcome: &dtx_input::readiness::GuidedHitOutcome) -> String {
    match outcome {
        dtx_input::readiness::GuidedHitOutcome::Expected { verb } => {
            format!("matched {}", verb.label())
        }
        dtx_input::readiness::GuidedHitOutcome::OtherOwners { owners } => {
            format!("owned by {}", format_owners(owners))
        }
        dtx_input::readiness::GuidedHitOutcome::Unbound => "unbound note".into(),
    }
}

/// Human-readable MIDI port name for DISPLAY only — raw names stay the
/// persisted/matched identity (`configured_port_matches` handles the ALSA
/// address). Strips the trailing ALSA " client:port" numeric suffix and the
/// leading "Client:" prefix: "Midi Through:Midi Through Port-0 14:0" →
/// "Midi Through Port-0".
// ponytail: colon-based heuristic; a port name legitimately containing ':'
// loses its prefix. Move next to stable_port_name in dtx-input if more
// surfaces need it.
pub fn display_port_name(raw: &str) -> String {
    let mut name = raw;
    if let Some((stem, address)) = name.rsplit_once(' ') {
        if let Some((client, port)) = address.split_once(':') {
            if !client.is_empty()
                && !port.is_empty()
                && client.chars().all(|c| c.is_ascii_digit())
                && port.chars().all(|c| c.is_ascii_digit())
            {
                name = stem;
            }
        }
    }
    match name.split_once(':') {
        Some((_, port)) if !port.trim().is_empty() => port.trim().to_owned(),
        _ => name.to_owned(),
    }
}

pub fn port_choices(ports: &[String], configured: Option<&str>) -> Vec<String> {
    let mut choices = ports.to_vec();
    choices.sort();
    choices.dedup();
    if let Some(configured) = configured.filter(|name| !name.is_empty()) {
        if !choices.iter().any(|name| name == configured) {
            choices.push(configured.to_owned());
            choices.sort();
        }
    }
    choices.insert(0, "None".into());
    choices
}

fn live_hit_row(profile: &MidiProfile, hit: &dtx_input::LastMidiHit) -> SettingsRow {
    let Some(_) = hit.at else {
        return status(
            RowId("kit.live-hit"),
            "Live MIDI hit",
            "No MIDI hit observed yet.".into(),
        );
    };
    let mut owners = BINDABLE_CHANNELS
        .into_iter()
        .filter(|lane| {
            profile
                .map
                .get(lane)
                .is_some_and(|notes| notes.contains(&hit.note))
        })
        .map(BindingOwner::Lane)
        .collect::<Vec<_>>();
    owners.extend(
        SYSTEM_VERBS
            .into_iter()
            .filter(|verb| {
                profile
                    .system
                    .get(verb)
                    .is_some_and(|notes| notes.contains(&hit.note))
            })
            .map(BindingOwner::System),
    );
    let threshold = if crate::kit::hit_is_below_threshold(profile, hit) {
        " · below threshold"
    } else {
        ""
    };
    let mut row = status(
        RowId("kit.live-hit"),
        "Live MIDI hit",
        if owners.is_empty() {
            "No configured owner.".into()
        } else {
            format!("Owners: {}", format_owners(&owners))
        },
    );
    row.value = format!("Note {} · velocity {}{threshold}", hit.note, hit.velocity);
    row
}

fn format_owners(owners: &[BindingOwner]) -> String {
    owners
        .iter()
        .map(|owner| match owner {
            BindingOwner::Lane(lane) => super::controls::lane_label(*lane).to_owned(),
            BindingOwner::System(verb) => verb.label().to_owned(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn availability(access: &RegistryAccess) -> RowAvailability {
    match access {
        RegistryAccess::Writable => RowAvailability::Enabled,
        RegistryAccess::ReadOnly { path, reason } => RowAvailability::Disabled {
            reason: format!("{}: {reason}", path.display()),
        },
    }
}
fn status(id: RowId, label: &str, description: String) -> SettingsRow {
    let mut row = SettingsRow::status(id, label);
    row.description = description;
    row
}
fn action_row(
    id: RowId,
    label: &str,
    value: String,
    description: String,
    action: &'static str,
    availability: RowAvailability,
) -> SettingsRow {
    SettingsRow {
        id,
        label: label.into(),
        value,
        description,
        keywords: vec!["midi", "kit", "input"],
        kind: SettingsRowKind::Action,
        availability,
        source: SettingsRowSource::Action(action),
        preview_effect: PreviewEffect::None,
    }
}
fn binding_row(
    id: RowId,
    label: &str,
    value: String,
    availability: RowAvailability,
    source: SettingsRowSource,
    description: &str,
) -> SettingsRow {
    SettingsRow {
        id,
        label: label.into(),
        value,
        description: description.into(),
        keywords: vec!["midi", "kit", "binding"],
        kind: SettingsRowKind::BindingCapture,
        availability,
        source,
        preview_effect: PreviewEffect::None,
    }
}
fn format_notes(notes: &[u8]) -> String {
    if notes.is_empty() {
        "Unbound".into()
    } else {
        notes
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

const fn midi_lane_id(lane: EChannel) -> RowId {
    RowId(match lane {
        EChannel::HiHatClose => "kit.lane.HH",
        EChannel::Snare => "kit.lane.SD",
        EChannel::BassDrum => "kit.lane.BD",
        EChannel::HighTom => "kit.lane.HT",
        EChannel::LowTom => "kit.lane.LT",
        EChannel::FloorTom => "kit.lane.FT",
        EChannel::Cymbal => "kit.lane.CY",
        EChannel::HiHatOpen => "kit.lane.HHO",
        EChannel::RideCymbal => "kit.lane.RD",
        EChannel::LeftCymbal => "kit.lane.LC",
        EChannel::LeftPedal => "kit.lane.LP",
        EChannel::LeftBassDrum => "kit.lane.LBD",
        _ => "kit.lane.unknown",
    })
}
const fn midi_system_id(verb: SystemVerb) -> RowId {
    RowId(match verb {
        SystemVerb::NavigateUp => "kit.system.navigate-up",
        SystemVerb::NavigateDown => "kit.system.navigate-down",
        SystemVerb::NavigateLeft => "kit.system.navigate-left",
        SystemVerb::NavigateRight => "kit.system.navigate-right",
        SystemVerb::Confirm => "kit.system.confirm",
        SystemVerb::Back => "kit.system.back",
        SystemVerb::PreviousTab => "kit.system.previous-tab",
        SystemVerb::NextTab => "kit.system.next-tab",
        SystemVerb::PreviousPage => "kit.system.previous-page",
        SystemVerb::NextPage => "kit.system.next-page",
        SystemVerb::Decrease => "kit.system.decrease",
        SystemVerb::Increase => "kit.system.increase",
        SystemVerb::Preview => "kit.system.preview",
        SystemVerb::OpenSystemMenu => "kit.system.open-system-menu",
        SystemVerb::Pause => "kit.system.pause",
        SystemVerb::Restart => "kit.system.restart",
    })
}
const fn throne_id(verb: SystemVerb) -> RowId {
    RowId(match verb {
        SystemVerb::NavigateUp => "kit.throne.navigate-up",
        SystemVerb::NavigateDown => "kit.throne.navigate-down",
        SystemVerb::NavigateLeft => "kit.throne.navigate-left",
        SystemVerb::NavigateRight => "kit.throne.navigate-right",
        SystemVerb::Confirm => "kit.throne.confirm",
        SystemVerb::Back => "kit.throne.back",
        SystemVerb::OpenSystemMenu => "kit.throne.open-system-menu",
        _ => "kit.throne.unknown",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        draft::SettingsDraft,
        model::{RowId, SettingsRowSource},
        pages::PageContext,
        session::{RegistryAccess, SettingsAccess},
    };
    use dtx_config::Config;
    use dtx_core::EChannel;
    use dtx_input::{
        profiles::{keyboard_registry, midi_registry},
        ActiveInputIdentity, InputReadiness, LastMidiHit, BINDABLE_CHANNELS, SYSTEM_VERBS,
        THRONE_VERBS,
    };
    fn fixture() -> (
        SettingsDraft,
        SettingsAccess,
        InputReadiness,
        ActiveInputIdentity,
        LastMidiHit,
    ) {
        (
            SettingsDraft::from_entries(Config::default(), keyboard_registry(), midi_registry()),
            SettingsAccess {
                keyboard: RegistryAccess::Writable,
                midi: RegistryAccess::Writable,
            },
            InputReadiness::default(),
            ActiveInputIdentity::default(),
            LastMidiHit::default(),
        )
    }
    #[test]
    fn kit_contains_full_configuration_and_no_device_status() {
        let (draft, access, readiness, identity, last) = fixture();
        let rows = super::rows(&PageContext::without_library(
            &draft, &access, &readiness, &identity, false, &last,
        ));
        assert!(rows
            .iter()
            .any(|row| row.id == RowId("kit.status.no-device")));
        assert!(rows.iter().any(|row| row.id == RowId("kit.port")));
        assert!(rows.iter().any(|row| row.id == RowId("kit.threshold")));
        for lane in BINDABLE_CHANNELS {
            assert!(rows.iter().any(|row| matches!(row.source, SettingsRowSource::MidiBinding { lane: Some(candidate), verb: None } if candidate == lane)));
        }
        for verb in SYSTEM_VERBS {
            assert!(rows.iter().any(|row| matches!(row.source, SettingsRowSource::MidiBinding { lane: None, verb: Some(candidate) } if candidate == verb)));
        }
        let throne = rows
            .iter()
            .filter_map(|row| match row.source {
                SettingsRowSource::MidiBinding {
                    lane: None,
                    verb: Some(verb),
                } if row.id.0.starts_with("kit.throne.") => Some(verb),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(throne, THRONE_VERBS);
    }
    #[test]
    fn hit_copy_names_every_lane_and_system_owner_and_threshold() {
        let (mut draft, access, readiness, identity, mut last) = fixture();
        apply_midi_profile_action(&mut draft, MidiProfileAction::Duplicate).expect("editable");
        let active = draft.midi_registry.draft.active.clone();
        let profile = draft
            .midi_registry
            .draft
            .profiles
            .get_mut(&active)
            .expect("profile");
        profile.velocity_threshold = 80;
        profile.map.entry(EChannel::Snare).or_default().push(70);
        for verb in SYSTEM_VERBS {
            profile.system.entry(verb).or_default().push(70);
        }
        last.note = 70;
        last.velocity = 40;
        last.below_threshold = true;
        last.at = Some(std::time::Instant::now());
        let rows = super::rows(&PageContext::without_library(
            &draft, &access, &readiness, &identity, true, &last,
        ));
        let live = rows
            .iter()
            .find(|row| row.id == RowId("kit.live-hit"))
            .expect("live hit");
        assert!(
            live.value.contains("70")
                && live.value.contains("40")
                && live.value.contains("below threshold")
        );
        assert!(live.description.contains("Snare"));
        for verb in SYSTEM_VERBS {
            assert!(live.description.contains(verb.label()));
        }
    }

    #[test]
    fn live_hit_threshold_uses_the_midi_draft_not_the_committed_hit_flag() {
        let (mut draft, access, readiness, identity, mut last) = fixture();
        apply_midi_profile_action(&mut draft, MidiProfileAction::Duplicate).expect("editable");
        let active = draft.midi_registry.draft.active.clone();
        draft
            .midi_registry
            .draft
            .profiles
            .get_mut(&active)
            .expect("profile")
            .velocity_threshold = 100;
        last.note = 70;
        last.velocity = 80;
        last.below_threshold = false;
        last.at = Some(std::time::Instant::now());

        let rows = super::rows(&PageContext::without_library(
            &draft, &access, &readiness, &identity, true, &last,
        ));
        let live = rows
            .iter()
            .find(|row| row.id == RowId("kit.live-hit"))
            .expect("live hit");
        assert!(live.value.contains("below threshold"));
    }

    #[test]
    fn connection_status_matches_draft_port_to_actual_identity() {
        let (mut draft, access, readiness, mut identity, last) = fixture();
        apply_midi_profile_action(&mut draft, MidiProfileAction::Duplicate).expect("editable");
        let active = draft.midi_registry.draft.active.clone();
        draft
            .midi_registry
            .draft
            .profiles
            .get_mut(&active)
            .expect("profile")
            .port = Some("Draft B".into());
        identity.connected_midi_port = Some("Committed A".into());

        let rows = super::rows(&PageContext::without_library(
            &draft, &access, &readiness, &identity, true, &last,
        ));
        assert!(rows[0].description.contains("unavailable"));

        identity.connected_midi_port = Some("Draft B".into());
        let rows = super::rows(&PageContext::without_library(
            &draft, &access, &readiness, &identity, false, &last,
        ));
        assert!(rows[0].description.contains("connected"));
    }
    #[test]
    fn display_port_name_strips_alsa_client_prefix_and_address() {
        assert_eq!(
            display_port_name("Midi Through:Midi Through Port-0 14:0"),
            "Midi Through Port-0"
        );
        assert_eq!(
            display_port_name("Roland TD-17:TD-17 MIDI 1 24:0"),
            "TD-17 MIDI 1"
        );
        // Non-ALSA names pass through untouched.
        assert_eq!(display_port_name("None"), "None");
        assert_eq!(display_port_name("TD-17 MIDI"), "TD-17 MIDI");
    }

    #[test]
    fn port_row_caption_shows_humanized_names_and_keeps_raw_ids() {
        let (mut draft, access, readiness, identity, last) = fixture();
        apply_midi_profile_action(&mut draft, MidiProfileAction::Duplicate).expect("editable");
        let active = draft.midi_registry.draft.active.clone();
        draft
            .midi_registry
            .draft
            .profiles
            .get_mut(&active)
            .expect("profile")
            .port = Some("Midi Through:Midi Through Port-0 14:0".into());
        let ports = vec!["Midi Through:Midi Through Port-0 14:0".to_string()];
        let context = PageContext::without_library(&draft, &access, &readiness, &identity, false, &last);
        let context = PageContext { ports: &ports, ..context };
        let rows = super::rows(&context);
        let port_row = rows
            .iter()
            .find(|row| row.id == RowId("kit.port"))
            .expect("port row");
        assert_eq!(port_row.value, "Midi Through Port-0");
        assert!(port_row.description.contains("Available: None, Midi Through Port-0"));
        assert!(!port_row.description.contains("14:0"));
        // Raw ids stay intact for matching/persistence.
        assert_eq!(
            port_choices(&ports, Some("Midi Through:Midi Through Port-0 14:0")),
            vec!["None".to_string(), "Midi Through:Midi Through Port-0 14:0".to_string()]
        );
    }

    #[test]
    fn ports_are_sorted_deduplicated_and_retain_unavailable_configured() {
        assert_eq!(
            port_choices(
                &["Zulu".into(), "Alpha".into(), "Alpha".into()],
                Some("Missing")
            ),
            vec!["None", "Alpha", "Missing", "Zulu"]
        );
    }
    #[test]
    fn duplicate_retains_port_threshold_and_bindings() {
        let (mut draft, ..) = fixture();
        let before = draft.active_midi_draft().expect("profile");
        apply_midi_profile_action(&mut draft, MidiProfileAction::Duplicate).expect("duplicate");
        assert_eq!(draft.active_midi_draft(), Some(before));
        assert!(draft
            .dirty_domains()
            .contains(&crate::draft::SettingsDomain::MidiRegistry));
    }
}
