//! Results screen presentation: layout spawn/despawn + staggered reveal.

use bevy::prelude::*;
use dtx_scoring::Rank;
use dtx_ui::easing::EaseFunction;
use dtx_ui::motion::EnterChoreo;
use dtx_ui::widget::nav_legend::{
    MouseGesture, PromptAction, PromptBarBundle, PromptSpec, PromptTrigger,
};
use dtx_ui::{theme::Theme, ThemeResource};
use game_shell::{despawn_stage, InputSource, MouseIntent, NavAction, SystemVerb};
use gameplay_drums::resources::JudgmentCounts;

use crate::input::ResultVerb;
use crate::{ResultAnalysis, ResultDisplaySnapshot, ResultEntity, SaveStatus};

/// Marks a revealed element: fade starts at `reveal_at_ms`, rises to
/// `target_alpha` (the element's authored alpha, e.g. 0.5 for
/// `text_secondary`) over `FADE_DURATION_MS` with OutQuint.
#[derive(Component)]
pub(crate) struct StatRow {
    pub reveal_at_ms: f32,
    pub target_alpha: f32,
}

/// Reveal progress for the whole screen. `done` flips on timeout or on the
/// first input (skip); while `!done` the input driver consumes everything.
#[derive(Resource, Debug, Clone, Copy)]
pub(crate) struct RevealState {
    pub elapsed_ms: f32,
    pub total_ms: f32,
    pub done: bool,
}

impl RevealState {
    pub(crate) fn new(last_slot: f32) -> Self {
        Self {
            elapsed_ms: 0.0,
            total_ms: last_slot * STAGGER_MS + FADE_DURATION_MS,
            done: false,
        }
    }
}

/// Eased alpha for one element at `elapsed_ms`. Pure.
pub(crate) fn reveal_alpha(elapsed_ms: f32, reveal_at_ms: f32, target_alpha: f32) -> f32 {
    let since = elapsed_ms - reveal_at_ms;
    if since < 0.0 {
        return 0.0;
    }
    EaseFunction::OutQuint.ease((since / FADE_DURATION_MS).clamp(0.0, 1.0)) * target_alpha
}

pub(crate) const STAGGER_MS: f32 = 60.0;
pub(crate) const FADE_DURATION_MS: f32 = 350.0;

// Layout (spec §Layout).
const CARD_MAX_WIDTH: f32 = 900.0;
const CARD_PADDING: f32 = 48.0;
const LABEL_COL: f32 = 120.0;
const COUNT_COL: f32 = 80.0;

// Motion (spec §Motion): 24px upward slide, 350ms OutQuint per element.
const SLIDE_OFFSET: Vec2 = Vec2::new(0.0, 24.0);
const SLIDE_DURATION_MS: f32 = 350.0;

// Stagger slots × STAGGER_MS: header → rank → failed tag → judgments →
// divider → combo → score → save → verbs → legends. Last fade ends at
// 13 × 60 + 350 = 1130ms (~1.1s).
const SLOT_HEADER: f32 = 0.0;
const SLOT_RANK: f32 = 1.0;
const SLOT_FAILED: f32 = 2.0;
const SLOT_JUDGE_FIRST: f32 = 3.0; // five rows: slots 3..=7
const SLOT_TABLE_DIVIDER: f32 = 8.0;
const SLOT_COMBO: f32 = 9.0;
const SLOT_SCORE: f32 = 10.0;
const SLOT_SAVE: f32 = 11.0;
const SLOT_VERBS: f32 = 12.0;
const SLOT_LEGEND: f32 = 13.0;
pub(crate) const LAST_SLOT: f32 = SLOT_LEGEND;

/// Marks one verb-row label; `sync_verb_row` renders the cursor onto it.
#[derive(Component)]
pub(crate) struct VerbLabel(pub ResultVerb);

/// Whether the focused diagnostic surface is visible on the Result screen.
#[derive(Resource, Default, Debug, Clone, Copy)]
pub(crate) struct ResultDetailsOpen(pub bool);

#[derive(Component)]
pub(crate) struct ResultDetailsPanel;

#[derive(Component)]
pub(crate) struct ResultScroll;

/// Verb label text with a width-stable selection prefix.
pub(crate) fn practice_label(has_recommendation: bool) -> &'static str {
    if has_recommendation {
        "Practice weakest section"
    } else {
        "Practice"
    }
}

pub(crate) fn verb_text(verb: ResultVerb, selected: bool, has_recommendation: bool) -> String {
    let name = match verb {
        ResultVerb::Continue => "Continue",
        ResultVerb::Retry => "Retry",
        ResultVerb::Practice => practice_label(has_recommendation),
    };
    if selected {
        format!("▸ {name}")
    } else {
        format!("  {name}")
    }
}

/// Text element bundle with fade (to the color's own alpha) + slide at `slot`.
fn reveal_text(
    text: impl Into<String>,
    font: TextFont,
    color: Color,
    slot: f32,
) -> (
    Text,
    TextFont,
    TextColor,
    StatRow,
    EnterChoreo,
    UiTransform,
    dtx_ui::AccessibleText,
) {
    (
        Text::new(text),
        font,
        TextColor(color.with_alpha(0.0)),
        StatRow {
            reveal_at_ms: slot * STAGGER_MS,
            target_alpha: color.alpha(),
        },
        EnterChoreo::slide(SLIDE_OFFSET, slot * STAGGER_MS, SLIDE_DURATION_MS),
        UiTransform::default(),
        dtx_ui::AccessibleText,
    )
}

/// 1px horizontal rule fading to a quarter-alpha `text_secondary`.
fn divider(parent: &mut ChildSpawnerCommands, t: &Theme, slot: f32) {
    let color = t.text_secondary.with_alpha(0.25);
    parent.spawn((
        Node {
            width: Val::Percent(100.0),
            height: Val::Px(1.0),
            ..default()
        },
        BackgroundColor(color.with_alpha(0.0)),
        StatRow {
            reveal_at_ms: slot * STAGGER_MS,
            target_alpha: color.alpha(),
        },
        EnterChoreo::slide(SLIDE_OFFSET, slot * STAGGER_MS, SLIDE_DURATION_MS),
        UiTransform::default(),
    ));
}

/// Rank → theme color: SS/S gold, A green, B blue, C purple, D/E red,
/// Unknown secondary (spec §Left panel).
pub(crate) fn rank_color(rank: Rank, theme: &Theme) -> Color {
    match rank {
        Rank::SS | Rank::S => theme.judgment_perfect,
        Rank::A => theme.judgment_great,
        Rank::B => theme.judgment_good,
        Rank::C => theme.judgment_ok,
        Rank::D | Rank::E => theme.judgment_miss,
        Rank::Unknown => theme.text_secondary,
    }
}

/// Rank headline text: `Display` string, except Unknown renders `--`.
pub(crate) fn rank_label(rank: Rank) -> String {
    if rank == Rank::Unknown {
        "--".into()
    } else {
        rank.to_string()
    }
}

/// `912340` → `"912,340"` (comma thousands separator).
pub(crate) fn format_thousands(v: i64) -> String {
    let digits = v.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + usize::from(v < 0));
    if v < 0 {
        out.push('-');
    }
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub(crate) fn pct(count: u32, total: u32) -> f32 {
    if total == 0 {
        0.0
    } else {
        count as f32 / total as f32 * 100.0
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_result(
    mut commands: Commands,
    theme: Res<ThemeResource>,
    display: Res<ResultDisplaySnapshot>,
) {
    let Some(display) = display.0.as_ref() else {
        return;
    };

    commands.insert_resource(RevealState::new(LAST_SLOT));
    commands.insert_resource(ResultVerb::default());
    commands.insert_resource(ResultDetailsOpen::default());

    let t = theme.0;
    let dlevel = display
        .drum_level
        .map(|v| format!("{v:.2}"))
        .unwrap_or_else(|| "--".into());
    let rank = crate::result_rank(&display.counts, display.max_combo, display.total_notes);
    commands
        .spawn((
            ResultEntity,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(t.bg_bottom),
        ))
        .with_children(|root| {
            root.spawn((
                ResultScroll,
                Node {
                    width: Val::Percent(100.0),
                    max_width: Val::Px(CARD_MAX_WIDTH),
                    max_height: Val::Percent(100.0),
                    padding: UiRect::all(Val::Px(CARD_PADDING)),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(16.0),
                    overflow: Overflow::scroll_y(),
                    ..default()
                },
                // If XL content exceeds 720p, start at the action row. Bevy's
                // layout pass clamps this sentinel to the actual maximum.
                ScrollPosition(Vec2::new(0.0, f32::MAX)),
                BackgroundColor(t.panel_bg),
            ))
            .with_children(|card| {
                spawn_header(
                    card,
                    &t,
                    &display.title,
                    &display.artist,
                    &dlevel,
                    display.difficulty,
                );
                divider(card, &t, SLOT_HEADER);
                card.spawn(Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(32.0),
                    ..default()
                })
                .with_children(|body| {
                    spawn_rank_panel(body, &t, rank, display.failed, display.status);
                    spawn_stats_panel(
                        body,
                        &t,
                        &display.counts,
                        display.total_notes,
                        display.max_combo,
                        display.score,
                        display.status,
                        &display.analysis,
                    );
                });
                spawn_details_panel(card, &t, &display.analysis);
                divider(card, &t, SLOT_VERBS);
                spawn_verb_row(card, &t, display.analysis.recommendation.is_some());
                spawn_legends(card);
            });
        });
}

fn spawn_header(
    card: &mut ChildSpawnerCommands,
    t: &Theme,
    title: &str,
    artist: &str,
    dlevel: &str,
    difficulty: u8,
) {
    card.spawn(Node {
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(4.0),
        ..default()
    })
    .with_children(|head| {
        head.spawn(reveal_text(
            title,
            Theme::font(28.0),
            t.text_primary,
            SLOT_HEADER,
        ));
        head.spawn(Node {
            flex_direction: FlexDirection::Row,
            column_gap: Val::Px(8.0),
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|meta| {
            meta.spawn(reveal_text(
                format!("{artist} ·"),
                Theme::font(16.0),
                t.text_secondary,
                SLOT_HEADER,
            ));
            meta.spawn(reveal_text(
                format!("Lv {dlevel}"),
                Theme::font(16.0),
                t.difficulty_color(difficulty),
                SLOT_HEADER,
            ));
        });
    });
}

const fn assistance_badge(status: SaveStatus) -> Option<&'static str> {
    match status {
        SaveStatus::NoFail => Some("NO FAIL ◈"),
        _ => None,
    }
}

fn spawn_rank_panel(
    body: &mut ChildSpawnerCommands,
    t: &Theme,
    rank: Rank,
    failed: bool,
    status: SaveStatus,
) {
    body.spawn(Node {
        width: Val::Percent(40.0),
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        row_gap: Val::Px(8.0),
        ..default()
    })
    .with_children(|left| {
        left.spawn(reveal_text(
            rank_label(rank),
            Theme::font(160.0),
            rank_color(rank, t),
            SLOT_RANK,
        ));
        if failed {
            left.spawn(reveal_text(
                "STAGE FAILED",
                Theme::font(16.0),
                t.judgment_miss,
                SLOT_FAILED,
            ));
        }
        if let Some(label) = assistance_badge(status) {
            left.spawn(reveal_text(label, Theme::font(16.0), t.accent, SLOT_FAILED));
        }
    });
}

fn spawn_stats_panel(
    body: &mut ChildSpawnerCommands,
    t: &Theme,
    counts: &JudgmentCounts,
    total: u32,
    max_combo: u32,
    score: i64,
    status: SaveStatus,
    analysis: &ResultAnalysis,
) {
    body.spawn(Node {
        flex_grow: 1.0,
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        row_gap: Val::Px(6.0),
        ..default()
    })
    .with_children(|right| {
        let rows = [
            ("PERFECT", counts.perfect),
            ("GREAT", counts.great),
            ("GOOD", counts.good),
            ("POOR", counts.ok),
            ("MISS", counts.miss),
        ];
        for (i, (label, count)) in rows.into_iter().enumerate() {
            judgment_row(right, t, label, count, total, SLOT_JUDGE_FIRST + i as f32);
        }
        divider(right, t, SLOT_TABLE_DIVIDER);
        value_row(
            right,
            t,
            "MAX COMBO",
            &max_combo.to_string(),
            Theme::font(18.0),
            SLOT_COMBO,
        );
        value_row(
            right,
            t,
            "SCORE",
            &format_thousands(score),
            Theme::font(28.0),
            SLOT_SCORE,
        );
        match status {
            SaveStatus::Saved => {
                right.spawn(reveal_text(
                    "saved ✓",
                    Theme::font(14.0),
                    t.clear_green,
                    SLOT_SAVE,
                ));
            }
            SaveStatus::Failed => {
                right.spawn(reveal_text(
                    "save failed — score kept this session only",
                    Theme::font(14.0),
                    t.judgment_miss,
                    SLOT_SAVE,
                ));
            }
            SaveStatus::Practice => {}
            SaveStatus::NoFail => {
                right.spawn(reveal_text(
                    "NO FAIL · saved to history — does not count as a record",
                    Theme::font(14.0),
                    t.text_secondary,
                    SLOT_SAVE,
                ));
            }
            SaveStatus::ModifiedSpeed { rate } => {
                right.spawn(reveal_text(
                    format!("{rate:.2}× play speed — result not saved as a normal record"),
                    Theme::font(14.0),
                    t.text_secondary,
                    SLOT_SAVE,
                ));
            }
        }
        if let Some(delta) = analysis.pb_delta {
            let text = if delta >= 0 {
                format!("+{} vs PB", format_thousands(delta))
            } else {
                format!("{} below PB", format_thousands(delta.unsigned_abs() as i64))
            };
            right.spawn(reveal_text(
                text,
                Theme::font(14.0),
                t.text_secondary,
                SLOT_SAVE,
            ));
        }
        if let Some(section) = analysis.report.weakest_section {
            let lane = analysis
                .report
                .weakest_lane
                .map(|lane| lane_name(lane.lane))
                .unwrap_or_else(|| "timing".into());
            right.spawn(reveal_text(
                format!(
                    "Weakest: {lane} · {}",
                    chart_time_label(section.bar_start_ms)
                ),
                Theme::font(14.0),
                t.text_secondary,
                SLOT_SAVE,
            ));
        }
    });
}

/// Real pad name ("SD", "HH", …) for a recorded lane index; L<n> fallback.
fn lane_name(lane: u8) -> String {
    gameplay_drums::lane_map::lane_channel(lane)
        .and_then(dtx_core::EChannel::short_name)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("L{}", lane + 1))
}

fn chart_time_label(ms: i64) -> String {
    let total_tenths = (ms.max(0) + 50) / 100;
    format!(
        "{}:{:02}.{}",
        total_tenths / 600,
        (total_tenths / 10) % 60,
        total_tenths % 10
    )
}

fn details_text(analysis: &ResultAnalysis) -> String {
    let report = &analysis.report;
    let bias = match report.bias_ms {
        Some(value) if value < -3 => format!("{}ms early", value.unsigned_abs()),
        Some(value) if value > 3 => format!("{}ms late", value),
        Some(_) => "centred".into(),
        None => "no hit timing data".into(),
    };
    let spread = report
        .spread_ms
        .map(|value| format!("±{value}ms typical deviation (MAD)"))
        .unwrap_or_else(|| "no spread".into());
    let lanes = if report.lane_weaknesses.is_empty() {
        "no lane evidence".into()
    } else {
        report
            .lane_weaknesses
            .iter()
            .map(|lane| format!("{} {:.0}%", lane_name(lane.lane), lane.average_weight * 100.0))
            .collect::<Vec<_>>()
            .join(" · ")
    };
    let section = report
        .weakest_section
        .map(|section| {
            format!(
                "{}–{}",
                chart_time_label(section.bar_start_ms),
                chart_time_label(section.bar_end_ms)
            )
        })
        .unwrap_or_else(|| "no section evidence".into());
    let truncated = if report.truncated {
        "\nFirst 8,192 events shown."
    } else {
        ""
    };
    format!("DETAILS\nTiming: {bias} · {spread}\nLanes: {lanes}\nSection: {section}{truncated}")
}

fn spawn_details_panel(card: &mut ChildSpawnerCommands, t: &Theme, analysis: &ResultAnalysis) {
    card.spawn((
        ResultDetailsPanel,
        Node {
            width: Val::Percent(100.0),
            padding: UiRect::all(Val::Px(12.0)),
            ..default()
        },
        BackgroundColor(t.bg_top),
        Visibility::Hidden,
    ))
    .with_children(|panel| {
        panel.spawn((
            Text::new(details_text(analysis)),
            Theme::font(14.0),
            dtx_ui::SemanticText(dtx_ui::TypographyRole::Body),
            TextColor(t.text_secondary),
        ));
    });
}

fn judgment_row(
    parent: &mut ChildSpawnerCommands,
    t: &Theme,
    label: &str,
    count: u32,
    total: u32,
    slot: f32,
) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: Val::Px(12.0),
            ..default()
        })
        .with_children(|row| {
            row.spawn(Node {
                width: Val::Px(LABEL_COL),
                ..default()
            })
            .with_children(|cell| {
                cell.spawn(reveal_text(
                    label,
                    Theme::font(18.0),
                    t.judgment_color(label),
                    slot,
                ));
            });
            row.spawn(Node {
                width: Val::Px(COUNT_COL),
                justify_content: JustifyContent::FlexEnd,
                ..default()
            })
            .with_children(|cell| {
                cell.spawn(reveal_text(
                    count.to_string(),
                    Theme::font(18.0),
                    t.text_primary,
                    slot,
                ));
            });
            row.spawn(reveal_text(
                format!("{:.1}%", pct(count, total)),
                Theme::font(14.0),
                t.text_secondary,
                slot,
            ));
        });
}

fn value_row(
    parent: &mut ChildSpawnerCommands,
    t: &Theme,
    label: &str,
    value: &str,
    value_font: TextFont,
    slot: f32,
) {
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Baseline,
            column_gap: Val::Px(12.0),
            ..default()
        })
        .with_children(|row| {
            row.spawn(Node {
                width: Val::Px(LABEL_COL),
                ..default()
            })
            .with_children(|cell| {
                cell.spawn(reveal_text(
                    label,
                    Theme::font(14.0),
                    t.text_secondary,
                    slot,
                ));
            });
            row.spawn(reveal_text(value, value_font, t.text_primary, slot));
        });
}

fn spawn_verb_row(card: &mut ChildSpawnerCommands, t: &Theme, has_recommendation: bool) {
    card.spawn(Node {
        width: Val::Percent(100.0),
        flex_direction: FlexDirection::Row,
        justify_content: JustifyContent::Center,
        column_gap: Val::Px(32.0),
        ..default()
    })
    .with_children(|row| {
        for verb in [
            ResultVerb::Continue,
            ResultVerb::Retry,
            ResultVerb::Practice,
        ] {
            let selected = verb == ResultVerb::default();
            let color = if selected { t.accent } else { t.text_secondary };
            row.spawn((
                Button,
                VerbLabel(verb),
                reveal_text(
                    verb_text(verb, selected, has_recommendation),
                    Theme::font(20.0),
                    color,
                    SLOT_VERBS,
                ),
            ));
        }
    });
}

pub(crate) fn result_prompt_spec() -> PromptSpec {
    PromptSpec::new(vec![
        PromptAction::new(
            "Move",
            [
                PromptTrigger::Verb(SystemVerb::NavigateLeft),
                PromptTrigger::Verb(SystemVerb::NavigateRight),
                PromptTrigger::Verb(SystemVerb::NavigateUp),
                PromptTrigger::Verb(SystemVerb::NavigateDown),
                PromptTrigger::Verb(SystemVerb::Decrease),
                PromptTrigger::Verb(SystemVerb::Increase),
            ],
        ),
        PromptAction::new(
            "Select",
            [
                PromptTrigger::Verb(SystemVerb::Confirm),
                PromptTrigger::Key(KeyCode::Space),
                PromptTrigger::Mouse(MouseGesture::Click),
            ],
        ),
        PromptAction::new("Continue", [PromptTrigger::Verb(SystemVerb::Back)]),
        PromptAction::new("Details", [PromptTrigger::Key(KeyCode::Tab)]),
        PromptAction::new("Retry", [PromptTrigger::Key(KeyCode::KeyR)]),
        PromptAction::new("Scroll", [PromptTrigger::Mouse(MouseGesture::Wheel)]),
    ])
}

fn spawn_legends(card: &mut ChildSpawnerCommands) {
    card.spawn((
        PromptBarBundle::new(result_prompt_spec()),
        EnterChoreo::slide(SLIDE_OFFSET, SLOT_LEGEND * STAGGER_MS, SLIDE_DURATION_MS),
        UiTransform::default(),
    ));
}

pub(crate) fn result_pointer_input(
    mut cursor: ResMut<ResultVerb>,
    rows: Query<(&Interaction, &VerbLabel), Changed<Interaction>>,
    mut actions: MessageWriter<NavAction>,
    mut mouse_intents: MessageWriter<MouseIntent>,
) {
    let mut pressed = false;
    for (interaction, row) in &rows {
        if matches!(*interaction, Interaction::Hovered | Interaction::Pressed) {
            *cursor = row.0;
        }
        if *interaction == Interaction::Pressed {
            pressed = true;
            actions.write(NavAction {
                verb: SystemVerb::Confirm,
                source: InputSource::Mouse,
                coarse: false,
                repeated: false,
            });
        }
    }
    if pressed {
        mouse_intents.write(MouseIntent);
    }
}

/// Renders the verb cursor: selected = accent + `▸ ` prefix, others =
/// secondary + two-space prefix (row width stays stable). While the reveal
/// runs, the fade's current alpha is preserved.
pub(crate) fn sync_verb_row(
    theme: Res<ThemeResource>,
    cursor: Res<ResultVerb>,
    reveal: Res<RevealState>,
    display: Res<ResultDisplaySnapshot>,
    mut q: Query<(&VerbLabel, &mut Text, &mut TextColor)>,
) {
    let Some(display) = display.0.as_ref() else {
        return;
    };

    let t = theme.0;
    for (label, mut text, mut color) in &mut q {
        let selected = label.0 == *cursor;
        let next = verb_text(label.0, selected, display.analysis.recommendation.is_some());
        if text.0 != next {
            text.0 = next;
        }
        let target = if selected { t.accent } else { t.text_secondary };
        color.0 = if reveal.done {
            target
        } else {
            target.with_alpha(color.0.alpha())
        };
    }
}

pub(crate) fn sync_details_panel(
    details: Res<ResultDetailsOpen>,
    mut panels: Query<&mut Visibility, With<ResultDetailsPanel>>,
) {
    for mut visibility in &mut panels {
        *visibility = if details.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}

pub(crate) fn scroll_result(
    keys: Res<ButtonInput<KeyCode>>,
    mut wheel: MessageReader<bevy::input::mouse::MouseWheel>,
    mut surfaces: Query<&mut ScrollPosition, With<ResultScroll>>,
    mut mouse_intents: MessageWriter<MouseIntent>,
) {
    let wheel_delta: f32 = wheel.read().map(|event| event.y * 48.0).sum();
    if wheel_delta != 0.0 && !surfaces.is_empty() {
        mouse_intents.write(MouseIntent);
    }
    for mut scroll in &mut surfaces {
        if keys.just_pressed(KeyCode::Home) {
            scroll.0.y = 0.0;
        } else if keys.just_pressed(KeyCode::End) {
            scroll.0.y = f32::MAX;
        } else {
            let keyboard = if keys.just_pressed(KeyCode::PageUp) {
                240.0
            } else if keys.just_pressed(KeyCode::PageDown) {
                -240.0
            } else {
                0.0
            };
            scroll.0.y = (scroll.0.y - wheel_delta - keyboard).max(0.0);
        }
    }
}

pub(crate) fn animate_staggered_reveal(
    time: Res<Time>,
    mut reveal: ResMut<RevealState>,
    mut q: Query<(
        &StatRow,
        Option<&mut TextColor>,
        Option<&mut BackgroundColor>,
    )>,
) {
    if reveal.done {
        return;
    }
    reveal.elapsed_ms += time.delta_secs() * 1000.0;
    for (stat, text, bg) in &mut q {
        let alpha = reveal_alpha(reveal.elapsed_ms, stat.reveal_at_ms, stat.target_alpha);
        if let Some(mut c) = text {
            c.0 = c.0.with_alpha(alpha);
        } else if let Some(mut b) = bg {
            // Node-only elements (dividers). Text entities also carry an
            // auto-inserted default BackgroundColor (transparent black);
            // fading that would paint a black chip behind every glyph.
            b.0 = b.0.with_alpha(alpha);
        }
    }
    if reveal.elapsed_ms >= reveal.total_ms {
        reveal.done = true;
    }
}

pub(crate) fn despawn_result(commands: Commands, query: Query<Entity, With<ResultEntity>>) {
    despawn_stage::<ResultEntity>(commands, query);
}

#[cfg(test)]
mod tests {
    use super::*;
    use dtx_ui::widget::nav_legend::{PromptSpec, PromptTrigger};
    use game_shell::SystemVerb;

    fn has_trigger(spec: &PromptSpec, trigger: PromptTrigger, text: &str) -> bool {
        spec.actions
            .iter()
            .any(|action| action.text == text && action.triggers.contains(&trigger))
    }

    #[test]
    fn results_prompt_declares_navigation_and_screen_accelerators() {
        let spec = result_prompt_spec();
        assert!(has_trigger(
            &spec,
            PromptTrigger::Verb(SystemVerb::NavigateLeft),
            "Move"
        ));
        for verb in [
            SystemVerb::NavigateRight,
            SystemVerb::NavigateUp,
            SystemVerb::NavigateDown,
            SystemVerb::Decrease,
            SystemVerb::Increase,
        ] {
            assert!(has_trigger(&spec, PromptTrigger::Verb(verb), "Move"));
        }
        assert!(has_trigger(
            &spec,
            PromptTrigger::Verb(SystemVerb::Confirm),
            "Select"
        ));
        assert!(has_trigger(
            &spec,
            PromptTrigger::Verb(SystemVerb::Back),
            "Continue"
        ));
        assert!(has_trigger(
            &spec,
            PromptTrigger::Key(KeyCode::Tab),
            "Details"
        ));
        assert!(has_trigger(
            &spec,
            PromptTrigger::Key(KeyCode::KeyR),
            "Retry"
        ));
        assert!(has_trigger(
            &spec,
            PromptTrigger::Key(KeyCode::Space),
            "Select"
        ));
        assert!(has_trigger(
            &spec,
            PromptTrigger::Mouse(MouseGesture::Click),
            "Select"
        ));
        assert!(has_trigger(
            &spec,
            PromptTrigger::Mouse(MouseGesture::Wheel),
            "Scroll"
        ));
    }

    #[test]
    fn no_fail_status_has_persistent_non_color_badge() {
        assert_eq!(assistance_badge(SaveStatus::NoFail), Some("NO FAIL ◈"));
        assert_eq!(assistance_badge(SaveStatus::Saved), None);
    }

    fn spawn_world() -> World {
        let mut world = World::new();
        world.insert_resource(ThemeResource::default());
        world.insert_resource(ResultDisplaySnapshot(Some(crate::ResultDisplay {
            title: "Unknown".into(),
            artist: "Unknown".into(),
            difficulty: 2,
            score: 912_340,
            max_combo: 214,
            counts: JudgmentCounts {
                perfect: 412,
                great: 61,
                good: 12,
                ok: 6,
                miss: 9,
            },
            total_notes: 500,
            status: SaveStatus::Saved,
            ..Default::default()
        })));
        world
    }

    fn all_texts(world: &mut World) -> Vec<String> {
        let mut q = world.query::<&Text>();
        q.iter(world).map(|t| t.0.clone()).collect()
    }

    #[test]
    fn spawn_result_builds_verbs_columns_and_score() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = spawn_world();
        world
            .run_system_once(spawn_result)
            .expect("spawn_result runs");

        let mut verb_q = world.query::<&VerbLabel>();
        assert_eq!(
            verb_q.iter(&world).count(),
            3,
            "Continue / Retry / Practice"
        );

        let texts = all_texts(&mut world);
        assert!(
            texts.iter().any(|s| s == "912,340"),
            "score separated: {texts:?}"
        );
        assert!(texts.iter().any(|s| s == "saved ✓"), "save line kept");
        // 412/500 perfect, 61 great, combo 214 → XG rate 80.73 → S.
        assert!(texts.iter().any(|s| s == "S"), "rank letter: {texts:?}");
        assert!(
            !texts.iter().any(|s| s == "STAGE FAILED"),
            "no failed tag without LastStageOutcome"
        );
        // Column layout, not space padding: count is its own text node.
        assert!(texts.iter().any(|s| s == "412"));
        assert!(texts.iter().any(|s| s == "82.4%"));
    }

    #[test]
    fn spawn_result_refreshes_a_keyboard_prompt_without_midi_connected() {
        use bevy::ecs::system::RunSystemOnce;

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .insert_resource(ThemeResource::default())
            .insert_resource(ResultDisplaySnapshot(Some(crate::ResultDisplay::default())))
            .add_plugins(dtx_ui::plugin);
        app.world_mut()
            .run_system_once(spawn_result)
            .expect("spawn_result runs without MidiConnected");

        app.update();

        let texts = all_texts(app.world_mut());
        assert!(texts.iter().any(|text| text == "Enter/Space"), "{texts:?}");
        assert!(texts.iter().any(|text| text == "Select"), "{texts:?}");
    }

    #[test]
    fn results_pointer_reports_pressed_but_not_hovered_action_rows() {
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        world.init_resource::<ResultVerb>();
        world.init_resource::<Messages<game_shell::NavAction>>();
        world.init_resource::<Messages<game_shell::MouseIntent>>();
        let row = world
            .spawn((VerbLabel(ResultVerb::Retry), Interaction::Hovered))
            .id();

        world
            .run_system_once(result_pointer_input)
            .expect("result pointer system runs for hover");
        assert_eq!(
            world
                .resource_mut::<Messages<game_shell::MouseIntent>>()
                .drain()
                .count(),
            0,
        );

        world.entity_mut(row).insert(Interaction::Pressed);
        world
            .run_system_once(result_pointer_input)
            .expect("result pointer system runs for press");
        assert_eq!(
            world
                .resource_mut::<Messages<game_shell::MouseIntent>>()
                .drain()
                .count(),
            1,
        );
        let actions = world
            .resource_mut::<Messages<game_shell::NavAction>>()
            .drain()
            .collect::<Vec<_>>();
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].verb, SystemVerb::Confirm);
        assert_eq!(actions[0].source, game_shell::InputSource::Mouse);
    }

    #[test]
    fn results_scroll_reports_nonzero_wheel_but_not_zero_wheel() {
        use bevy::ecs::system::RunSystemOnce;

        let mut world = World::new();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<Messages<bevy::input::mouse::MouseWheel>>();
        world.init_resource::<Messages<game_shell::MouseIntent>>();
        world.spawn((ResultScroll, ScrollPosition::default()));

        let wheel = |y| bevy::input::mouse::MouseWheel {
            unit: bevy::input::mouse::MouseScrollUnit::Line,
            x: 0.0,
            y,
            window: Entity::PLACEHOLDER,
            phase: bevy::input::touch::TouchPhase::Moved,
        };
        world
            .resource_mut::<Messages<bevy::input::mouse::MouseWheel>>()
            .write(wheel(0.0));
        world
            .run_system_once(scroll_result)
            .expect("result scroll runs for zero wheel");
        assert_eq!(
            world
                .resource_mut::<Messages<game_shell::MouseIntent>>()
                .drain()
                .count(),
            0,
        );

        world
            .resource_mut::<Messages<bevy::input::mouse::MouseWheel>>()
            .write(wheel(1.0));
        world
            .run_system_once(scroll_result)
            .expect("result scroll runs for nonzero wheel");
        assert_eq!(
            world
                .resource_mut::<Messages<game_shell::MouseIntent>>()
                .drain()
                .count(),
            1,
        );
    }

    #[test]
    fn spawn_result_explains_modified_speed_is_not_saved() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = spawn_world();
        world
            .resource_mut::<ResultDisplaySnapshot>()
            .0
            .as_mut()
            .expect("display snapshot")
            .status = SaveStatus::ModifiedSpeed { rate: 0.75 };
        world
            .run_system_once(spawn_result)
            .expect("spawn_result runs");

        let texts = all_texts(&mut world);
        assert!(texts
            .iter()
            .any(|s| { s == "0.75× play speed — result not saved as a normal record" }));
    }

    #[test]
    fn spawn_result_colors_judgment_labels() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = spawn_world();
        world
            .run_system_once(spawn_result)
            .expect("spawn_result runs");
        let t = Theme::default();
        let mut q = world.query::<(&Text, &TextColor)>();
        let (_, color) = q
            .iter(&world)
            .find(|(text, _)| text.0 == "PERFECT")
            .expect("PERFECT label exists");
        assert_eq!(color.0, t.judgment_perfect.with_alpha(0.0));
    }

    #[test]
    fn spawn_result_failed_tag_and_unknown_rank() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = spawn_world();
        let mut display = world.resource_mut::<ResultDisplaySnapshot>();
        let display = display.0.as_mut().expect("display snapshot");
        display.failed = true;
        display.total_notes = 0;
        world
            .run_system_once(spawn_result)
            .expect("spawn_result runs");
        let texts = all_texts(&mut world);
        assert!(texts.iter().any(|s| s == "STAGE FAILED"));
        assert!(texts.iter().any(|s| s == "--"), "Unknown rank renders --");
        assert!(texts.iter().any(|s| s == "0.0%"), "zero total → 0.0%");
    }

    #[test]
    fn pct_zero_total_is_zero() {
        assert_eq!(pct(1, 0), 0.0);
    }

    #[test]
    fn lane_name_maps_recorded_lanes_to_pad_names() {
        assert_eq!(lane_name(0), "HH");
        assert_eq!(lane_name(1), "SD");
        assert_eq!(lane_name(9), "LC");
        assert_eq!(lane_name(99), "L100");
    }

    #[test]
    fn practice_label_names_a_recommended_section() {
        assert_eq!(practice_label(true), "Practice weakest section");
        assert_eq!(practice_label(false), "Practice");
    }

    #[test]
    fn rank_color_total_mapping() {
        let t = Theme::default();
        assert_eq!(rank_color(Rank::SS, &t), t.judgment_perfect);
        assert_eq!(rank_color(Rank::S, &t), t.judgment_perfect);
        assert_eq!(rank_color(Rank::A, &t), t.judgment_great);
        assert_eq!(rank_color(Rank::B, &t), t.judgment_good);
        assert_eq!(rank_color(Rank::C, &t), t.judgment_ok);
        assert_eq!(rank_color(Rank::D, &t), t.judgment_miss);
        assert_eq!(rank_color(Rank::E, &t), t.judgment_miss);
        assert_eq!(rank_color(Rank::Unknown, &t), t.text_secondary);
    }

    #[test]
    fn rank_label_unknown_is_dashes() {
        assert_eq!(rank_label(Rank::Unknown), "--");
        assert_eq!(rank_label(Rank::SS), "SS");
        assert_eq!(rank_label(Rank::A), "A");
    }

    #[test]
    fn format_thousands_boundaries() {
        assert_eq!(format_thousands(0), "0");
        assert_eq!(format_thousands(999), "999");
        assert_eq!(format_thousands(1_000), "1,000");
        assert_eq!(format_thousands(912_340), "912,340");
        assert_eq!(format_thousands(i64::MAX), "9,223,372,036,854,775,807");
        assert_eq!(format_thousands(-1_000), "-1,000");
    }

    #[test]
    fn reveal_alpha_is_zero_before_slot() {
        assert_eq!(reveal_alpha(59.0, 60.0, 1.0), 0.0);
    }

    #[test]
    fn reveal_alpha_is_outquint_front_loaded() {
        // OutQuint at t=0.5 is 1 - 0.5^5 = 0.96875 — well past linear.
        let a = reveal_alpha(FADE_DURATION_MS * 0.5, 0.0, 1.0);
        assert!(a > 0.9, "expected front-loaded ease, got {a}");
    }

    #[test]
    fn reveal_alpha_caps_at_target() {
        assert_eq!(reveal_alpha(10_000.0, 0.0, 0.5), 0.5);
    }

    #[test]
    fn reveal_state_new_totals_last_slot_plus_fade() {
        let s = RevealState::new(13.0);
        assert_eq!(s.total_ms, 13.0 * STAGGER_MS + FADE_DURATION_MS);
        assert!(!s.done);
    }

    #[test]
    fn sync_verb_row_renders_cursor() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(ThemeResource::default());
        world.insert_resource(ResultVerb::Retry);
        world.insert_resource(RevealState {
            elapsed_ms: 2_000.0,
            total_ms: 1_130.0,
            done: true,
        });
        world.insert_resource(ResultDisplaySnapshot(Some(crate::ResultDisplay::default())));
        let t = Theme::default();
        let retry = world
            .spawn((
                VerbLabel(ResultVerb::Retry),
                Text::new(verb_text(ResultVerb::Retry, false, false)),
                TextColor(t.text_secondary),
            ))
            .id();
        let cont = world
            .spawn((
                VerbLabel(ResultVerb::Continue),
                Text::new(verb_text(ResultVerb::Continue, true, false)),
                TextColor(t.accent),
            ))
            .id();
        world.run_system_once(sync_verb_row).expect("sync runs");
        assert_eq!(world.get::<Text>(retry).expect("text").0, "▸ Retry");
        assert_eq!(world.get::<TextColor>(retry).expect("color").0, t.accent);
        assert_eq!(world.get::<Text>(cont).expect("text").0, "  Continue");
        assert_eq!(
            world.get::<TextColor>(cont).expect("color").0,
            t.text_secondary
        );
    }

    #[test]
    fn animate_marks_done_at_timeout() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(RevealState {
            elapsed_ms: 2_000.0,
            total_ms: 1_130.0,
            done: false,
        });
        world
            .run_system_once(animate_staggered_reveal)
            .expect("system runs");
        assert!(world.resource::<RevealState>().done);
    }
}
