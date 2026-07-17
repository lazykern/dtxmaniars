use std::time::Instant;

use bevy::{
    input::{keyboard::KeyboardInput, ButtonState},
    prelude::*,
};
use dtx_core::EChannel;
use dtx_input::{
    profiles::{keyboard_builtins, midi_builtins, KeyboardProfile, MidiProfile, ProfileRegistry},
    KeyCode, SystemVerb,
};
use game_shell::{NavContext, NavContextStack};

use crate::{
    draft::SettingsDraft,
    model::RowId,
    rows::BindingTarget,
    state::{SettingsFocus, SettingsState},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureCandidate {
    Key(KeyCode),
    MidiNote(u8),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CaptureError {
    #[error("{0:?} owns this source")]
    LaneOwned(EChannel),
    #[error("confirm replacement of lane {owner:?}")]
    ReplacementRequired { owner: EChannel },
    #[error("confirm replacement of live-system binding {owner:?}")]
    SystemReplacementRequired { owner: SystemVerb },
    #[error("built-in profile must be duplicated before editing: {0}")]
    BuiltInProfile(String),
    #[error("capture candidate does not match the requested device")]
    WrongDevice,
    #[error("active profile is missing: {0}")]
    MissingProfile(String),
}

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct BeginBindingCapture {
    pub target: BindingTarget,
    pub row: RowId,
}

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureModalAction {
    Confirm,
    Clear,
    Cancel,
}

#[derive(Resource, Debug, Default, Clone)]
pub struct BindingCaptureState {
    pub target: Option<BindingTarget>,
    pub candidate: Option<CaptureCandidate>,
    pub error: Option<String>,
    pub(crate) confirmation_required: bool,
    before_keyboard: Option<ProfileRegistry<KeyboardProfile>>,
    before_midi: Option<ProfileRegistry<MidiProfile>>,
    last_seen_midi_at: Option<Instant>,
    originating_row: Option<RowId>,
    originating_index: Option<usize>,
    opened_this_frame: bool,
}

impl BindingCaptureState {
    pub fn is_open(&self) -> bool {
        self.target.is_some()
    }

    pub fn confirmation_required(&self) -> bool {
        self.confirmation_required
    }
}

pub fn candidate_for_key(key: KeyCode) -> Option<CaptureCandidate> {
    (key != KeyCode::Escape).then_some(CaptureCandidate::Key(key))
}

pub fn accept_candidate(
    target: BindingTarget,
    candidate: CaptureCandidate,
    draft: &mut SettingsDraft,
) -> Result<(), CaptureError> {
    accept_candidate_with_confirmation(target, candidate, draft, false)
}

pub fn accept_candidate_with_confirmation(
    target: BindingTarget,
    candidate: CaptureCandidate,
    draft: &mut SettingsDraft,
    confirm_replacement: bool,
) -> Result<(), CaptureError> {
    match (target, candidate) {
        (BindingTarget::KeyboardLane(lane), CaptureCandidate::Key(key)) => {
            let mut profile = editable_keyboard(draft)?;
            confirm_keyboard_lane_replacement(&mut profile, lane, key, confirm_replacement)?;
            profile.add_key(lane, key);
            save_keyboard(draft, profile)
        }
        (BindingTarget::KeyboardSystem(verb), CaptureCandidate::Key(key)) => {
            let mut profile = active_keyboard(draft)?;
            if !verb.allows_lane_sharing() {
                if let Some(owner) = profile.key_owners(key).into_iter().next() {
                    return Err(CaptureError::LaneOwned(owner));
                }
            }
            ensure_keyboard_editable(draft)?;
            profile.add_system_key(verb, key);
            save_keyboard(draft, profile)
        }
        (BindingTarget::MidiLane(lane), CaptureCandidate::MidiNote(note)) => {
            let mut profile = editable_midi(draft)?;
            confirm_midi_lane_replacement(&mut profile, lane, note, confirm_replacement)?;
            profile.bind_note(lane, note);
            save_midi(draft, profile)
        }
        (BindingTarget::MidiSystem(verb), CaptureCandidate::MidiNote(note)) => {
            let mut profile = active_midi(draft)?;
            if !verb.allows_lane_sharing() {
                if let Some(owner) = profile.note_owner(note) {
                    return Err(CaptureError::LaneOwned(owner));
                }
            }
            ensure_midi_editable(draft)?;
            profile.bind_system_note(verb, note);
            save_midi(draft, profile)
        }
        _ => Err(CaptureError::WrongDevice),
    }
}

fn confirm_keyboard_lane_replacement(
    profile: &mut KeyboardProfile,
    lane: EChannel,
    key: KeyCode,
    confirmed: bool,
) -> Result<(), CaptureError> {
    if let Some(owner) = profile
        .key_owners(key)
        .into_iter()
        .find(|owner| *owner != lane)
    {
        if !confirmed {
            return Err(CaptureError::ReplacementRequired { owner });
        }
        for keys in profile.map.values_mut() {
            keys.retain(|bound| *bound != key);
        }
    }
    if let Some(owner) = profile.system.iter().find_map(|(verb, keys)| {
        (!verb.allows_lane_sharing() && keys.contains(&key)).then_some(*verb)
    }) {
        if !confirmed {
            return Err(CaptureError::SystemReplacementRequired { owner });
        }
        for (verb, keys) in &mut profile.system {
            if !verb.allows_lane_sharing() {
                keys.retain(|bound| *bound != key);
            }
        }
    }
    Ok(())
}

fn confirm_midi_lane_replacement(
    profile: &mut MidiProfile,
    lane: EChannel,
    note: u8,
    confirmed: bool,
) -> Result<(), CaptureError> {
    if let Some(owner) = profile.note_owner(note).filter(|owner| *owner != lane) {
        if !confirmed {
            return Err(CaptureError::ReplacementRequired { owner });
        }
    }
    if let Some(owner) = profile.system.iter().find_map(|(verb, notes)| {
        (!verb.allows_lane_sharing() && notes.contains(&note)).then_some(*verb)
    }) {
        if !confirmed {
            return Err(CaptureError::SystemReplacementRequired { owner });
        }
        for (verb, notes) in &mut profile.system {
            if !verb.allows_lane_sharing() {
                notes.retain(|bound| *bound != note);
            }
        }
    }
    Ok(())
}

pub fn clear_binding(target: BindingTarget, draft: &mut SettingsDraft) -> Result<(), CaptureError> {
    match target {
        BindingTarget::KeyboardLane(lane) => {
            let mut profile = editable_keyboard(draft)?;
            profile.map.remove(&lane);
            save_keyboard(draft, profile)
        }
        BindingTarget::KeyboardSystem(verb) => {
            let mut profile = editable_keyboard(draft)?;
            profile.system.remove(&verb);
            save_keyboard(draft, profile)
        }
        BindingTarget::MidiLane(lane) => {
            let mut profile = editable_midi(draft)?;
            profile.map.remove(&lane);
            save_midi(draft, profile)
        }
        BindingTarget::MidiSystem(verb) => {
            let mut profile = editable_midi(draft)?;
            profile.system.remove(&verb);
            save_midi(draft, profile)
        }
    }
}

fn active_keyboard(draft: &SettingsDraft) -> Result<KeyboardProfile, CaptureError> {
    draft
        .active_keyboard_draft()
        .ok_or_else(|| CaptureError::MissingProfile(draft.keyboard_registry.draft.active.clone()))
}

fn active_midi(draft: &SettingsDraft) -> Result<MidiProfile, CaptureError> {
    draft
        .active_midi_draft()
        .ok_or_else(|| CaptureError::MissingProfile(draft.midi_registry.draft.active.clone()))
}

fn ensure_keyboard_editable(draft: &SettingsDraft) -> Result<(), CaptureError> {
    let active = &draft.keyboard_registry.draft.active;
    if keyboard_builtins().contains_key(active) {
        Err(CaptureError::BuiltInProfile(active.clone()))
    } else {
        Ok(())
    }
}

fn ensure_midi_editable(draft: &SettingsDraft) -> Result<(), CaptureError> {
    let active = &draft.midi_registry.draft.active;
    if midi_builtins().contains_key(active) {
        Err(CaptureError::BuiltInProfile(active.clone()))
    } else {
        Ok(())
    }
}

fn editable_keyboard(draft: &SettingsDraft) -> Result<KeyboardProfile, CaptureError> {
    ensure_keyboard_editable(draft)?;
    active_keyboard(draft)
}

fn editable_midi(draft: &SettingsDraft) -> Result<MidiProfile, CaptureError> {
    ensure_midi_editable(draft)?;
    active_midi(draft)
}

fn save_keyboard(draft: &mut SettingsDraft, profile: KeyboardProfile) -> Result<(), CaptureError> {
    let active = draft.keyboard_registry.draft.active.clone();
    let Some(slot) = draft.keyboard_registry.draft.profiles.get_mut(&active) else {
        return Err(CaptureError::MissingProfile(active));
    };
    *slot = profile;
    Ok(())
}

fn save_midi(draft: &mut SettingsDraft, profile: MidiProfile) -> Result<(), CaptureError> {
    let active = draft.midi_registry.draft.active.clone();
    let Some(slot) = draft.midi_registry.draft.profiles.get_mut(&active) else {
        return Err(CaptureError::MissingProfile(active));
    };
    *slot = profile;
    Ok(())
}

fn begin_capture(
    mut begins: MessageReader<BeginBindingCapture>,
    mut capture: ResMut<BindingCaptureState>,
    mut draft: Option<ResMut<SettingsDraft>>,
    state: Res<SettingsState>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<dtx_input::RawInputOwned>,
    last: Option<Res<dtx_input::LastMidiHit>>,
) {
    for begin in begins.read() {
        let Some(draft) = draft.as_deref_mut() else {
            continue;
        };
        let editable = match begin.target {
            BindingTarget::KeyboardLane(_) | BindingTarget::KeyboardSystem(_) => {
                ensure_keyboard_editable(draft)
            }
            BindingTarget::MidiLane(_) | BindingTarget::MidiSystem(_) => {
                ensure_midi_editable(draft)
            }
        };
        if editable.is_err() {
            continue;
        }
        capture.target = Some(begin.target);
        capture.candidate = None;
        capture.error = None;
        capture.before_keyboard = matches!(
            begin.target,
            BindingTarget::KeyboardLane(_) | BindingTarget::KeyboardSystem(_)
        )
        .then(|| draft.keyboard_registry.draft.clone());
        capture.before_midi = matches!(
            begin.target,
            BindingTarget::MidiLane(_) | BindingTarget::MidiSystem(_)
        )
        .then(|| draft.midi_registry.draft.clone());
        capture.last_seen_midi_at = last.as_deref().and_then(|hit| hit.at);
        capture.originating_row = Some(begin.row);
        capture.originating_index = match state.focus {
            SettingsFocus::Rows { index } | SettingsFocus::Edit { index } => Some(index),
            SettingsFocus::Tabs => None,
        };
        capture.opened_this_frame = true;
        stack.push(NavContext::BindingCapture);
        raw.0 = true;
    }
}

fn consume_keyboard_capture(
    mut input: MessageReader<KeyboardInput>,
    mut capture: ResMut<BindingCaptureState>,
    mut draft: Option<ResMut<SettingsDraft>>,
    mut state: ResMut<SettingsState>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<dtx_input::RawInputOwned>,
) {
    for event in input.read() {
        if capture.opened_this_frame {
            continue;
        }
        if event.repeat {
            continue;
        }
        if !capture.is_open() || event.state != ButtonState::Pressed {
            continue;
        }
        if event.key_code == KeyCode::Escape {
            cancel_capture(
                &mut capture,
                draft.as_deref_mut(),
                &mut state,
                &mut stack,
                &mut raw,
            );
            continue;
        }
        if matches!(event.key_code, KeyCode::Delete | KeyCode::Backspace) {
            if let (Some(target), Some(draft)) = (capture.target, draft.as_deref_mut()) {
                match clear_binding(target, draft) {
                    Ok(()) => finish_capture(&mut capture, &mut state, &mut stack, &mut raw),
                    Err(error) => capture.error = Some(error.to_string()),
                }
            }
            continue;
        }
        let Some(target @ (BindingTarget::KeyboardLane(_) | BindingTarget::KeyboardSystem(_))) =
            capture.target
        else {
            continue;
        };
        let Some(candidate) = candidate_for_key(event.key_code) else {
            continue;
        };
        try_candidate(
            target,
            candidate,
            &mut capture,
            draft.as_deref_mut(),
            &mut state,
            &mut stack,
            &mut raw,
        );
    }
    capture.opened_this_frame = false;
}

fn consume_midi_capture(
    last: Option<Res<dtx_input::LastMidiHit>>,
    mut capture: ResMut<BindingCaptureState>,
    mut draft: Option<ResMut<SettingsDraft>>,
    mut state: ResMut<SettingsState>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<dtx_input::RawInputOwned>,
) {
    let Some(last) = last else { return };
    let Some(target @ (BindingTarget::MidiLane(_) | BindingTarget::MidiSystem(_))) = capture.target
    else {
        return;
    };
    let Some(at) = last.at else { return };
    if capture.last_seen_midi_at.is_some_and(|seen| at <= seen) {
        return;
    }
    capture.last_seen_midi_at = Some(at);
    try_candidate(
        target,
        CaptureCandidate::MidiNote(last.note),
        &mut capture,
        draft.as_deref_mut(),
        &mut state,
        &mut stack,
        &mut raw,
    );
}

fn capture_modal_actions(
    mut actions: MessageReader<CaptureModalAction>,
    mut capture: ResMut<BindingCaptureState>,
    mut draft: Option<ResMut<SettingsDraft>>,
    mut state: ResMut<SettingsState>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<dtx_input::RawInputOwned>,
) {
    for action in actions.read() {
        let Some(target) = capture.target else {
            continue;
        };
        match action {
            CaptureModalAction::Cancel => cancel_capture(
                &mut capture,
                draft.as_deref_mut(),
                &mut state,
                &mut stack,
                &mut raw,
            ),
            CaptureModalAction::Clear => {
                let Some(draft) = draft.as_deref_mut() else {
                    continue;
                };
                match clear_binding(target, draft) {
                    Ok(()) => finish_capture(&mut capture, &mut state, &mut stack, &mut raw),
                    Err(error) => capture.error = Some(error.to_string()),
                }
            }
            CaptureModalAction::Confirm => {
                if !capture.confirmation_required {
                    continue;
                }
                let (Some(candidate), Some(draft)) = (capture.candidate, draft.as_deref_mut())
                else {
                    continue;
                };
                match accept_candidate_with_confirmation(target, candidate, draft, true) {
                    Ok(()) => finish_capture(&mut capture, &mut state, &mut stack, &mut raw),
                    Err(error) => capture.error = Some(error.to_string()),
                }
            }
        }
    }
}

fn try_candidate(
    target: BindingTarget,
    candidate: CaptureCandidate,
    capture: &mut BindingCaptureState,
    draft: Option<&mut SettingsDraft>,
    state: &mut SettingsState,
    stack: &mut NavContextStack,
    raw: &mut dtx_input::RawInputOwned,
) {
    let Some(draft) = draft else { return };
    let confirmed = capture.confirmation_required && capture.candidate == Some(candidate);
    match accept_candidate_with_confirmation(target, candidate, draft, confirmed) {
        Ok(()) => finish_capture(capture, state, stack, raw),
        Err(CaptureError::ReplacementRequired { owner }) => {
            capture.candidate = Some(candidate);
            capture.confirmation_required = true;
            capture.error = Some(format!(
                "{} is assigned to {}; press again or confirm replacement",
                capture_candidate_label(candidate),
                crate::pages::controls::lane_label(owner),
            ));
        }
        Err(CaptureError::SystemReplacementRequired { owner }) => {
            capture.candidate = Some(candidate);
            capture.confirmation_required = true;
            capture.error = Some(format!(
                "{} is assigned to {}; press again or confirm replacement",
                capture_candidate_label(candidate),
                owner.label(),
            ));
        }
        Err(error) => {
            capture.candidate = Some(candidate);
            capture.confirmation_required = false;
            capture.error = Some(error.to_string());
        }
    }
}

pub(crate) fn capture_candidate_label(candidate: CaptureCandidate) -> String {
    match candidate {
        CaptureCandidate::Key(key) => {
            format!("Key {}", dtx_ui::widget::nav_legend::format_key_label(key))
        }
        CaptureCandidate::MidiNote(note) => format!("MIDI note {note}"),
    }
}

fn finish_capture(
    capture: &mut BindingCaptureState,
    state: &mut SettingsState,
    stack: &mut NavContextStack,
    raw: &mut dtx_input::RawInputOwned,
) {
    restore_origin_focus(capture, state);
    *capture = BindingCaptureState::default();
    stack.pop(NavContext::BindingCapture);
    raw.0 = false;
}

fn cancel_capture(
    capture: &mut BindingCaptureState,
    draft: Option<&mut SettingsDraft>,
    state: &mut SettingsState,
    stack: &mut NavContextStack,
    raw: &mut dtx_input::RawInputOwned,
) {
    if let Some(draft) = draft {
        if let Some(before) = capture.before_keyboard.take() {
            draft.keyboard_registry.draft = before;
        }
        if let Some(before) = capture.before_midi.take() {
            draft.midi_registry.draft = before;
        }
    }
    finish_capture(capture, state, stack, raw);
}

fn restore_origin_focus(capture: &BindingCaptureState, state: &mut SettingsState) {
    state.focus = capture
        .originating_index
        .map_or(SettingsFocus::Tabs, |index| SettingsFocus::Rows { index });
}

pub fn cleanup_capture(
    mut capture: ResMut<BindingCaptureState>,
    mut draft: Option<ResMut<SettingsDraft>>,
    mut state: ResMut<SettingsState>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<dtx_input::RawInputOwned>,
) {
    cancel_capture(
        &mut capture,
        draft.as_deref_mut(),
        &mut state,
        &mut stack,
        &mut raw,
    );
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<BindingCaptureState>()
        .init_resource::<dtx_input::RawInputOwned>()
        .add_message::<BeginBindingCapture>()
        .add_message::<CaptureModalAction>()
        .add_message::<KeyboardInput>()
        .add_systems(
            Update,
            (
                begin_capture,
                consume_keyboard_capture,
                consume_midi_capture,
                capture_modal_actions,
            )
                .chain()
                .after(crate::kit::KitWorkflowSet)
                .run_if(in_state(game_shell::AppState::Settings)),
        );
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use dtx_config::Config;
    use dtx_input::profiles::{keyboard_registry, midi_registry};

    use super::*;

    fn fixture_draft() -> SettingsDraft {
        SettingsDraft::from_entries(Config::default(), keyboard_registry(), midi_registry())
    }

    fn editable_draft() -> SettingsDraft {
        let mut keyboard = keyboard_registry();
        keyboard.active = "User".into();
        keyboard
            .profiles
            .insert("User".into(), KeyboardProfile::default());
        let mut midi = midi_registry();
        midi.active = "User".into();
        midi.profiles.insert("User".into(), MidiProfile::default());
        SettingsDraft::from_entries(Config::default(), keyboard, midi)
    }

    fn key_event(key_code: KeyCode) -> KeyboardInput {
        KeyboardInput {
            key_code,
            logical_key: bevy::input::keyboard::Key::Unidentified(
                bevy::input::keyboard::NativeKey::Unidentified,
            ),
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        }
    }

    #[test]
    fn open_system_menu_capture_refuses_snare_note() {
        let mut draft = fixture_draft();
        assert_eq!(
            accept_candidate(
                BindingTarget::MidiSystem(SystemVerb::OpenSystemMenu),
                CaptureCandidate::MidiNote(38),
                &mut draft,
            ),
            Err(CaptureError::LaneOwned(EChannel::Snare))
        );
    }

    #[test]
    fn escape_is_a_cancel_command_and_never_a_keyboard_candidate() {
        assert_eq!(candidate_for_key(KeyCode::Escape), None);
        assert_eq!(
            candidate_for_key(KeyCode::KeyQ),
            Some(CaptureCandidate::Key(KeyCode::KeyQ))
        );
    }

    #[test]
    fn lane_capture_preserves_menu_sharing_but_confirms_live_system_replacement() {
        let mut draft = editable_draft();
        let profile = draft
            .keyboard_registry
            .draft
            .profiles
            .get_mut("User")
            .expect("fixture user profile");
        profile.add_system_key(SystemVerb::Confirm, KeyCode::KeyQ);
        profile.add_system_key(SystemVerb::Pause, KeyCode::KeyW);

        assert_eq!(
            accept_candidate(
                BindingTarget::KeyboardLane(EChannel::Snare),
                CaptureCandidate::Key(KeyCode::KeyQ),
                &mut draft,
            ),
            Ok(())
        );
        assert!(draft.active_keyboard_draft().is_some_and(|profile| {
            profile
                .system
                .get(&SystemVerb::Confirm)
                .is_some_and(|keys| keys.contains(&KeyCode::KeyQ))
        }));

        assert_eq!(
            accept_candidate(
                BindingTarget::KeyboardLane(EChannel::Snare),
                CaptureCandidate::Key(KeyCode::KeyW),
                &mut draft,
            ),
            Err(CaptureError::SystemReplacementRequired {
                owner: SystemVerb::Pause
            })
        );
        accept_candidate_with_confirmation(
            BindingTarget::KeyboardLane(EChannel::Snare),
            CaptureCandidate::Key(KeyCode::KeyW),
            &mut draft,
            true,
        )
        .expect("confirmed live-system replacement succeeds");
        assert!(draft.active_keyboard_draft().is_some_and(|profile| {
            profile
                .system
                .get(&SystemVerb::Pause)
                .is_none_or(|keys| !keys.contains(&KeyCode::KeyW))
        }));
    }

    #[test]
    fn cancel_restores_exact_registry_and_originating_focus() {
        let mut draft = editable_draft();
        let before = draft.keyboard_registry.draft.clone();
        let mut capture = BindingCaptureState {
            target: Some(BindingTarget::KeyboardLane(EChannel::Snare)),
            before_keyboard: Some(before.clone()),
            originating_row: Some(RowId("controls.lane.SD")),
            originating_index: Some(7),
            ..default()
        };
        draft.keyboard_registry.draft.active = "corrupted during capture".into();
        let mut state = SettingsState::default();
        let mut stack = NavContextStack::default();
        stack.push(NavContext::BindingCapture);
        let mut raw = dtx_input::RawInputOwned(true);

        cancel_capture(
            &mut capture,
            Some(&mut draft),
            &mut state,
            &mut stack,
            &mut raw,
        );

        assert_eq!(draft.keyboard_registry.draft, before);
        assert_eq!(state.focus, SettingsFocus::Rows { index: 7 });
        assert_eq!(stack.top(), None);
        assert!(!raw.0);
    }

    #[test]
    fn midi_capture_accepts_only_a_hit_newer_than_open_snapshot() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<SettingsState>()
            .init_resource::<NavContextStack>()
            .insert_resource(editable_draft())
            .init_resource::<dtx_input::LastMidiHit>();
        plugin(&mut app);
        let opened_at = Instant::now();
        app.world_mut().resource_mut::<dtx_input::LastMidiHit>().at = Some(opened_at);
        app.world_mut().write_message(BeginBindingCapture {
            target: BindingTarget::MidiLane(EChannel::Snare),
            row: RowId("kit.lane.SD"),
        });
        app.update();
        assert!(app.world().resource::<BindingCaptureState>().is_open());
        assert!(app.world().resource::<dtx_input::RawInputOwned>().0);
        assert!(app
            .world()
            .resource::<NavContextStack>()
            .top()
            .is_some_and(NavContext::exclusive));

        app.update();
        assert!(app.world().resource::<BindingCaptureState>().is_open());

        {
            let mut hit = app.world_mut().resource_mut::<dtx_input::LastMidiHit>();
            hit.note = 99;
            hit.at = Some(opened_at + Duration::from_millis(1));
        }
        app.update();
        assert!(!app.world().resource::<BindingCaptureState>().is_open());
        assert!(!app.world().resource::<dtx_input::RawInputOwned>().0);
        assert!(app
            .world()
            .resource::<SettingsDraft>()
            .active_midi_draft()
            .is_some_and(|profile| profile
                .map
                .get(&EChannel::Snare)
                .is_some_and(|notes| notes.contains(&99))));
        assert_eq!(app.world().resource::<dtx_input::LastMidiHit>().note, 99);
        assert_eq!(
            app.world().resource::<dtx_input::LastMidiHit>().at,
            Some(opened_at + Duration::from_millis(1))
        );
    }

    #[test]
    fn clear_key_removes_only_the_requested_binding_slot() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<SettingsState>()
            .init_resource::<NavContextStack>()
            .insert_resource(editable_draft());
        plugin(&mut app);
        let before_bass = app
            .world()
            .resource::<SettingsDraft>()
            .active_keyboard_draft()
            .and_then(|profile| profile.map.get(&EChannel::BassDrum).cloned());

        app.world_mut().write_message(BeginBindingCapture {
            target: BindingTarget::KeyboardLane(EChannel::Snare),
            row: RowId("controls.lane.SD"),
        });
        app.update();
        app.world_mut().write_message(key_event(KeyCode::Delete));
        app.update();

        let profile = app
            .world()
            .resource::<SettingsDraft>()
            .active_keyboard_draft()
            .expect("user profile remains active");
        assert!(!profile.map.contains_key(&EChannel::Snare));
        assert_eq!(profile.map.get(&EChannel::BassDrum).cloned(), before_bass);
        assert!(!app.world().resource::<BindingCaptureState>().is_open());
    }

    #[derive(Resource, Default)]
    struct RoutedActionCount(usize);

    fn count_routed_actions(
        mut actions: MessageReader<game_shell::NavAction>,
        mut count: ResMut<RoutedActionCount>,
    ) {
        count.0 += actions.read().count();
    }

    #[test]
    fn binding_capture_freezes_the_actual_game_shell_router() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<SettingsState>()
            .insert_resource(editable_draft())
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<dtx_input::SystemVerbHit>()
            .add_plugins(game_shell::navigation::plugin)
            .init_resource::<RoutedActionCount>()
            .add_systems(Update, count_routed_actions.after(game_shell::NavRouterSet));
        plugin(&mut app);
        app.world_mut().write_message(BeginBindingCapture {
            target: BindingTarget::KeyboardLane(EChannel::Snare),
            row: RowId("controls.lane.SD"),
        });
        app.update();
        assert_eq!(
            app.world().resource::<NavContextStack>().top(),
            Some(NavContext::BindingCapture)
        );

        app.world_mut().write_message(dtx_input::SystemVerbHit {
            verb: SystemVerb::Confirm,
            source: dtx_input::VerbSource::Keyboard,
        });
        app.update();
        assert_eq!(app.world().resource::<RoutedActionCount>().0, 0);
        assert!(app.world().resource::<BindingCaptureState>().is_open());
    }

    #[test]
    fn opening_key_event_is_drained_and_never_replays_into_capture() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<SettingsState>()
            .init_resource::<NavContextStack>()
            .insert_resource(editable_draft());
        plugin(&mut app);

        app.world_mut().write_message(key_event(KeyCode::F24));
        app.world_mut().write_message(BeginBindingCapture {
            target: BindingTarget::KeyboardLane(EChannel::Snare),
            row: RowId("controls.lane.SD"),
        });
        app.update();
        app.update();
        assert!(app.world().resource::<BindingCaptureState>().is_open());
        assert!(app
            .world()
            .resource::<SettingsDraft>()
            .active_keyboard_draft()
            .is_some_and(|profile| profile
                .map
                .get(&EChannel::Snare)
                .is_none_or(|keys| !keys.contains(&KeyCode::F24))));

        app.world_mut().write_message(key_event(KeyCode::F24));
        app.update();
        assert!(!app.world().resource::<BindingCaptureState>().is_open());
        assert!(app
            .world()
            .resource::<SettingsDraft>()
            .active_keyboard_draft()
            .is_some_and(|profile| profile
                .map
                .get(&EChannel::Snare)
                .is_some_and(|keys| keys.contains(&KeyCode::F24))));
    }

    #[test]
    fn repeated_keyboard_event_cannot_confirm_a_pending_replacement() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<SettingsState>()
            .init_resource::<NavContextStack>()
            .insert_resource(editable_draft());
        plugin(&mut app);
        app.world_mut().write_message(BeginBindingCapture {
            target: BindingTarget::KeyboardLane(EChannel::Snare),
            row: RowId("controls.lane.SD"),
        });
        app.update();
        app.world_mut().write_message(key_event(KeyCode::KeyX));
        app.update();
        assert!(app.world().resource::<BindingCaptureState>().is_open());
        assert_eq!(
            app.world().resource::<BindingCaptureState>().candidate,
            Some(CaptureCandidate::Key(KeyCode::KeyX))
        );

        let mut repeat = key_event(KeyCode::KeyX);
        repeat.repeat = true;
        app.world_mut().write_message(repeat);
        app.update();
        assert!(app.world().resource::<BindingCaptureState>().is_open());

        app.world_mut().write_message(key_event(KeyCode::KeyX));
        app.update();
        assert!(!app.world().resource::<BindingCaptureState>().is_open());
    }

    #[test]
    fn direct_capture_request_cannot_bypass_builtin_profile_protection() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<SettingsState>()
            .init_resource::<NavContextStack>()
            .insert_resource(fixture_draft());
        plugin(&mut app);
        app.world_mut().write_message(BeginBindingCapture {
            target: BindingTarget::KeyboardLane(EChannel::Snare),
            row: RowId("controls.lane.SD"),
        });

        app.update();

        assert!(!app.world().resource::<BindingCaptureState>().is_open());
        assert!(!app.world().resource::<dtx_input::RawInputOwned>().0);
        assert_ne!(
            app.world().resource::<NavContextStack>().top(),
            Some(NavContext::BindingCapture)
        );
    }

    #[test]
    fn on_exit_force_cancel_restores_snapshot_and_cleans_ownership() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<NavContextStack>()
            .add_message::<game_shell::NavAction>()
            .add_message::<game_shell::TransitionRequest>()
            .add_plugins(crate::GameSettingsPlugin);
        app.update();
        app.world_mut().insert_resource(editable_draft());
        let before = app
            .world()
            .resource::<SettingsDraft>()
            .keyboard_registry
            .draft
            .clone();
        app.world_mut().write_message(BeginBindingCapture {
            target: BindingTarget::KeyboardLane(EChannel::Snare),
            row: RowId("controls.lane.SD"),
        });
        app.update();
        app.world_mut()
            .resource_mut::<SettingsDraft>()
            .keyboard_registry
            .draft
            .active = "transient capture mutation".into();

        app.world_mut()
            .resource_mut::<NextState<game_shell::AppState>>()
            .set(game_shell::AppState::Title);
        app.update();

        assert_eq!(
            app.world()
                .resource::<SettingsDraft>()
                .keyboard_registry
                .draft,
            before
        );
        assert!(!app.world().resource::<dtx_input::RawInputOwned>().0);
        assert_ne!(
            app.world().resource::<NavContextStack>().top(),
            Some(NavContext::BindingCapture)
        );
        assert!(!app.world().resource::<BindingCaptureState>().is_open());
    }
}
