//! Quick-tier mini loop-strip: thin full-width bar at the bottom edge
//! showing playhead + armed A/B region over the full song extent.
//! Density is deliberately omitted at this size (spec §Quick tier).

use bevy::prelude::*;
use dtx_ui::theme::Theme;
use dtx_ui::widget::density_strip::time_to_pct;
use dtx_ui::widget::nav_legend::{PromptAction, PromptBarBundle, PromptSpec, PromptTrigger};
use game_shell::AppState;

use crate::practice::session::PracticeSession;
use crate::resources::GameplayClock;
use crate::timeline::ChipTimeline;

#[derive(Component)]
pub struct MiniStripRoot;
#[derive(Component)]
pub struct MiniPlayhead;
#[derive(Component)]
pub struct MiniLoopFill;

pub fn running_practice_prompt_spec() -> PromptSpec {
    PromptSpec::new(vec![
        PromptAction::new("Set A", [PromptTrigger::Key(KeyCode::BracketLeft)]),
        PromptAction::new("Set B", [PromptTrigger::Key(KeyCode::BracketRight)]),
        PromptAction::new("Clear", [PromptTrigger::Key(KeyCode::Backspace)]),
        PromptAction::new(
            "Tempo",
            [
                PromptTrigger::Key(KeyCode::Minus),
                PromptTrigger::Key(KeyCode::Equal),
            ],
        ),
        PromptAction::new("Restart", [PromptTrigger::Key(KeyCode::KeyR)]),
        PromptAction::new("Ramp", [PromptTrigger::Key(KeyCode::KeyT)]),
        PromptAction::new(
            "Pause",
            [
                PromptTrigger::Key(KeyCode::Escape),
                PromptTrigger::Verb(game_shell::SystemVerb::OpenSystemMenu),
            ],
        ),
        PromptAction::new("Settings", [PromptTrigger::Key(KeyCode::Tab)]),
    ])
}

pub fn spawn_mini_strip(mut commands: Commands) {
    let theme = Theme::default();
    commands
        .spawn((
            MiniStripRoot,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                right: Val::Px(0.0),
                bottom: Val::Px(0.0),
                height: Val::Px(10.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
            GlobalZIndex(crate::ui_z::PRACTICE),
        ))
        .with_children(|strip| {
            strip.spawn((
                MiniLoopFill,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(0.0),
                    top: Val::Px(0.0),
                    bottom: Val::Px(0.0),
                    width: Val::Percent(0.0),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.3, 0.9, 0.5, 0.35)),
                Visibility::Hidden,
            ));
            strip.spawn((
                MiniPlayhead,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(0.0),
                    top: Val::Px(0.0),
                    bottom: Val::Px(0.0),
                    width: Val::Px(2.0),
                    ..default()
                },
                BackgroundColor(theme.accent),
            ));
            strip
                .spawn(Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    right: Val::Px(0.0),
                    bottom: Val::Px(16.0),
                    justify_content: JustifyContent::Center,
                    ..default()
                })
                .with_children(|row| {
                    row.spawn(PromptBarBundle::new(running_practice_prompt_spec()));
                });
        });
}

pub fn despawn_mini_strip(mut commands: Commands, roots: Query<Entity, With<MiniStripRoot>>) {
    for e in &roots {
        commands.entity(e).despawn();
    }
}

#[allow(clippy::type_complexity)]
pub fn update_mini_strip(
    clock: Res<GameplayClock>,
    session: Res<PracticeSession>,
    timeline: Res<ChipTimeline>,
    mut markers: ParamSet<(
        Query<&mut Node, With<MiniPlayhead>>,
        Query<(&mut Node, &mut Visibility), With<MiniLoopFill>>,
    )>,
) {
    let end = timeline.end_ms;
    if let Ok(mut node) = markers.p0().single_mut() {
        node.left = Val::Percent(time_to_pct(clock.current_ms, end));
    }
    if let Ok((mut node, mut vis)) = markers.p1().single_mut() {
        match session
            .transport
            .loop_region
            .filter(|r| r.end_ms != i64::MAX)
        {
            Some(r) => {
                let a = time_to_pct(r.start_ms, end);
                let b = time_to_pct(r.end_ms, end);
                node.left = Val::Percent(a);
                node.width = Val::Percent((b - a).max(0.0));
                *vis = Visibility::Visible;
            }
            None => *vis = Visibility::Hidden,
        }
    }
}

pub(crate) fn plugin(app: &mut App) {
    app.add_systems(
        OnEnter(AppState::Performance),
        spawn_mini_strip
            .after(crate::timeline::build_chip_timeline)
            .run_if(resource_exists::<PracticeSession>),
    )
    .add_systems(OnExit(AppState::Performance), despawn_mini_strip)
    .add_systems(
        Update,
        update_mini_strip
            .run_if(in_state(AppState::Performance))
            .run_if(in_state(game_shell::PauseState::Running))
            .run_if(resource_exists::<PracticeSession>),
    );
}

#[cfg(test)]
mod tests {
    use dtx_ui::widget::nav_legend::{
        render_prompt_items, PromptDevice, PromptTrigger, RenderedPrompt,
    };

    use super::*;

    #[test]
    fn running_prompt_uses_the_existing_quick_action_keys() {
        let spec = running_practice_prompt_spec();
        for trigger in [
            PromptTrigger::Key(KeyCode::BracketLeft),
            PromptTrigger::Key(KeyCode::BracketRight),
            PromptTrigger::Key(KeyCode::Backspace),
            PromptTrigger::Key(KeyCode::Minus),
            PromptTrigger::Key(KeyCode::Equal),
            PromptTrigger::Key(KeyCode::KeyR),
            PromptTrigger::Key(KeyCode::KeyT),
            PromptTrigger::Key(KeyCode::Escape),
            PromptTrigger::Key(KeyCode::Tab),
            PromptTrigger::Verb(game_shell::SystemVerb::OpenSystemMenu),
        ] {
            assert!(spec
                .actions
                .iter()
                .any(|action| action.triggers.contains(&trigger)));
        }
    }

    #[test]
    fn running_midi_prompt_advertises_only_the_safe_pause_binding() {
        assert_eq!(
            render_prompt_items(
                &running_practice_prompt_spec(),
                PromptDevice::MidiKit,
                &dtx_input::ActiveInputProfiles::default(),
            ),
            vec![RenderedPrompt::enabled("Unbound", "Pause")],
        );
    }
}
