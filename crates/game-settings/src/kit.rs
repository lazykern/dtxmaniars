use std::time::Instant;

use bevy::{
    input::{
        keyboard::{Key, KeyboardInput},
        ButtonState,
    },
    prelude::*,
};
use dtx_input::{
    midi::available_ports,
    profiles::{midi_builtins, MidiProfile},
    readiness::{test_throne_note, GuidedHitOutcome},
    LastMidiHit, RawInputOwned, SystemVerb, THRONE_VERBS,
};
use dtx_persistence::suggest_copy_name;
use game_shell::{InputSource, NavAction, NavContext, NavContextStack};

use crate::{
    draft::SettingsDraft,
    model::{AvailableMidiPorts, RowId},
    pages::kit::{apply_midi_profile_action, port_choices, MidiProfileAction},
};

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct KitWorkflowSet;

#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub struct GuidedThroneState {
    pub expected: Option<SystemVerb>,
    pub last_outcome: Option<GuidedHitOutcome>,
    pub last_seen_at: Option<Instant>,
}

pub fn normalize_ports(mut ports: Vec<String>) -> Vec<String> {
    ports.retain(|name| !name.trim().is_empty());
    ports.sort();
    ports.dedup();
    ports
}

pub fn guided_outcome_copy(outcome: &GuidedHitOutcome) -> String {
    match outcome {
        GuidedHitOutcome::Expected { verb } => format!("Matched {}", verb.label()),
        GuidedHitOutcome::Unbound => "Unbound note".into(),
        GuidedHitOutcome::OtherOwners { owners } => {
            let names = owners
                .iter()
                .map(|owner| match owner {
                    dtx_input::readiness::BindingOwner::Lane(lane) => {
                        crate::pages::controls::lane_label(*lane).to_owned()
                    }
                    dtx_input::readiness::BindingOwner::System(verb) => verb.label().to_owned(),
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!("Owned by {names}")
        }
    }
}

pub const fn guided_mutations_available(state: &GuidedThroneState) -> bool {
    state.expected.is_some()
}

pub fn advance_guided_throne(
    state: &mut GuidedThroneState,
    profile: &MidiProfile,
    hit: &LastMidiHit,
) -> bool {
    let Some(expected) = state.expected else {
        return false;
    };
    let Some(at) = hit.at else { return false };
    if state.last_seen_at.is_some_and(|seen| at <= seen) {
        return false;
    }
    state.last_seen_at = Some(at);
    if hit_is_below_threshold(profile, hit) {
        return false;
    }
    let outcome = test_throne_note(profile, expected, hit.note);
    if matches!(outcome, GuidedHitOutcome::Expected { .. }) {
        state.expected = THRONE_VERBS
            .iter()
            .position(|verb| *verb == expected)
            .and_then(|index| THRONE_VERBS.get(index + 1))
            .copied();
    }
    state.last_outcome = Some(outcome);
    true
}

pub const fn hit_is_below_threshold(profile: &MidiProfile, hit: &LastMidiHit) -> bool {
    hit.velocity == 0 || hit.velocity <= profile.velocity_threshold
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KitWorkflowMode {
    Port,
    ProfileSelect,
    ProfileCreate,
    ProfileRename,
    ProfileDelete,
    Threshold,
    Guided,
}

#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub struct KitWorkflowState {
    pub mode: Option<KitWorkflowMode>,
    pub input: String,
    pub choices: Vec<String>,
    pub selected: usize,
    pub error: Option<String>,
    pub guided_verb: Option<SystemVerb>,
    pub active_name: String,
    pub fallback_name: String,
    opened_this_frame: bool,
}

impl KitWorkflowState {
    pub fn is_open(&self) -> bool {
        self.mode.is_some()
    }
}

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActivateKitRow(pub RowId);

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum KitModalAction {
    Choose(usize),
    Confirm,
    Cancel,
    Adjust(i32),
    Rebind,
    Clear,
}

#[derive(Resource)]
struct PortRefreshTimer(Timer);

#[derive(Resource, Clone, Copy)]
struct MidiPortEnumerator(fn() -> Vec<String>);

impl Default for MidiPortEnumerator {
    fn default() -> Self {
        Self(available_ports)
    }
}

impl Default for PortRefreshTimer {
    fn default() -> Self {
        Self(Timer::from_seconds(1.0, TimerMode::Repeating))
    }
}

fn enumerate_ports(
    enumerator: Res<MidiPortEnumerator>,
    mut ports: ResMut<AvailableMidiPorts>,
    mut timer: ResMut<PortRefreshTimer>,
) {
    let next = normalize_ports((enumerator.0)());
    if ports.0 != next {
        ports.0 = next;
    }
    timer.0.reset();
}

fn refresh_ports_periodically(
    time: Option<Res<Time>>,
    enumerator: Res<MidiPortEnumerator>,
    mut timer: ResMut<PortRefreshTimer>,
    mut ports: ResMut<AvailableMidiPorts>,
) {
    let Some(time) = time else { return };
    if timer.0.tick(time.delta()).just_finished() {
        let next = normalize_ports((enumerator.0)());
        if ports.0 != next {
            ports.0 = next;
        }
    }
}

fn open_modal(state: &mut KitWorkflowState, stack: &mut NavContextStack, raw: &mut RawInputOwned) {
    state.error = None;
    state.opened_this_frame = true;
    stack.push(NavContext::ModalDialog);
    raw.0 = true;
}

fn close_modal(state: &mut KitWorkflowState, stack: &mut NavContextStack, raw: &mut RawInputOwned) {
    *state = KitWorkflowState::default();
    stack.pop(NavContext::ModalDialog);
    raw.0 = false;
}

fn close_modal_and_disarm(
    state: &mut KitWorkflowState,
    guided: &mut GuidedThroneState,
    stack: &mut NavContextStack,
    raw: &mut RawInputOwned,
) {
    if state.mode == Some(KitWorkflowMode::Guided) {
        guided.expected = None;
    }
    close_modal(state, stack, raw);
}

fn active_user_midi_mut(draft: &mut SettingsDraft) -> Result<&mut MidiProfile, String> {
    let active = draft.midi_registry.draft.active.clone();
    draft
        .midi_registry
        .draft
        .profiles
        .get_mut(&active)
        .ok_or_else(|| "Duplicate this built-in profile before editing MIDI settings".into())
}

#[allow(clippy::too_many_arguments)]
fn activate_rows(
    mut actions: MessageReader<ActivateKitRow>,
    mut state: ResMut<KitWorkflowState>,
    mut draft: Option<ResMut<SettingsDraft>>,
    ports: Res<AvailableMidiPorts>,
    mut guided: ResMut<GuidedThroneState>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<RawInputOwned>,
    last: Option<Res<LastMidiHit>>,
) {
    for action in actions.read() {
        let Some(draft) = draft.as_deref_mut() else {
            continue;
        };
        match action.0 .0 {
            "kit.port" => {
                let configured = draft.active_midi_draft().and_then(|profile| profile.port);
                state.choices = port_choices(&ports.0, configured.as_deref());
                state.selected = state
                    .choices
                    .iter()
                    .position(|choice| configured.as_deref().unwrap_or("None") == choice)
                    .unwrap_or(0);
                state.mode = Some(KitWorkflowMode::Port);
            }
            "kit.profile.select" => {
                state.choices = midi_builtins()
                    .keys()
                    .chain(draft.midi_registry.draft.profiles.keys())
                    .cloned()
                    .collect();
                state.selected = state
                    .choices
                    .iter()
                    .position(|name| name == &draft.midi_registry.draft.active)
                    .unwrap_or(0);
                state.mode = Some(KitWorkflowMode::ProfileSelect);
            }
            "kit.profile.create" => {
                let builtins = midi_builtins();
                state.input = suggest_copy_name(
                    "MIDI profile",
                    builtins
                        .keys()
                        .chain(draft.midi_registry.draft.profiles.keys())
                        .map(String::as_str),
                );
                state.mode = Some(KitWorkflowMode::ProfileCreate);
            }
            "kit.profile.rename" => {
                state.input = draft.midi_registry.draft.active.clone();
                state.mode = Some(KitWorkflowMode::ProfileRename);
            }
            "kit.profile.duplicate" => {
                state.error = apply_midi_profile_action(draft, MidiProfileAction::Duplicate).err();
                continue;
            }
            "kit.profile.delete" => {
                state.active_name = draft.midi_registry.draft.active.clone();
                state.fallback_name = midi_builtins().keys().next().cloned().unwrap_or_default();
                state.mode = Some(KitWorkflowMode::ProfileDelete);
            }
            "kit.threshold" => {
                state.input = draft.active_midi_draft().map_or_else(
                    || "0".into(),
                    |profile| profile.velocity_threshold.to_string(),
                );
                state.mode = Some(KitWorkflowMode::Threshold);
            }
            id if id.starts_with("kit.throne.") => {
                let Some(verb) = guided_verb_for_row(id) else {
                    continue;
                };
                state.guided_verb = Some(verb);
                state.mode = Some(KitWorkflowMode::Guided);
                guided.expected = Some(verb);
                guided.last_outcome = None;
                guided.last_seen_at = last.as_deref().and_then(|hit| hit.at);
            }
            _ => continue,
        }
        open_modal(&mut state, &mut stack, &mut raw);
    }
}

fn apply_workflow(state: &KitWorkflowState, draft: &mut SettingsDraft) -> Result<(), String> {
    match state.mode {
        Some(KitWorkflowMode::Port) => {
            let choice = state
                .choices
                .get(state.selected)
                .ok_or("No MIDI port is selected")?;
            active_user_midi_mut(draft)?.port = (choice != "None").then(|| choice.clone());
            Ok(())
        }
        Some(KitWorkflowMode::ProfileSelect) => {
            let name = state
                .choices
                .get(state.selected)
                .cloned()
                .ok_or("No MIDI profile is selected")?;
            apply_midi_profile_action(draft, MidiProfileAction::Select(name)).map(|_| ())
        }
        Some(KitWorkflowMode::ProfileCreate) => apply_midi_profile_action(
            draft,
            MidiProfileAction::Create {
                name: state.input.clone(),
            },
        )
        .map(|_| ()),
        Some(KitWorkflowMode::ProfileRename) => apply_midi_profile_action(
            draft,
            MidiProfileAction::Rename {
                name: state.input.clone(),
            },
        )
        .map(|_| ()),
        Some(KitWorkflowMode::ProfileDelete) => {
            apply_midi_profile_action(draft, MidiProfileAction::Delete { confirmed: true })
                .map(|_| ())
        }
        Some(KitWorkflowMode::Threshold) => {
            let value = state
                .input
                .parse::<u8>()
                .map_err(|_| "Velocity threshold must be between 0 and 127".to_owned())?;
            if value > 127 {
                return Err("Velocity threshold must be between 0 and 127".to_owned());
            }
            active_user_midi_mut(draft)?.velocity_threshold = value;
            Ok(())
        }
        Some(KitWorkflowMode::Guided) => Ok(()),
        None => Ok(()),
    }
}

fn confirm(
    state: &mut KitWorkflowState,
    draft: &mut SettingsDraft,
    guided: &mut GuidedThroneState,
    stack: &mut NavContextStack,
    raw: &mut RawInputOwned,
) {
    match apply_workflow(state, draft) {
        Ok(()) => close_modal_and_disarm(state, guided, stack, raw),
        Err(error) => state.error = Some(error),
    }
}

fn adjust_selection(state: &mut KitWorkflowState, delta: i32) {
    if matches!(state.mode, Some(KitWorkflowMode::Threshold)) {
        let current = state.input.parse::<i32>().unwrap_or(0);
        state.input = (current + delta).clamp(0, 127).to_string();
    } else if !state.choices.is_empty() {
        state.selected =
            (state.selected as i32 + delta).rem_euclid(state.choices.len() as i32) as usize;
    }
}

fn keyboard_input(
    mut events: MessageReader<KeyboardInput>,
    mut state: ResMut<KitWorkflowState>,
    mut draft: Option<ResMut<SettingsDraft>>,
    mut guided: ResMut<GuidedThroneState>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<RawInputOwned>,
) {
    for event in events.read() {
        if !state.is_open()
            || state.opened_this_frame
            || event.repeat
            || event.state != ButtonState::Pressed
        {
            continue;
        }
        match event.key_code {
            dtx_input::KeyCode::Escape => {
                close_modal_and_disarm(&mut state, &mut guided, &mut stack, &mut raw)
            }
            dtx_input::KeyCode::Enter => {
                if let Some(draft) = draft.as_deref_mut() {
                    confirm(&mut state, draft, &mut guided, &mut stack, &mut raw);
                }
            }
            dtx_input::KeyCode::ArrowUp | dtx_input::KeyCode::ArrowLeft => {
                adjust_selection(&mut state, -1)
            }
            dtx_input::KeyCode::ArrowDown | dtx_input::KeyCode::ArrowRight => {
                adjust_selection(&mut state, 1)
            }
            dtx_input::KeyCode::Backspace
                if matches!(
                    state.mode,
                    Some(
                        KitWorkflowMode::ProfileCreate
                            | KitWorkflowMode::ProfileRename
                            | KitWorkflowMode::Threshold
                    )
                ) =>
            {
                state.input.pop();
                state.error = None;
            }
            _ if matches!(
                state.mode,
                Some(
                    KitWorkflowMode::ProfileCreate
                        | KitWorkflowMode::ProfileRename
                        | KitWorkflowMode::Threshold
                )
            ) =>
            {
                let text = match &event.logical_key {
                    Key::Character(text) if !text.chars().any(char::is_control) => {
                        Some(text.as_str())
                    }
                    Key::Space => Some(" "),
                    _ => None,
                };
                if let Some(text) = text {
                    state.input.push_str(text);
                    state.error = None;
                }
            }
            _ => {}
        }
    }
}

fn midi_navigation(
    mut actions: MessageReader<NavAction>,
    mut state: ResMut<KitWorkflowState>,
    mut draft: Option<ResMut<SettingsDraft>>,
    mut guided: ResMut<GuidedThroneState>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<RawInputOwned>,
) {
    for action in actions.read() {
        if !state.is_open()
            || state.opened_this_frame
            || stack.top() != Some(NavContext::ModalDialog)
            || action.source != InputSource::MidiKit
        {
            continue;
        }
        match action.verb {
            SystemVerb::NavigateUp | SystemVerb::NavigateLeft | SystemVerb::Decrease => {
                adjust_selection(&mut state, -1)
            }
            SystemVerb::NavigateDown | SystemVerb::NavigateRight | SystemVerb::Increase => {
                adjust_selection(&mut state, 1)
            }
            SystemVerb::Confirm => {
                if let Some(draft) = draft.as_deref_mut() {
                    confirm(&mut state, draft, &mut guided, &mut stack, &mut raw);
                }
            }
            SystemVerb::Back => {
                close_modal_and_disarm(&mut state, &mut guided, &mut stack, &mut raw)
            }
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn modal_actions(
    mut actions: MessageReader<KitModalAction>,
    mut state: ResMut<KitWorkflowState>,
    mut draft: Option<ResMut<SettingsDraft>>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<RawInputOwned>,
    mut guided: ResMut<GuidedThroneState>,
    mut captures: MessageWriter<crate::capture::BeginBindingCapture>,
    mut capture_actions: MessageWriter<crate::capture::CaptureModalAction>,
) {
    for action in actions.read() {
        if !state.is_open() {
            continue;
        }
        match *action {
            KitModalAction::Choose(index) => {
                state.selected = index.min(state.choices.len().saturating_sub(1));
                if let Some(draft) = draft.as_deref_mut() {
                    confirm(&mut state, draft, &mut guided, &mut stack, &mut raw);
                }
            }
            KitModalAction::Confirm => {
                if let Some(draft) = draft.as_deref_mut() {
                    confirm(&mut state, draft, &mut guided, &mut stack, &mut raw);
                }
            }
            KitModalAction::Cancel => {
                close_modal_and_disarm(&mut state, &mut guided, &mut stack, &mut raw)
            }
            KitModalAction::Adjust(delta) => adjust_selection(&mut state, delta),
            KitModalAction::Rebind => {
                if let Some(verb) = guided.expected {
                    let row = RowId(guided_row_id(verb));
                    close_modal_and_disarm(&mut state, &mut guided, &mut stack, &mut raw);
                    captures.write(crate::capture::BeginBindingCapture {
                        target: crate::rows::BindingTarget::MidiSystem(verb),
                        row,
                    });
                }
            }
            KitModalAction::Clear => {
                if let Some(verb) = guided.expected {
                    let row = RowId(guided_row_id(verb));
                    close_modal_and_disarm(&mut state, &mut guided, &mut stack, &mut raw);
                    captures.write(crate::capture::BeginBindingCapture {
                        target: crate::rows::BindingTarget::MidiSystem(verb),
                        row,
                    });
                    capture_actions.write(crate::capture::CaptureModalAction::Clear);
                }
            }
        }
    }
}

fn observe_hits(
    last: Option<Res<LastMidiHit>>,
    draft: Option<Res<SettingsDraft>>,
    workflow: Res<KitWorkflowState>,
    stack: Res<NavContextStack>,
    mut state: ResMut<GuidedThroneState>,
) {
    if workflow.mode != Some(KitWorkflowMode::Guided)
        || stack.top() != Some(NavContext::ModalDialog)
    {
        return;
    }
    let (Some(last), Some(draft)) = (last, draft) else {
        return;
    };
    if !last.is_changed() {
        return;
    }
    if let Some(profile) = draft.active_midi_draft() {
        advance_guided_throne(&mut state, &profile, &last);
    }
}

fn finish_open_frame(mut state: ResMut<KitWorkflowState>) {
    state.opened_this_frame = false;
}

pub fn cleanup_kit(
    mut state: ResMut<KitWorkflowState>,
    mut guided: ResMut<GuidedThroneState>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<RawInputOwned>,
) {
    if state.is_open() {
        close_modal_and_disarm(&mut state, &mut guided, &mut stack, &mut raw);
    }
    *guided = GuidedThroneState::default();
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<KitWorkflowState>()
        .init_resource::<GuidedThroneState>()
        .init_resource::<PortRefreshTimer>()
        .init_resource::<MidiPortEnumerator>()
        .add_message::<ActivateKitRow>()
        .add_message::<KitModalAction>()
        .add_message::<KeyboardInput>()
        .add_message::<crate::capture::BeginBindingCapture>()
        .add_message::<crate::capture::CaptureModalAction>()
        .add_systems(OnEnter(game_shell::AppState::Settings), enumerate_ports)
        .add_systems(
            Update,
            (
                refresh_ports_periodically,
                activate_rows,
                keyboard_input,
                midi_navigation,
                modal_actions,
                observe_hits,
                finish_open_frame,
            )
                .chain()
                .in_set(KitWorkflowSet)
                .after(crate::navigation::consume_settings_navigation)
                .run_if(in_state(game_shell::AppState::Settings)),
        );
}

fn guided_verb_for_row(id: &str) -> Option<SystemVerb> {
    THRONE_VERBS
        .into_iter()
        .find(|verb| guided_row_id(*verb) == id)
}

const fn guided_row_id(verb: SystemVerb) -> &'static str {
    match verb {
        SystemVerb::NavigateUp => "kit.throne.navigate-up",
        SystemVerb::NavigateDown => "kit.throne.navigate-down",
        SystemVerb::NavigateLeft => "kit.throne.navigate-left",
        SystemVerb::NavigateRight => "kit.throne.navigate-right",
        SystemVerb::Confirm => "kit.throne.confirm",
        SystemVerb::Back => "kit.throne.back",
        SystemVerb::OpenSystemMenu => "kit.throne.open-system-menu",
        _ => "kit.throne.unknown",
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use bevy::prelude::Messages;
    use dtx_input::{
        profiles::MidiProfile, readiness::GuidedHitOutcome, LastMidiHit, SystemVerb, THRONE_VERBS,
    };

    use super::{advance_guided_throne, normalize_ports, GuidedThroneState};

    fn editable_draft() -> crate::draft::SettingsDraft {
        let mut draft = crate::draft::SettingsDraft::from_entries(
            dtx_config::Config::default(),
            dtx_input::profiles::keyboard_registry(),
            dtx_input::profiles::midi_registry(),
        );
        crate::pages::kit::apply_midi_profile_action(
            &mut draft,
            crate::pages::kit::MidiProfileAction::Duplicate,
        )
        .expect("editable MIDI profile");
        draft
    }

    fn workflow_app_builder(draft: crate::draft::SettingsDraft) -> bevy::prelude::App {
        use bevy::prelude::*;

        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<game_shell::NavContextStack>()
            .init_resource::<crate::model::AvailableMidiPorts>()
            .init_resource::<dtx_input::RawInputOwned>()
            .insert_resource(draft)
            .add_message::<game_shell::NavAction>();
        super::plugin(&mut app);
        app
    }

    fn workflow_app(draft: crate::draft::SettingsDraft) -> bevy::prelude::App {
        let mut app = workflow_app_builder(draft);
        app.update();
        app
    }

    fn open_workflow(app: &mut bevy::prelude::App, row: &'static str) {
        app.world_mut()
            .write_message(super::ActivateKitRow(crate::model::RowId(row)));
        app.update();
        assert!(app.world().resource::<super::KitWorkflowState>().is_open());
    }

    #[test]
    fn ports_are_sorted_deduplicated() {
        assert_eq!(
            normalize_ports(vec!["Zulu".into(), "Alpha".into(), "Alpha".into()]),
            vec!["Alpha", "Zulu"]
        );
    }

    #[test]
    fn port_refresh_runs_on_enter_and_after_one_second_with_missing_time_safe() {
        fn first_ports() -> Vec<String> {
            vec!["Zulu".into(), "Alpha".into(), "Alpha".into()]
        }
        fn second_ports() -> Vec<String> {
            vec!["Beta".into()]
        }

        let mut app = workflow_app_builder(editable_draft());
        app.world_mut()
            .insert_resource(super::MidiPortEnumerator(first_ports));
        app.update();
        assert_eq!(
            app.world().resource::<crate::model::AvailableMidiPorts>().0,
            vec!["Alpha", "Zulu"]
        );

        app.world_mut()
            .insert_resource(super::MidiPortEnumerator(second_ports));
        app.world_mut()
            .insert_resource(bevy::prelude::Time::<()>::default());
        app.world_mut()
            .resource_mut::<bevy::prelude::Time>()
            .advance_by(Duration::from_secs(1));
        app.update();
        assert_eq!(
            app.world().resource::<crate::model::AvailableMidiPorts>().0,
            vec!["Beta"]
        );
    }

    #[test]
    fn midi_profile_workflows_validate_create_rename_select_delete_and_cancel() {
        let mut app = workflow_app(editable_draft());
        open_workflow(&mut app, "kit.profile.create");
        assert!(app
            .world()
            .resource::<super::KitWorkflowState>()
            .input
            .contains(' '));

        let before_invalid = app
            .world()
            .resource::<crate::draft::SettingsDraft>()
            .midi_registry
            .draft
            .clone();
        app.world_mut()
            .resource_mut::<super::KitWorkflowState>()
            .input = dtx_input::profiles::MIDI_DEFAULT_NAME.into();
        app.world_mut()
            .write_message(super::KitModalAction::Confirm);
        app.update();
        let workflow = app.world().resource::<super::KitWorkflowState>();
        assert!(workflow.is_open());
        assert!(workflow.error.is_some());
        assert_eq!(
            app.world()
                .resource::<crate::draft::SettingsDraft>()
                .midi_registry
                .draft,
            before_invalid
        );

        app.world_mut()
            .resource_mut::<super::KitWorkflowState>()
            .input = "Studio Kit".into();
        app.world_mut()
            .write_message(super::KitModalAction::Confirm);
        app.update();
        assert_eq!(
            app.world()
                .resource::<crate::draft::SettingsDraft>()
                .midi_registry
                .draft
                .active,
            "Studio Kit"
        );

        open_workflow(&mut app, "kit.profile.rename");
        app.world_mut()
            .resource_mut::<super::KitWorkflowState>()
            .input = "Stage Kit".into();
        app.world_mut()
            .write_message(super::KitModalAction::Confirm);
        app.update();
        assert_eq!(
            app.world()
                .resource::<crate::draft::SettingsDraft>()
                .midi_registry
                .draft
                .active,
            "Stage Kit"
        );

        open_workflow(&mut app, "kit.profile.select");
        let selected = app
            .world()
            .resource::<super::KitWorkflowState>()
            .choices
            .iter()
            .position(|name| name == "Stage Kit")
            .expect("renamed user profile remains selectable");
        app.world_mut()
            .write_message(super::KitModalAction::Choose(selected));
        app.update();

        open_workflow(&mut app, "kit.profile.delete");
        app.world_mut().write_message(super::KitModalAction::Cancel);
        app.update();
        assert_eq!(
            app.world()
                .resource::<crate::draft::SettingsDraft>()
                .midi_registry
                .draft
                .active,
            "Stage Kit"
        );
        open_workflow(&mut app, "kit.profile.delete");
        app.world_mut()
            .write_message(super::KitModalAction::Confirm);
        app.update();
        let registry = &app
            .world()
            .resource::<crate::draft::SettingsDraft>()
            .midi_registry
            .draft;
        assert_eq!(registry.active, dtx_input::profiles::MIDI_DEFAULT_NAME);
        assert!(!registry.profiles.contains_key("Stage Kit"));
    }

    #[test]
    fn port_workflow_preserves_entry_and_commits_none_or_unavailable_to_draft() {
        let mut draft = editable_draft();
        let active = draft.midi_registry.draft.active.clone();
        draft
            .midi_registry
            .draft
            .profiles
            .get_mut(&active)
            .expect("user MIDI profile")
            .port = Some("Configured but unavailable".into());
        let entry = draft.midi_registry.entry.clone();
        let mut app = workflow_app(draft);
        app.world_mut()
            .resource_mut::<crate::model::AvailableMidiPorts>()
            .0 = vec!["Zulu".into()];

        open_workflow(&mut app, "kit.port");
        assert_eq!(
            app.world().resource::<super::KitWorkflowState>().choices,
            vec!["None", "Configured but unavailable", "Zulu"]
        );
        app.world_mut()
            .write_message(super::KitModalAction::Choose(0));
        app.update();
        let draft = app.world().resource::<crate::draft::SettingsDraft>();
        assert_eq!(draft.midi_registry.entry, entry);
        assert_eq!(
            draft.active_midi_draft().and_then(|profile| profile.port),
            None
        );

        open_workflow(&mut app, "kit.port");
        let zulu = app
            .world()
            .resource::<super::KitWorkflowState>()
            .choices
            .iter()
            .position(|choice| choice == "Zulu")
            .expect("discovered port");
        app.world_mut()
            .write_message(super::KitModalAction::Choose(zulu));
        app.update();
        assert_eq!(
            app.world()
                .resource::<crate::draft::SettingsDraft>()
                .active_midi_draft()
                .and_then(|profile| profile.port),
            Some("Zulu".into())
        );
    }

    #[test]
    fn delete_opening_confirm_is_drained_and_back_does_not_replay() {
        let draft = editable_draft();
        let active = draft.midi_registry.draft.active.clone();
        let mut app = workflow_app(draft);
        app.world_mut()
            .write_message(super::ActivateKitRow(crate::model::RowId(
                "kit.profile.delete",
            )));
        app.world_mut().write_message(game_shell::NavAction {
            verb: SystemVerb::Confirm,
            source: game_shell::InputSource::MidiKit,
            coarse: false,
            repeated: false,
        });
        app.update();
        assert!(app.world().resource::<super::KitWorkflowState>().is_open());
        assert!(app
            .world()
            .resource::<crate::draft::SettingsDraft>()
            .midi_registry
            .draft
            .profiles
            .contains_key(&active));

        app.update();
        assert!(app
            .world()
            .resource::<crate::draft::SettingsDraft>()
            .midi_registry
            .draft
            .profiles
            .contains_key(&active));
        app.world_mut().write_message(game_shell::NavAction {
            verb: SystemVerb::Back,
            source: game_shell::InputSource::MidiKit,
            coarse: false,
            repeated: false,
        });
        app.update();
        app.update();
        assert!(!app.world().resource::<super::KitWorkflowState>().is_open());
        assert!(app
            .world()
            .resource::<crate::draft::SettingsDraft>()
            .midi_registry
            .draft
            .profiles
            .contains_key(&active));
    }

    #[test]
    fn guided_workflow_starts_capture_only_after_explicit_rebind() {
        let mut app = workflow_app_builder(editable_draft());
        app.insert_resource(crate::state::SettingsState {
            page: crate::model::SettingsPage::Kit,
            focus: crate::state::SettingsFocus::Rows { index: 0 },
        });
        app.add_plugins(crate::capture::plugin);
        app.update();

        open_workflow(&mut app, "kit.throne.navigate-up");
        assert!(app
            .world()
            .resource::<crate::capture::BindingCaptureState>()
            .target
            .is_none());

        app.world_mut().write_message(super::KitModalAction::Rebind);
        app.update();
        app.update();
        assert_eq!(
            app.world()
                .resource::<crate::capture::BindingCaptureState>()
                .target,
            Some(crate::rows::BindingTarget::MidiSystem(
                SystemVerb::NavigateUp
            ))
        );
        assert_eq!(
            app.world().resource::<game_shell::NavContextStack>().top(),
            Some(game_shell::NavContext::BindingCapture)
        );
    }

    #[test]
    fn guided_throne_ignores_old_and_below_threshold_hits() {
        let at = Instant::now();
        let mut state = GuidedThroneState {
            expected: Some(SystemVerb::NavigateUp),
            last_outcome: None,
            last_seen_at: Some(at),
        };
        let profile = MidiProfile {
            velocity_threshold: 100,
            ..Default::default()
        };
        let old = LastMidiHit {
            note: 60,
            velocity: 100,
            below_threshold: false,
            at: Some(at),
        };
        assert!(!advance_guided_throne(&mut state, &profile, &old));
        let quiet = LastMidiHit {
            at: Some(at + Duration::from_millis(1)),
            below_threshold: true,
            ..old
        };
        assert!(!advance_guided_throne(&mut state, &profile, &quiet));
        assert_eq!(state.expected, Some(SystemVerb::NavigateUp));
        assert_eq!(state.last_seen_at, quiet.at);
    }

    #[test]
    fn guided_threshold_uses_the_draft_profile_not_the_committed_hit_flag() {
        let at = Instant::now();
        let mut profile = MidiProfile {
            velocity_threshold: 100,
            ..Default::default()
        };
        profile.bind_system_note(SystemVerb::NavigateUp, 60);
        let mut state = GuidedThroneState {
            expected: Some(SystemVerb::NavigateUp),
            ..Default::default()
        };
        let hit = LastMidiHit {
            note: 60,
            velocity: 80,
            below_threshold: false,
            at: Some(at),
        };

        assert!(!advance_guided_throne(&mut state, &profile, &hit));
        assert_eq!(state.expected, Some(SystemVerb::NavigateUp));
        assert_eq!(state.last_outcome, None);
        assert_eq!(state.last_seen_at, Some(at));
    }

    #[test]
    fn guided_clear_is_routed_through_capture_messages() {
        let mut app = workflow_app(editable_draft());
        app.add_message::<crate::capture::CaptureModalAction>();
        open_workflow(&mut app, "kit.throne.navigate-up");
        app.world_mut().write_message(super::KitModalAction::Clear);
        app.update();

        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<crate::capture::BeginBindingCapture>>()
                .drain()
                .collect::<Vec<_>>(),
            vec![crate::capture::BeginBindingCapture {
                target: crate::rows::BindingTarget::MidiSystem(SystemVerb::NavigateUp),
                row: crate::model::RowId("kit.throne.navigate-up"),
            }]
        );
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<crate::capture::CaptureModalAction>>()
                .drain()
                .collect::<Vec<_>>(),
            vec![crate::capture::CaptureModalAction::Clear]
        );
    }

    #[test]
    fn guided_clear_is_performed_by_capture_and_changes_only_the_selected_draft_verb() {
        let mut draft = editable_draft();
        let active = draft.midi_registry.draft.active.clone();
        let profile = draft
            .midi_registry
            .draft
            .profiles
            .get_mut(&active)
            .expect("profile");
        profile.bind_system_note(SystemVerb::NavigateUp, 60);
        profile.bind_system_note(SystemVerb::NavigateDown, 61);
        let expected_down = profile.system.get(&SystemVerb::NavigateDown).cloned();
        let entry = draft.midi_registry.entry.clone();
        let mut app = workflow_app_builder(draft);
        app.insert_resource(crate::state::SettingsState {
            page: crate::model::SettingsPage::Kit,
            focus: crate::state::SettingsFocus::Rows { index: 37 },
        });
        app.add_plugins(crate::capture::plugin);
        app.update();

        open_workflow(&mut app, "kit.throne.navigate-up");
        app.world_mut().write_message(super::KitModalAction::Clear);
        app.update();

        let draft = app.world().resource::<crate::draft::SettingsDraft>();
        let profile = draft.active_midi_draft().expect("active profile");
        assert!(!profile.system.contains_key(&SystemVerb::NavigateUp));
        assert_eq!(
            profile.system.get(&SystemVerb::NavigateDown),
            expected_down.as_ref()
        );
        assert_eq!(draft.midi_registry.entry, entry);
        assert!(!app
            .world()
            .resource::<crate::capture::BindingCaptureState>()
            .is_open());
        assert!(!app.world().resource::<dtx_input::RawInputOwned>().0);
        assert_ne!(
            app.world().resource::<game_shell::NavContextStack>().top(),
            Some(game_shell::NavContext::BindingCapture)
        );
    }

    #[test]
    fn inactive_guided_state_ignores_unrelated_hits_without_arming() {
        let mut state = GuidedThroneState::default();
        let hit = LastMidiHit {
            note: 60,
            velocity: 100,
            below_threshold: false,
            at: Some(Instant::now()),
        };
        assert!(!advance_guided_throne(
            &mut state,
            &MidiProfile::default(),
            &hit
        ));
        assert_eq!(state, GuidedThroneState::default());
    }

    #[test]
    fn completed_guided_state_has_no_silent_rebind_or_clear_actions() {
        let state = GuidedThroneState {
            expected: None,
            last_outcome: Some(GuidedHitOutcome::Expected {
                verb: SystemVerb::OpenSystemMenu,
            }),
            last_seen_at: Some(Instant::now()),
        };
        assert!(!super::guided_mutations_available(&state));
    }

    #[test]
    fn guided_throne_reports_all_outcomes_and_advances_only_expected() {
        let mut profile = MidiProfile::default();
        profile.bind_system_note(SystemVerb::NavigateUp, 60);
        profile.bind_system_note(SystemVerb::NavigateDown, 61);
        let mut state = GuidedThroneState {
            expected: Some(SystemVerb::NavigateUp),
            ..Default::default()
        };
        let first_at = Instant::now();
        let expected = LastMidiHit {
            note: 60,
            velocity: 100,
            below_threshold: false,
            at: Some(first_at),
        };
        assert!(advance_guided_throne(&mut state, &profile, &expected));
        assert_eq!(
            state.last_outcome,
            Some(GuidedHitOutcome::Expected {
                verb: SystemVerb::NavigateUp
            })
        );
        assert_eq!(state.expected, Some(SystemVerb::NavigateDown));

        let other = LastMidiHit {
            note: 60,
            at: Some(first_at + Duration::from_millis(1)),
            ..expected
        };
        assert!(advance_guided_throne(&mut state, &profile, &other));
        assert!(matches!(
            state.last_outcome,
            Some(GuidedHitOutcome::OtherOwners { .. })
        ));
        assert_eq!(state.expected, Some(SystemVerb::NavigateDown));

        let unbound = LastMidiHit {
            note: 127,
            at: Some(first_at + Duration::from_millis(2)),
            ..expected
        };
        assert!(advance_guided_throne(&mut state, &profile, &unbound));
        assert_eq!(state.last_outcome, Some(GuidedHitOutcome::Unbound));
        assert_eq!(state.expected, Some(SystemVerb::NavigateDown));

        state.expected = Some(*THRONE_VERBS.last().expect("throne verb"));
        profile.bind_system_note(SystemVerb::OpenSystemMenu, 70);
        let final_hit = LastMidiHit {
            note: 70,
            at: Some(first_at + Duration::from_millis(3)),
            ..expected
        };
        assert!(advance_guided_throne(&mut state, &profile, &final_hit));
        assert_eq!(state.expected, None);
        let after_completion = LastMidiHit {
            at: Some(first_at + Duration::from_millis(4)),
            ..final_hit
        };
        assert!(!advance_guided_throne(
            &mut state,
            &profile,
            &after_completion
        ));
        assert_eq!(state.expected, None);
    }

    #[test]
    fn kit_workflow_opens_exclusively_and_commits_only_the_midi_draft() {
        use bevy::prelude::*;
        use dtx_config::Config;
        use dtx_input::profiles::{keyboard_registry, midi_registry};
        use game_shell::{NavContext, NavContextStack};

        let mut draft = crate::draft::SettingsDraft::from_entries(
            Config::default(),
            keyboard_registry(),
            midi_registry(),
        );
        crate::pages::kit::apply_midi_profile_action(
            &mut draft,
            crate::pages::kit::MidiProfileAction::Duplicate,
        )
        .expect("editable profile");
        let entry = draft.midi_registry.entry.clone();

        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<NavContextStack>()
            .init_resource::<crate::model::AvailableMidiPorts>()
            .init_resource::<dtx_input::RawInputOwned>()
            .insert_resource(draft)
            .add_message::<game_shell::NavAction>();
        super::plugin(&mut app);
        app.update();

        app.world_mut()
            .write_message(super::ActivateKitRow(crate::model::RowId("kit.threshold")));
        app.update();
        assert!(app.world().resource::<super::KitWorkflowState>().is_open());
        assert!(app.world().resource::<dtx_input::RawInputOwned>().0);
        assert_eq!(
            app.world().resource::<NavContextStack>().top(),
            Some(NavContext::ModalDialog)
        );

        app.world_mut()
            .write_message(super::KitModalAction::Adjust(1));
        app.world_mut()
            .write_message(super::KitModalAction::Confirm);
        app.update();
        let draft = app.world().resource::<crate::draft::SettingsDraft>();
        assert_eq!(draft.midi_registry.entry, entry);
        assert_ne!(draft.midi_registry.draft, draft.midi_registry.entry);
        assert!(!app.world().resource::<super::KitWorkflowState>().is_open());
        assert!(!app.world().resource::<dtx_input::RawInputOwned>().0);
    }

    #[test]
    fn threshold_text_accepts_127_and_rejects_larger_u8_values_without_mutation() {
        for invalid in ["128", "255"] {
            let mut app = workflow_app(editable_draft());
            let before = app
                .world()
                .resource::<crate::draft::SettingsDraft>()
                .active_midi_draft()
                .expect("active MIDI profile")
                .velocity_threshold;
            open_workflow(&mut app, "kit.threshold");
            app.world_mut()
                .resource_mut::<super::KitWorkflowState>()
                .input = invalid.into();
            app.world_mut()
                .write_message(super::KitModalAction::Confirm);
            app.update();

            assert!(app.world().resource::<super::KitWorkflowState>().is_open());
            assert!(app
                .world()
                .resource::<super::KitWorkflowState>()
                .error
                .as_deref()
                .is_some_and(|error| error.contains("0 and 127")));
            assert_eq!(
                app.world()
                    .resource::<crate::draft::SettingsDraft>()
                    .active_midi_draft()
                    .expect("active MIDI profile")
                    .velocity_threshold,
                before
            );
        }

        let mut app = workflow_app(editable_draft());
        open_workflow(&mut app, "kit.threshold");
        app.world_mut()
            .resource_mut::<super::KitWorkflowState>()
            .input = "127".into();
        app.world_mut()
            .write_message(super::KitModalAction::Confirm);
        app.update();
        assert!(!app.world().resource::<super::KitWorkflowState>().is_open());
        assert_eq!(
            app.world()
                .resource::<crate::draft::SettingsDraft>()
                .active_midi_draft()
                .expect("active MIDI profile")
                .velocity_threshold,
            127
        );
    }

    #[test]
    fn guided_arm_snapshots_current_hit_and_requires_a_strictly_newer_hit() {
        let mut draft = editable_draft();
        let active = draft.midi_registry.draft.active.clone();
        draft
            .midi_registry
            .draft
            .profiles
            .get_mut(&active)
            .expect("profile")
            .bind_system_note(SystemVerb::NavigateUp, 60);
        let at = Instant::now();
        let mut app = workflow_app_builder(draft);
        app.init_resource::<LastMidiHit>();
        app.update();
        *app.world_mut().resource_mut::<LastMidiHit>() = LastMidiHit {
            note: 60,
            velocity: 100,
            below_threshold: false,
            at: Some(at),
        };

        open_workflow(&mut app, "kit.throne.navigate-up");
        assert_eq!(
            app.world().resource::<GuidedThroneState>().expected,
            Some(SystemVerb::NavigateUp)
        );
        assert_eq!(
            app.world().resource::<GuidedThroneState>().last_outcome,
            None
        );

        app.update();
        assert_eq!(
            app.world().resource::<GuidedThroneState>().expected,
            Some(SystemVerb::NavigateUp)
        );
        app.world_mut().resource_mut::<LastMidiHit>().at = Some(at + Duration::from_millis(1));
        app.update();
        assert_eq!(
            app.world().resource::<GuidedThroneState>().expected,
            Some(SystemVerb::NavigateDown)
        );
    }

    #[test]
    fn cancelling_guided_workflow_disarms_hidden_hit_processing() {
        use bevy::prelude::*;
        use dtx_config::Config;
        use dtx_input::profiles::{keyboard_registry, midi_registry};

        let mut draft = crate::draft::SettingsDraft::from_entries(
            Config::default(),
            keyboard_registry(),
            midi_registry(),
        );
        crate::pages::kit::apply_midi_profile_action(
            &mut draft,
            crate::pages::kit::MidiProfileAction::Duplicate,
        )
        .expect("editable profile");
        let active = draft.midi_registry.draft.active.clone();
        draft
            .midi_registry
            .draft
            .profiles
            .get_mut(&active)
            .expect("profile")
            .bind_system_note(SystemVerb::NavigateUp, 60);

        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<game_shell::NavContextStack>()
            .init_resource::<crate::model::AvailableMidiPorts>()
            .init_resource::<dtx_input::RawInputOwned>()
            .init_resource::<LastMidiHit>()
            .insert_resource(draft)
            .add_message::<game_shell::NavAction>();
        super::plugin(&mut app);
        app.update();
        app.world_mut()
            .write_message(super::ActivateKitRow(crate::model::RowId(
                "kit.throne.navigate-up",
            )));
        app.update();
        assert_eq!(
            app.world().resource::<GuidedThroneState>().expected,
            Some(SystemVerb::NavigateUp)
        );

        app.world_mut().write_message(super::KitModalAction::Cancel);
        app.update();
        assert_eq!(app.world().resource::<GuidedThroneState>().expected, None);
        *app.world_mut().resource_mut::<LastMidiHit>() = LastMidiHit {
            note: 60,
            velocity: 100,
            below_threshold: false,
            at: Some(Instant::now()),
        };
        app.update();
        let guided = app.world().resource::<GuidedThroneState>();
        assert_eq!(guided.expected, None);
        assert_eq!(guided.last_outcome, None);
    }
}
