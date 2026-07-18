use bevy::prelude::*;
use game_shell::{
    request_transition, AppState, NavAction, NavContext, NavContextStack, NavRouterSet,
    TransitionRequest,
};

use crate::{
    draft::SettingsDraft,
    persistence::{ApplySettings, SettingsSaveStatus},
    rows::{restore_entry_previews, PreviewChanged, SettingsEditSnapshot},
};

/// Typed destination requested after leaving Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsExitTarget {
    Home,
    FullLayoutEditor,
}

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsExitRequest(pub SettingsExitTarget);

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsExitApproved(pub SettingsExitTarget);

#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PendingSettingsExit(pub Option<SettingsExitTarget>);

/// Ordered dirty-exit arbitration boundary consumed by approved destinations.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct SettingsExitArbitrationSet;

#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirtyExitChoice {
    KeepEditing,
    DiscardChanges,
    ApplyChanges,
}

#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DirtyExitModal {
    pub open: bool,
    pub apply_waiting: bool,
    pub selected: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExitChoiceOutcome {
    KeptEditing,
    Discarded {
        approved: SettingsExitApproved,
        previews: Vec<PreviewChanged>,
    },
    ApplyRequested,
    None,
}

pub fn request_exit(
    target: SettingsExitTarget,
    draft: &SettingsDraft,
    pending: &mut PendingSettingsExit,
    modal: &mut DirtyExitModal,
    stack: &mut NavContextStack,
) -> Option<SettingsExitApproved> {
    if draft.dirty_count() == 0 {
        pending.0 = None;
        close_modal(modal, stack);
        Some(SettingsExitApproved(target))
    } else {
        pending.0 = Some(target);
        modal.open = true;
        modal.apply_waiting = false;
        modal.selected = 0;
        stack.push(NavContext::ModalDialog);
        None
    }
}

pub fn choose_exit(
    choice: DirtyExitChoice,
    draft: &mut SettingsDraft,
    pending: &mut PendingSettingsExit,
    modal: &mut DirtyExitModal,
    stack: &mut NavContextStack,
) -> ExitChoiceOutcome {
    if !modal.open || modal.apply_waiting || pending.0.is_none() {
        return ExitChoiceOutcome::None;
    }
    match choice {
        DirtyExitChoice::KeepEditing => {
            pending.0 = None;
            close_modal(modal, stack);
            ExitChoiceOutcome::KeptEditing
        }
        DirtyExitChoice::DiscardChanges => {
            let Some(target) = pending.0.take() else {
                return ExitChoiceOutcome::None;
            };
            draft.discard_all();
            let previews = restore_entry_previews(draft);
            close_modal(modal, stack);
            ExitChoiceOutcome::Discarded {
                approved: SettingsExitApproved(target),
                previews,
            }
        }
        DirtyExitChoice::ApplyChanges => {
            modal.apply_waiting = true;
            ExitChoiceOutcome::ApplyRequested
        }
    }
}

pub fn finish_apply_exit(
    complete: bool,
    pending: &mut PendingSettingsExit,
    modal: &mut DirtyExitModal,
) -> Option<SettingsExitApproved> {
    modal.apply_waiting = false;
    if !complete {
        return None;
    }
    let target = pending.0.take()?;
    modal.open = false;
    Some(SettingsExitApproved(target))
}

pub fn reduce_dirty_exit_navigation(
    modal: &mut DirtyExitModal,
    verb: dtx_input::SystemVerb,
) -> Option<DirtyExitChoice> {
    match verb {
        dtx_input::SystemVerb::NavigateUp => {
            modal.selected = (modal.selected + 2) % 3;
            None
        }
        dtx_input::SystemVerb::NavigateDown => {
            modal.selected = (modal.selected + 1) % 3;
            None
        }
        dtx_input::SystemVerb::Confirm => Some(
            [
                DirtyExitChoice::KeepEditing,
                DirtyExitChoice::DiscardChanges,
                DirtyExitChoice::ApplyChanges,
            ][modal.selected.min(2)],
        ),
        dtx_input::SystemVerb::Back => Some(DirtyExitChoice::KeepEditing),
        _ => None,
    }
}

fn close_modal(modal: &mut DirtyExitModal, stack: &mut NavContextStack) {
    *modal = DirtyExitModal::default();
    stack.pop(NavContext::ModalDialog);
}

fn handle_exit_requests(
    mut requests: MessageReader<SettingsExitRequest>,
    draft: Option<Res<SettingsDraft>>,
    mut pending: ResMut<PendingSettingsExit>,
    mut modal: ResMut<DirtyExitModal>,
    mut stack: ResMut<NavContextStack>,
    mut approved: MessageWriter<SettingsExitApproved>,
) {
    let Some(draft) = draft else {
        return;
    };
    for request in requests.read() {
        if let Some(value) = request_exit(request.0, &draft, &mut pending, &mut modal, &mut stack) {
            approved.write(value);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn handle_exit_choices(
    mut choices: MessageReader<DirtyExitChoice>,
    mut draft: Option<ResMut<SettingsDraft>>,
    mut pending: ResMut<PendingSettingsExit>,
    mut modal: ResMut<DirtyExitModal>,
    mut stack: ResMut<NavContextStack>,
    mut apply: MessageWriter<ApplySettings>,
    mut previews: MessageWriter<PreviewChanged>,
    mut approved: MessageWriter<SettingsExitApproved>,
    mut snapshot: ResMut<SettingsEditSnapshot>,
) {
    let Some(draft) = draft.as_deref_mut() else {
        return;
    };
    for choice in choices.read() {
        match choose_exit(*choice, draft, &mut pending, &mut modal, &mut stack) {
            ExitChoiceOutcome::KeptEditing | ExitChoiceOutcome::None => {}
            ExitChoiceOutcome::ApplyRequested => {
                apply.write(ApplySettings);
            }
            ExitChoiceOutcome::Discarded {
                approved: value,
                previews: values,
            } => {
                snapshot.clear();
                previews.write_batch(values);
                approved.write(value);
            }
        }
    }
}

fn consume_dirty_modal_navigation(
    mut actions: MessageReader<NavAction>,
    stack: Res<NavContextStack>,
    mut modal: ResMut<DirtyExitModal>,
    mut choices: MessageWriter<DirtyExitChoice>,
) {
    let handles_actions =
        stack.top() == Some(NavContext::ModalDialog) && modal.open && !modal.apply_waiting;
    for action in actions.read() {
        if !handles_actions {
            continue;
        }
        if let Some(choice) = reduce_dirty_exit_navigation(&mut modal, action.verb) {
            choices.write(choice);
        }
    }
}

fn finish_pending_apply(
    status: Res<SettingsSaveStatus>,
    mut pending: ResMut<PendingSettingsExit>,
    mut modal: ResMut<DirtyExitModal>,
    mut stack: ResMut<NavContextStack>,
    mut approved: MessageWriter<SettingsExitApproved>,
) {
    if !modal.apply_waiting || !status.is_changed() {
        return;
    }
    if let Some(value) = finish_apply_exit(status.last_apply_complete, &mut pending, &mut modal) {
        stack.pop(NavContext::ModalDialog);
        approved.write(value);
    }
}

fn route_approved_home(
    mut approved: MessageReader<SettingsExitApproved>,
    mut transitions: MessageWriter<TransitionRequest>,
) {
    for approved in approved.read() {
        if approved.0 == SettingsExitTarget::Home {
            request_transition(&mut transitions, AppState::Title);
        }
    }
}

pub(super) fn cleanup_exit(
    mut pending: ResMut<PendingSettingsExit>,
    mut modal: ResMut<DirtyExitModal>,
    mut snapshot: ResMut<SettingsEditSnapshot>,
    mut stack: ResMut<NavContextStack>,
    draft: Option<Res<SettingsDraft>>,
    mut previews: MessageWriter<PreviewChanged>,
    mut raw_input_owned: Option<ResMut<dtx_input::RawInputOwned>>,
) {
    if let Some(draft) = draft {
        previews.write_batch(restore_entry_previews(&draft));
    }
    pending.0 = None;
    snapshot.clear();
    if let Some(raw_input_owned) = raw_input_owned.as_deref_mut() {
        raw_input_owned.0 = false;
    }
    stack.pop(NavContext::BindingCapture);
    close_modal(&mut modal, &mut stack);
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<PendingSettingsExit>()
        .init_resource::<DirtyExitModal>()
        .add_message::<SettingsExitRequest>()
        .add_message::<SettingsExitApproved>()
        .add_message::<DirtyExitChoice>()
        .add_systems(
            Update,
            (
                consume_dirty_modal_navigation.after(NavRouterSet),
                handle_exit_requests.after(crate::navigation::consume_settings_navigation),
                handle_exit_choices,
                finish_pending_apply.after(crate::persistence::apply_settings_messages),
                route_approved_home,
            )
                .chain()
                .in_set(SettingsExitArbitrationSet)
                .run_if(in_state(AppState::Settings)),
        );
}

#[cfg(test)]
mod tests {
    use dtx_config::Config;
    use dtx_input::profiles::{keyboard_registry, midi_registry};
    use game_shell::{NavContext, NavContextStack};

    use crate::draft::SettingsDraft;

    use super::*;

    fn clean_draft() -> SettingsDraft {
        SettingsDraft::from_entries(Config::default(), keyboard_registry(), midi_registry())
    }

    #[test]
    fn clean_request_approves_immediately_without_modal() {
        let draft = clean_draft();
        let mut pending = PendingSettingsExit::default();
        let mut modal = DirtyExitModal::default();
        let mut stack = NavContextStack::default();

        assert_eq!(
            request_exit(
                SettingsExitTarget::Home,
                &draft,
                &mut pending,
                &mut modal,
                &mut stack,
            ),
            Some(SettingsExitApproved(SettingsExitTarget::Home))
        );
        assert_eq!(pending.0, None);
        assert!(!modal.open);
        assert_ne!(stack.top(), Some(NavContext::ModalDialog));
    }

    #[test]
    fn dirty_request_preserves_target_and_pushes_modal() {
        let mut draft = clean_draft();
        draft.config.draft.audio.master_volume = 0.25;
        let mut pending = PendingSettingsExit::default();
        let mut modal = DirtyExitModal::default();
        let mut stack = NavContextStack::default();

        assert_eq!(
            request_exit(
                SettingsExitTarget::FullLayoutEditor,
                &draft,
                &mut pending,
                &mut modal,
                &mut stack,
            ),
            None
        );
        assert_eq!(pending.0, Some(SettingsExitTarget::FullLayoutEditor));
        assert!(modal.open);
        assert_eq!(stack.top(), Some(NavContext::ModalDialog));
    }

    #[test]
    fn keep_editing_clears_pending_and_closes_modal() {
        let mut draft = clean_draft();
        draft.config.draft.audio.master_volume = 0.25;
        let mut pending = PendingSettingsExit(Some(SettingsExitTarget::Home));
        let mut modal = DirtyExitModal {
            open: true,
            ..Default::default()
        };
        let mut stack = NavContextStack::default();
        stack.push(NavContext::ModalDialog);

        let outcome = choose_exit(
            DirtyExitChoice::KeepEditing,
            &mut draft,
            &mut pending,
            &mut modal,
            &mut stack,
        );
        assert_eq!(outcome, ExitChoiceOutcome::KeptEditing);
        assert_eq!(pending.0, None);
        assert!(!modal.open);
        assert_ne!(stack.top(), Some(NavContext::ModalDialog));
        assert_eq!(draft.dirty_count(), 1);
    }

    #[test]
    fn discard_restores_all_domains_and_approves_exact_target_with_entry_previews() {
        let mut draft = clean_draft();
        draft.config.draft.audio.master_volume = 0.25;
        draft.keyboard_registry.draft.active = "missing".into();
        draft.midi_registry.draft.active = "missing".into();
        let mut pending = PendingSettingsExit(Some(SettingsExitTarget::FullLayoutEditor));
        let mut modal = DirtyExitModal {
            open: true,
            ..Default::default()
        };
        let mut stack = NavContextStack::default();
        stack.push(NavContext::ModalDialog);

        let outcome = choose_exit(
            DirtyExitChoice::DiscardChanges,
            &mut draft,
            &mut pending,
            &mut modal,
            &mut stack,
        );
        let ExitChoiceOutcome::Discarded { approved, previews } = outcome else {
            panic!("discard must approve");
        };
        assert_eq!(
            approved,
            SettingsExitApproved(SettingsExitTarget::FullLayoutEditor)
        );
        assert_eq!(previews, crate::rows::restore_entry_previews(&draft));
        assert_eq!(draft.dirty_count(), 0);
        assert_eq!(pending.0, None);
        assert!(!modal.open);
    }

    #[test]
    fn apply_waits_and_partial_apply_never_approves_pending_exit() {
        let mut draft = clean_draft();
        draft.config.draft.audio.master_volume = 0.25;
        let mut pending = PendingSettingsExit(Some(SettingsExitTarget::Home));
        let mut modal = DirtyExitModal {
            open: true,
            ..Default::default()
        };
        let mut stack = NavContextStack::default();
        stack.push(NavContext::ModalDialog);

        assert_eq!(
            choose_exit(
                DirtyExitChoice::ApplyChanges,
                &mut draft,
                &mut pending,
                &mut modal,
                &mut stack,
            ),
            ExitChoiceOutcome::ApplyRequested
        );
        assert!(modal.apply_waiting);

        assert_eq!(finish_apply_exit(false, &mut pending, &mut modal), None);
        assert_eq!(pending.0, Some(SettingsExitTarget::Home));
        assert!(modal.open);
        assert!(!modal.apply_waiting);
    }

    #[test]
    fn choices_injected_while_apply_is_waiting_are_ignored() {
        let mut draft = clean_draft();
        draft.config.draft.audio.master_volume = 0.25;
        let mut pending = PendingSettingsExit(Some(SettingsExitTarget::Home));
        let mut modal = DirtyExitModal {
            open: true,
            apply_waiting: true,
            selected: 2,
        };
        let mut stack = NavContextStack::default();
        stack.push(NavContext::ModalDialog);

        assert_eq!(
            choose_exit(
                DirtyExitChoice::DiscardChanges,
                &mut draft,
                &mut pending,
                &mut modal,
                &mut stack,
            ),
            ExitChoiceOutcome::None
        );
        assert_eq!(draft.dirty_count(), 1);
        assert_eq!(pending.0, Some(SettingsExitTarget::Home));
        assert!(modal.open && modal.apply_waiting);
    }

    #[test]
    fn complete_apply_approves_preserved_full_editor_target() {
        let mut pending = PendingSettingsExit(Some(SettingsExitTarget::FullLayoutEditor));
        let mut modal = DirtyExitModal {
            open: true,
            apply_waiting: true,
            ..Default::default()
        };

        assert_eq!(
            finish_apply_exit(true, &mut pending, &mut modal),
            Some(SettingsExitApproved(SettingsExitTarget::FullLayoutEditor))
        );
        assert_eq!(pending.0, None);
        assert!(!modal.open);
        assert!(!modal.apply_waiting);
    }

    #[test]
    fn modal_navigation_selects_choices_without_touching_settings_behind_it() {
        let mut modal = DirtyExitModal {
            open: true,
            ..Default::default()
        };
        assert_eq!(
            reduce_dirty_exit_navigation(&mut modal, dtx_input::SystemVerb::NavigateDown),
            None
        );
        assert_eq!(modal.selected, 1);
        assert_eq!(
            reduce_dirty_exit_navigation(&mut modal, dtx_input::SystemVerb::Confirm),
            Some(DirtyExitChoice::DiscardChanges)
        );
        assert_eq!(
            reduce_dirty_exit_navigation(&mut modal, dtx_input::SystemVerb::Back),
            Some(DirtyExitChoice::KeepEditing)
        );
    }

    #[test]
    fn dirty_back_opens_modal_and_the_same_action_does_not_immediately_close_it() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<NavContextStack>()
            .add_message::<game_shell::NavAction>()
            .add_message::<game_shell::TransitionRequest>()
            .add_plugins(crate::GameSettingsPlugin);
        app.update();
        app.world_mut()
            .resource_mut::<SettingsDraft>()
            .config
            .draft
            .audio
            .master_volume = 0.25;
        let back = game_shell::NavAction {
            verb: dtx_input::SystemVerb::Back,
            source: game_shell::InputSource::Keyboard,
            coarse: false,
            repeated: false,
        };

        app.world_mut().write_message(back);
        app.update();

        assert_eq!(
            app.world().resource::<PendingSettingsExit>().0,
            Some(SettingsExitTarget::Home)
        );
        assert!(app.world().resource::<DirtyExitModal>().open);
        assert_eq!(
            app.world().resource::<NavContextStack>().top(),
            Some(NavContext::ModalDialog)
        );

        app.update();
        assert_eq!(
            app.world().resource::<PendingSettingsExit>().0,
            Some(SettingsExitTarget::Home)
        );
        assert!(app.world().resource::<DirtyExitModal>().open);

        app.world_mut().write_message(back);
        app.update();

        assert_eq!(app.world().resource::<PendingSettingsExit>().0, None);
        assert!(!app.world().resource::<DirtyExitModal>().open);
        assert_eq!(app.world().resource::<SettingsDraft>().dirty_count(), 1);
        assert!(app
            .world()
            .resource::<Messages<game_shell::TransitionRequest>>()
            .iter_current_update_messages()
            .next()
            .is_none());
    }

    #[test]
    fn action_arriving_while_apply_waits_is_drained_and_does_not_replay_after_failure() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<NavContextStack>()
            .add_message::<game_shell::NavAction>()
            .add_message::<game_shell::TransitionRequest>()
            .add_plugins(crate::GameSettingsPlugin);
        app.update();
        app.world_mut()
            .resource_mut::<SettingsDraft>()
            .config
            .draft
            .audio
            .master_volume = 0.25;
        {
            let mut stack = app.world_mut().resource_mut::<NavContextStack>();
            stack.push(NavContext::ModalDialog);
        }
        *app.world_mut().resource_mut::<PendingSettingsExit>() =
            PendingSettingsExit(Some(SettingsExitTarget::Home));
        *app.world_mut().resource_mut::<DirtyExitModal>() = DirtyExitModal {
            open: true,
            apply_waiting: true,
            selected: 2,
        };
        app.world_mut().write_message(game_shell::NavAction {
            verb: dtx_input::SystemVerb::Back,
            source: game_shell::InputSource::Keyboard,
            coarse: false,
            repeated: false,
        });

        app.update();
        app.world_mut()
            .resource_mut::<SettingsSaveStatus>()
            .last_apply_complete = false;
        app.update();
        app.update();

        assert_eq!(
            app.world().resource::<PendingSettingsExit>().0,
            Some(SettingsExitTarget::Home)
        );
        assert!(app.world().resource::<DirtyExitModal>().open);
        assert!(!app.world().resource::<DirtyExitModal>().apply_waiting);
        assert_eq!(app.world().resource::<SettingsDraft>().dirty_count(), 1);
    }

    #[test]
    fn exiting_clears_raw_and_every_settings_overlay_context() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<NavContextStack>()
            .add_message::<game_shell::NavAction>()
            .add_message::<game_shell::TransitionRequest>()
            .insert_resource(dtx_input::RawInputOwned(true))
            .add_plugins(crate::GameSettingsPlugin);
        app.update();
        {
            let mut stack = app.world_mut().resource_mut::<NavContextStack>();
            stack.push(NavContext::BindingCapture);
            stack.push(NavContext::ModalDialog);
        }
        app.world_mut().resource_mut::<dtx_input::RawInputOwned>().0 = true;

        app.world_mut()
            .resource_mut::<NextState<game_shell::AppState>>()
            .set(game_shell::AppState::Title);
        app.update();

        assert!(!app.world().resource::<dtx_input::RawInputOwned>().0);
        let stack = app.world().resource::<NavContextStack>();
        assert_ne!(stack.top(), Some(NavContext::ModalDialog));
        assert_ne!(stack.top(), Some(NavContext::BindingCapture));
    }
}
