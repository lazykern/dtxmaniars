//! Editor-session runtime: force-open on Performance enter, seamless
//! chart-end loop (seek back to 0 instead of Results), exit-to-title.

use bevy::prelude::*;
use game_shell::{
    request_transition, AppState, EditorReturnTo, EditorSession, PauseState, TransitionRequest,
};

use crate::orchestrator::DrumsStageCompletion;
use crate::resources::GameplayClock;
use crate::seek::SeekToChartTime;

pub fn plugin(app: &mut App) {
    app.add_systems(OnEnter(AppState::Performance), force_open_for_session)
        .add_systems(
            FixedUpdate,
            session_loop_watcher
                .before(crate::seek::apply_seek_system)
                .run_if(in_state(AppState::Performance))
                .run_if(in_state(PauseState::Running))
                .run_if(session_active),
        );
}

pub fn session_active(session: Res<EditorSession>) -> bool {
    session.0
}

/// Observable state produced by a normal editor-session close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CloseResult {
    pub autoplay: bool,
    pub session: bool,
    pub transition: Option<AppState>,
    pub return_to: EditorReturnTo,
}

/// Pure close reducer used to verify restoration and one-shot destination
/// consumption independently of Bevy scheduling.
pub fn close_session_model(previous: bool, mut return_to: EditorReturnTo) -> CloseResult {
    let transition = Some(return_to.take_target());
    CloseResult {
        autoplay: previous,
        session: false,
        transition,
        return_to,
    }
}

/// Complete a user-approved editor close. The session flag is the once-only
/// guard: only an active chart-backed session may consume its destination and
/// publish a transition request.
pub fn finish_editor_session(
    open: &mut super::EditorOpen,
    autoplay: &mut crate::autoplay::AutoplayEnabled,
    previous: super::PrevAutoplay,
    session: &mut EditorSession,
    return_to: &mut EditorReturnTo,
    completion: &mut DrumsStageCompletion,
    requests: &mut MessageWriter<TransitionRequest>,
) {
    open.0 = false;
    autoplay.0 = previous.0;
    if session.0 {
        // AppState remains Performance throughout the fade. Latch the
        // existing terminal-request guard before clearing the editor session
        // so chart-end/failure detectors cannot supersede this destination.
        completion.end_requested = true;
        session.0 = false;
        request_transition(requests, return_to.take_target());
    }
}

/// Apply the dirty guard's resolved outcome to the shared runtime state.
/// Only an approved close reaches the finalizer; cancellation and failed
/// saves leave the editor session and its one-shot destination untouched.
pub fn apply_close_outcome(
    outcome: super::profile_state::CloseOutcome,
    intent: super::profile_state::CloseIntent,
    pending: &mut super::profile_state::PendingCloseState,
    open: &mut super::EditorOpen,
    autoplay: &mut crate::autoplay::AutoplayEnabled,
    previous: super::PrevAutoplay,
    session: &mut EditorSession,
    return_to: &mut EditorReturnTo,
    completion: &mut DrumsStageCompletion,
    requests: &mut MessageWriter<TransitionRequest>,
) {
    match outcome {
        super::profile_state::CloseOutcome::Cancelled => {
            *pending = super::profile_state::PendingCloseState::None;
        }
        super::profile_state::CloseOutcome::Close(_) => {
            *pending = super::profile_state::PendingCloseState::None;
            finish_editor_session(
                open, autoplay, previous, session, return_to, completion, requests,
            );
        }
        super::profile_state::CloseOutcome::StayOpen { failed } => {
            *pending = super::profile_state::PendingCloseState::Pending(
                super::profile_state::PendingClose {
                    intent,
                    dirty: failed,
                },
            );
        }
    }
}

/// Restore session-owned state when Performance exits for an external reason.
/// The transition is already underway, so this cleanup deliberately emits no
/// second request.
pub fn cleanup_forced_exit(
    open: &mut super::EditorOpen,
    autoplay: &mut crate::autoplay::AutoplayEnabled,
    previous: super::PrevAutoplay,
    session: &mut EditorSession,
    return_to: &mut EditorReturnTo,
) {
    let active = open.0 || session.0;
    open.0 = false;
    if active {
        autoplay.0 = previous.0;
    }
    session.0 = false;
    *return_to = EditorReturnTo::Legacy;
}

/// Entering Performance in a session: editor opens immediately, autoplay on.
fn force_open_for_session(
    session: Res<EditorSession>,
    mut open: ResMut<super::EditorOpen>,
    mut prev: ResMut<super::PrevAutoplay>,
    mut autoplay: ResMut<crate::autoplay::AutoplayEnabled>,
) {
    if !session.0 {
        return;
    }
    prev.0 = autoplay.0;
    autoplay.0 = true;
    open.0 = true;
}

/// Past chart end → seek to 0 (same mechanism as the practice A/B loop);
/// the orchestrator's StageClear transition is gated off during a session.
fn session_loop_watcher(
    clock: Res<GameplayClock>,
    completion: Res<DrumsStageCompletion>,
    mut seeks: MessageWriter<SeekToChartTime>,
) {
    if !clock.is_ready() || completion.chart_end_ms <= 0 {
        return;
    }
    if clock.current_ms >= completion.chart_end_ms {
        seeks.write(SeekToChartTime {
            target_ms: 0,
            snap: None,
            attempt_start_ms: Some(0),
        });
    }
}
