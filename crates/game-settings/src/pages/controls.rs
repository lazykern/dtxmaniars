use bevy::{
    input::{
        keyboard::{Key, KeyboardInput},
        ButtonState,
    },
    prelude::*,
};
use dtx_core::EChannel;
use dtx_input::{
    effective_keyboard_sources,
    profiles::{keyboard_builtins, reduce_registry, KeyboardProfile, RegistryAction},
    SystemVerb, BINDABLE_CHANNELS, SYSTEM_VERBS,
};
use dtx_persistence::{suggest_copy_name, validate_profile_name};
use game_shell::{NavAction, NavContext, NavContextStack};

use crate::{
    model::{
        PreviewEffect, RowAvailability, RowId, SettingsRow, SettingsRowKind, SettingsRowSource,
    },
    pages::PageContext,
    session::RegistryAccess,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyboardProfileAction {
    Select(String),
    Create { name: String },
    Rename { name: String },
    Duplicate,
    Delete { confirmed: bool },
}

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActivateProfileRow(pub RowId);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileWorkflowMode {
    Select,
    Create,
    Rename,
    Delete,
}

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileModalAction {
    Choose(usize),
    Confirm,
    Cancel,
}

#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub struct ProfileWorkflowState {
    pub mode: Option<ProfileWorkflowMode>,
    pub input: String,
    pub choices: Vec<String>,
    pub selected: usize,
    pub active_name: String,
    pub fallback_name: String,
    pub delete_confirmation: bool,
    pub error: Option<String>,
    opened_this_frame: bool,
}

impl ProfileWorkflowState {
    pub fn is_open(&self) -> bool {
        self.mode.is_some()
    }
}

pub fn apply_keyboard_profile_action(
    draft: &mut crate::draft::SettingsDraft,
    action: KeyboardProfileAction,
) -> Result<String, String> {
    let builtins = keyboard_builtins();
    let registry = &draft.keyboard_registry.draft;
    let existing = || registry.profiles.keys().map(String::as_str);
    let reserved = || builtins.keys().map(String::as_str);
    let update = match action {
        KeyboardProfileAction::Select(name) => {
            reduce_registry(registry, &builtins, RegistryAction::Select(name))
        }
        KeyboardProfileAction::Create { name } => {
            let name = validate_profile_name(&name, reserved(), existing(), None)
                .map_err(|error| error.to_string())?;
            reduce_registry(
                registry,
                &builtins,
                RegistryAction::SaveAs {
                    name,
                    value: KeyboardProfile::default(),
                },
            )
        }
        KeyboardProfileAction::Rename { name } => {
            let name = validate_profile_name(
                &name,
                reserved(),
                existing(),
                Some(registry.active.as_str()),
            )
            .map_err(|error| error.to_string())?;
            reduce_registry(registry, &builtins, RegistryAction::Rename(name))
        }
        KeyboardProfileAction::Duplicate => {
            let profile = draft
                .active_keyboard_draft()
                .ok_or_else(|| format!("profile not found: {}", registry.active))?;
            let all_names = builtins
                .keys()
                .chain(registry.profiles.keys())
                .map(String::as_str);
            let suggestion = suggest_copy_name(&registry.active, all_names);
            let name = validate_profile_name(&suggestion, reserved(), existing(), None)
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
        KeyboardProfileAction::Delete { confirmed: false } => {
            return Err("confirmation is required before deleting the active profile".into());
        }
        KeyboardProfileAction::Delete { confirmed: true } => {
            reduce_registry(registry, &builtins, RegistryAction::Delete)
        }
    }
    .map_err(|error| error.to_string())?;
    let active = update.active.clone();
    draft.keyboard_registry.draft = update;
    Ok(active)
}

pub fn refresh_draft_profiles(
    draft: Option<bevy::prelude::Res<crate::draft::SettingsDraft>>,
    mut profiles: bevy::prelude::ResMut<crate::model::SettingsDraftProfiles>,
) {
    let Some(draft) = draft else {
        return;
    };
    let next = crate::model::SettingsDraftProfiles {
        keyboard: draft.active_keyboard_draft().unwrap_or_default(),
        midi: draft.active_midi_draft().unwrap_or_default(),
    };
    if *profiles != next {
        *profiles = next;
    }
}

fn activate_profile_rows(
    mut actions: MessageReader<ActivateProfileRow>,
    mut workflow: ResMut<ProfileWorkflowState>,
    mut draft: Option<ResMut<crate::draft::SettingsDraft>>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<dtx_input::RawInputOwned>,
) {
    for action in actions.read() {
        let Some(draft) = draft.as_deref_mut() else {
            continue;
        };
        let result = match action.0 .0 {
            "controls.profile.select" => {
                let builtins = keyboard_builtins();
                workflow.choices = builtins
                    .keys()
                    .chain(draft.keyboard_registry.draft.profiles.keys())
                    .cloned()
                    .collect::<Vec<_>>();
                workflow.selected = workflow
                    .choices
                    .iter()
                    .position(|name| name == &draft.keyboard_registry.draft.active)
                    .unwrap_or(0);
                workflow.mode = Some(ProfileWorkflowMode::Select);
                open_profile_modal(&mut workflow, &mut stack, &mut raw);
                continue;
            }
            "controls.profile.create" => {
                let builtins = keyboard_builtins();
                workflow.input = suggest_copy_name(
                    "Keyboard profile",
                    builtins
                        .keys()
                        .chain(draft.keyboard_registry.draft.profiles.keys())
                        .map(String::as_str),
                );
                workflow.mode = Some(ProfileWorkflowMode::Create);
                open_profile_modal(&mut workflow, &mut stack, &mut raw);
                continue;
            }
            "controls.profile.rename" => {
                workflow.input = draft.keyboard_registry.draft.active.clone();
                workflow.mode = Some(ProfileWorkflowMode::Rename);
                open_profile_modal(&mut workflow, &mut stack, &mut raw);
                continue;
            }
            "controls.profile.duplicate" => {
                apply_keyboard_profile_action(draft, KeyboardProfileAction::Duplicate)
            }
            "controls.profile.delete" => {
                workflow.mode = Some(ProfileWorkflowMode::Delete);
                workflow.delete_confirmation = true;
                workflow.active_name = draft.keyboard_registry.draft.active.clone();
                workflow.fallback_name = keyboard_builtins()
                    .keys()
                    .next()
                    .cloned()
                    .unwrap_or_default();
                open_profile_modal(&mut workflow, &mut stack, &mut raw);
                continue;
            }
            _ => continue,
        };
        workflow.error = result.err();
    }
}

fn open_profile_modal(
    workflow: &mut ProfileWorkflowState,
    stack: &mut NavContextStack,
    raw: &mut dtx_input::RawInputOwned,
) {
    workflow.error = None;
    workflow.opened_this_frame = true;
    stack.push(NavContext::ModalDialog);
    raw.0 = true;
}

fn close_profile_modal(
    workflow: &mut ProfileWorkflowState,
    stack: &mut NavContextStack,
    raw: &mut dtx_input::RawInputOwned,
) {
    *workflow = ProfileWorkflowState::default();
    stack.pop(NavContext::ModalDialog);
    raw.0 = false;
}

fn confirm_profile_workflow(
    workflow: &mut ProfileWorkflowState,
    draft: &mut crate::draft::SettingsDraft,
    stack: &mut NavContextStack,
    raw: &mut dtx_input::RawInputOwned,
) {
    let result = match workflow.mode {
        Some(ProfileWorkflowMode::Select) => workflow
            .choices
            .get(workflow.selected)
            .cloned()
            .ok_or_else(|| "no keyboard profile is selected".into())
            .and_then(|name| {
                apply_keyboard_profile_action(draft, KeyboardProfileAction::Select(name))
            }),
        Some(ProfileWorkflowMode::Create) => apply_keyboard_profile_action(
            draft,
            KeyboardProfileAction::Create {
                name: workflow.input.clone(),
            },
        ),
        Some(ProfileWorkflowMode::Rename) => apply_keyboard_profile_action(
            draft,
            KeyboardProfileAction::Rename {
                name: workflow.input.clone(),
            },
        ),
        Some(ProfileWorkflowMode::Delete) => {
            apply_keyboard_profile_action(draft, KeyboardProfileAction::Delete { confirmed: true })
        }
        None => return,
    };
    match result {
        Ok(_) => close_profile_modal(workflow, stack, raw),
        Err(error) => workflow.error = Some(error),
    }
}

fn move_profile_selection(workflow: &mut ProfileWorkflowState, delta: isize) {
    if workflow.choices.is_empty() {
        workflow.selected = 0;
        return;
    }
    workflow.selected =
        (workflow.selected as isize + delta).rem_euclid(workflow.choices.len() as isize) as usize;
}

fn raw_profile_keyboard(
    mut input: MessageReader<KeyboardInput>,
    mut workflow: ResMut<ProfileWorkflowState>,
    mut draft: Option<ResMut<crate::draft::SettingsDraft>>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<dtx_input::RawInputOwned>,
) {
    for event in input.read() {
        if !workflow.is_open()
            || workflow.opened_this_frame
            || event.repeat
            || event.state != ButtonState::Pressed
        {
            continue;
        }
        match event.key_code {
            dtx_input::KeyCode::Escape => close_profile_modal(&mut workflow, &mut stack, &mut raw),
            dtx_input::KeyCode::Enter => {
                if let Some(draft) = draft.as_deref_mut() {
                    confirm_profile_workflow(&mut workflow, draft, &mut stack, &mut raw);
                }
            }
            dtx_input::KeyCode::ArrowUp => move_profile_selection(&mut workflow, -1),
            dtx_input::KeyCode::ArrowDown => move_profile_selection(&mut workflow, 1),
            dtx_input::KeyCode::Backspace
                if matches!(
                    workflow.mode,
                    Some(ProfileWorkflowMode::Create | ProfileWorkflowMode::Rename)
                ) =>
            {
                workflow.input.pop();
                workflow.error = None;
            }
            _ if matches!(
                workflow.mode,
                Some(ProfileWorkflowMode::Create | ProfileWorkflowMode::Rename)
            ) =>
            {
                if let Key::Character(text) = &event.logical_key {
                    if !text.chars().any(char::is_control) {
                        workflow.input.push_str(text);
                        workflow.error = None;
                    }
                }
            }
            _ => {}
        }
    }
}

fn profile_modal_navigation(
    mut actions: MessageReader<NavAction>,
    mut workflow: ResMut<ProfileWorkflowState>,
    mut draft: Option<ResMut<crate::draft::SettingsDraft>>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<dtx_input::RawInputOwned>,
) {
    for action in actions.read() {
        if !workflow.is_open() || stack.top() != Some(NavContext::ModalDialog) {
            continue;
        }
        if workflow.opened_this_frame || action.source != game_shell::InputSource::MidiKit {
            continue;
        }
        match action.verb {
            SystemVerb::NavigateUp => move_profile_selection(&mut workflow, -1),
            SystemVerb::NavigateDown => move_profile_selection(&mut workflow, 1),
            SystemVerb::Confirm => {
                if let Some(draft) = draft.as_deref_mut() {
                    confirm_profile_workflow(&mut workflow, draft, &mut stack, &mut raw);
                }
            }
            SystemVerb::Back => close_profile_modal(&mut workflow, &mut stack, &mut raw),
            _ => {}
        }
    }
}

fn profile_modal_actions(
    mut actions: MessageReader<ProfileModalAction>,
    mut workflow: ResMut<ProfileWorkflowState>,
    mut draft: Option<ResMut<crate::draft::SettingsDraft>>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<dtx_input::RawInputOwned>,
) {
    for action in actions.read() {
        if !workflow.is_open() {
            continue;
        }
        match action {
            ProfileModalAction::Choose(index) => {
                workflow.selected = (*index).min(workflow.choices.len().saturating_sub(1));
                if let Some(draft) = draft.as_deref_mut() {
                    confirm_profile_workflow(&mut workflow, draft, &mut stack, &mut raw);
                }
            }
            ProfileModalAction::Confirm => {
                if let Some(draft) = draft.as_deref_mut() {
                    confirm_profile_workflow(&mut workflow, draft, &mut stack, &mut raw);
                }
            }
            ProfileModalAction::Cancel => {
                close_profile_modal(&mut workflow, &mut stack, &mut raw);
            }
        }
    }
}

fn finish_profile_open_frame(mut workflow: ResMut<ProfileWorkflowState>) {
    workflow.opened_this_frame = false;
}

pub fn cleanup_profile_workflow(
    mut workflow: ResMut<ProfileWorkflowState>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<dtx_input::RawInputOwned>,
) {
    close_profile_modal(&mut workflow, &mut stack, &mut raw);
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<ProfileWorkflowState>()
        .init_resource::<dtx_input::RawInputOwned>()
        .add_message::<ActivateProfileRow>()
        .add_message::<ProfileModalAction>()
        .add_message::<KeyboardInput>()
        .add_systems(
            Update,
            (
                activate_profile_rows,
                raw_profile_keyboard,
                profile_modal_navigation,
                profile_modal_actions,
                finish_profile_open_frame,
            )
                .chain()
                .after(crate::navigation::consume_settings_navigation)
                .run_if(in_state(game_shell::AppState::Settings)),
        );
}

pub fn rows(context: &PageContext<'_>) -> Vec<SettingsRow> {
    let keyboard = context.draft.active_keyboard_draft().unwrap_or_default();
    let keyboard_availability = availability(&context.access.keyboard);
    let keyboard_builtin =
        keyboard_builtins().contains_key(&context.draft.keyboard_registry.draft.active);
    let binding_availability =
        if keyboard_builtin && keyboard_availability == RowAvailability::Enabled {
            RowAvailability::Disabled {
                reason: "Duplicate this built-in profile before editing bindings".into(),
            }
        } else {
            keyboard_availability.clone()
        };

    let mut rows = vec![
        status(
            RowId("controls.banner"),
            "Input profiles",
            format!(
                "Keyboard: {} · MIDI: {}",
                context.draft.keyboard_registry.draft.active,
                context.draft.midi_registry.draft.active
            ),
        ),
        profile_action(
            RowId("controls.profile.select"),
            "Select keyboard profile",
            "controls.profile.select",
            keyboard_availability.clone(),
        ),
        profile_action(
            RowId("controls.profile.create"),
            "Create keyboard profile",
            "controls.profile.create",
            keyboard_availability.clone(),
        ),
        profile_action(
            RowId("controls.profile.rename"),
            "Rename keyboard profile",
            "controls.profile.rename",
            if keyboard_builtin && keyboard_availability == RowAvailability::Enabled {
                RowAvailability::Disabled {
                    reason: "Built-in profiles must be duplicated before editing".into(),
                }
            } else {
                keyboard_availability.clone()
            },
        ),
        profile_action(
            RowId("controls.profile.duplicate"),
            "Duplicate keyboard profile",
            "controls.profile.duplicate",
            keyboard_availability.clone(),
        ),
        profile_action(
            RowId("controls.profile.delete"),
            "Delete keyboard profile",
            "controls.profile.delete",
            if keyboard_builtin && keyboard_availability == RowAvailability::Enabled {
                RowAvailability::Disabled {
                    reason: "Built-in profiles cannot be deleted".into(),
                }
            } else {
                keyboard_availability.clone()
            },
        ),
    ];

    for lane in BINDABLE_CHANNELS {
        rows.push(binding_row(
            keyboard_lane_id(lane),
            lane_label(lane).into(),
            format_keys(keyboard.map.get(&lane).map(Vec::as_slice).unwrap_or(&[])),
            binding_availability.clone(),
            SettingsRowSource::KeyboardBinding {
                lane: Some(lane),
                verb: None,
            },
        ));
    }

    for verb in SYSTEM_VERBS {
        let sharing = if verb.allows_lane_sharing() {
            "Menu binding; sharing with gameplay lanes is allowed."
        } else {
            "Live-system binding; gameplay lane sources are refused."
        };
        let keyboard_value = if keyboard.system.get(&verb).is_none_or(Vec::is_empty) {
            let fallback = effective_keyboard_sources(&keyboard, verb);
            if fallback.is_empty() {
                "Unbound".into()
            } else {
                format!("Default recovery: {}", format_keys(&fallback))
            }
        } else {
            format_keys(keyboard.system.get(&verb).map(Vec::as_slice).unwrap_or(&[]))
        };
        let conflict = keyboard
            .system
            .get(&verb)
            .into_iter()
            .flatten()
            .find_map(|key| {
                keyboard.key_owners(*key).into_iter().next().map(|owner| {
                    format!(
                        "{key:?}: {} conflicts with {}.",
                        verb.label(),
                        lane_label(owner)
                    )
                })
            });
        let description = conflict.as_deref().unwrap_or(sharing);
        rows.push(binding_row_with_description(
            keyboard_system_id(verb),
            verb.label().into(),
            keyboard_value,
            description,
            binding_availability.clone(),
            SettingsRowSource::KeyboardBinding {
                lane: None,
                verb: Some(verb),
            },
        ));
    }

    rows.push(status(
        RowId("controls.conflicts"),
        "Conflict policy",
        "Lane replacement requires confirmation; menu systems may share; live systems may not share lane-owned sources.".into(),
    ));
    rows.push(status(
        RowId("controls.recovery"),
        "Keyboard recovery",
        "Unbound menu actions use the built-in keyboard recovery bindings.".into(),
    ));
    rows.push(status(
        RowId("controls.mouse-policy"),
        "Mouse policy",
        "Mouse clicks select controls but are never captured as bindings.".into(),
    ));
    let identity = if context.identity_available {
        format!(
            "Keyboard profile {}; MIDI profile {}",
            context.identity.keyboard_profile, context.identity.midi_profile
        )
    } else {
        "input identity unavailable".into()
    };
    let connected = if context.midi_status_available {
        format!("connected {}", context.midi_connected)
    } else {
        "MIDI connection status unavailable".into()
    };
    let last_hit = if !context.last_midi_hit_available {
        "MIDI hit status unavailable".into()
    } else {
        context.last_midi_hit.at.map_or_else(
            || "no MIDI hit observed".into(),
            |_| format!("last MIDI note {}", context.last_midi_hit.note),
        )
    };
    let songs = context.song_db.map_or_else(
        || "song library unavailable".into(),
        |songs| format!("{} songs", songs.len()),
    );
    let ports = if !context.ports_available {
        "MIDI port list unavailable".into()
    } else if context.ports.is_empty() {
        "no enumerated MIDI ports".into()
    } else {
        format!("ports {}", context.ports.join(", "))
    };
    rows.push(status(
        RowId("controls.runtime-context"),
        "Runtime input context",
        format!("{identity}; {connected}; {last_hit}; {songs}; {ports}.",),
    ));
    rows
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

fn profile_action(
    id: RowId,
    label: &str,
    action: &'static str,
    availability: RowAvailability,
) -> SettingsRow {
    let mut row = SettingsRow::action(id, label);
    row.source = SettingsRowSource::Action(action);
    row.availability = availability;
    row
}

fn binding_row(
    id: RowId,
    label: String,
    value: String,
    availability: RowAvailability,
    source: SettingsRowSource,
) -> SettingsRow {
    binding_row_with_description(
        id,
        label,
        value,
        "Capture or clear this binding.",
        availability,
        source,
    )
}

fn binding_row_with_description(
    id: RowId,
    label: String,
    value: String,
    description: &str,
    availability: RowAvailability,
    source: SettingsRowSource,
) -> SettingsRow {
    SettingsRow {
        id,
        label,
        value,
        description: description.into(),
        keywords: vec!["input", "binding", "keyboard", "midi", "controls"],
        kind: SettingsRowKind::BindingCapture,
        availability,
        source,
        preview_effect: PreviewEffect::None,
    }
}

fn format_keys(keys: &[dtx_input::KeyCode]) -> String {
    if keys.is_empty() {
        "Unbound".into()
    } else {
        keys.iter()
            .map(|key| format!("{key:?}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

pub(crate) const fn lane_label(lane: EChannel) -> &'static str {
    match lane {
        EChannel::HiHatClose => "Hi-Hat Close",
        EChannel::Snare => "Snare",
        EChannel::BassDrum => "Bass Drum",
        EChannel::HighTom => "High Tom",
        EChannel::LowTom => "Low Tom",
        EChannel::FloorTom => "Floor Tom",
        EChannel::Cymbal => "Cymbal",
        EChannel::HiHatOpen => "Hi-Hat Open",
        EChannel::RideCymbal => "Ride Cymbal",
        EChannel::LeftCymbal => "Left Cymbal",
        EChannel::LeftPedal => "Left Pedal",
        EChannel::LeftBassDrum => "Left Bass Drum",
        _ => "Drum Lane",
    }
}

const fn keyboard_lane_id(lane: EChannel) -> RowId {
    RowId(match lane {
        EChannel::HiHatClose => "controls.lane.HH",
        EChannel::Snare => "controls.lane.SD",
        EChannel::BassDrum => "controls.lane.BD",
        EChannel::HighTom => "controls.lane.HT",
        EChannel::LowTom => "controls.lane.LT",
        EChannel::FloorTom => "controls.lane.FT",
        EChannel::Cymbal => "controls.lane.CY",
        EChannel::HiHatOpen => "controls.lane.HHO",
        EChannel::RideCymbal => "controls.lane.RD",
        EChannel::LeftCymbal => "controls.lane.LC",
        EChannel::LeftPedal => "controls.lane.LP",
        EChannel::LeftBassDrum => "controls.lane.LBD",
        _ => "controls.lane.unknown",
    })
}

const fn keyboard_system_id(verb: SystemVerb) -> RowId {
    RowId(match verb {
        SystemVerb::NavigateUp => "controls.system.navigate-up",
        SystemVerb::NavigateDown => "controls.system.navigate-down",
        SystemVerb::NavigateLeft => "controls.system.navigate-left",
        SystemVerb::NavigateRight => "controls.system.navigate-right",
        SystemVerb::Confirm => "controls.system.confirm",
        SystemVerb::Back => "controls.system.back",
        SystemVerb::PreviousTab => "controls.system.previous-tab",
        SystemVerb::NextTab => "controls.system.next-tab",
        SystemVerb::PreviousPage => "controls.system.previous-page",
        SystemVerb::NextPage => "controls.system.next-page",
        SystemVerb::Decrease => "controls.system.decrease",
        SystemVerb::Increase => "controls.system.increase",
        SystemVerb::Preview => "controls.system.preview",
        SystemVerb::OpenSystemMenu => "controls.system.open-system-menu",
        SystemVerb::Pause => "controls.system.pause",
        SystemVerb::Restart => "controls.system.restart",
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Instant;

    use dtx_config::Config;
    use dtx_input::{
        profiles::{keyboard_registry, midi_registry},
        ActiveInputIdentity, InputReadiness, LastMidiHit, BINDABLE_CHANNELS, SYSTEM_VERBS,
    };
    use game_shell::{InputSource, NavAction, NavContext, NavContextStack, SystemVerb};

    use super::*;

    fn press_key(app: &mut App, key_code: dtx_input::KeyCode, logical_key: Key) {
        app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key,
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }

    fn type_text(app: &mut App, text: &str) {
        for character in text.chars() {
            press_key(
                app,
                dtx_input::KeyCode::Unidentified(
                    bevy::input::keyboard::NativeKeyCode::Unidentified,
                ),
                Key::Character(character.to_string().into()),
            );
        }
    }

    fn clear_profile_input(app: &mut App) {
        let count = app
            .world()
            .resource::<ProfileWorkflowState>()
            .input
            .chars()
            .count();
        for _ in 0..count {
            press_key(app, dtx_input::KeyCode::Backspace, Key::Backspace);
        }
    }
    use crate::{
        draft::SettingsDraft,
        model::{RowAvailability, SettingsRowSource},
        pages::PageContext,
        session::{RegistryAccess, SettingsAccess},
    };

    fn fixture_draft() -> SettingsDraft {
        SettingsDraft::from_entries(Config::default(), keyboard_registry(), midi_registry())
    }

    #[test]
    fn controls_contains_every_lane_and_system_verb() {
        let draft = fixture_draft();
        let access = SettingsAccess {
            keyboard: RegistryAccess::Writable,
            midi: RegistryAccess::Writable,
        };
        let readiness = InputReadiness::default();
        let identity = ActiveInputIdentity::default();
        let last = LastMidiHit::default();
        let context =
            PageContext::without_library(&draft, &access, &readiness, &identity, false, &last);
        let rows = super::rows(&context);

        for lane in BINDABLE_CHANNELS {
            assert!(rows.iter().any(|row| matches!(
                row.source,
                SettingsRowSource::KeyboardBinding { lane: Some(candidate), verb: None }
                    if candidate == lane
            )));
        }
        for verb in SYSTEM_VERBS {
            assert!(rows.iter().any(|row| matches!(
                row.source,
                SettingsRowSource::KeyboardBinding { lane: None, verb: Some(candidate) }
                    if candidate == verb
            )));
        }
    }

    #[test]
    fn builtin_binding_rows_require_duplicate_and_user_copy_enables_them() {
        let mut draft = fixture_draft();
        let access = SettingsAccess {
            keyboard: RegistryAccess::Writable,
            midi: RegistryAccess::Writable,
        };
        let readiness = InputReadiness::default();
        let identity = ActiveInputIdentity::default();
        let last = LastMidiHit::default();
        let rows = super::rows(&PageContext::without_library(
            &draft, &access, &readiness, &identity, false, &last,
        ));
        assert!(rows
            .iter()
            .filter(|row| matches!(row.source, SettingsRowSource::KeyboardBinding { .. }))
            .all(|row| matches!(
                &row.availability,
                RowAvailability::Disabled { reason } if reason.contains("Duplicate")
            )));

        apply_keyboard_profile_action(&mut draft, KeyboardProfileAction::Duplicate)
            .expect("duplicate creates editable user profile");
        let rows = super::rows(&PageContext::without_library(
            &draft, &access, &readiness, &identity, false, &last,
        ));
        assert!(rows
            .iter()
            .filter(|row| matches!(row.source, SettingsRowSource::KeyboardBinding { .. }))
            .all(|row| row.availability == RowAvailability::Enabled));
    }

    #[test]
    fn live_system_conflict_names_source_verb_and_lane_owner() {
        let mut draft = fixture_draft();
        apply_keyboard_profile_action(&mut draft, KeyboardProfileAction::Duplicate)
            .expect("editable profile");
        let active = draft.keyboard_registry.draft.active.clone();
        let profile = draft
            .keyboard_registry
            .draft
            .profiles
            .get_mut(&active)
            .expect("profile");
        profile.add_key(dtx_core::EChannel::Snare, dtx_input::KeyCode::KeyQ);
        profile.add_system_key(SystemVerb::Pause, dtx_input::KeyCode::KeyQ);
        let access = SettingsAccess {
            keyboard: RegistryAccess::Writable,
            midi: RegistryAccess::Writable,
        };
        let readiness = InputReadiness::default();
        let identity = ActiveInputIdentity::default();
        let last = LastMidiHit::default();
        let rows = super::rows(&PageContext::without_library(
            &draft, &access, &readiness, &identity, false, &last,
        ));
        let pause = rows
            .iter()
            .find(|row| row.id == RowId("controls.system.pause"))
            .expect("Pause row");
        assert!(pause.description.contains("KeyQ"));
        assert!(pause.description.contains("Pause"));
        assert!(pause.description.contains("Snare"));
        let confirm = rows
            .iter()
            .find(|row| row.id == RowId("controls.system.confirm"))
            .expect("Confirm row");
        assert!(confirm
            .description
            .contains("sharing with gameplay lanes is allowed"));
    }

    #[derive(Resource, Default)]
    struct RuntimeRowProbe(String);

    fn probe_runtime_rows(
        runtime: crate::pages::PageRuntimeSignals,
        draft: Res<SettingsDraft>,
        access: Res<SettingsAccess>,
        readiness: Res<InputReadiness>,
        mut probe: ResMut<RuntimeRowProbe>,
    ) {
        probe.0 = crate::pages::runtime_rows(
            crate::model::SettingsPage::Controls,
            &readiness,
            Some(&draft),
            Some(&access),
            runtime.view(),
        )
        .into_iter()
        .find(|row| row.id == RowId("controls.runtime-context"))
        .map(|row| row.description)
        .unwrap_or_default();
    }

    #[test]
    fn system_param_threads_actual_optional_runtime_resources_into_rows() {
        let mut app = App::new();
        app.insert_resource(fixture_draft())
            .insert_resource(SettingsAccess {
                keyboard: RegistryAccess::Writable,
                midi: RegistryAccess::Writable,
            })
            .init_resource::<InputReadiness>()
            .insert_resource(ActiveInputIdentity {
                keyboard_profile: "Actual Keyboard".into(),
                midi_profile: "Actual Kit".into(),
                configured_midi_port: Some("Configured".into()),
                connected_midi_port: Some("Live Port".into()),
            })
            .insert_resource(dtx_input::MidiConnected(true))
            .insert_resource(LastMidiHit {
                note: 77,
                at: Some(Instant::now()),
                ..default()
            })
            .insert_resource(dtx_library::SongDb::default())
            .insert_resource(crate::model::AvailableMidiPorts(vec!["Live Port".into()]))
            .init_resource::<RuntimeRowProbe>()
            .add_systems(Update, probe_runtime_rows);
        app.update();
        let evidence = &app.world().resource::<RuntimeRowProbe>().0;
        assert!(evidence.contains("Actual Keyboard"));
        assert!(evidence.contains("Actual Kit"));
        assert!(evidence.contains("connected true"));
        assert!(evidence.contains("note 77"));
        assert!(evidence.contains("0 songs"));
        assert!(evidence.contains("Live Port"));
    }

    #[test]
    fn read_only_keyboard_disables_mutations_with_truthful_reason() {
        let draft = fixture_draft();
        let access = SettingsAccess {
            keyboard: RegistryAccess::ReadOnly {
                path: PathBuf::from("/readonly/keyboard-profiles.toml"),
                reason: "parse failed".into(),
            },
            midi: RegistryAccess::Writable,
        };
        let readiness = InputReadiness::default();
        let identity = ActiveInputIdentity::default();
        let last = LastMidiHit::default();
        let context =
            PageContext::without_library(&draft, &access, &readiness, &identity, false, &last);

        for row in super::rows(&context).iter().filter(|row| {
            matches!(row.source, SettingsRowSource::KeyboardBinding { .. })
                || matches!(row.source, SettingsRowSource::Action(action) if action.starts_with("controls.profile"))
        }) {
            assert!(matches!(
                &row.availability,
                RowAvailability::Disabled { reason }
                    if reason.contains("/readonly/keyboard-profiles.toml")
                        && reason.contains("parse failed")
            ));
        }
    }

    #[test]
    fn profile_workflows_use_registry_rules_and_confirm_delete() {
        let mut draft = fixture_draft();
        let duplicate = apply_keyboard_profile_action(&mut draft, KeyboardProfileAction::Duplicate)
            .expect("built-in can be duplicated");
        assert_ne!(duplicate, dtx_input::profiles::KEYBOARD_DEFAULT_NAME);
        assert!(draft
            .keyboard_registry
            .draft
            .profiles
            .contains_key(&duplicate));

        let renamed = apply_keyboard_profile_action(
            &mut draft,
            KeyboardProfileAction::Rename {
                name: "Studio".into(),
            },
        )
        .expect("user profile can be renamed");
        assert_eq!(renamed, "Studio");
        assert!(apply_keyboard_profile_action(
            &mut draft,
            KeyboardProfileAction::Delete { confirmed: false }
        )
        .is_err());
        assert_eq!(draft.keyboard_registry.draft.active, "Studio");
        apply_keyboard_profile_action(
            &mut draft,
            KeyboardProfileAction::Delete { confirmed: true },
        )
        .expect("confirmed user profile deletion succeeds");
        assert_eq!(
            draft.keyboard_registry.draft.active,
            dtx_input::profiles::KEYBOARD_DEFAULT_NAME
        );
    }

    #[test]
    fn create_select_and_builtin_refusals_are_explicit() {
        let mut draft = fixture_draft();
        assert!(apply_keyboard_profile_action(
            &mut draft,
            KeyboardProfileAction::Rename {
                name: "Nope".into()
            }
        )
        .is_err());
        assert!(apply_keyboard_profile_action(
            &mut draft,
            KeyboardProfileAction::Delete { confirmed: true }
        )
        .is_err());

        apply_keyboard_profile_action(
            &mut draft,
            KeyboardProfileAction::Create {
                name: "Studio".into(),
            },
        )
        .expect("validated user profile is created");
        assert_eq!(draft.keyboard_registry.draft.active, "Studio");
        apply_keyboard_profile_action(
            &mut draft,
            KeyboardProfileAction::Select(dtx_input::profiles::KEYBOARD_DEFAULT_NAME.to_owned()),
        )
        .expect("built-in profile can be selected");
        assert_eq!(
            draft.keyboard_registry.draft.active,
            dtx_input::profiles::KEYBOARD_DEFAULT_NAME
        );
    }

    #[test]
    fn profile_rows_are_reachable_and_delete_uses_modal_confirmation() {
        let mut draft = fixture_draft();
        apply_keyboard_profile_action(&mut draft, KeyboardProfileAction::Duplicate)
            .expect("fixture user profile");
        let original = draft.keyboard_registry.draft.active.clone();
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .insert_resource(draft)
            .init_resource::<NavContextStack>()
            .add_message::<NavAction>();
        plugin(&mut app);

        app.world_mut()
            .write_message(ActivateProfileRow(RowId("controls.profile.duplicate")));
        app.update();
        let duplicated = app
            .world()
            .resource::<SettingsDraft>()
            .keyboard_registry
            .draft
            .active
            .clone();
        assert_ne!(duplicated, original);

        app.world_mut()
            .write_message(ActivateProfileRow(RowId("controls.profile.delete")));
        app.update();
        assert!(
            app.world()
                .resource::<ProfileWorkflowState>()
                .delete_confirmation
        );
        assert_eq!(
            app.world().resource::<NavContextStack>().top(),
            Some(NavContext::ModalDialog)
        );
        assert!(app
            .world()
            .resource::<SettingsDraft>()
            .keyboard_registry
            .draft
            .profiles
            .contains_key(&duplicated));

        press_key(&mut app, dtx_input::KeyCode::Enter, Key::Enter);
        assert!(
            !app.world()
                .resource::<ProfileWorkflowState>()
                .delete_confirmation
        );
        assert_ne!(
            app.world()
                .resource::<SettingsDraft>()
                .keyboard_registry
                .draft
                .active,
            duplicated
        );
        assert_ne!(
            app.world().resource::<NavContextStack>().top(),
            Some(NavContext::ModalDialog)
        );
    }

    #[test]
    fn create_rename_select_and_cancel_run_as_visible_user_driven_workflows() {
        let initial = fixture_draft();
        let initial_registry = initial.keyboard_registry.draft.clone();
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .insert_resource(initial)
            .init_resource::<NavContextStack>()
            .add_message::<NavAction>();
        plugin(&mut app);

        app.world_mut()
            .write_message(ActivateProfileRow(RowId("controls.profile.create")));
        app.update();
        assert!(app
            .world()
            .resource::<ProfileWorkflowState>()
            .input
            .starts_with("Keyboard profile"));
        assert_eq!(
            app.world()
                .resource::<SettingsDraft>()
                .keyboard_registry
                .draft,
            initial_registry
        );

        clear_profile_input(&mut app);
        type_text(&mut app, dtx_input::profiles::KEYBOARD_DEFAULT_NAME);
        press_key(&mut app, dtx_input::KeyCode::Enter, Key::Enter);
        assert!(app.world().resource::<ProfileWorkflowState>().is_open());
        assert!(app
            .world()
            .resource::<ProfileWorkflowState>()
            .error
            .is_some());
        assert_eq!(
            app.world()
                .resource::<SettingsDraft>()
                .keyboard_registry
                .draft,
            initial_registry
        );
        press_key(&mut app, dtx_input::KeyCode::Escape, Key::Escape);
        assert!(!app.world().resource::<ProfileWorkflowState>().is_open());
        assert!(!app.world().resource::<dtx_input::RawInputOwned>().0);
        assert_eq!(
            app.world()
                .resource::<SettingsDraft>()
                .keyboard_registry
                .draft,
            initial_registry
        );

        app.world_mut()
            .write_message(ActivateProfileRow(RowId("controls.profile.duplicate")));
        app.update();
        let duplicated = app
            .world()
            .resource::<SettingsDraft>()
            .keyboard_registry
            .draft
            .active
            .clone();
        app.world_mut()
            .write_message(ActivateProfileRow(RowId("controls.profile.rename")));
        app.update();
        assert_eq!(
            app.world().resource::<ProfileWorkflowState>().input,
            duplicated
        );
        clear_profile_input(&mut app);
        type_text(&mut app, "Studio");
        press_key(&mut app, dtx_input::KeyCode::Enter, Key::Enter);
        assert_eq!(
            app.world()
                .resource::<SettingsDraft>()
                .keyboard_registry
                .draft
                .active,
            "Studio"
        );

        app.world_mut()
            .write_message(ActivateProfileRow(RowId("controls.profile.select")));
        app.update();
        let default_index = app
            .world()
            .resource::<ProfileWorkflowState>()
            .choices
            .iter()
            .position(|name| name == dtx_input::profiles::KEYBOARD_DEFAULT_NAME)
            .expect("built-in profile is present in the chooser");
        app.world_mut()
            .write_message(ProfileModalAction::Choose(default_index));
        app.update();
        assert_eq!(
            app.world()
                .resource::<SettingsDraft>()
                .keyboard_registry
                .draft
                .active,
            dtx_input::profiles::KEYBOARD_DEFAULT_NAME
        );
        assert!(!app.world().resource::<ProfileWorkflowState>().is_open());
    }

    #[test]
    fn delete_opening_confirm_cannot_self_confirm_in_the_same_frame() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<NavContextStack>()
            .add_message::<NavAction>()
            .add_message::<game_shell::TransitionRequest>()
            .add_plugins(crate::GameSettingsPlugin);
        app.update();
        let mut draft = fixture_draft();
        let active = apply_keyboard_profile_action(&mut draft, KeyboardProfileAction::Duplicate)
            .expect("fixture user profile");
        app.world_mut().insert_resource(draft);
        *app.world_mut()
            .resource_mut::<crate::state::SettingsState>() = crate::state::SettingsState {
            page: crate::model::SettingsPage::Controls,
            focus: crate::state::SettingsFocus::Rows { index: 5 },
        };
        app.world_mut()
            .resource_mut::<NavContextStack>()
            .push(NavContext::SettingsRows);

        app.world_mut().write_message(NavAction {
            verb: SystemVerb::Confirm,
            source: InputSource::Keyboard,
            coarse: false,
            repeated: false,
        });
        app.update();

        assert!(app
            .world()
            .resource::<SettingsDraft>()
            .keyboard_registry
            .draft
            .profiles
            .contains_key(&active));
        assert!(
            app.world()
                .resource::<ProfileWorkflowState>()
                .delete_confirmation
        );

        press_key(&mut app, dtx_input::KeyCode::Enter, Key::Enter);
        assert!(!app
            .world()
            .resource::<SettingsDraft>()
            .keyboard_registry
            .draft
            .profiles
            .contains_key(&active));
    }
}
