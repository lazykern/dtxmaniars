//! Publishes which surface owns semantic input onto the shared context stack.
//!
//! The pad→verb mapper, `NavContext`, and `NavGuard` moved to
//! `game_shell::navigation` (menu-nav extraction, 2026-07-15 spec). This
//! module publishes only Performance-owned facts (editor, capture,
//! calibration, pause, practice phase), ordered before the router.

use bevy::prelude::*;
use game_shell::navigation::{NavContextStack, NavRouterSet, NavStackWriteSet};
use game_shell::{AppState, PauseState};

use crate::editor::bindings_capture::CaptureState;
use crate::editor::calibration::CalibrationState;

// Compat adapter (migration): keeps `gameplay_drums::menu_nav::…` paths alive
// for the Practice branch and integration tests.
pub use game_shell::navigation::{InputSource, NavAction, NavContext, NavGuard, SystemVerb};

pub(super) fn plugin(app: &mut App) {
    // NavGuard/NavContextStack are normally registered by game-shell's
    // navigation plugin; init here too (idempotent) so drums-only test apps
    // that poke `menu_nav::NavGuard` keep working without GameShellPlugin.
    app.init_resource::<NavGuard>()
        .init_resource::<NavContextStack>()
        .add_systems(
            Update,
            publish_nav_context
                .in_set(NavStackWriteSet)
                .before(NavRouterSet)
                .run_if(in_state(AppState::Performance)),
        )
        .add_systems(OnExit(AppState::Performance), clear_performance_contexts);
}

const PERFORMANCE_CONTEXTS: [NavContext; 5] = [
    NavContext::BindingCapture,
    NavContext::LayoutEditor,
    NavContext::PauseMenu,
    NavContext::PracticeSetupSettings,
    NavContext::LiveGameplay,
];

fn performance_context(
    pause: PauseState,
    editor_open: bool,
    capture_armed: bool,
    practice_phase: Option<crate::practice::PracticePhase>,
) -> NavContext {
    if capture_armed {
        return NavContext::BindingCapture;
    }
    if editor_open {
        return NavContext::LayoutEditor;
    }
    if pause == PauseState::Paused {
        return NavContext::PauseMenu;
    }
    if matches!(
        practice_phase,
        Some(crate::practice::PracticePhase::Setup | crate::practice::PracticePhase::Editing)
    ) {
        return NavContext::PracticeSetupSettings;
    }
    NavContext::LiveGameplay
}

fn pop_performance_contexts(stack: &mut NavContextStack) {
    for context in PERFORMANCE_CONTEXTS {
        stack.pop(context);
    }
}

fn replace_performance_context(stack: &mut NavContextStack, desired: NavContext) {
    if stack
        .top()
        .is_some_and(|top| !PERFORMANCE_CONTEXTS.contains(&top))
    {
        return;
    }
    pop_performance_contexts(stack);
    stack.push(desired);
}

fn publish_nav_context(
    pause: Res<State<PauseState>>,
    editor_open: Res<crate::editor::EditorOpen>,
    capture: Res<CaptureState>,
    calibration: Res<CalibrationState>,
    practice: Option<Res<crate::practice::PracticeFlow>>,
    mut stack: ResMut<NavContextStack>,
) {
    let next = performance_context(
        *pause.get(),
        editor_open.0,
        !matches!(*capture, CaptureState::Idle) || !matches!(*calibration, CalibrationState::Idle),
        practice.as_deref().map(|flow| flow.phase),
    );
    replace_performance_context(&mut stack, next);
}

fn clear_performance_contexts(mut stack: ResMut<NavContextStack>) {
    pop_performance_contexts(&mut stack);
}

#[cfg(test)]
mod tests {
    use game_shell::navigation::{route, Routed};

    use super::*;

    /// Whether a MIDI menu verb routes to the given owning context (guard
    /// grace already elapsed) — what the pad mapper's suppression used to be.
    fn pads_navigate(ctx: Option<NavContext>) -> bool {
        let now = std::time::Instant::now();
        let mut guard = NavGuard::default();
        if let Some(c) = ctx {
            guard.force_ready(c, now);
        }
        matches!(
            route(
                ctx,
                SystemVerb::NavigateUp,
                dtx_input::VerbSource::Midi,
                false,
                &mut guard,
                now,
            ),
            Routed::Menu(_)
        )
    }

    #[test]
    fn performance_reconciliation_preserves_unrelated_modal_owner() {
        let mut stack = NavContextStack::default();
        stack.push(NavContext::ModalDialog);
        replace_performance_context(&mut stack, NavContext::LiveGameplay);
        assert_eq!(stack.top(), Some(NavContext::ModalDialog));
        stack.pop(NavContext::ModalDialog);
        replace_performance_context(&mut stack, NavContext::LiveGameplay);
        assert_eq!(stack.top(), Some(NavContext::LiveGameplay));
    }

    #[test]
    fn live_play_and_capture_own_the_stack_but_drop_menu_verbs() {
        let live = performance_context(PauseState::Running, false, false, None);
        assert_eq!(live, NavContext::LiveGameplay);
        assert!(!pads_navigate(Some(live)), "pads stay gameplay input");

        let capture = performance_context(PauseState::Paused, true, true, None);
        assert_eq!(capture, NavContext::BindingCapture);
        assert!(!pads_navigate(Some(capture)), "capture suppresses pad nav");
    }

    #[test]
    fn performance_precedence_is_capture_editor_pause_practice_live() {
        assert_eq!(
            performance_context(PauseState::Paused, true, true, None),
            NavContext::BindingCapture
        );
        assert_eq!(
            performance_context(PauseState::Paused, true, false, None),
            NavContext::LayoutEditor
        );
        assert_eq!(
            performance_context(PauseState::Paused, false, false, None),
            NavContext::PauseMenu
        );
        assert_eq!(
            performance_context(
                PauseState::Running,
                false,
                false,
                Some(crate::practice::PracticePhase::Setup),
            ),
            NavContext::PracticeSetupSettings
        );
        assert_eq!(
            performance_context(PauseState::Running, false, false, None),
            NavContext::LiveGameplay
        );
    }

    #[test]
    fn practice_setup_and_editing_own_pad_navigation_but_running_does_not() {
        for phase in [
            crate::practice::PracticePhase::Setup,
            crate::practice::PracticePhase::Editing,
        ] {
            let ctx = performance_context(PauseState::Running, false, false, Some(phase));
            assert_eq!(ctx, NavContext::PracticeSetupSettings, "{phase:?}");
            assert!(pads_navigate(Some(ctx)), "{phase:?}");
        }
        let running = performance_context(
            PauseState::Running,
            false,
            false,
            Some(crate::practice::PracticePhase::Running),
        );
        assert_eq!(running, NavContext::LiveGameplay);
        assert!(!pads_navigate(Some(running)), "pads are gameplay input");
    }

    #[test]
    fn performance_replacement_removes_only_performance_contexts() {
        let mut stack = NavContextStack::default();
        stack.push(NavContext::Home);
        stack.push(NavContext::LiveGameplay);
        replace_performance_context(&mut stack, NavContext::PauseMenu);
        assert_eq!(stack.top(), Some(NavContext::PauseMenu));
        stack.pop(NavContext::PauseMenu);
        assert_eq!(stack.top(), Some(NavContext::Home));
    }
}
