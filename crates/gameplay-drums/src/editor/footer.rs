//! Full-width Customize footer chrome: a 1-2 line description of the hovered
//! or keyboard-focused settings row on the left, and the unified device-aware
//! prompt bar on the right. Window-space, tagged `EditorChrome`, spawned on
//! surface open and despawned on close.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use dtx_ui::widget::nav_legend::{
    MouseGesture, PromptAction, PromptBar, PromptBarBundle, PromptDevices, PromptSpec,
    PromptTrigger,
};

use super::EditorOpen;

/// The description of the settings row currently under the cursor. Updated by
/// `panel::update_hovered_desc` on hover; rendered into the footer's left text.
#[derive(Resource, Default)]
pub struct HoveredDesc(pub String);

/// Transient save-failure banner shown in the footer's description slot.
#[derive(Resource, Default)]
pub struct EditorSaveError {
    pub message: Option<String>,
    pub until_secs: f64,
}

impl EditorSaveError {
    pub fn set(&mut self, now: f64, message: impl Into<String>) {
        self.message = Some(message.into());
        self.until_secs = now + 4.0;
    }
}

#[derive(Component)]
pub(super) struct FooterRoot;

#[derive(Component)]
struct FooterDescText;

/// The footer's device-aware prompt bar (unified PromptBar chrome).
#[derive(Component)]
struct FooterPromptBar;

/// Hint shown when no layout control is hovered.
const HINT: &str = "Hover a layout control for details.";

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<HoveredDesc>()
        .init_resource::<EditorSaveError>()
        .add_systems(
            Update,
            (
                spawn_footer_on_open.run_if(resource_changed::<EditorOpen>),
                sync_footer_inset,
                (update_footer_desc, sync_footer_prompts).run_if(super::editor_open),
            )
                .run_if(in_state(game_shell::AppState::Performance)),
        )
        .add_systems(OnExit(game_shell::AppState::Performance), despawn_footer);
}

fn sync_footer_inset(
    windows: Query<&Window, With<PrimaryWindow>>,
    mut descriptions: Query<&mut Node, With<FooterDescText>>,
) {
    let Ok(window) = windows.single() else { return };
    let inset = Val::Px(super::chrome::left_panel_width(window.width()));
    for mut node in &mut descriptions {
        if node.margin.left != inset {
            node.margin.left = inset;
        }
    }
}

/// Device-aware footer prompts. Keyboard chips render the configured system
/// bindings; MIDI-kit chips render the bound pad names for the current nav
/// level (the old pad legend); mouse gets its gesture prompts. `Ctrl+S` has no
/// `SystemVerb`/`PromptTrigger` form, so it stays a static chip next to the bar.
fn editor_prompt_spec(level: &super::keyboard_nav::NavLevel) -> PromptSpec {
    use super::keyboard_nav::NavLevel;
    use game_shell::SystemVerb;
    let keyboard = PromptDevices::KEYBOARD;
    let midi = PromptDevices::MIDI_KIT;
    let mouse = PromptDevices::MOUSE;
    let mut actions = vec![
        PromptAction::new(
            "Row",
            [
                PromptTrigger::Verb(SystemVerb::NavigateUp),
                PromptTrigger::Verb(SystemVerb::NavigateDown),
            ],
        )
        .with_devices(keyboard),
        PromptAction::new(
            "Adjust",
            [
                PromptTrigger::Verb(SystemVerb::NavigateLeft),
                PromptTrigger::Verb(SystemVerb::NavigateRight),
            ],
        )
        .with_devices(keyboard),
        PromptAction::new(
            "Tab",
            [
                PromptTrigger::Verb(SystemVerb::PreviousPage),
                PromptTrigger::Verb(SystemVerb::NextPage),
            ],
        )
        .with_devices(keyboard),
        PromptAction::new("Peek", [PromptTrigger::Key(KeyCode::Tab)]).with_devices(keyboard),
        PromptAction::new("Close", [PromptTrigger::Verb(SystemVerb::Back)]).with_devices(keyboard),
    ];
    let midi_actions: [(&'static str, SystemVerb); 4] = match level {
        NavLevel::Rail => [
            ("Prev Tab", SystemVerb::NavigateUp),
            ("Next Tab", SystemVerb::NavigateDown),
            ("Enter", SystemVerb::Confirm),
            ("Close", SystemVerb::Back),
        ],
        NavLevel::Rows => [
            ("Up", SystemVerb::NavigateUp),
            ("Down", SystemVerb::NavigateDown),
            ("Adjust", SystemVerb::Confirm),
            ("Tabs", SystemVerb::Back),
        ],
        NavLevel::Adjust { .. } => [
            ("−", SystemVerb::NavigateUp),
            ("+", SystemVerb::NavigateDown),
            ("Confirm", SystemVerb::Confirm),
            ("Cancel", SystemVerb::Back),
        ],
    };
    actions.extend(
        midi_actions
            .map(|(text, verb)| PromptAction::new(text, [PromptTrigger::Verb(verb)]).with_devices(midi)),
    );
    actions.extend([
        PromptAction::new("Select", [PromptTrigger::Mouse(MouseGesture::Click)])
            .with_devices(mouse),
        PromptAction::new("Move", [PromptTrigger::Mouse(MouseGesture::Drag)]).with_devices(mouse),
    ]);
    PromptSpec::new(actions)
}

/// The MIDI-kit verb labels depend on the nav level; refresh the bar spec when
/// the level changes.
fn sync_footer_prompts(
    level: Res<super::keyboard_nav::NavLevel>,
    mut bars: Query<&mut PromptBar, With<FooterPromptBar>>,
) {
    if !level.is_changed() {
        return;
    }
    let spec = editor_prompt_spec(&level);
    for mut bar in &mut bars {
        if bar.spec != spec {
            bar.spec = spec.clone();
        }
    }
}

/// Left-hand text: the hovered row's description, or a hint if none.
fn desc_text(desc: &HoveredDesc) -> String {
    if desc.0.is_empty() {
        HINT.to_string()
    } else {
        desc.0.clone()
    }
}

/// Rebuild the footer when the editor opens/closes.
fn spawn_footer_on_open(
    mut commands: Commands,
    open: Res<EditorOpen>,
    desc: Res<HoveredDesc>,
    level: Res<super::keyboard_nav::NavLevel>,
    theme: Res<dtx_ui::ThemeResource>,
    existing: Query<Entity, With<FooterRoot>>,
) {
    for e in &existing {
        commands.entity(e).despawn();
    }
    if !open.0 {
        return;
    }
    let t = theme.0;
    let root = commands
        .spawn((
            FooterRoot,
            super::picking::EditorChrome,
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(0.0),
                left: Val::Px(0.0),
                width: Val::Percent(100.0),
                min_height: Val::Px(super::chrome::FOOTER_HEIGHT),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                padding: UiRect::horizontal(Val::Px(16.0)),
                column_gap: Val::Px(12.0),
                ..default()
            },
            BackgroundColor(t.panel_bg),
            GlobalZIndex(crate::ui_z::EDITOR_CHROME),
        ))
        .id();

    commands.entity(root).with_children(|p| {
        p.spawn((
            FooterDescText,
            Text::new(desc_text(&desc)),
            dtx_ui::theme::Theme::font(12.0),
            dtx_ui::SemanticText(dtx_ui::TypographyRole::Hint),
            TextColor(t.text_primary),
            Node {
                margin: UiRect::left(Val::Px(super::chrome::LEFT_PANEL_WIDTH)),
                // Take the leftover width so the text wraps as sentences,
                // not one squeezed word per line.
                flex_grow: 1.0,
                flex_shrink: 1.0,
                flex_basis: Val::Px(0.0),
                min_width: Val::Px(160.0),
                ..default()
            },
        ));
        // Shrinkable (default flex_shrink) so the prompt bar wraps its chips
        // instead of clipping off the right window edge at narrow widths.
        p.spawn(Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: Val::Px(12.0),
            ..default()
        })
        .with_children(|right| {
            let mut bar = PromptBarBundle::new(editor_prompt_spec(&level));
            bar.node.width = Val::Auto;
            bar.node.margin = UiRect::default();
            bar.node.justify_content = JustifyContent::FlexEnd;
            right.spawn((FooterPromptBar, bar));
            // Ctrl+S has no SystemVerb; static chip in the prompt style.
            right
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(4.0),
                    // The static chip must stay intact; the wrapping prompt
                    // bar absorbs the shrink instead.
                    flex_shrink: 0.0,
                    ..default()
                })
                .with_children(|cell| {
                    cell.spawn((
                        Node {
                            padding: UiRect::axes(Val::Px(5.0), Val::Px(1.0)),
                            ..default()
                        },
                        BackgroundColor(super::chrome::CHIP_BG),
                        children![(
                            Text::new("Ctrl+S"),
                            dtx_ui::theme::Theme::font(
                                dtx_ui::Typography.base_px(dtx_ui::TypographyRole::Prompt)
                            ),
                            dtx_ui::SemanticText(dtx_ui::TypographyRole::Prompt),
                            TextColor(t.text_primary),
                        )],
                    ));
                    cell.spawn((
                        Text::new("Save Layout"),
                        dtx_ui::theme::Theme::font(
                            dtx_ui::Typography.base_px(dtx_ui::TypographyRole::Prompt)
                        ),
                        dtx_ui::SemanticText(dtx_ui::TypographyRole::Prompt),
                        TextColor(t.text_secondary),
                    ));
                });
        });
    });
}

/// Who already drives a source a system capture refused — a lane, or the other
/// system verb.
fn refusal_owner(refusal: super::bindings_capture::Refusal) -> &'static str {
    use super::bindings_capture::Refusal;
    match refusal {
        Refusal::Lane(ch) => ch.short_name().unwrap_or("a lane"),
        Refusal::Verb(verb) => verb.label(),
    }
}

/// Footer text while a capture is armed; None outside capture.
pub fn capture_footer_text(state: &super::bindings_capture::CaptureState) -> Option<String> {
    use super::bindings_capture::CaptureState;
    match state {
        CaptureState::Idle => None,
        CaptureState::Keyboard(channel) => Some(format!(
            "Press a key for {} — Esc cancels",
            channel.short_name().unwrap_or("channel")
        )),
        CaptureState::Midi(channel) => Some(format!(
            "Hit a pad for {} — Esc cancels",
            channel.short_name().unwrap_or("channel")
        )),
        // Refusal first: it must win over the plain "press a key/hit a pad" line.
        CaptureState::SystemKey {
            refused: Some(refusal),
            ..
        }
        | CaptureState::SystemMidi {
            refused: Some(refusal),
            ..
        } => Some(format!(
            "{} already drives that input — pick another",
            refusal_owner(*refusal)
        )),
        CaptureState::SystemKey { verb, .. } => {
            Some(format!("Press a key for {} — Esc cancels", verb.label()))
        }
        CaptureState::SystemMidi { verb, .. } => {
            Some(format!("Hit a pad for {} — Esc cancels", verb.label()))
        }
        CaptureState::KeyArrived { owners, .. } | CaptureState::MidiArrived { owners, .. }
            if owners.is_empty() =>
        {
            Some("Enter confirm · Esc cancel".to_string())
        }
        CaptureState::KeyArrived { .. } | CaptureState::MidiArrived { .. } => {
            Some("Enter confirm · ←→ shared/move · Esc cancel".to_string())
        }
    }
}

/// Key-hint line for the focused kit-tab level; None = fall through to the
/// hover description. Sits below capture text and the save-error banner in
/// the footer's priority chain.
pub fn nav_hint_text(
    tab: game_shell::CustomizeTab,
    controls: super::controls_panel::ControlsFocus,
    lanes: super::lanes_panel::LanesFocus,
) -> Option<&'static str> {
    use super::controls_panel::ControlsFocus;
    use super::lanes_panel::LanesFocus;
    match tab {
        game_shell::CustomizeTab::Controls if controls == ControlsFocus::Rows => {
            Some("Enter capture · Bksp remove")
        }
        game_shell::CustomizeTab::Lanes => match lanes {
            LanesFocus::Rows => Some("↑↓ select · Shift+↑↓ reorder · Enter detail"),
            LanesFocus::Detail => Some("←→ width · Shift ×4 · Esc back"),
            LanesFocus::TabBar => None,
        },
        _ => None,
    }
}

/// Detail text for the keyboard-focused control — the same description the
/// footer shows on hover, so keyboard users aren't left with nothing. None
/// while focus sits on the tab bar or on tabs without focused-row details.
pub fn focused_desc(
    tab: game_shell::CustomizeTab,
    level: &super::keyboard_nav::NavLevel,
    row: usize,
) -> Option<&'static str> {
    if matches!(level, super::keyboard_nav::NavLevel::Rail) {
        return None;
    }
    if tab == game_shell::CustomizeTab::Widgets {
        return Some("↑↓ select widget · Esc back");
    }
    if !tab.is_settings() {
        return None;
    }
    crate::editor::settings_data::settings_items(tab)
        .get(row)
        .map(|item| item.description)
}

/// Refresh the left-hand description when the hovered row, capture state,
/// focused nav level or save-error banner changes. Priority: armed capture >
/// save-error banner > nav key hint > keyboard-focused-row description >
/// hover description. The banner shows in `chrome::ERR` red until it expires,
/// then the normal description (and color) is restored.
#[allow(clippy::too_many_arguments)]
fn update_footer_desc(
    desc: Res<HoveredDesc>,
    capture: Res<super::bindings_capture::CaptureState>,
    active: Res<super::tabs::ActiveTab>,
    controls_focus: Res<super::controls_panel::ControlsFocus>,
    lanes_focus: Res<super::lanes_panel::LanesFocus>,
    focused_row: Res<super::keyboard_nav::FocusedRow>,
    level: Res<super::keyboard_nav::NavLevel>,
    time: Res<Time>,
    theme: Res<dtx_ui::ThemeResource>,
    mut err: ResMut<EditorSaveError>,
    mut q: Query<(&mut Text, &mut TextColor), With<FooterDescText>>,
) {
    if !desc.is_changed()
        && !capture.is_changed()
        && !active.is_changed()
        && !controls_focus.is_changed()
        && !lanes_focus.is_changed()
        && !focused_row.is_changed()
        && !level.is_changed()
        && err.message.is_none()
    {
        return;
    }
    if err.message.is_some() && time.elapsed_secs_f64() >= err.until_secs {
        err.message = None;
    }
    let (line, color) = if let Some(cap) = capture_footer_text(&capture) {
        (cap, theme.0.text_primary)
    } else if let Some(msg) = &err.message {
        (msg.clone(), super::chrome::ERR)
    } else if let Some(hint) = nav_hint_text(active.0, *controls_focus, *lanes_focus) {
        (hint.to_string(), theme.0.text_primary)
    } else if let Some(focused) = focused_desc(active.0, &level, focused_row.0) {
        (focused.to_string(), theme.0.text_primary)
    } else {
        (desc_text(&desc), theme.0.text_primary)
    };
    for (mut text, mut text_color) in &mut q {
        if text.0 != line {
            text.0 = line.clone();
        }
        if text_color.0 != color {
            text_color.0 = color;
        }
    }
}

/// Despawn the footer when leaving Performance (song-ended-mid-edit path).
fn despawn_footer(mut commands: Commands, existing: Query<Entity, With<FooterRoot>>) {
    for e in &existing {
        commands.entity(e).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::controls_panel::ControlsFocus;
    use crate::editor::lanes_panel::LanesFocus;
    use game_shell::CustomizeTab;

    #[test]
    fn nav_hints_cover_controls_rows_and_lanes_levels() {
        // Controls: hint only at Rows.
        assert_eq!(
            nav_hint_text(
                CustomizeTab::Controls,
                ControlsFocus::Rows,
                LanesFocus::TabBar
            ),
            Some("Enter capture · Bksp remove")
        );
        assert_eq!(
            nav_hint_text(
                CustomizeTab::Controls,
                ControlsFocus::SegmentSelector,
                LanesFocus::TabBar
            ),
            None
        );
        // Lanes: per-level hints.
        assert_eq!(
            nav_hint_text(CustomizeTab::Lanes, ControlsFocus::TabBar, LanesFocus::Rows),
            Some("↑↓ select · Shift+↑↓ reorder · Enter detail")
        );
        assert_eq!(
            nav_hint_text(
                CustomizeTab::Lanes,
                ControlsFocus::TabBar,
                LanesFocus::Detail
            ),
            Some("←→ width · Shift ×4 · Esc back")
        );
        assert_eq!(
            nav_hint_text(
                CustomizeTab::Lanes,
                ControlsFocus::TabBar,
                LanesFocus::TabBar
            ),
            None
        );
        // Other tabs: never.
        assert_eq!(
            nav_hint_text(
                CustomizeTab::Gameplay,
                ControlsFocus::Rows,
                LanesFocus::Detail
            ),
            None
        );
    }

    #[test]
    fn footer_prompt_spec_covers_all_devices_and_levels() {
        use crate::editor::keyboard_nav::NavLevel;
        use dtx_ui::widget::nav_legend::{render_prompt_items, PromptDevice};
        let profiles = dtx_input::ActiveInputProfiles::default();

        let rail = editor_prompt_spec(&NavLevel::Rail);
        let kb = render_prompt_items(&rail, PromptDevice::Keyboard, &profiles);
        assert!(kb.iter().any(|item| item.text == "Close"));
        assert!(kb
            .iter()
            .any(|item| item.text == "Peek" && item.binding == "Tab"));
        let midi = render_prompt_items(&rail, PromptDevice::MidiKit, &profiles);
        assert_eq!(
            midi.iter().map(|item| item.text).collect::<Vec<_>>(),
            vec!["Prev Tab", "Next Tab", "Enter", "Close"],
        );

        let adjust = editor_prompt_spec(&NavLevel::Adjust {
            saved: Box::new(dtx_config::Config::default()),
        });
        let midi = render_prompt_items(&adjust, PromptDevice::MidiKit, &profiles);
        assert_eq!(
            midi.iter().map(|item| item.text).collect::<Vec<_>>(),
            vec!["−", "+", "Confirm", "Cancel"],
        );

        let mouse = render_prompt_items(&rail, PromptDevice::Mouse, &profiles);
        assert!(mouse
            .iter()
            .any(|item| item.text == "Select" && item.binding == "Click"));
    }

    #[test]
    fn focused_desc_surfaces_settings_row_details_without_hover() {
        use crate::editor::keyboard_nav::NavLevel;
        // Tab bar focus: hover text owns the slot.
        assert_eq!(focused_desc(CustomizeTab::Gameplay, &NavLevel::Rail, 0), None);
        // Row focus: the same description hover shows.
        let items = crate::editor::settings_data::settings_items(CustomizeTab::Gameplay);
        assert_eq!(
            focused_desc(CustomizeTab::Gameplay, &NavLevel::Rows, 0),
            Some(items[0].description),
        );
        // Widgets list focus gets its nav hint; kit tabs fall through.
        assert!(focused_desc(CustomizeTab::Widgets, &NavLevel::Rows, 0).is_some());
        assert_eq!(focused_desc(CustomizeTab::Lanes, &NavLevel::Rows, 0), None);
    }
}
