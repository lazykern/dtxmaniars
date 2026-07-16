use bevy::ecs::system::SystemParam;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::MouseWheel;
use bevy::prelude::*;
use dtx_ui::widget::nav_legend::PromptBarUpdateSet;
use game_shell::MouseIntent;

use crate::practice::session::{LoopRegion, PrerollSetting, RATE_MAX, RATE_MIN, RATE_STEP};
use crate::practice::{
    PracticeDraft, PracticeDraftSource, PracticeFlow, PracticePhase, PracticePresetStore,
    PracticeSourceCatalog, PracticeTrainerMode, PresetCommand, PreviewAction, PreviewState,
};
use crate::timeline::{ChipTimeline, SnapDivisor};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupItem {
    Source,
    LoopStart,
    LoopEnd,
    Tempo,
    Snap,
    Preroll,
    CountIn,
    TrainerMode,
    RampStart,
    RampTarget,
    RampStep,
    RampThreshold,
    RampPasses,
    PresetName,
    SaveAsNew,
    UpdateSaved,
    DeleteSaved,
    ConfirmDelete,
    CancelDelete,
    RetryPreset,
    CancelRetry,
    StartOrContinue,
}

const SETUP_ITEMS: [SetupItem; 22] = [
    SetupItem::Source,
    SetupItem::LoopStart,
    SetupItem::LoopEnd,
    SetupItem::Tempo,
    SetupItem::Snap,
    SetupItem::Preroll,
    SetupItem::CountIn,
    SetupItem::TrainerMode,
    SetupItem::RampStart,
    SetupItem::RampTarget,
    SetupItem::RampStep,
    SetupItem::RampThreshold,
    SetupItem::RampPasses,
    SetupItem::PresetName,
    SetupItem::SaveAsNew,
    SetupItem::UpdateSaved,
    SetupItem::DeleteSaved,
    SetupItem::ConfirmDelete,
    SetupItem::CancelDelete,
    SetupItem::RetryPreset,
    SetupItem::CancelRetry,
    SetupItem::StartOrContinue,
];

#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetupSelection(pub SetupItem);

impl Default for SetupSelection {
    fn default() -> Self {
        Self(SetupItem::Source)
    }
}

#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub struct PresetNameInput {
    pub value: String,
}

impl PresetNameInput {
    pub fn name(&self) -> Option<String> {
        let trimmed = self.value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    }
}

fn apply_preset_name_key(input: &mut PresetNameInput, key: &Key) {
    match key {
        Key::Character(value) => {
            for character in value.chars() {
                if input.value.chars().count() >= 48 {
                    break;
                }
                if !character.is_control() {
                    input.value.push(character);
                }
            }
        }
        Key::Space if input.value.chars().count() < 48 => input.value.push(' '),
        Key::Backspace => {
            input.value.pop();
        }
        _ => {}
    }
}

#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub enum PracticePresetPrompt {
    #[default]
    None,
    ConfirmDelete {
        id: u64,
    },
    Retry {
        message: String,
        command: Box<PresetCommand>,
    },
}

#[derive(SystemParam)]
pub struct PresetUiState<'w> {
    prompt: ResMut<'w, PracticePresetPrompt>,
    preset_name: ResMut<'w, PresetNameInput>,
}

pub fn visible_setup_items(draft: &PracticeDraft, prompt: &PracticePresetPrompt) -> Vec<SetupItem> {
    SETUP_ITEMS
        .into_iter()
        .filter(|item| {
            (!matches!(
                item,
                SetupItem::RampStart
                    | SetupItem::RampTarget
                    | SetupItem::RampStep
                    | SetupItem::RampThreshold
                    | SetupItem::RampPasses
            ) || draft.trainer_mode() == PracticeTrainerMode::Ramp)
                && (!matches!(item, SetupItem::UpdateSaved | SetupItem::DeleteSaved)
                    || matches!(draft.source, PracticeDraftSource::Saved(_)))
                && (!matches!(item, SetupItem::ConfirmDelete | SetupItem::CancelDelete)
                    || matches!(prompt, PracticePresetPrompt::ConfirmDelete { .. }))
                && (!matches!(item, SetupItem::RetryPreset | SetupItem::CancelRetry)
                    || matches!(prompt, PracticePresetPrompt::Retry { .. }))
        })
        .collect()
}

pub fn normalize_selection(
    selection: &mut SetupSelection,
    draft: &PracticeDraft,
    prompt: &PracticePresetPrompt,
) {
    let visible = visible_setup_items(draft, prompt);
    if visible.contains(&selection.0) {
        return;
    }
    let old = SETUP_ITEMS
        .iter()
        .position(|item| *item == selection.0)
        .unwrap_or(0);
    selection.0 = visible
        .iter()
        .rev()
        .copied()
        .find(|item| {
            SETUP_ITEMS
                .iter()
                .position(|candidate| candidate == item)
                .is_some_and(|index| index < old)
        })
        .unwrap_or(SetupItem::Source);
}

#[derive(Message, Debug, Clone, Copy, PartialEq)]
pub enum PracticeUiAction {
    SelectSource(PracticeDraftSource),
    SelectItem(SetupItem),
    MoveSelection(i8),
    Adjust(i8),
    SetLoopStart(i64),
    SetLoopEnd(i64),
    SetLoopRegion(LoopRegion),
    SetTempo(f32),
    SetSnap(SnapDivisor),
    SetPreroll(PrerollSetting),
    SetCountIn(bool),
    SetTrainerMode(PracticeTrainerMode),
    SetRampStart(f32),
    SetRampTarget(f32),
    SetRampStep(f32),
    SetRampThreshold(f32),
    SetRampPasses(u8),
    SaveAsNew,
    UpdateSaved,
    RequestDeleteSaved,
    ConfirmDeleteSaved,
    RetryPreset,
    CancelPresetPrompt,
    StartOrContinue,
    Preview(PreviewAction),
    ToggleSurfaceFocus,
    MoveTransportFocus(i8),
    ActivateTransport,
    SelectTab(super::setup::PracticeTab),
    MoveTab(i8),
    Confirm,
    Back,
}

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartOrContinueRequested;

/// Screen-local Space accelerator (Space is not a bound menu key). Mirrors
/// the retired raw-key mapping exactly: transport activation in split
/// preview, play/pause on the Preview tab, back-to-Setup on Progress,
/// swallowed while editing the preset name, Confirm otherwise.
pub fn space_accelerator(
    keys: Res<ButtonInput<KeyCode>>,
    tab: Res<super::setup::PracticeTab>,
    focus: Res<super::setup::PracticeSurfaceFocus>,
    layouts: Query<&super::setup::PracticeSetupLayout>,
    flow: Res<PracticeFlow>,
    selection: Res<SetupSelection>,
    mut actions: MessageWriter<PracticeUiAction>,
) {
    if !keys.just_pressed(KeyCode::Space) {
        return;
    }
    let split = layouts
        .single()
        .is_ok_and(|layout| layout.0 == super::setup::PracticeLayoutMode::Split);
    let editing_name = *tab == super::setup::PracticeTab::Setup
        && matches!(*focus, super::setup::PracticeSurfaceFocus::Settings)
        && selection.0 == SetupItem::PresetName;
    let action = if split && matches!(*focus, super::setup::PracticeSurfaceFocus::Preview(_)) {
        PracticeUiAction::ActivateTransport
    } else if *tab == super::setup::PracticeTab::Preview {
        PracticeUiAction::Preview(if flow.preview == PreviewState::Playing {
            PreviewAction::Pause
        } else {
            PreviewAction::Play
        })
    } else if *tab == super::setup::PracticeTab::Progress {
        PracticeUiAction::SelectTab(super::setup::PracticeTab::Setup)
    } else if editing_name {
        // Space is text input while renaming a preset.
        return;
    } else {
        PracticeUiAction::Confirm
    };
    actions.write(action);
}

/// The base publisher writes `PracticeSetupSettings` for the whole setup
/// surface; refine to `PracticeSetupPreview` (not an edit context: Left/Right
/// stay NavigateLeft/Right for the transport) when the preview owns focus —
/// split layout focus, or the Preview tab in single-column layout.
fn refine_nav_stack_for_practice(
    tab: Res<super::setup::PracticeTab>,
    focus: Res<super::setup::PracticeSurfaceFocus>,
    layouts: Query<&super::setup::PracticeSetupLayout>,
    mut stack: ResMut<game_shell::NavContextStack>,
) {
    use game_shell::NavContext;
    let split = layouts
        .single()
        .is_ok_and(|layout| layout.0 == super::setup::PracticeLayoutMode::Split);
    let preview = if split {
        matches!(*focus, super::setup::PracticeSurfaceFocus::Preview(_))
    } else {
        *tab == super::setup::PracticeTab::Preview
    };
    let desired = if preview {
        NavContext::PracticeSetupPreview
    } else {
        NavContext::PracticeSetupSettings
    };
    if matches!(
        stack.top(),
        Some(NavContext::PracticeSetupSettings | NavContext::PracticeSetupPreview)
    ) && stack.top() != Some(desired)
    {
        stack.pop(NavContext::PracticeSetupSettings);
        stack.pop(NavContext::PracticeSetupPreview);
        stack.push(desired);
    }
}

fn preset_name_keyboard_input(
    mut events: MessageReader<KeyboardInput>,
    selection: Res<SetupSelection>,
    tab: Res<super::setup::PracticeTab>,
    focus: Res<super::setup::PracticeSurfaceFocus>,
    mut input: ResMut<PresetNameInput>,
) {
    if *tab != super::setup::PracticeTab::Setup
        || !matches!(*focus, super::setup::PracticeSurfaceFocus::Settings)
        || selection.0 != SetupItem::PresetName
    {
        events.clear();
        return;
    }
    for event in events.read() {
        if event.state.is_pressed() {
            apply_preset_name_key(&mut input, &event.logical_key);
        }
    }
}

pub fn nav_actions(
    mut nav: MessageReader<game_shell::NavAction>,
    tab: Res<super::setup::PracticeTab>,
    focus: Res<super::setup::PracticeSurfaceFocus>,
    layouts: Query<&super::setup::PracticeSetupLayout>,
    flow: Res<PracticeFlow>,
    mut actions: MessageWriter<PracticeUiAction>,
) {
    let split = layouts
        .single()
        .is_ok_and(|layout| layout.0 == super::setup::PracticeLayoutMode::Split);
    for action in nav.read() {
        let action = if split && action.verb == game_shell::SystemVerb::NextTab {
            PracticeUiAction::ToggleSurfaceFocus
        } else if split && matches!(*focus, super::setup::PracticeSurfaceFocus::Preview(_)) {
            match action.verb {
                game_shell::SystemVerb::Back => PracticeUiAction::Back,
                // PracticeSetupPreview is not an edit context: router keyboard
                // arrows arrive as NavigateLeft/Right. Decrease/Increase kept
                // for pads.
                game_shell::SystemVerb::Decrease | game_shell::SystemVerb::NavigateLeft => {
                    PracticeUiAction::MoveTransportFocus(-1)
                }
                game_shell::SystemVerb::Increase | game_shell::SystemVerb::NavigateRight => {
                    PracticeUiAction::MoveTransportFocus(1)
                }
                game_shell::SystemVerb::Confirm => PracticeUiAction::ActivateTransport,
                game_shell::SystemVerb::NavigateUp | game_shell::SystemVerb::NavigateDown => {
                    PracticeUiAction::ToggleSurfaceFocus
                }
                _ => continue,
            }
        } else if *tab == super::setup::PracticeTab::Progress {
            match action.verb {
                game_shell::SystemVerb::Back => PracticeUiAction::Back,
                game_shell::SystemVerb::NavigateUp | game_shell::SystemVerb::Decrease => {
                    PracticeUiAction::MoveTab(-1)
                }
                game_shell::SystemVerb::NavigateDown
                | game_shell::SystemVerb::Increase
                | game_shell::SystemVerb::NextTab => PracticeUiAction::MoveTab(1),
                game_shell::SystemVerb::Confirm => {
                    PracticeUiAction::SelectTab(super::setup::PracticeTab::Setup)
                }
                _ => continue,
            }
        } else if split {
            match (*focus, action.verb) {
                (_, game_shell::SystemVerb::Back) => PracticeUiAction::Back,
                (
                    super::setup::PracticeSurfaceFocus::Preview(_),
                    game_shell::SystemVerb::Decrease,
                ) => PracticeUiAction::MoveTransportFocus(-1),
                (
                    super::setup::PracticeSurfaceFocus::Preview(_),
                    game_shell::SystemVerb::Increase,
                ) => PracticeUiAction::MoveTransportFocus(1),
                (
                    super::setup::PracticeSurfaceFocus::Preview(_),
                    game_shell::SystemVerb::Confirm,
                ) => PracticeUiAction::ActivateTransport,
                (
                    super::setup::PracticeSurfaceFocus::Preview(_),
                    game_shell::SystemVerb::NavigateUp | game_shell::SystemVerb::NavigateDown,
                ) => PracticeUiAction::ToggleSurfaceFocus,
                (
                    super::setup::PracticeSurfaceFocus::Settings,
                    game_shell::SystemVerb::NavigateUp,
                ) => PracticeUiAction::MoveSelection(-1),
                (
                    super::setup::PracticeSurfaceFocus::Settings,
                    game_shell::SystemVerb::NavigateDown,
                ) => PracticeUiAction::MoveSelection(1),
                (
                    super::setup::PracticeSurfaceFocus::Settings,
                    game_shell::SystemVerb::Decrease,
                ) => PracticeUiAction::Adjust(-1),
                (
                    super::setup::PracticeSurfaceFocus::Settings,
                    game_shell::SystemVerb::Increase,
                ) => PracticeUiAction::Adjust(1),
                (super::setup::PracticeSurfaceFocus::Settings, game_shell::SystemVerb::Confirm) => {
                    PracticeUiAction::Confirm
                }
                _ => continue,
            }
        } else {
            match (*tab, action.verb) {
                (_, game_shell::SystemVerb::Back) => PracticeUiAction::Back,
                (_, game_shell::SystemVerb::NextTab) => PracticeUiAction::MoveTab(1),
                (super::setup::PracticeTab::Setup, game_shell::SystemVerb::NavigateUp) => {
                    PracticeUiAction::MoveSelection(-1)
                }
                (super::setup::PracticeTab::Setup, game_shell::SystemVerb::NavigateDown) => {
                    PracticeUiAction::MoveSelection(1)
                }
                (super::setup::PracticeTab::Setup, game_shell::SystemVerb::Decrease) => {
                    PracticeUiAction::Adjust(-1)
                }
                (super::setup::PracticeTab::Setup, game_shell::SystemVerb::Increase) => {
                    PracticeUiAction::Adjust(1)
                }
                (super::setup::PracticeTab::Setup, game_shell::SystemVerb::Confirm) => {
                    PracticeUiAction::Confirm
                }
                (
                    super::setup::PracticeTab::Progress,
                    game_shell::SystemVerb::NavigateUp | game_shell::SystemVerb::Decrease,
                )
                | (super::setup::PracticeTab::Preview, game_shell::SystemVerb::NavigateUp) => {
                    PracticeUiAction::MoveTab(-1)
                }
                (
                    super::setup::PracticeTab::Progress,
                    game_shell::SystemVerb::NavigateDown | game_shell::SystemVerb::Increase,
                )
                | (super::setup::PracticeTab::Preview, game_shell::SystemVerb::NavigateDown) => {
                    PracticeUiAction::MoveTab(1)
                }
                (super::setup::PracticeTab::Progress, game_shell::SystemVerb::Confirm) => {
                    PracticeUiAction::SelectTab(super::setup::PracticeTab::Setup)
                }
                (
                    super::setup::PracticeTab::Preview,
                    game_shell::SystemVerb::Decrease | game_shell::SystemVerb::NavigateLeft,
                ) => PracticeUiAction::Preview(PreviewAction::PrevBar),
                (
                    super::setup::PracticeTab::Preview,
                    game_shell::SystemVerb::Increase | game_shell::SystemVerb::NavigateRight,
                ) => PracticeUiAction::Preview(PreviewAction::NextBar),
                (super::setup::PracticeTab::Preview, game_shell::SystemVerb::Confirm) => {
                    PracticeUiAction::Preview(if flow.preview == PreviewState::Playing {
                        PreviewAction::Pause
                    } else {
                        PreviewAction::Play
                    })
                }
                _ => continue,
            }
        };
        actions.write(action);
    }
}

pub fn report_practice_wheel_intent(
    mut wheel: MessageReader<MouseWheel>,
    mut mouse_intents: MessageWriter<MouseIntent>,
) {
    if wheel.read().any(|event| event.x != 0.0 || event.y != 0.0) {
        mouse_intents.write(MouseIntent);
    }
}

pub fn apply_ui_actions(
    mut actions: MessageReader<PracticeUiAction>,
    mut selection: ResMut<SetupSelection>,
    mut tab: ResMut<super::setup::PracticeTab>,
    mut focus: ResMut<super::setup::PracticeSurfaceFocus>,
    mut draft: ResMut<PracticeDraft>,
    mut flow: ResMut<PracticeFlow>,
    preset_ui: PresetUiState,
    timeline: Res<ChipTimeline>,
    store: Option<Res<PracticePresetStore>>,
    catalog: Option<Res<PracticeSourceCatalog>>,
    mut preset_commands: MessageWriter<PresetCommand>,
    mut previews: MessageWriter<PreviewAction>,
    mut starts: MessageWriter<StartOrContinueRequested>,
    mut cancels: MessageWriter<crate::practice::CancelPracticeSettings>,
    mut initial_cancels: MessageWriter<crate::practice::InitialSetupCancelRequested>,
    mut toasts: ResMut<crate::practice::toast::ToastQueue>,
) {
    let PresetUiState {
        mut prompt,
        mut preset_name,
    } = preset_ui;
    for action in actions.read().copied() {
        match action {
            PracticeUiAction::SelectSource(source) => {
                if let Some((validated, name)) = selected_source(
                    &draft,
                    store.as_deref(),
                    catalog.as_deref(),
                    &timeline,
                    source,
                ) {
                    if let Some(warning) = &validated.warning {
                        toasts.push(warning.clone());
                    }
                    *draft = validated.draft;
                    preset_name.value = name;
                    flow.preview = PreviewState::Stopped;
                    previews.write(PreviewAction::Pause);
                    previews.write(PreviewAction::Seek(
                        draft.loop_region.map_or(0, |region| region.start_ms),
                    ));
                }
            }
            PracticeUiAction::SelectItem(item) => selection.0 = item,
            PracticeUiAction::MoveSelection(direction) => {
                let visible = visible_setup_items(&draft, &prompt);
                let current = visible
                    .iter()
                    .position(|item| *item == selection.0)
                    .unwrap_or(0);
                let next = if direction > 0 {
                    (current + 1) % visible.len()
                } else {
                    (current + visible.len() - 1) % visible.len()
                };
                selection.0 = visible[next];
            }
            PracticeUiAction::Adjust(direction) => {
                if selection.0 == SetupItem::Source {
                    if let Some(store) = store.as_deref() {
                        let sources = crate::practice::presets::ordered_sources(
                            store,
                            catalog.as_deref(),
                            &timeline,
                        );
                        let current = sources
                            .iter()
                            .position(|(source, _)| *source == draft.source)
                            .unwrap_or(0);
                        let next = if direction > 0 {
                            (current + 1) % sources.len()
                        } else {
                            (current + sources.len() - 1) % sources.len()
                        };
                        let source = sources[next].0;
                        if let Some((validated, name)) = selected_source(
                            &draft,
                            Some(store),
                            catalog.as_deref(),
                            &timeline,
                            source,
                        ) {
                            if let Some(warning) = &validated.warning {
                                toasts.push(warning.clone());
                            }
                            *draft = validated.draft;
                            preset_name.value = name;
                            flow.preview = PreviewState::Stopped;
                            previews.write(PreviewAction::Pause);
                            previews.write(PreviewAction::Seek(
                                draft.loop_region.map_or(0, |region| region.start_ms),
                            ));
                        }
                    }
                } else {
                    edit_draft(&mut draft, &timeline, |draft| {
                        adjust_selected(draft, &timeline, selection.0, direction)
                    });
                }
            }
            PracticeUiAction::SetLoopStart(ms) => {
                edit_draft(&mut draft, &timeline, |draft| {
                    set_loop_bound(draft, ms, true, timeline.end_ms)
                });
            }
            PracticeUiAction::SetLoopEnd(ms) => {
                edit_draft(&mut draft, &timeline, |draft| {
                    set_loop_bound(draft, ms, false, timeline.end_ms)
                });
            }
            PracticeUiAction::SetLoopRegion(region) => {
                edit_draft(&mut draft, &timeline, |draft| {
                    draft.loop_region = Some(region)
                });
            }
            PracticeUiAction::SetTempo(value) => {
                edit_draft(&mut draft, &timeline, |draft| draft.user_tempo = value)
            }
            PracticeUiAction::SetSnap(value) => {
                edit_draft(&mut draft, &timeline, |draft| draft.snap = value)
            }
            PracticeUiAction::SetPreroll(value) => edit_draft(&mut draft, &timeline, |draft| {
                draft.preroll = normalize_preroll(value)
            }),
            PracticeUiAction::SetCountIn(value) => {
                edit_draft(&mut draft, &timeline, |draft| draft.count_in = value)
            }
            PracticeUiAction::SetTrainerMode(value) => {
                edit_draft(&mut draft, &timeline, |draft| draft.set_trainer_mode(value))
            }
            PracticeUiAction::SetRampStart(value) => edit_draft(&mut draft, &timeline, |draft| {
                draft.trainer.ramp_config.start_tempo = value
            }),
            PracticeUiAction::SetRampTarget(value) => edit_draft(&mut draft, &timeline, |draft| {
                draft.trainer.ramp_config.target_tempo = value
            }),
            PracticeUiAction::SetRampStep(value) => edit_draft(&mut draft, &timeline, |draft| {
                draft.trainer.ramp_config.step = value
            }),
            PracticeUiAction::SetRampThreshold(value) => {
                edit_draft(&mut draft, &timeline, |draft| {
                    draft.trainer.ramp_config.threshold_pct = value
                })
            }
            PracticeUiAction::SetRampPasses(value) => edit_draft(&mut draft, &timeline, |draft| {
                draft.trainer.ramp_config.required_successes = value
            }),
            PracticeUiAction::SaveAsNew => {
                preset_commands.write(PresetCommand::SaveNew {
                    name: preset_name.name(),
                    draft: draft.clone(),
                });
            }
            PracticeUiAction::UpdateSaved => {
                write_update_command(&draft, preset_name.name(), &mut preset_commands)
            }
            PracticeUiAction::RequestDeleteSaved => {
                if let PracticeDraftSource::Saved(id) = draft.source {
                    *prompt = PracticePresetPrompt::ConfirmDelete { id };
                }
            }
            PracticeUiAction::ConfirmDeleteSaved => {
                if let PracticePresetPrompt::ConfirmDelete { id } = *prompt {
                    preset_commands.write(PresetCommand::DeleteSaved { id });
                    *prompt = PracticePresetPrompt::None;
                }
            }
            PracticeUiAction::RetryPreset => {
                if let PracticePresetPrompt::Retry { command, .. } = &*prompt {
                    preset_commands.write((**command).clone());
                }
            }
            PracticeUiAction::CancelPresetPrompt => *prompt = PracticePresetPrompt::None,
            PracticeUiAction::StartOrContinue => {
                starts.write(StartOrContinueRequested);
            }
            PracticeUiAction::Preview(action) => {
                previews.write(action);
            }
            PracticeUiAction::ToggleSurfaceFocus => {
                *focus = match *focus {
                    super::setup::PracticeSurfaceFocus::Settings => {
                        super::setup::PracticeSurfaceFocus::Preview(
                            super::timeline_ui::PreviewTransportButton::Back,
                        )
                    }
                    super::setup::PracticeSurfaceFocus::Preview(_) => {
                        super::setup::PracticeSurfaceFocus::Settings
                    }
                };
            }
            PracticeUiAction::MoveTransportFocus(direction) => {
                let current = match *focus {
                    super::setup::PracticeSurfaceFocus::Preview(button) => button,
                    super::setup::PracticeSurfaceFocus::Settings => {
                        super::timeline_ui::PreviewTransportButton::Back
                    }
                };
                *focus = super::setup::PracticeSurfaceFocus::Preview(transport_offset(
                    current, direction,
                ));
            }
            PracticeUiAction::ActivateTransport => {
                let button = match *focus {
                    super::setup::PracticeSurfaceFocus::Preview(button) => button,
                    super::setup::PracticeSurfaceFocus::Settings => {
                        super::timeline_ui::PreviewTransportButton::Back
                    }
                };
                match button {
                    super::timeline_ui::PreviewTransportButton::Back => {
                        flow.preview = PreviewState::Stopped;
                        match flow.phase {
                            PracticePhase::Setup => {
                                initial_cancels.write(crate::practice::InitialSetupCancelRequested);
                            }
                            PracticePhase::Editing => {
                                cancels.write(crate::practice::CancelPracticeSettings);
                            }
                            PracticePhase::Running => {}
                        }
                    }
                    super::timeline_ui::PreviewTransportButton::PrevBar => {
                        previews.write(PreviewAction::PrevBar);
                    }
                    super::timeline_ui::PreviewTransportButton::PlayPause => {
                        previews.write(if flow.preview == PreviewState::Playing {
                            PreviewAction::Pause
                        } else {
                            PreviewAction::Play
                        });
                    }
                    super::timeline_ui::PreviewTransportButton::NextBar => {
                        previews.write(PreviewAction::NextBar);
                    }
                }
            }
            PracticeUiAction::SelectTab(next) => {
                *tab = next;
                *focus = super::setup::PracticeSurfaceFocus::Settings;
                if next == super::setup::PracticeTab::Progress {
                    selection.0 = SetupItem::Source;
                }
            }
            PracticeUiAction::MoveTab(direction) => {
                *tab = tab.offset(direction);
                *focus = super::setup::PracticeSurfaceFocus::Settings;
                if *tab == super::setup::PracticeTab::Progress {
                    selection.0 = SetupItem::Source;
                }
            }
            PracticeUiAction::Confirm => activate_selected(
                selection.0,
                &draft,
                &preset_name,
                &mut prompt,
                &mut preset_commands,
                &mut starts,
            ),
            PracticeUiAction::Back => {
                flow.preview = PreviewState::Stopped;
                match flow.phase {
                    PracticePhase::Setup => {
                        initial_cancels.write(crate::practice::InitialSetupCancelRequested);
                    }
                    PracticePhase::Editing => {
                        cancels.write(crate::practice::CancelPracticeSettings);
                    }
                    PracticePhase::Running => {}
                }
            }
        }
        let validated = draft
            .validate(&timeline)
            .expect("draft validation is infallible");
        if let Some(warning) = &validated.warning {
            toasts.push(warning.clone());
        }
        *draft = validated.draft;
        normalize_selection(&mut selection, &draft, &prompt);
    }
}

fn transport_offset(
    current: super::timeline_ui::PreviewTransportButton,
    direction: i8,
) -> super::timeline_ui::PreviewTransportButton {
    use super::timeline_ui::PreviewTransportButton::{Back, NextBar, PlayPause, PrevBar};
    let all = [Back, PrevBar, PlayPause, NextBar];
    let index = all
        .iter()
        .position(|button| *button == current)
        .unwrap_or(0);
    let next = if direction >= 0 {
        (index + 1) % all.len()
    } else {
        (index + all.len() - 1) % all.len()
    };
    all[next]
}

pub fn apply_preset_results(
    mut results: MessageReader<crate::practice::PresetResult>,
    mut draft: ResMut<PracticeDraft>,
    mut prompt: ResMut<PracticePresetPrompt>,
) {
    for result in results.read() {
        match result {
            crate::practice::PresetResult::Saved { id }
            | crate::practice::PresetResult::Updated { id } => {
                draft.source = PracticeDraftSource::Saved(*id);
                *prompt = PracticePresetPrompt::None;
            }
            crate::practice::PresetResult::Deleted { id }
                if draft.source == PracticeDraftSource::Saved(*id) =>
            {
                draft.source = PracticeDraftSource::Custom;
                *prompt = PracticePresetPrompt::None;
            }
            crate::practice::PresetResult::Deleted { .. }
            | crate::practice::PresetResult::LastUsedRecorded => {
                *prompt = PracticePresetPrompt::None;
            }
            crate::practice::PresetResult::Failed { message, retry } => {
                *prompt = PracticePresetPrompt::Retry {
                    message: message.clone(),
                    command: retry.clone(),
                };
            }
        }
    }
}

fn activate_selected(
    item: SetupItem,
    draft: &PracticeDraft,
    preset_name: &PresetNameInput,
    prompt: &mut PracticePresetPrompt,
    commands: &mut MessageWriter<PresetCommand>,
    starts: &mut MessageWriter<StartOrContinueRequested>,
) {
    match item {
        SetupItem::SaveAsNew => {
            commands.write(PresetCommand::SaveNew {
                name: preset_name.name(),
                draft: draft.clone(),
            });
        }
        SetupItem::UpdateSaved => write_update_command(draft, preset_name.name(), commands),
        SetupItem::DeleteSaved => {
            if let PracticeDraftSource::Saved(id) = draft.source {
                *prompt = PracticePresetPrompt::ConfirmDelete { id };
            }
        }
        SetupItem::ConfirmDelete => {
            if let PracticePresetPrompt::ConfirmDelete { id } = *prompt {
                commands.write(PresetCommand::DeleteSaved { id });
                *prompt = PracticePresetPrompt::None;
            }
        }
        SetupItem::CancelDelete | SetupItem::CancelRetry => *prompt = PracticePresetPrompt::None,
        SetupItem::RetryPreset => {
            if let PracticePresetPrompt::Retry { command, .. } = prompt {
                commands.write((**command).clone());
            }
        }
        SetupItem::StartOrContinue => {
            starts.write(StartOrContinueRequested);
        }
        _ => {}
    }
}

fn adjust_selected(
    draft: &mut PracticeDraft,
    timeline: &ChipTimeline,
    item: SetupItem,
    direction: i8,
) {
    match item {
        SetupItem::LoopStart => {
            let current = draft.loop_region.map_or(0, |region| region.start_ms);
            set_loop_bound(
                draft,
                timeline.snap_neighbor(current, draft.snap, direction),
                true,
                timeline.end_ms,
            );
        }
        SetupItem::LoopEnd => {
            let current = draft
                .loop_region
                .map_or(timeline.end_ms, |region| region.end_ms);
            set_loop_bound(
                draft,
                timeline.snap_neighbor(current, draft.snap, direction),
                false,
                timeline.end_ms,
            );
        }
        SetupItem::Tempo => {
            draft.user_tempo =
                (draft.user_tempo + RATE_STEP * direction as f32).clamp(RATE_MIN, RATE_MAX)
        }
        SetupItem::Snap => {
            draft.snap = adjust_snap(draft.snap, direction);
        }
        SetupItem::Preroll => draft.preroll = adjust_preroll(draft.preroll, direction),
        SetupItem::CountIn => draft.count_in = !draft.count_in,
        SetupItem::TrainerMode => {
            let next = match (draft.trainer_mode(), direction > 0) {
                (PracticeTrainerMode::Off, true) | (PracticeTrainerMode::Ramp, false) => {
                    PracticeTrainerMode::Wait
                }
                (PracticeTrainerMode::Wait, true) => PracticeTrainerMode::Ramp,
                (PracticeTrainerMode::Wait, false) | (PracticeTrainerMode::Ramp, true) => {
                    PracticeTrainerMode::Off
                }
                (PracticeTrainerMode::Off, false) => PracticeTrainerMode::Ramp,
            };
            draft.set_trainer_mode(next);
        }
        SetupItem::RampStart => {
            draft.trainer.ramp_config.start_tempo += RATE_STEP * direction as f32
        }
        SetupItem::RampTarget => {
            draft.trainer.ramp_config.target_tempo += RATE_STEP * direction as f32
        }
        SetupItem::RampStep => draft.trainer.ramp_config.step += RATE_STEP * direction as f32,
        SetupItem::RampThreshold => {
            draft.trainer.ramp_config.threshold_pct += 1.0 * direction as f32
        }
        SetupItem::RampPasses => {
            draft.trainer.ramp_config.required_successes =
                (draft.trainer.ramp_config.required_successes as i16 + direction as i16).clamp(1, 3)
                    as u8
        }
        _ => {}
    }
}

fn adjust_snap(value: SnapDivisor, direction: i8) -> SnapDivisor {
    match (value, direction.cmp(&0)) {
        (value, std::cmp::Ordering::Equal) => value,
        (SnapDivisor::Bar, std::cmp::Ordering::Greater)
        | (SnapDivisor::Quarter, std::cmp::Ordering::Less) => SnapDivisor::Beat,
        (SnapDivisor::Beat, std::cmp::Ordering::Greater)
        | (SnapDivisor::Bar, std::cmp::Ordering::Less) => SnapDivisor::Quarter,
        (SnapDivisor::Quarter, std::cmp::Ordering::Greater)
        | (SnapDivisor::Beat, std::cmp::Ordering::Less) => SnapDivisor::Bar,
    }
}

fn adjust_preroll(value: PrerollSetting, direction: i8) -> PrerollSetting {
    match (normalize_preroll(value), direction.cmp(&0)) {
        (value, std::cmp::Ordering::Equal) => value,
        (PrerollSetting::OneBar, std::cmp::Ordering::Greater)
        | (PrerollSetting::Off, std::cmp::Ordering::Less) => PrerollSetting::Seconds(2.0),
        (PrerollSetting::Seconds(_), std::cmp::Ordering::Greater)
        | (PrerollSetting::OneBar, std::cmp::Ordering::Less) => PrerollSetting::Off,
        (PrerollSetting::Off, std::cmp::Ordering::Greater)
        | (PrerollSetting::Seconds(_), std::cmp::Ordering::Less) => PrerollSetting::OneBar,
    }
}

fn set_loop_bound(draft: &mut PracticeDraft, ms: i64, start: bool, chart_end: i64) {
    let ms = ms.clamp(0, chart_end.max(0));
    let mut region = draft.loop_region.unwrap_or(LoopRegion {
        start_ms: 0,
        end_ms: chart_end.max(0),
    });
    if start {
        region.start_ms = ms;
    } else {
        region.end_ms = ms;
    }
    if region.start_ms > region.end_ms {
        std::mem::swap(&mut region.start_ms, &mut region.end_ms);
    }
    draft.loop_region = (region.start_ms < region.end_ms).then_some(region);
}

fn edit_draft(
    draft: &mut PracticeDraft,
    _timeline: &ChipTimeline,
    edit: impl FnOnce(&mut PracticeDraft),
) {
    let source = draft.source;
    edit(draft);
    draft.source = match source {
        PracticeDraftSource::Saved(id) => PracticeDraftSource::Saved(id),
        PracticeDraftSource::Custom => PracticeDraftSource::Custom,
        _ => PracticeDraftSource::Custom,
    };
}

fn selected_source_draft(
    current: &PracticeDraft,
    store: Option<&PracticePresetStore>,
    catalog: Option<&PracticeSourceCatalog>,
    source: PracticeDraftSource,
) -> Option<PracticeDraft> {
    if source == PracticeDraftSource::Custom {
        let mut custom = current.clone();
        custom.source = PracticeDraftSource::Custom;
        Some(custom)
    } else {
        crate::practice::presets::source_draft(store, catalog, source)
    }
}

fn selected_source(
    current: &PracticeDraft,
    store: Option<&PracticePresetStore>,
    catalog: Option<&PracticeSourceCatalog>,
    timeline: &ChipTimeline,
    source: PracticeDraftSource,
) -> Option<(crate::practice::ValidatedDraft, String)> {
    let draft = selected_source_draft(current, store, catalog, source)?;
    let validated = draft
        .validate(timeline)
        .expect("draft validation is infallible");
    let name = match source {
        PracticeDraftSource::Saved(id) => store
            .and_then(|store| store.registry.preset(id))
            .and_then(|preset| preset.name.clone())
            .unwrap_or_default(),
        _ => String::new(),
    };
    Some((validated, name))
}

fn normalize_preroll(value: PrerollSetting) -> PrerollSetting {
    match value {
        PrerollSetting::OneBar | PrerollSetting::Off => value,
        PrerollSetting::Seconds(value) if value.is_finite() => PrerollSetting::Seconds(2.0),
        PrerollSetting::Seconds(_) => PrerollSetting::OneBar,
    }
}

fn write_update_command(
    draft: &PracticeDraft,
    name: Option<String>,
    commands: &mut MessageWriter<PresetCommand>,
) {
    if let PracticeDraftSource::Saved(id) = draft.source {
        commands.write(PresetCommand::UpdateSaved {
            id,
            name,
            draft: draft.clone(),
        });
    }
}

pub(super) fn reset_selection(
    mut selection: ResMut<SetupSelection>,
    mut prompt: ResMut<PracticePresetPrompt>,
    mut preset_name: ResMut<PresetNameInput>,
) {
    *selection = SetupSelection::default();
    *prompt = PracticePresetPrompt::None;
    *preset_name = PresetNameInput::default();
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<SetupSelection>()
        .init_resource::<PracticePresetPrompt>()
        .init_resource::<PresetNameInput>()
        .add_message::<PracticeUiAction>()
        .add_message::<StartOrContinueRequested>()
        .add_message::<crate::practice::InitialSetupCancelRequested>()
        .add_systems(OnEnter(game_shell::AppState::Performance), reset_selection)
        .add_systems(
            Update,
            (
                preset_name_keyboard_input,
                space_accelerator,
                nav_actions,
                report_practice_wheel_intent,
            )
                .chain()
                .after(game_shell::NavRouterSet)
                .run_if(crate::practice::practice_surface_open)
                .before(apply_ui_actions),
        )
        .add_systems(
            Update,
            super::setup::sync_practice_prompt
                .after(super::setup::ensure_setup_shell)
                .before(PromptBarUpdateSet)
                .run_if(crate::practice::practice_surface_open),
        )
        .add_systems(
            Update,
            refine_nav_stack_for_practice
                .in_set(game_shell::NavStackRefineSet)
                .run_if(crate::practice::practice_surface_open),
        )
        .add_systems(
            Update,
            apply_ui_actions
                .after(super::setup::setup_button_actions)
                .after(super::setup::update_tab_selection)
                .after(super::timeline_ui::timeline_mouse)
                .after(super::timeline_ui::preview_transport_buttons)
                .before(super::setup::ensure_setup_shell)
                .run_if(crate::practice::practice_surface_open),
        )
        .add_systems(
            Update,
            apply_preset_results
                .after(crate::practice::presets::preset_system)
                .before(super::setup::ensure_setup_shell)
                .run_if(resource_exists::<PracticeDraft>)
                .run_if(resource_exists::<crate::practice::PracticeSession>),
        );
}

#[cfg(test)]
mod preset_name_tests {
    use super::*;
    use bevy::input::keyboard::Key;

    #[test]
    fn preset_name_input_is_optional_bounded_and_rejects_controls() {
        let mut input = PresetNameInput::default();
        apply_preset_name_key(&mut input, &Key::Character("Chorus".into()));
        apply_preset_name_key(&mut input, &Key::Space);
        apply_preset_name_key(&mut input, &Key::Character("A\nB".into()));
        assert_eq!(input.value, "Chorus AB");
        assert_eq!(input.name(), Some("Chorus AB".to_owned()));

        apply_preset_name_key(&mut input, &Key::Backspace);
        assert_eq!(input.value, "Chorus A");
        apply_preset_name_key(&mut input, &Key::Character("x".repeat(100).into()));
        assert_eq!(input.value.chars().count(), 48);

        input.value = "   ".to_owned();
        assert_eq!(input.name(), None);
    }
}
