use bevy::prelude::*;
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

#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub struct ProfileWorkflowState {
    pub delete_confirmation: bool,
    pub error: Option<String>,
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
) {
    for action in actions.read() {
        let Some(draft) = draft.as_deref_mut() else {
            continue;
        };
        let result = match action.0 .0 {
            "controls.profile.select" => {
                let builtins = keyboard_builtins();
                let names = builtins
                    .keys()
                    .chain(draft.keyboard_registry.draft.profiles.keys())
                    .cloned()
                    .collect::<Vec<_>>();
                let current = names
                    .iter()
                    .position(|name| name == &draft.keyboard_registry.draft.active)
                    .unwrap_or(0);
                names.get((current + 1) % names.len().max(1)).map_or_else(
                    || Err("no keyboard profiles are available".into()),
                    |name| {
                        apply_keyboard_profile_action(
                            draft,
                            KeyboardProfileAction::Select(name.clone()),
                        )
                    },
                )
            }
            "controls.profile.create" => {
                let builtins = keyboard_builtins();
                let name = suggest_copy_name(
                    "Keyboard profile",
                    builtins
                        .keys()
                        .chain(draft.keyboard_registry.draft.profiles.keys())
                        .map(String::as_str),
                );
                apply_keyboard_profile_action(draft, KeyboardProfileAction::Create { name })
            }
            "controls.profile.rename" => {
                let builtins = keyboard_builtins();
                let name = suggest_copy_name(
                    &draft.keyboard_registry.draft.active,
                    builtins
                        .keys()
                        .chain(draft.keyboard_registry.draft.profiles.keys())
                        .map(String::as_str),
                );
                apply_keyboard_profile_action(draft, KeyboardProfileAction::Rename { name })
            }
            "controls.profile.duplicate" => {
                apply_keyboard_profile_action(draft, KeyboardProfileAction::Duplicate)
            }
            "controls.profile.delete" => {
                workflow.delete_confirmation = true;
                workflow.error = None;
                stack.push(NavContext::ModalDialog);
                continue;
            }
            _ => continue,
        };
        workflow.error = result.err();
    }
}

fn confirm_profile_delete(
    mut actions: MessageReader<NavAction>,
    mut workflow: ResMut<ProfileWorkflowState>,
    mut draft: Option<ResMut<crate::draft::SettingsDraft>>,
    mut stack: ResMut<NavContextStack>,
) {
    for action in actions.read() {
        if !workflow.delete_confirmation || stack.top() != Some(NavContext::ModalDialog) {
            continue;
        }
        match action.verb {
            SystemVerb::Confirm => {
                workflow.error = draft.as_deref_mut().and_then(|draft| {
                    apply_keyboard_profile_action(
                        draft,
                        KeyboardProfileAction::Delete { confirmed: true },
                    )
                    .err()
                });
                workflow.delete_confirmation = false;
                stack.pop(NavContext::ModalDialog);
            }
            SystemVerb::Back => {
                workflow.delete_confirmation = false;
                stack.pop(NavContext::ModalDialog);
            }
            _ => {}
        }
    }
}

pub fn cleanup_profile_workflow(
    mut workflow: ResMut<ProfileWorkflowState>,
    mut stack: ResMut<NavContextStack>,
) {
    *workflow = ProfileWorkflowState::default();
    stack.pop(NavContext::ModalDialog);
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<ProfileWorkflowState>()
        .add_message::<ActivateProfileRow>()
        .add_systems(
            Update,
            (activate_profile_rows, confirm_profile_delete)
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
            keyboard_availability.clone(),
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
        rows.push(binding_row_with_description(
            keyboard_system_id(verb),
            verb.label().into(),
            keyboard_value,
            sharing,
            keyboard_availability.clone(),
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

const fn lane_label(lane: EChannel) -> &'static str {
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

    use dtx_config::Config;
    use dtx_input::{
        profiles::{keyboard_registry, midi_registry},
        ActiveInputIdentity, InputReadiness, LastMidiHit, BINDABLE_CHANNELS, SYSTEM_VERBS,
    };
    use game_shell::{InputSource, NavAction, NavContext, NavContextStack, SystemVerb};

    use super::*;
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

        app.world_mut().write_message(NavAction {
            verb: SystemVerb::Confirm,
            source: InputSource::Keyboard,
            coarse: false,
            repeated: false,
        });
        app.update();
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
}
