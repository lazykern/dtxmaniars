//! Editor session + snap invariants.

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use dtx_layout::{nearest_anchor, Anchor9, Placement, WidgetKind};
use game_shell::{AppState, EditorReturnTo, EditorSession, TransitionRequest};
use gameplay_drums::{
    autoplay::AutoplayEnabled,
    editor::{
        profile_state::{
            reduce_close_decision, CloseDecision, CloseIntent, CloseOutcome, PendingClose,
            PendingCloseState, ProfileKind, ProfileSession,
        },
        session::{
            apply_close_outcome, cleanup_forced_exit, close_session_model, finish_editor_session,
        },
        EditorOpen, PrevAutoplay,
    },
    orchestrator::DrumsStageCompletion,
};

fn run_finish_editor_session(
    mut open: ResMut<EditorOpen>,
    mut autoplay: ResMut<AutoplayEnabled>,
    previous: Res<PrevAutoplay>,
    mut shell: (
        ResMut<EditorSession>,
        ResMut<EditorReturnTo>,
        ResMut<DrumsStageCompletion>,
    ),
    mut requests: MessageWriter<TransitionRequest>,
) {
    finish_editor_session(
        &mut open,
        &mut autoplay,
        *previous,
        &mut shell.0,
        &mut shell.1,
        &mut shell.2,
        &mut requests,
    );
}

fn run_forced_exit_cleanup(
    mut open: ResMut<EditorOpen>,
    mut autoplay: ResMut<AutoplayEnabled>,
    previous: Res<PrevAutoplay>,
    mut session: ResMut<EditorSession>,
    mut return_to: ResMut<EditorReturnTo>,
) {
    cleanup_forced_exit(
        &mut open,
        &mut autoplay,
        *previous,
        &mut session,
        &mut return_to,
    );
}

fn run_cancelled_close(
    mut pending: ResMut<PendingCloseState>,
    mut open: ResMut<EditorOpen>,
    mut autoplay: ResMut<AutoplayEnabled>,
    previous: Res<PrevAutoplay>,
    mut shell: (
        ResMut<EditorSession>,
        ResMut<EditorReturnTo>,
        ResMut<DrumsStageCompletion>,
    ),
    mut requests: MessageWriter<TransitionRequest>,
) {
    apply_close_outcome(
        CloseOutcome::Cancelled,
        CloseIntent::Customize,
        &mut pending,
        &mut open,
        &mut autoplay,
        *previous,
        &mut shell.0,
        &mut shell.1,
        &mut shell.2,
        &mut requests,
    );
}

fn run_failed_save_close(
    mut pending: ResMut<PendingCloseState>,
    mut open: ResMut<EditorOpen>,
    mut autoplay: ResMut<AutoplayEnabled>,
    previous: Res<PrevAutoplay>,
    mut shell: (
        ResMut<EditorSession>,
        ResMut<EditorReturnTo>,
        ResMut<DrumsStageCompletion>,
    ),
    mut requests: MessageWriter<TransitionRequest>,
) {
    apply_close_outcome(
        CloseOutcome::StayOpen {
            failed: vec![ProfileKind::Midi],
        },
        CloseIntent::Customize,
        &mut pending,
        &mut open,
        &mut autoplay,
        *previous,
        &mut shell.0,
        &mut shell.1,
        &mut shell.2,
        &mut requests,
    );
}

fn run_approved_dirty_close(
    mut pending: ResMut<PendingCloseState>,
    mut open: ResMut<EditorOpen>,
    mut autoplay: ResMut<AutoplayEnabled>,
    previous: Res<PrevAutoplay>,
    mut shell: (
        ResMut<EditorSession>,
        ResMut<EditorReturnTo>,
        ResMut<DrumsStageCompletion>,
    ),
    mut requests: MessageWriter<TransitionRequest>,
) {
    apply_close_outcome(
        CloseOutcome::Close(CloseIntent::Customize),
        CloseIntent::Customize,
        &mut pending,
        &mut open,
        &mut autoplay,
        *previous,
        &mut shell.0,
        &mut shell.1,
        &mut shell.2,
        &mut requests,
    );
}

fn guarded_close_app() -> App {
    let mut app = App::new();
    app.insert_resource(PendingCloseState::Pending(PendingClose {
        intent: CloseIntent::Customize,
        dirty: vec![ProfileKind::Midi],
    }))
    .insert_resource(EditorOpen(true))
    .insert_resource(AutoplayEnabled(true))
    .insert_resource(PrevAutoplay(false))
    .insert_resource(EditorSession(true))
    .insert_resource(EditorReturnTo::Settings)
    .init_resource::<DrumsStageCompletion>()
    .add_message::<TransitionRequest>();
    app
}

#[test]
fn settings_close_restores_false_autoplay_and_consumes_target() {
    let result = close_session_model(false, EditorReturnTo::Settings);
    assert!(!result.autoplay);
    assert!(!result.session);
    assert_eq!(result.transition, Some(AppState::Settings));
    assert_eq!(result.return_to, EditorReturnTo::Legacy);
}

#[test]
fn legacy_close_restores_true_autoplay_and_returns_title() {
    let result = close_session_model(true, EditorReturnTo::Legacy);
    assert!(result.autoplay);
    assert!(!result.session);
    assert_eq!(result.transition, Some(AppState::Title));
    assert_eq!(result.return_to, EditorReturnTo::Legacy);
}

#[test]
fn runtime_finalizer_restores_previous_autoplay_and_requests_settings_once() {
    let mut app = App::new();
    app.insert_resource(EditorOpen(true))
        .insert_resource(AutoplayEnabled(true))
        .insert_resource(PrevAutoplay(false))
        .insert_resource(EditorSession(true))
        .insert_resource(EditorReturnTo::Settings)
        .init_resource::<DrumsStageCompletion>()
        .add_message::<TransitionRequest>();

    app.world_mut()
        .run_system_once(run_finish_editor_session)
        .expect("finalizer runs");

    assert!(!app.world().resource::<EditorOpen>().0);
    assert!(!app.world().resource::<AutoplayEnabled>().0);
    assert!(!app.world().resource::<EditorSession>().0);
    assert!(app.world().resource::<DrumsStageCompletion>().end_requested);
    assert_eq!(
        *app.world().resource::<EditorReturnTo>(),
        EditorReturnTo::Legacy
    );
    let requests = app
        .world()
        .resource::<Messages<TransitionRequest>>()
        .iter_current_update_messages()
        .collect::<Vec<_>>();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].0, AppState::Settings);

    app.world_mut()
        .run_system_once(run_finish_editor_session)
        .expect("idempotent finalizer runs");
    let requests = app
        .world()
        .resource::<Messages<TransitionRequest>>()
        .iter_current_update_messages()
        .collect::<Vec<_>>();
    assert_eq!(requests.len(), 1, "closed sessions do not transition twice");
}

#[test]
fn stage_end_detector_cannot_overwrite_editor_destination_during_fade() {
    use gameplay_drums::{
        orchestrator::detect_end_of_stage,
        resources::{
            ActiveChart, Combo, DrumScoring, EffectivePlaybackRate, GameplayClock, JudgmentCounts,
            Score,
        },
    };

    let mut app = App::new();
    app.insert_resource(EditorOpen(true))
        .insert_resource(AutoplayEnabled(true))
        .insert_resource(PrevAutoplay(false))
        .insert_resource(EditorSession(true))
        .insert_resource(EditorReturnTo::Settings)
        .init_resource::<ActiveChart>()
        .init_resource::<Score>()
        .init_resource::<DrumScoring>()
        .init_resource::<JudgmentCounts>()
        .init_resource::<Combo>()
        .init_resource::<EffectivePlaybackRate>()
        .init_resource::<game_shell::CompletedRunContext>()
        .add_message::<TransitionRequest>()
        .add_systems(
            Update,
            run_finish_editor_session.before(detect_end_of_stage),
        )
        .add_systems(Update, detect_end_of_stage);
    let mut clock = GameplayClock::default();
    clock.start_wall_clock();
    clock.current_ms = 1_000;
    app.insert_resource(clock)
        .insert_resource(DrumsStageCompletion {
            chart_end_ms: 500,
            ..default()
        });

    app.update();

    let targets = app
        .world()
        .resource::<Messages<TransitionRequest>>()
        .iter_current_update_messages()
        .map(|request| request.0)
        .collect::<Vec<_>>();
    assert_eq!(targets, vec![AppState::Settings]);
}

#[test]
fn runtime_legacy_finalizer_restores_true_autoplay_and_requests_title() {
    let mut app = App::new();
    app.insert_resource(EditorOpen(true))
        .insert_resource(AutoplayEnabled(true))
        .insert_resource(PrevAutoplay(true))
        .insert_resource(EditorSession(true))
        .insert_resource(EditorReturnTo::Legacy)
        .init_resource::<DrumsStageCompletion>()
        .add_message::<TransitionRequest>();
    app.world_mut()
        .run_system_once(run_finish_editor_session)
        .expect("legacy finalizer runs");

    assert!(app.world().resource::<AutoplayEnabled>().0);
    let requests = app
        .world()
        .resource::<Messages<TransitionRequest>>()
        .iter_current_update_messages()
        .collect::<Vec<_>>();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].0, AppState::Title);
}

#[test]
fn forced_exit_restores_state_without_emitting_a_transition() {
    let mut app = App::new();
    app.insert_resource(EditorOpen(true))
        .insert_resource(AutoplayEnabled(true))
        .insert_resource(PrevAutoplay(false))
        .insert_resource(EditorSession(true))
        .insert_resource(EditorReturnTo::Settings)
        .add_message::<TransitionRequest>();

    app.world_mut()
        .run_system_once(run_forced_exit_cleanup)
        .expect("forced cleanup runs");

    assert!(!app.world().resource::<EditorOpen>().0);
    assert!(!app.world().resource::<AutoplayEnabled>().0);
    assert!(!app.world().resource::<EditorSession>().0);
    assert_eq!(
        *app.world().resource::<EditorReturnTo>(),
        EditorReturnTo::Legacy
    );
    assert_eq!(
        app.world()
            .resource::<Messages<TransitionRequest>>()
            .iter_current_update_messages()
            .count(),
        0
    );
}

#[test]
fn keep_editing_does_not_consume_target_or_close_runtime_state() {
    let mut app = guarded_close_app();
    app.world_mut()
        .run_system_once(run_cancelled_close)
        .expect("cancel close outcome runs");

    assert!(app.world().resource::<EditorOpen>().0);
    assert!(app.world().resource::<AutoplayEnabled>().0);
    assert!(app.world().resource::<EditorSession>().0);
    assert_eq!(
        *app.world().resource::<EditorReturnTo>(),
        EditorReturnTo::Settings
    );
    assert!(matches!(
        *app.world().resource::<PendingCloseState>(),
        PendingCloseState::None
    ));
    assert_eq!(
        app.world()
            .resource::<Messages<TransitionRequest>>()
            .iter_current_update_messages()
            .count(),
        0
    );
}

#[test]
fn failed_save_does_not_consume_target_or_close_runtime_state() {
    let mut app = guarded_close_app();
    app.world_mut()
        .run_system_once(run_failed_save_close)
        .expect("failed save close outcome runs");

    assert!(app.world().resource::<EditorOpen>().0);
    assert!(app.world().resource::<AutoplayEnabled>().0);
    assert!(app.world().resource::<EditorSession>().0);
    assert_eq!(
        *app.world().resource::<EditorReturnTo>(),
        EditorReturnTo::Settings
    );
    assert_eq!(
        *app.world().resource::<PendingCloseState>(),
        PendingCloseState::Pending(PendingClose {
            intent: CloseIntent::Customize,
            dirty: vec![ProfileKind::Midi],
        })
    );
    assert_eq!(
        app.world()
            .resource::<Messages<TransitionRequest>>()
            .iter_current_update_messages()
            .count(),
        0
    );
}

#[test]
fn successful_dirty_save_and_discard_converge_on_the_runtime_finalizer() {
    let pending = PendingClose {
        intent: CloseIntent::Customize,
        dirty: vec![ProfileKind::Midi],
    };
    let mut saved = ProfileSession::default();
    let mut discarded = ProfileSession::default();
    assert!(matches!(
        reduce_close_decision(
            &pending,
            CloseDecision::SaveAll,
            &mut saved,
            &[(ProfileKind::Midi, true)],
        ),
        CloseOutcome::Close(CloseIntent::Customize)
    ));
    assert!(matches!(
        reduce_close_decision(&pending, CloseDecision::DiscardAll, &mut discarded, &[],),
        CloseOutcome::Close(CloseIntent::Customize)
    ));

    let mut app = guarded_close_app();
    app.world_mut()
        .run_system_once(run_approved_dirty_close)
        .expect("approved dirty close outcome runs");
    assert!(!app.world().resource::<EditorOpen>().0);
    assert!(!app.world().resource::<AutoplayEnabled>().0);
    assert!(!app.world().resource::<EditorSession>().0);
    assert_eq!(
        *app.world().resource::<EditorReturnTo>(),
        EditorReturnTo::Legacy
    );
    let requests = app
        .world()
        .resource::<Messages<TransitionRequest>>()
        .iter_current_update_messages()
        .collect::<Vec<_>>();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].0, AppState::Settings);
}

#[test]
fn anchor_auto_default_true_and_survives_file_round_trip() {
    let mut map = dtx_layout::SceneSection::default().resolve();
    assert!(map[&WidgetKind::Combo].anchor_auto);
    let c = map.get_mut(&WidgetKind::Combo).unwrap();
    c.placement = Placement::Anchored;
    c.anchor = Anchor9::BottomRight;
    c.origin = Anchor9::BottomRight;
    c.anchor_auto = false;
    c.offset = (5.0, 5.0);
    let section = dtx_layout::SceneSection::from_map(&map);
    let back = section.resolve();
    assert!(!back[&WidgetKind::Combo].anchor_auto);
}

#[test]
fn drag_path_across_thirds_walks_anchors_without_jumps() {
    // Simulate a widget center sweeping left→right at mid height; anchors
    // must walk Left→Center→Right and every rewrite must be position-exact.
    let parent = (0.0, 0.0, 1280.0, 720.0);
    let size = (100.0, 40.0);
    let mut anchor = Anchor9::CenterLeft;
    let mut offset =
        dtx_layout::offset_for_top_left(anchor, anchor, size, 1.0, (50.0, 340.0), parent);
    let mut seen = vec![anchor];
    for x in (50..1150).step_by(50) {
        let visual = (x as f32, 340.0);
        let frac_x = (visual.0 + size.0 / 2.0) / 1280.0;
        let frac_y = (visual.1 + size.1 / 2.0) / 720.0;
        let want = nearest_anchor(frac_x, frac_y);
        if want != anchor {
            // No-jump rewrite: recompute offset at the same visual position.
            offset = dtx_layout::offset_for_top_left(want, want, size, 1.0, visual, parent);
            anchor = want;
            seen.push(anchor);
        }
        let tl = dtx_layout::resolve_top_left(anchor, anchor, size, 1.0, offset, parent);
        assert!((tl.0 - visual.0).abs() < 0.001, "jump at x={x}");
        // (offset is only exact at rewrite points; between them the caller
        // adds drag deltas — emulate that:)
        offset = dtx_layout::offset_for_top_left(
            anchor,
            anchor,
            size,
            1.0,
            (visual.0 + 50.0, visual.1),
            parent,
        );
    }
    assert_eq!(
        seen,
        vec![Anchor9::CenterLeft, Anchor9::Center, Anchor9::CenterRight]
    );
}

#[test]
fn session_resource_defaults_off() {
    assert!(!game_shell::EditorSession::default().0);
}
