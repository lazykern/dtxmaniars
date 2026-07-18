//! Pure Settings focus reducer and semantic navigation effects.

use bevy::prelude::*;
use game_shell::{
    AppState, NavAction, NavContext, NavContextStack, NavRouterSet, NavStackRefineSet, SystemVerb,
};

use crate::{
    model::{
        resolve_target, RowAvailability, RowId, SettingsDeepLink, SettingsPage, SettingsRow,
        SettingsRowKind, SettingsTarget,
    },
    rows::{
        dispatch_row_command_with_snapshot, preview_for_draft, PreviewChanged, RowCommand,
        RowOutcome, SettingsEditSnapshot,
    },
    state::SettingsState,
};

pub fn focus_settings_target(
    state: &mut SettingsState,
    deep_link: &mut SettingsDeepLink,
    target: SettingsTarget,
    rows: &[SettingsRow],
) {
    let resolved = resolve_target(target, rows);
    state.page = target.page;
    state.focus = resolved
        .and_then(|row| rows.iter().position(|candidate| candidate.id == row))
        .map_or(SettingsFocus::Tabs, |index| SettingsFocus::Rows { index });
    deep_link.0 = Some(SettingsTarget {
        page: target.page,
        row: resolved,
    });
}

pub use crate::state::SettingsFocus;

/// One command emitted by Settings navigation for a domain owner to handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsNavEffect {
    None,
    ExitHome,
    Invoke(RowId),
    Adjust {
        row: RowId,
        delta: i32,
        coarse: bool,
    },
    AcceptEdit(RowId),
    CancelEdit(RowId),
}

/// Apply one semantic navigation action to the Settings presentation state.
pub fn reduce_navigation(
    state: &mut SettingsState,
    rows: &[SettingsRow],
    action: NavAction,
) -> SettingsNavEffect {
    normalize_focus(state, rows);
    match state.focus {
        SettingsFocus::Tabs => reduce_tabs(state, rows, action.verb),
        SettingsFocus::Rows { index } => reduce_rows(state, rows, index, action.verb),
        SettingsFocus::Edit { index } => reduce_edit(state, rows, index, action),
    }
}

fn reduce_tabs(
    state: &mut SettingsState,
    rows: &[SettingsRow],
    verb: SystemVerb,
) -> SettingsNavEffect {
    match verb {
        SystemVerb::NavigateLeft | SystemVerb::PreviousTab => shift_page(state, -1),
        SystemVerb::NavigateRight | SystemVerb::NextTab => shift_page(state, 1),
        SystemVerb::NavigateDown | SystemVerb::Confirm => {
            if let Some(index) = first_enabled(rows) {
                state.focus = SettingsFocus::Rows { index };
            }
        }
        SystemVerb::Back => return SettingsNavEffect::ExitHome,
        _ => {}
    }
    SettingsNavEffect::None
}

fn reduce_rows(
    state: &mut SettingsState,
    rows: &[SettingsRow],
    index: usize,
    verb: SystemVerb,
) -> SettingsNavEffect {
    match verb {
        SystemVerb::NavigateUp => {
            state.focus = previous_enabled(rows, index)
                .map_or(SettingsFocus::Tabs, |index| SettingsFocus::Rows { index });
        }
        SystemVerb::NavigateDown => {
            if let Some(index) = next_enabled(rows, index) {
                state.focus = SettingsFocus::Rows { index };
            }
        }
        SystemVerb::Confirm => {
            let Some(row) = rows.get(index) else {
                return SettingsNavEffect::None;
            };
            match row.kind {
                SettingsRowKind::Toggle
                | SettingsRowKind::Choice
                | SettingsRowKind::Stepper
                | SettingsRowKind::Slider => {
                    state.focus = SettingsFocus::Edit { index };
                }
                SettingsRowKind::Action
                | SettingsRowKind::Link
                | SettingsRowKind::BindingCapture => {
                    return SettingsNavEffect::Invoke(row.id);
                }
                SettingsRowKind::ReadOnlyStatus => {}
            }
        }
        SystemVerb::Back => state.focus = SettingsFocus::Tabs,
        _ => {}
    }
    SettingsNavEffect::None
}

fn reduce_edit(
    state: &mut SettingsState,
    rows: &[SettingsRow],
    index: usize,
    action: NavAction,
) -> SettingsNavEffect {
    let Some(row) = rows.get(index) else {
        return SettingsNavEffect::None;
    };
    match action.verb {
        SystemVerb::NavigateLeft | SystemVerb::Decrease => SettingsNavEffect::Adjust {
            row: row.id,
            delta: -1,
            coarse: action.coarse,
        },
        SystemVerb::NavigateRight | SystemVerb::Increase => SettingsNavEffect::Adjust {
            row: row.id,
            delta: 1,
            coarse: action.coarse,
        },
        SystemVerb::Confirm => {
            state.focus = SettingsFocus::Rows { index };
            SettingsNavEffect::AcceptEdit(row.id)
        }
        SystemVerb::Back => {
            state.focus = SettingsFocus::Rows { index };
            SettingsNavEffect::CancelEdit(row.id)
        }
        _ => SettingsNavEffect::None,
    }
}

fn normalize_focus(state: &mut SettingsState, rows: &[SettingsRow]) {
    let (index, editing) = match state.focus {
        SettingsFocus::Tabs => return,
        SettingsFocus::Rows { index } => (index, false),
        SettingsFocus::Edit { index } => (index, true),
    };
    let Some(index) = closest_enabled(rows, index) else {
        state.focus = SettingsFocus::Tabs;
        return;
    };
    state.focus = if editing {
        SettingsFocus::Edit { index }
    } else {
        SettingsFocus::Rows { index }
    };
}

fn enabled(row: &SettingsRow) -> bool {
    row.availability == RowAvailability::Enabled
}

fn first_enabled(rows: &[SettingsRow]) -> Option<usize> {
    rows.iter().position(enabled)
}

fn closest_enabled(rows: &[SettingsRow], index: usize) -> Option<usize> {
    if rows.get(index).is_some_and(enabled) {
        return Some(index);
    }
    rows.iter()
        .enumerate()
        .find(|(candidate, row)| *candidate >= index && enabled(row))
        .map(|(candidate, _)| candidate)
        .or_else(|| rows.iter().rposition(enabled))
}

fn previous_enabled(rows: &[SettingsRow], index: usize) -> Option<usize> {
    rows.get(..index)?.iter().rposition(enabled)
}

fn next_enabled(rows: &[SettingsRow], index: usize) -> Option<usize> {
    rows.iter()
        .enumerate()
        .skip(index.saturating_add(1))
        .find(|(_, row)| enabled(row))
        .map(|(index, _)| index)
}

fn shift_page(state: &mut SettingsState, delta: isize) {
    let Some(current) = SettingsPage::ALL
        .iter()
        .position(|page| *page == state.page)
    else {
        return;
    };
    let len = SettingsPage::ALL.len() as isize;
    let next = (current as isize + delta).rem_euclid(len) as usize;
    state.page = SettingsPage::ALL[next];
    state.focus = SettingsFocus::Tabs;
}

/// Replace every Settings-owned stack entry with the one matching focus.
pub fn publish_settings_context(state: Res<SettingsState>, mut stack: ResMut<NavContextStack>) {
    if !matches!(
        stack.top(),
        None | Some(NavContext::SettingsTabs | NavContext::SettingsRows | NavContext::SettingsEdit)
    ) {
        return;
    }
    pop_settings_contexts(&mut stack);
    stack.push(match state.focus {
        SettingsFocus::Tabs => NavContext::SettingsTabs,
        SettingsFocus::Rows { .. } => NavContext::SettingsRows,
        SettingsFocus::Edit { .. } => NavContext::SettingsEdit,
    });
}

/// Remove Settings ownership when leaving the screen.
pub fn clear_settings_contexts(mut stack: ResMut<NavContextStack>) {
    pop_settings_contexts(&mut stack);
}

fn pop_settings_contexts(stack: &mut NavContextStack) {
    stack.pop(NavContext::SettingsTabs);
    stack.pop(NavContext::SettingsRows);
    stack.pop(NavContext::SettingsEdit);
}

/// Consume routed semantic actions for the active Settings focus layer.
#[allow(clippy::too_many_arguments)]
pub fn consume_settings_navigation(
    mut actions: MessageReader<NavAction>,
    stack: Res<NavContextStack>,
    mut state: ResMut<SettingsState>,
    readiness: Option<Res<dtx_input::InputReadiness>>,
    mut draft: Option<ResMut<crate::draft::SettingsDraft>>,
    access: Option<Res<crate::session::SettingsAccess>>,
    runtime: crate::pages::PageRuntimeSignals,
    mut snapshot: ResMut<SettingsEditSnapshot>,
    mut previews: MessageWriter<PreviewChanged>,
    mut exits: MessageWriter<crate::exit::SettingsExitRequest>,
    mut deep_link: ResMut<crate::model::SettingsDeepLink>,
    mut captures: MessageWriter<crate::capture::BeginBindingCapture>,
    mut profile_actions: MessageWriter<crate::pages::controls::ActivateProfileRow>,
    mut kit_actions: MessageWriter<crate::kit::ActivateKitRow>,
    mut library_actions: MessageWriter<crate::pages::library::ActivateLibraryRow>,
) {
    let fallback = dtx_input::InputReadiness::default();
    let readiness = readiness.as_deref().unwrap_or(&fallback);
    let settings_owns_input = matches!(
        stack.top(),
        Some(NavContext::SettingsTabs | NavContext::SettingsRows | NavContext::SettingsEdit)
    );
    for action in actions.read() {
        // Messages are broadcast. Drain actions owned by an overlay so they
        // cannot mutate Settings behind it or replay after the overlay closes.
        if !settings_owns_input {
            continue;
        }
        let rows = crate::pages::runtime_rows(
            state.page,
            readiness,
            draft.as_deref(),
            access.as_deref(),
            runtime.view(),
        );
        let effect = reduce_navigation(&mut state, &rows, *action);
        if effect == SettingsNavEffect::ExitHome {
            exits.write(crate::exit::SettingsExitRequest(
                crate::exit::SettingsExitTarget::Home,
            ));
            continue;
        }
        if let SettingsNavEffect::Invoke(row_id) = effect {
            if let Some(row) = rows.iter().find(|row| row.id == row_id) {
                if let crate::model::SettingsRowSource::Navigation(target) = row.source {
                    let target_rows = crate::pages::runtime_rows(
                        target.page,
                        readiness,
                        draft.as_deref(),
                        access.as_deref(),
                        runtime.view(),
                    );
                    focus_settings_target(&mut state, &mut deep_link, target, &target_rows);
                    continue;
                }
                if row.id.0.starts_with("kit.throne.") {
                    kit_actions.write(crate::kit::ActivateKitRow(row_id));
                    continue;
                }
                if row.id == crate::editor::FULL_LAYOUT_ROW_ID {
                    exits.write(crate::exit::SettingsExitRequest(
                        crate::exit::SettingsExitTarget::FullLayoutEditor,
                    ));
                    continue;
                }
                if let Some(target) = crate::rows::binding_target(row) {
                    captures.write(crate::capture::BeginBindingCapture {
                        target,
                        row: row_id,
                    });
                    continue;
                }
                if matches!(row.source, crate::model::SettingsRowSource::Action(action) if action.starts_with("controls.profile."))
                {
                    profile_actions.write(crate::pages::controls::ActivateProfileRow(row_id));
                    continue;
                }
                if matches!(row.source, crate::model::SettingsRowSource::Action(action) if action.starts_with("kit."))
                {
                    kit_actions.write(crate::kit::ActivateKitRow(row_id));
                    continue;
                }
                if let Some(action) = crate::pages::library::activation(row) {
                    library_actions.write(action);
                    continue;
                }
            }
        }
        let Some(draft) = draft.as_deref_mut() else {
            continue;
        };
        if let Some(preview) = dispatch_settings_effect(
            &mut state,
            &rows,
            effect,
            draft,
            &mut snapshot,
            &mut deep_link,
        ) {
            previews.write(preview);
        }
    }
}

/// Apply one reducer effect through the shared row dispatcher. Keyboard/MIDI
/// and pointer paths use this boundary so edit snapshots cannot diverge.
pub fn dispatch_settings_effect(
    state: &mut SettingsState,
    rows: &[SettingsRow],
    effect: SettingsNavEffect,
    draft: &mut crate::draft::SettingsDraft,
    snapshot: &mut SettingsEditSnapshot,
    deep_link: &mut crate::model::SettingsDeepLink,
) -> Option<PreviewChanged> {
    let (row_id, command) = match effect {
        SettingsNavEffect::Invoke(row) => (row, RowCommand::Activate),
        SettingsNavEffect::Adjust { row, delta, coarse } => {
            snapshot.begin(row, draft);
            (row, RowCommand::Adjust { delta, coarse })
        }
        SettingsNavEffect::AcceptEdit(row) => (row, RowCommand::AcceptEdit),
        SettingsNavEffect::CancelEdit(row) => (row, RowCommand::CancelEdit),
        SettingsNavEffect::None | SettingsNavEffect::ExitHome => return None,
    };
    let row = rows.iter().find(|row| row.id == row_id)?;
    let outcome = dispatch_row_command_with_snapshot(row, command, draft, snapshot).ok()?;
    match outcome {
        RowOutcome::Preview(effect) => Some(preview_for_draft(effect, draft)),
        RowOutcome::Navigate(target) => {
            focus_settings_target(state, deep_link, target, rows);
            None
        }
        RowOutcome::None | RowOutcome::Invoke(_) | RowOutcome::BeginCapture(_) => None,
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        publish_settings_context
            .in_set(NavStackRefineSet)
            .run_if(in_state(AppState::Settings)),
    )
    .add_systems(
        Update,
        consume_settings_navigation
            .after(NavRouterSet)
            .run_if(in_state(AppState::Settings)),
    );
}

#[cfg(test)]
mod tests {
    use bevy::prelude::*;
    use game_shell::{InputSource, NavAction, SystemVerb};

    use super::*;
    use crate::{
        model::{RowAvailability, RowId, SettingsPage, SettingsRow, SettingsRowKind},
        state::{SettingsFocus, SettingsState},
    };

    fn action(verb: SystemVerb) -> NavAction {
        NavAction {
            verb,
            source: InputSource::Keyboard,
            coarse: false,
            repeated: false,
        }
    }

    fn coarse(verb: SystemVerb) -> NavAction {
        NavAction {
            coarse: true,
            ..action(verb)
        }
    }

    fn row(id: &'static str, kind: SettingsRowKind) -> SettingsRow {
        let mut row = SettingsRow::action(RowId(id), id);
        row.kind = kind;
        row
    }

    fn disabled(id: &'static str) -> SettingsRow {
        let mut row = row(id, SettingsRowKind::Action);
        row.availability = RowAvailability::Disabled {
            reason: "Unavailable".into(),
        };
        row
    }

    #[test]
    fn tabs_change_pages_with_wrap_and_tab_verbs() {
        let cases = [
            (
                SettingsPage::Setup,
                SystemVerb::NavigateRight,
                SettingsPage::Controls,
            ),
            (
                SettingsPage::Setup,
                SystemVerb::NavigateLeft,
                SettingsPage::Accessibility,
            ),
            (
                SettingsPage::Setup,
                SystemVerb::NextTab,
                SettingsPage::Controls,
            ),
            (
                SettingsPage::Setup,
                SystemVerb::PreviousTab,
                SettingsPage::Accessibility,
            ),
        ];
        for (page, verb, expected) in cases {
            let mut state = SettingsState {
                page,
                focus: SettingsFocus::Tabs,
            };
            assert_eq!(
                reduce_navigation(&mut state, &[], action(verb)),
                SettingsNavEffect::None
            );
            assert_eq!(state.page, expected);
            assert_eq!(state.focus, SettingsFocus::Tabs);
        }
    }

    #[test]
    fn tabs_enter_only_the_first_enabled_row_and_back_exits_home() {
        for verb in [SystemVerb::NavigateDown, SystemVerb::Confirm] {
            let mut state = SettingsState::default();
            let rows = [
                disabled("disabled"),
                row("enabled", SettingsRowKind::Action),
            ];
            assert_eq!(
                reduce_navigation(&mut state, &rows, action(verb)),
                SettingsNavEffect::None
            );
            assert_eq!(state.focus, SettingsFocus::Rows { index: 1 });
        }

        let mut state = SettingsState::default();
        assert_eq!(
            reduce_navigation(&mut state, &[], action(SystemVerb::Back)),
            SettingsNavEffect::ExitHome
        );
    }

    #[test]
    fn empty_or_fully_disabled_pages_remain_on_tabs() {
        for rows in [&[][..], &[disabled("disabled")][..]] {
            let mut state = SettingsState::default();
            assert_eq!(
                reduce_navigation(&mut state, rows, action(SystemVerb::Confirm)),
                SettingsNavEffect::None
            );
            assert_eq!(state.focus, SettingsFocus::Tabs);
        }
    }

    #[test]
    fn row_navigation_skips_disabled_rows_and_up_from_first_returns_to_tabs() {
        let rows = [
            row("first", SettingsRowKind::Action),
            disabled("disabled"),
            row("last", SettingsRowKind::Action),
        ];
        let mut state = SettingsState {
            page: SettingsPage::Controls,
            focus: SettingsFocus::Rows { index: 0 },
        };
        assert_eq!(
            reduce_navigation(&mut state, &rows, action(SystemVerb::NavigateUp)),
            SettingsNavEffect::None
        );
        assert_eq!(state.focus, SettingsFocus::Tabs);

        state.focus = SettingsFocus::Rows { index: 0 };
        reduce_navigation(&mut state, &rows, action(SystemVerb::NavigateDown));
        assert_eq!(state.focus, SettingsFocus::Rows { index: 2 });
        reduce_navigation(&mut state, &rows, action(SystemVerb::NavigateDown));
        assert_eq!(state.focus, SettingsFocus::Rows { index: 2 });
        reduce_navigation(&mut state, &rows, action(SystemVerb::NavigateUp));
        assert_eq!(state.focus, SettingsFocus::Rows { index: 0 });
    }

    #[test]
    fn stale_and_disabled_row_indices_clamp_to_enabled_rows() {
        let rows = [
            disabled("disabled"),
            row("enabled", SettingsRowKind::Action),
        ];
        for index in [0, usize::MAX] {
            let mut state = SettingsState {
                page: SettingsPage::Controls,
                focus: SettingsFocus::Rows { index },
            };
            let effect = reduce_navigation(&mut state, &rows, action(SystemVerb::Confirm));
            assert_eq!(state.focus, SettingsFocus::Rows { index: 1 });
            assert_eq!(effect, SettingsNavEffect::Invoke(RowId("enabled")));
        }
    }

    #[test]
    fn confirm_edits_values_invokes_commands_and_ignores_read_only_rows() {
        for kind in [
            SettingsRowKind::Toggle,
            SettingsRowKind::Choice,
            SettingsRowKind::Stepper,
            SettingsRowKind::Slider,
        ] {
            let rows = [row("value", kind)];
            let mut state = SettingsState {
                page: SettingsPage::Audio,
                focus: SettingsFocus::Rows { index: 0 },
            };
            assert_eq!(
                reduce_navigation(&mut state, &rows, action(SystemVerb::Confirm)),
                SettingsNavEffect::None
            );
            assert_eq!(state.focus, SettingsFocus::Edit { index: 0 });
        }
        for kind in [
            SettingsRowKind::Action,
            SettingsRowKind::Link,
            SettingsRowKind::BindingCapture,
        ] {
            let rows = [row("command", kind)];
            let mut state = SettingsState {
                page: SettingsPage::Controls,
                focus: SettingsFocus::Rows { index: 0 },
            };
            assert_eq!(
                reduce_navigation(&mut state, &rows, action(SystemVerb::Confirm)),
                SettingsNavEffect::Invoke(RowId("command"))
            );
            assert_eq!(state.focus, SettingsFocus::Rows { index: 0 });
        }
        let mut read_only = row("status", SettingsRowKind::ReadOnlyStatus);
        read_only.availability = RowAvailability::Enabled;
        let mut state = SettingsState {
            page: SettingsPage::Setup,
            focus: SettingsFocus::Rows { index: 0 },
        };
        assert_eq!(
            reduce_navigation(&mut state, &[read_only], action(SystemVerb::Confirm)),
            SettingsNavEffect::None
        );
        assert_eq!(state.focus, SettingsFocus::Rows { index: 0 });
    }

    #[test]
    fn rows_back_to_tabs_and_edit_adjusts_accepts_or_cancels() {
        let rows = [row("volume", SettingsRowKind::Slider)];
        let mut rows_state = SettingsState {
            page: SettingsPage::Audio,
            focus: SettingsFocus::Rows { index: 0 },
        };
        assert_eq!(
            reduce_navigation(&mut rows_state, &rows, action(SystemVerb::Back)),
            SettingsNavEffect::None
        );
        assert_eq!(rows_state.focus, SettingsFocus::Tabs);

        for (verb, delta) in [
            (SystemVerb::NavigateLeft, -1),
            (SystemVerb::Decrease, -1),
            (SystemVerb::NavigateRight, 1),
            (SystemVerb::Increase, 1),
        ] {
            let mut state = SettingsState {
                page: SettingsPage::Audio,
                focus: SettingsFocus::Edit { index: 0 },
            };
            assert_eq!(
                reduce_navigation(&mut state, &rows, coarse(verb)),
                SettingsNavEffect::Adjust {
                    row: RowId("volume"),
                    delta,
                    coarse: true
                }
            );
            assert_eq!(state.focus, SettingsFocus::Edit { index: 0 });
        }

        let mut state = SettingsState {
            page: SettingsPage::Audio,
            focus: SettingsFocus::Edit { index: 0 },
        };
        assert_eq!(
            reduce_navigation(&mut state, &rows, action(SystemVerb::Confirm)),
            SettingsNavEffect::AcceptEdit(RowId("volume"))
        );
        assert_eq!(state.focus, SettingsFocus::Rows { index: 0 });
        state.focus = SettingsFocus::Edit { index: 0 };
        assert_eq!(
            reduce_navigation(&mut state, &rows, action(SystemVerb::Back)),
            SettingsNavEffect::CancelEdit(RowId("volume"))
        );
        assert_eq!(state.focus, SettingsFocus::Rows { index: 0 });
    }

    fn navigation_app() -> App {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<game_shell::NavContextStack>()
            .add_message::<game_shell::NavAction>()
            .add_message::<game_shell::TransitionRequest>()
            .add_plugins(crate::GameSettingsPlugin);
        app
    }

    #[test]
    fn keyboard_and_midi_confirm_emit_the_typed_library_activation() {
        for source in [InputSource::Keyboard, InputSource::MidiKit] {
            let mut app = navigation_app();
            app.insert_resource(dtx_library::SongDb {
                scan_root: Some(std::path::PathBuf::from("/missing/library")),
                ..Default::default()
            });
            app.update();
            *app.world_mut().resource_mut::<SettingsState>() = SettingsState {
                page: SettingsPage::Library,
                focus: SettingsFocus::Rows { index: 2 },
            };
            app.update();
            app.world_mut().write_message(NavAction {
                verb: SystemVerb::Confirm,
                source,
                coarse: false,
                repeated: false,
            });

            app.update();

            assert_eq!(
                app.world_mut()
                    .resource_mut::<Messages<crate::pages::library::ActivateLibraryRow>>()
                    .drain()
                    .collect::<Vec<_>>(),
                vec![crate::pages::library::ActivateLibraryRow(RowId(
                    "library.rescan"
                ))]
            );
        }
    }

    #[test]
    fn plugin_establishes_empty_stack_and_replaces_its_own_top() {
        let mut app = navigation_app();
        app.update();
        assert_eq!(
            app.world().resource::<game_shell::NavContextStack>().top(),
            Some(game_shell::NavContext::SettingsTabs)
        );

        for (focus, expected) in [
            (SettingsFocus::Tabs, game_shell::NavContext::SettingsTabs),
            (
                SettingsFocus::Rows { index: 4 },
                game_shell::NavContext::SettingsRows,
            ),
            (
                SettingsFocus::Edit { index: 9 },
                game_shell::NavContext::SettingsEdit,
            ),
        ] {
            app.world_mut().resource_mut::<SettingsState>().focus = focus;
            app.update();
            let stack = app.world().resource::<game_shell::NavContextStack>();
            assert_eq!(stack.top(), Some(expected));
            let mut remainder = stack.clone();
            remainder.pop(expected);
            assert_eq!(remainder.top(), None);
        }
    }

    #[test]
    fn plugin_preserves_unrelated_overlay_ownership_until_it_pops() {
        for overlay in [
            game_shell::NavContext::ModalDialog,
            game_shell::NavContext::BindingCapture,
        ] {
            let mut app = navigation_app();
            app.update();
            app.world_mut().resource_mut::<SettingsState>().focus =
                SettingsFocus::Rows { index: 4 };
            app.world_mut()
                .resource_mut::<game_shell::NavContextStack>()
                .push(overlay);
            let before = app
                .world()
                .resource::<game_shell::NavContextStack>()
                .clone();

            app.update();

            assert_eq!(
                app.world().resource::<game_shell::NavContextStack>(),
                &before
            );
            app.world_mut()
                .resource_mut::<game_shell::NavContextStack>()
                .pop(overlay);
            app.update();
            assert_eq!(
                app.world().resource::<game_shell::NavContextStack>().top(),
                Some(game_shell::NavContext::SettingsRows)
            );
        }
    }

    #[test]
    fn modal_actions_are_drained_without_mutating_settings_or_replaying() {
        let mut app = navigation_app();
        app.update();
        let before = {
            let state = app.world().resource::<SettingsState>();
            (state.page, state.focus)
        };
        app.world_mut()
            .resource_mut::<game_shell::NavContextStack>()
            .push(game_shell::NavContext::ModalDialog);
        app.world_mut()
            .write_message(action(SystemVerb::NavigateRight));
        app.world_mut().write_message(action(SystemVerb::Back));

        app.update();

        {
            let state = app.world().resource::<SettingsState>();
            assert_eq!((state.page, state.focus), before);
        }
        assert!(app
            .world()
            .resource::<Messages<game_shell::TransitionRequest>>()
            .iter_current_update_messages()
            .next()
            .is_none());

        app.world_mut()
            .resource_mut::<game_shell::NavContextStack>()
            .pop(game_shell::NavContext::ModalDialog);
        app.update();

        {
            let state = app.world().resource::<SettingsState>();
            assert_eq!((state.page, state.focus), before);
        }
        assert_eq!(
            app.world().resource::<game_shell::NavContextStack>().top(),
            Some(game_shell::NavContext::SettingsTabs)
        );
        assert!(app
            .world()
            .resource::<Messages<game_shell::TransitionRequest>>()
            .iter_current_update_messages()
            .next()
            .is_none());
    }

    #[test]
    fn tabs_back_requests_home_through_transition_message() {
        let mut app = navigation_app();
        app.update();
        app.world_mut().write_message(action(SystemVerb::Back));
        app.update();

        let requests = app
            .world()
            .resource::<Messages<game_shell::TransitionRequest>>();
        assert_eq!(
            requests
                .iter_current_update_messages()
                .map(|request| request.0)
                .collect::<Vec<_>>(),
            vec![game_shell::AppState::Title]
        );
    }

    #[test]
    fn keyboard_setup_links_focus_live_targets_and_stale_pages_once() {
        let mut app = navigation_app();
        app.update();

        for (setup_row, page, expected_row) in [
            (
                "setup.complete-controls",
                SettingsPage::Controls,
                Some("controls.profile"),
            ),
            (
                "setup.complete-throne",
                SettingsPage::Kit,
                Some("kit.throne.navigate-up"),
            ),
            (
                "setup.calibrate-latency",
                SettingsPage::Gameplay,
                Some("gameplay.input-offset"),
            ),
            (
                "setup.manage-library",
                SettingsPage::Library,
                Some("library.import"),
            ),
        ] {
            if page == SettingsPage::Kit {
                crate::pages::kit::apply_midi_profile_action(
                    &mut app
                        .world_mut()
                        .resource_mut::<crate::draft::SettingsDraft>(),
                    crate::pages::kit::MidiProfileAction::Duplicate,
                )
                .expect("editable Kit target");
            }
            let setup_rows =
                crate::pages::rows(SettingsPage::Setup, &dtx_input::InputReadiness::default());
            let setup_index = setup_rows
                .iter()
                .position(|row| row.id == RowId(setup_row))
                .expect("Setup link");
            {
                let mut state = app.world_mut().resource_mut::<SettingsState>();
                state.page = SettingsPage::Setup;
                state.focus = SettingsFocus::Rows { index: setup_index };
            }
            app.update();
            app.world_mut().write_message(action(SystemVerb::Confirm));
            app.update();

            let state = app.world().resource::<SettingsState>();
            assert_eq!(state.page, page);
            match expected_row {
                Some(expected_row) => {
                    let target_rows =
                        crate::pages::rows(page, &dtx_input::InputReadiness::default());
                    let expected_index = target_rows
                        .iter()
                        .position(|row| row.id == RowId(expected_row))
                        .expect("live target row");
                    assert_eq!(
                        state.focus,
                        SettingsFocus::Rows {
                            index: expected_index
                        }
                    );
                }
                None => assert_eq!(state.focus, SettingsFocus::Tabs),
            }
            let before = state.focus;
            app.update();
            assert_eq!(app.world().resource::<SettingsState>().focus, before);
            assert!(app
                .world()
                .resource::<crate::model::SettingsDeepLink>()
                .0
                .is_some());
        }
    }

    #[test]
    fn exiting_settings_removes_every_settings_context() {
        let mut app = navigation_app();
        app.update();
        {
            let mut stack = app
                .world_mut()
                .resource_mut::<game_shell::NavContextStack>();
            stack.push(game_shell::NavContext::Home);
            stack.push(game_shell::NavContext::SettingsTabs);
            stack.push(game_shell::NavContext::SettingsRows);
            stack.push(game_shell::NavContext::SettingsEdit);
        }
        app.world_mut()
            .resource_mut::<NextState<game_shell::AppState>>()
            .set(game_shell::AppState::Title);
        app.update();

        let stack = app.world().resource::<game_shell::NavContextStack>();
        assert_eq!(stack.top(), Some(game_shell::NavContext::Home));
    }
}
