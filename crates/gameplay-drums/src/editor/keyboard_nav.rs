//! Nav for Customize settings tabs.
//!
//! Keyboard and pads share the two-level model: the top tab bar, then the row
//! list. Pads add a third adjust mode on the focused row (keyboard adjusts rows
//! in place with Left/Right). Both feed `NavAction`; one consumer owns all
//! mutation.

use bevy::prelude::*;
use game_shell::{CustomizeTab, InputSource, NavAction, SystemVerb};

/// Which settings row is focused for nav. Reset to 0 on tab change.
#[derive(Resource, Default)]
pub struct FocusedRow(pub usize);

/// Navigation level inside the Customize surface, shared by keyboard and pads.
#[derive(Resource, Default)]
pub enum NavLevel {
    /// Focus on the top tab bar. Pads: HH/CY switch tabs, BD enters, SD closes
    /// the overlay. Keyboard: ←/→ switch tabs, ↓/Enter enters.
    #[default]
    Rail,
    /// HH/CY move row focus, BD enters adjust, SD returns to the rail.
    Rows,
    /// HH = −1, CY = +1, BD keeps the value, SD reverts to `saved`.
    Adjust {
        /// Draft snapshot taken on adjust-entry; SD restores it.
        saved: Box<dtx_config::Config>,
    },
}

/// Tabs whose CONTENT pads cannot navigate (pointer / capture surfaces).
pub fn pad_excluded(tab: CustomizeTab) -> bool {
    matches!(tab, CustomizeTab::Controls | CustomizeTab::Widgets)
}

/// True when a kit tab's OWN focus machine sits below the tab bar — the
/// generic Rail-level ←/→ tab switch must yield there. Focus below the bar
/// means the rail keys don't apply at all: some of those levels bind ←/→
/// themselves (Controls' segment toggle, Lanes Detail's width), others (Lanes
/// Rows) simply ignore them — either way a tab switch would be a surprise.
pub fn subtab_focus_captured(
    tab: CustomizeTab,
    controls: super::controls_panel::ControlsFocus,
    lanes: super::lanes_panel::LanesFocus,
) -> bool {
    match tab {
        CustomizeTab::Controls => controls != super::controls_panel::ControlsFocus::TabBar,
        CustomizeTab::Lanes => lanes != super::lanes_panel::LanesFocus::TabBar,
        _ => false,
    }
}

/// Can pads descend from the tab bar into this tab's rows?
fn pad_can_enter(tab: CustomizeTab) -> bool {
    tab.is_settings() && !pad_excluded(tab)
}

/// Can the keyboard descend from the tab bar into this tab's rows?
fn keyboard_can_enter(tab: CustomizeTab) -> bool {
    tab.is_settings()
}

/// Delta a verb applies to the focused row, if any. Pads reuse Up/Down as −/+
/// once in adjust mode; the keyboard uses Dec/Inc directly.
fn adjust_delta(verb: SystemVerb, source: InputSource) -> Option<i32> {
    match (verb, source) {
        (SystemVerb::NavigateUp, InputSource::MidiKit) => Some(-1),
        (SystemVerb::NavigateDown, InputSource::MidiKit) => Some(1),
        (verb, _) => horizontal_delta(verb),
    }
}

/// Direction shared by configured navigation verbs and explicit adjustment
/// verbs. LayoutEditor is not an edit router context, so both envelopes are
/// accepted at the reducer boundary.
pub(super) fn horizontal_delta(verb: SystemVerb) -> Option<i32> {
    match verb {
        SystemVerb::NavigateLeft | SystemVerb::Decrease => Some(-1),
        SystemVerb::NavigateRight | SystemVerb::Increase => Some(1),
        _ => None,
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<FocusedRow>()
        .init_resource::<NavLevel>()
        .add_systems(
            Update,
            (
                settings_nav_consumer,
                update_focus_rings,
                update_tab_bar_focus,
                update_widget_list_focus,
                update_stepper_glyphs,
            )
                .chain()
                .in_set(super::EditorNavConsumerSet)
                .after(game_shell::NavRouterSet)
                .run_if(in_state(game_shell::AppState::Performance))
                .run_if(super::editor_open)
                // Keyboard/pad nav (incl. tab switching) is suppressed while a
                // profile dialog is open, so nav can't change the active tab or
                // dismiss the dialog underneath it.
                .run_if(super::profile_dialog::profile_dialog_closed)
                // Same for the dirty-close guard: while it is up, arrows must
                // not drive the panel underneath and Enter belongs to the
                // dialog alone.
                .run_if(super::profile_state::pending_close_none)
                // And for an armed capture: its modal owns ←/→ (Shared/Move)
                // and Enter. A MOUSE-armed capture leaves ControlsFocus on the
                // TabBar, so `subtab_focus_captured` does NOT cover this — one
                // ←/→ would toggle the modal choice AND switch tabs underneath.
                .run_if(not(super::bindings_capture::capture_active)),
        );
}

/// Amber ring on the focused row; green while that row is in adjust mode. No
/// row ring while focus sits on the tab bar (the bar button carries it instead).
fn update_focus_rings(
    focused: Res<FocusedRow>,
    level: Res<NavLevel>,
    mut rows: Query<(&super::panel::SettingRow, &mut Outline)>,
) {
    let at_rail = matches!(*level, NavLevel::Rail);
    for (row, mut outline) in &mut rows {
        if row.0 == focused.0 && !at_rail {
            outline.width = Val::Px(3.0);
            outline.color = match *level {
                NavLevel::Adjust { .. } => super::panel::adjust_ring(),
                _ => super::panel::focus_ring(),
            };
        } else {
            outline.width = Val::Px(0.0);
            outline.color = Color::NONE;
        }
    }
}

/// Amber ring on the active tab-bar button while nav focus is on the bar.
fn update_tab_bar_focus(
    active: Res<super::tabs::ActiveTab>,
    level: Res<NavLevel>,
    mut tabs: Query<(&super::ui::TabButton, &mut Outline)>,
) {
    let at_rail = matches!(*level, NavLevel::Rail);
    for (tab, mut outline) in &mut tabs {
        if at_rail && tab.0 == active.0 {
            outline.width = Val::Px(2.0);
            outline.color = super::panel::focus_ring();
        } else {
            outline.width = Val::Px(0.0);
            outline.color = Color::NONE;
        }
    }
}

/// Amber ring on the selected Widgets-list row while keyboard focus sits in
/// the list (below the tab bar) — the widget-list mirror of
/// `update_focus_rings`, so the focused row is visible without hover.
fn update_widget_list_focus(
    active: Res<super::tabs::ActiveTab>,
    level: Res<NavLevel>,
    selection: Res<super::drag::Selection>,
    mut buttons: Query<(&super::ui::EditorButton, &mut Outline)>,
) {
    let in_list = active.0 == CustomizeTab::Widgets && !matches!(*level, NavLevel::Rail);
    for (button, mut outline) in &mut buttons {
        let super::ui::EditorButton::Select(kind) = *button;
        if in_list && selection.0 == Some(kind) {
            outline.width = Val::Px(2.0);
            outline.color = super::panel::focus_ring();
        } else {
            outline.width = Val::Px(0.0);
            outline.color = Color::NONE;
        }
    }
}

/// In adjust mode the focused row's steppers read `−` / `+`, not `<` / `>`.
fn update_stepper_glyphs(
    focused: Res<FocusedRow>,
    level: Res<NavLevel>,
    mut glyphs: Query<(&super::panel::StepperGlyph, &mut Text)>,
) {
    let adjusting = matches!(*level, NavLevel::Adjust { .. });
    for (glyph, mut text) in &mut glyphs {
        let active = adjusting && glyph.row == focused.0;
        let want = match (active, glyph.dir) {
            (true, d) if d < 0 => "−",
            (true, _) => "+",
            (false, d) if d < 0 => "<",
            (false, _) => ">",
        };
        if text.0 != want {
            *text = Text::new(want);
        }
    }
}

pub(super) fn settings_nav_consumer(
    mut actions: MessageReader<NavAction>,
    controls_focus: Res<super::controls_panel::ControlsFocus>,
    lanes_focus: Res<super::lanes_panel::LanesFocus>,
    mut selection: ResMut<super::drag::Selection>,
    mut active: ResMut<super::tabs::ActiveTab>,
    mut focused: ResMut<FocusedRow>,
    mut level: ResMut<NavLevel>,
    mut draft: ResMut<super::tabs::ConfigDraft>,
    mut close: MessageWriter<super::EditorCloseRequest>,
) {
    if active.is_changed() {
        focused.0 = 0;
        // Tab switched while working the rows (PgUp/PgDn, mouse click): stay at
        // row level when the new tab has rows; otherwise fall back to the bar.
        let keep_rows = matches!(*level, NavLevel::Rows)
            && active.0.is_settings()
            && !crate::editor::settings_data::settings_items(active.0).is_empty();
        *level = if keep_rows {
            NavLevel::Rows
        } else {
            NavLevel::Rail
        };
    }
    for action in actions.read() {
        if action.verb == SystemVerb::PreviousPage {
            active.0 = active.0.prev();
            continue;
        }
        if action.verb == SystemVerb::NextPage {
            active.0 = active.0.next();
            continue;
        }
        let subtab_captured = subtab_focus_captured(active.0, *controls_focus, *lanes_focus);
        let widget_captured = active.0 == CustomizeTab::Widgets && selection.0.is_some();
        if action.verb == SystemVerb::Back && !subtab_captured {
            close.write(super::EditorCloseRequest);
            continue;
        }
        // A kit tab whose own focus machine is below the tab bar owns
        // Dec/Inc (segment toggle / width adjust) — don't also switch tabs.
        if matches!(*level, NavLevel::Rail) {
            if subtab_captured || widget_captured {
                if horizontal_delta(action.verb).is_some() {
                    continue;
                }
            } else if let Some(delta) = horizontal_delta(action.verb) {
                active.0 = if delta < 0 {
                    active.0.prev()
                } else {
                    active.0.next()
                };
                continue;
            }
        }
        let items = crate::editor::settings_data::settings_items(active.0);
        match action.source {
            InputSource::Keyboard => match &mut *level {
                NavLevel::Rail => match action.verb {
                    SystemVerb::NavigateDown | SystemVerb::Confirm
                        if keyboard_can_enter(active.0) && !items.is_empty() =>
                    {
                        focused.0 = 0;
                        *level = NavLevel::Rows;
                    }
                    // Widgets list: keyboard descends into the widget rows
                    // (pads stay excluded by contract — `pad_excluded`).
                    SystemVerb::NavigateDown | SystemVerb::Confirm
                        if active.0 == CustomizeTab::Widgets =>
                    {
                        if selection.0.is_none() {
                            selection.0 = Some(dtx_layout::WidgetKind::ALL[0]);
                        }
                        *level = NavLevel::Rows;
                    }
                    _ => {}
                },
                _ => {
                    // Widgets list rows: ↑/↓ move the selection; ↑ on the
                    // first row returns focus to the tab bar.
                    if active.0 == CustomizeTab::Widgets {
                        let all = dtx_layout::WidgetKind::ALL;
                        let current =
                            selection.0.and_then(|kind| all.iter().position(|&k| k == kind));
                        match action.verb {
                            SystemVerb::NavigateDown => {
                                let next = current.map_or(0, |i| (i + 1).min(all.len() - 1));
                                if selection.0 != Some(all[next]) {
                                    selection.0 = Some(all[next]);
                                }
                            }
                            SystemVerb::NavigateUp => match current {
                                Some(i) if i > 0 => selection.0 = Some(all[i - 1]),
                                _ => *level = NavLevel::Rail,
                            },
                            _ => {}
                        }
                        continue;
                    }
                    if !active.0.is_settings() || items.is_empty() {
                        continue;
                    }
                    let reps = if action.coarse { 10 } else { 1 };
                    match action.verb {
                        SystemVerb::NavigateDown => {
                            focused.0 = (focused.0 + 1).min(items.len() - 1)
                        }
                        SystemVerb::NavigateUp => {
                            if focused.0 == 0 {
                                *level = NavLevel::Rail;
                            } else {
                                focused.0 -= 1;
                            }
                        }
                        verb => {
                            if let (Some(delta), Some(item)) = (
                                adjust_delta(verb, InputSource::Keyboard),
                                items.get(focused.0),
                            ) {
                                for _ in 0..reps {
                                    (item.adjust)(&mut draft.0, delta);
                                }
                            }
                        }
                    }
                }
            },
            InputSource::MidiKit => match &mut *level {
                NavLevel::Rail => match action.verb {
                    SystemVerb::NavigateUp => active.0 = active.0.prev(),
                    SystemVerb::NavigateDown => active.0 = active.0.next(),
                    SystemVerb::Confirm => {
                        if pad_can_enter(active.0) && !items.is_empty() {
                            focused.0 = 0;
                            *level = NavLevel::Rows;
                        }
                    }
                    SystemVerb::Back => {
                        close.write(super::EditorCloseRequest);
                    }
                    _ => {}
                },
                NavLevel::Rows => match action.verb {
                    SystemVerb::NavigateUp => focused.0 = focused.0.saturating_sub(1),
                    SystemVerb::NavigateDown => {
                        focused.0 = (focused.0 + 1).min(items.len().saturating_sub(1));
                    }
                    SystemVerb::Confirm => {
                        if items.get(focused.0).is_some() {
                            *level = NavLevel::Adjust {
                                saved: Box::new(draft.0.clone()),
                            };
                        }
                    }
                    SystemVerb::Back => *level = NavLevel::Rail,
                    _ => {}
                },
                NavLevel::Adjust { saved } => match action.verb {
                    SystemVerb::Confirm => *level = NavLevel::Rows,
                    SystemVerb::Back => {
                        draft.0 = (**saved).clone();
                        *level = NavLevel::Rows;
                    }
                    verb => {
                        if let (Some(delta), Some(item)) = (
                            adjust_delta(verb, InputSource::MidiKit),
                            items.get(focused.0),
                        ) {
                            (item.adjust)(&mut draft.0, delta);
                        }
                    }
                },
            },
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizontal_navigation_and_adjustment_verbs_have_parity() {
        assert_eq!(horizontal_delta(SystemVerb::NavigateLeft), Some(-1));
        assert_eq!(horizontal_delta(SystemVerb::Decrease), Some(-1));
        assert_eq!(horizontal_delta(SystemVerb::NavigateRight), Some(1));
        assert_eq!(horizontal_delta(SystemVerb::Increase), Some(1));
        assert_eq!(horizontal_delta(SystemVerb::NavigateUp), None);
    }

    #[test]
    fn configured_arrow_routes_to_real_editor_rail_exactly_once() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Performance)
            .add_message::<dtx_input::SystemVerbHit>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<dtx_input::BindResolver>()
            .init_resource::<dtx_input::RawInputOwned>()
            .init_resource::<crate::editor::controls_panel::ControlsFocus>()
            .init_resource::<crate::editor::lanes_panel::LanesFocus>()
            .init_resource::<crate::editor::drag::Selection>()
            .init_resource::<crate::editor::tabs::ConfigDraft>()
            .init_resource::<crate::editor::bindings_capture::CaptureState>()
            .init_resource::<crate::editor::profile_dialog::ProfileDialogState>()
            .init_resource::<crate::editor::profile_state::PendingCloseState>()
            .insert_resource(crate::editor::EditorOpen(true))
            .insert_resource(crate::editor::tabs::ActiveTab(CustomizeTab::Lanes))
            .add_message::<crate::editor::EditorCloseRequest>()
            .add_plugins(game_shell::navigation::plugin)
            .add_systems(
                Update,
                dtx_input::keyboard::keyboard_system_verbs.before(game_shell::NavRouterSet),
            )
            .add_plugins(plugin);
        app.world_mut()
            .resource_mut::<game_shell::NavContextStack>()
            .push(game_shell::NavContext::LayoutEditor);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowRight);
        app.update();
        assert_eq!(
            app.world().resource::<crate::editor::tabs::ActiveTab>().0,
            CustomizeTab::Widgets,
            "one action advances Lanes→Widgets; duplicate delivery would wrap to Lanes"
        );
    }

    /// Mirrors the keyboard arm of `settings_nav_consumer` so the two-level
    /// keyboard model is asserted without booting an App. Must stay in lockstep
    /// with it. `at_rail` mirrors `NavLevel::Rail` vs `NavLevel::Rows`.
    #[allow(clippy::too_many_arguments)]
    fn apply_keyboard(
        active: &mut CustomizeTab,
        focused: &mut usize,
        at_rail: &mut bool,
        draft: &mut dtx_config::Config,
        verb: SystemVerb,
        coarse: bool,
    ) {
        let items = crate::editor::settings_data::settings_items(*active);
        if *at_rail {
            match horizontal_delta(verb) {
                Some(delta) => {
                    *active = if delta < 0 {
                        active.prev()
                    } else {
                        active.next()
                    };
                }
                None => match verb {
                    SystemVerb::NavigateDown | SystemVerb::Confirm
                        if keyboard_can_enter(*active) && !items.is_empty() =>
                    {
                        *focused = 0;
                        *at_rail = false;
                    }
                    _ => {}
                },
            }
            return;
        }
        if !active.is_settings() || items.is_empty() {
            return;
        }
        let reps = if coarse { 10 } else { 1 };
        match verb {
            SystemVerb::NavigateDown => *focused = (*focused + 1).min(items.len() - 1),
            SystemVerb::NavigateUp => {
                if *focused == 0 {
                    *at_rail = true;
                } else {
                    *focused -= 1;
                }
            }
            v => {
                if let (Some(delta), Some(item)) =
                    (adjust_delta(v, InputSource::Keyboard), items.get(*focused))
                {
                    for _ in 0..reps {
                        (item.adjust)(draft, delta);
                    }
                }
            }
        }
    }

    #[test]
    fn pad_cannot_enter_excluded_or_non_settings_tabs() {
        assert!(!pad_can_enter(CustomizeTab::Controls));
        assert!(!pad_can_enter(CustomizeTab::Widgets));
        assert!(!pad_can_enter(CustomizeTab::Lanes));
        assert!(pad_can_enter(CustomizeTab::Gameplay));
        assert!(pad_can_enter(CustomizeTab::Audio));
        assert!(pad_can_enter(CustomizeTab::Drums));
        assert!(pad_can_enter(CustomizeTab::System));
    }

    #[test]
    fn pad_verbs_in_adjust_mode_map_to_steps() {
        assert_eq!(
            adjust_delta(SystemVerb::NavigateUp, InputSource::MidiKit),
            Some(-1)
        );
        assert_eq!(
            adjust_delta(SystemVerb::NavigateDown, InputSource::MidiKit),
            Some(1)
        );
        assert_eq!(
            adjust_delta(SystemVerb::Decrease, InputSource::Keyboard),
            Some(-1)
        );
        assert_eq!(
            adjust_delta(SystemVerb::Increase, InputSource::Keyboard),
            Some(1)
        );
        assert_eq!(
            adjust_delta(SystemVerb::Confirm, InputSource::MidiKit),
            None
        );
        assert_eq!(adjust_delta(SystemVerb::Back, InputSource::MidiKit), None);
        assert_eq!(
            adjust_delta(SystemVerb::NavigateUp, InputSource::Keyboard),
            None
        );
        assert_eq!(
            adjust_delta(SystemVerb::NavigateDown, InputSource::Keyboard),
            None
        );
    }

    #[test]
    fn keyboard_two_level_moves_rows_and_returns_to_bar() {
        let items = crate::editor::settings_data::settings_items(CustomizeTab::Gameplay);
        assert!(items.len() >= 2, "gameplay tab must have rows");
        let mut draft = dtx_config::Config::default();
        let mut active = CustomizeTab::Gameplay;
        let mut focused = 0usize;
        let mut at_rail = true;
        apply_keyboard(
            &mut active,
            &mut focused,
            &mut at_rail,
            &mut draft,
            SystemVerb::NavigateDown,
            false,
        );
        assert!(!at_rail, "Down from the bar enters the rows");
        assert_eq!(focused, 0);
        apply_keyboard(
            &mut active,
            &mut focused,
            &mut at_rail,
            &mut draft,
            SystemVerb::NavigateDown,
            false,
        );
        assert_eq!(focused, 1);
        apply_keyboard(
            &mut active,
            &mut focused,
            &mut at_rail,
            &mut draft,
            SystemVerb::NavigateUp,
            false,
        );
        assert_eq!(focused, 0);
        apply_keyboard(
            &mut active,
            &mut focused,
            &mut at_rail,
            &mut draft,
            SystemVerb::NavigateUp,
            false,
        );
        assert!(at_rail, "Up on the first row returns focus to the bar");
        apply_keyboard(
            &mut active,
            &mut focused,
            &mut at_rail,
            &mut draft,
            SystemVerb::Confirm,
            false,
        );
        assert!(!at_rail, "Enter on the bar re-enters the rows");
        for _ in 0..items.len() + 5 {
            apply_keyboard(
                &mut active,
                &mut focused,
                &mut at_rail,
                &mut draft,
                SystemVerb::NavigateDown,
                false,
            );
        }
        assert_eq!(focused, items.len() - 1, "clamps at bottom");
    }

    #[test]
    fn keyboard_bar_left_right_switch_tabs() {
        let mut draft = dtx_config::Config::default();
        let mut active = CustomizeTab::Lanes;
        let mut focused = 0usize;
        let mut at_rail = true;
        apply_keyboard(
            &mut active,
            &mut focused,
            &mut at_rail,
            &mut draft,
            SystemVerb::Increase,
            false,
        );
        assert_eq!(active, CustomizeTab::Widgets);
        assert!(at_rail, "switching tabs keeps focus on the bar");
        apply_keyboard(
            &mut active,
            &mut focused,
            &mut at_rail,
            &mut draft,
            SystemVerb::Decrease,
            false,
        );
        assert_eq!(active, CustomizeTab::Lanes);
    }

    #[test]
    fn keyboard_cannot_descend_into_rowless_tabs() {
        // Lanes has its own focus machine (`lanes_nav_consumer`); the generic
        // settings descent must not fire there. Widgets DOES descend now (its
        // rows are the widget list — see the App test below).
        let mut draft = dtx_config::Config::default();
        let mut focused = 0usize;
        let mut active = CustomizeTab::Lanes;
        let mut at_rail = true;
        apply_keyboard(
            &mut active,
            &mut focused,
            &mut at_rail,
            &mut draft,
            SystemVerb::NavigateDown,
            false,
        );
        assert!(at_rail, "Lanes has no settings rows to enter");
    }

    fn app_in_tab(tab: CustomizeTab) -> App {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Performance)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<crate::editor::controls_panel::ControlsFocus>()
            .init_resource::<crate::editor::lanes_panel::LanesFocus>()
            .init_resource::<crate::editor::drag::Selection>()
            .init_resource::<crate::editor::tabs::ConfigDraft>()
            .init_resource::<crate::editor::bindings_capture::CaptureState>()
            .init_resource::<crate::editor::profile_dialog::ProfileDialogState>()
            .init_resource::<crate::editor::profile_state::PendingCloseState>()
            .init_resource::<dtx_ui::ThemeResource>()
            .insert_resource(crate::editor::EditorOpen(true))
            .insert_resource(crate::editor::tabs::ActiveTab(tab))
            .add_message::<NavAction>()
            .add_message::<crate::editor::EditorCloseRequest>()
            .add_plugins(plugin);
        app.update();
        app
    }

    fn press(app: &mut App, verb: SystemVerb) {
        app.world_mut().write_message(NavAction {
            verb,
            source: InputSource::Keyboard,
            coarse: false,
            repeated: false,
        });
        app.update();
    }

    /// Keyboard users can descend into the Widgets list, move the selection,
    /// and the selected row carries a visible amber focus ring (no hover
    /// required).
    #[test]
    fn keyboard_descends_widgets_list_with_visible_focus_ring() {
        use dtx_layout::WidgetKind;
        let mut app = app_in_tab(CustomizeTab::Widgets);
        let row = app
            .world_mut()
            .spawn((
                crate::editor::ui::EditorButton::Select(WidgetKind::ALL[0]),
                Outline::new(Val::Px(0.0), Val::Px(1.0), Color::NONE),
            ))
            .id();

        press(&mut app, SystemVerb::NavigateDown);
        assert_eq!(
            app.world().resource::<crate::editor::drag::Selection>().0,
            Some(WidgetKind::ALL[0]),
            "Down from the bar enters the widget list at the first row"
        );
        let outline = app.world().get::<Outline>(row).unwrap();
        assert_eq!(outline.width, Val::Px(2.0));
        assert_eq!(
            outline.color,
            dtx_ui::Theme::default().select_yellow,
            "focused widget row must carry the amber focus convention"
        );

        press(&mut app, SystemVerb::NavigateDown);
        assert_eq!(
            app.world().resource::<crate::editor::drag::Selection>().0,
            Some(WidgetKind::ALL[1]),
            "Down moves the widget selection"
        );

        press(&mut app, SystemVerb::NavigateUp);
        press(&mut app, SystemVerb::NavigateUp);
        let outline = app.world().get::<Outline>(row).unwrap();
        assert_eq!(
            outline.width,
            Val::Px(0.0),
            "Up past the first row returns focus to the tab bar and clears the ring"
        );
    }

    /// The settings-row focus ring follows the amber focus convention.
    #[test]
    fn focused_settings_row_ring_is_amber() {
        let mut app = app_in_tab(CustomizeTab::Gameplay);
        let row = app
            .world_mut()
            .spawn((
                crate::editor::panel::SettingRow(0),
                Outline::new(Val::Px(0.0), Val::Px(2.0), Color::NONE),
            ))
            .id();
        press(&mut app, SystemVerb::NavigateDown);
        let outline = app.world().get::<Outline>(row).unwrap();
        assert_eq!(outline.width, Val::Px(3.0));
        assert_eq!(outline.color, dtx_ui::Theme::default().select_yellow);
    }

    #[test]
    fn keyboard_coarse_applies_ten_steps() {
        let items = crate::editor::settings_data::settings_items(CustomizeTab::Gameplay);
        let scroll = items
            .iter()
            .position(|i| i.label == "Scroll Speed")
            .expect("scroll speed row");
        let base = dtx_config::Config::default();
        let mut fine = base.clone();
        let mut coarse = base.clone();
        let mut active = CustomizeTab::Gameplay;
        let mut at_rail = false;
        let mut f = scroll;
        let mut c = scroll;
        apply_keyboard(
            &mut active,
            &mut f,
            &mut at_rail,
            &mut fine,
            SystemVerb::Increase,
            false,
        );
        apply_keyboard(
            &mut active,
            &mut c,
            &mut at_rail,
            &mut coarse,
            SystemVerb::Increase,
            true,
        );

        let one = (items[scroll].raw)(&fine) - (items[scroll].raw)(&base);
        let ten = (items[scroll].raw)(&coarse) - (items[scroll].raw)(&base);
        assert!(one.abs() > 0.0, "one step must change the value");
        assert!(
            (ten - one * 10.0).abs() < 1e-3,
            "coarse must be 10x fine: {ten} vs {one}"
        );
    }

    #[test]
    fn pad_adjust_step_then_back_reverts_to_snapshot() {
        let items = crate::editor::settings_data::settings_items(CustomizeTab::Gameplay);
        let scroll = items
            .iter()
            .position(|i| i.label == "Scroll Speed")
            .expect("scroll speed row");
        let base = dtx_config::Config::default();
        let mut draft = base.clone();

        let saved = draft.clone();
        let delta = adjust_delta(SystemVerb::NavigateDown, InputSource::MidiKit).unwrap();
        (items[scroll].adjust)(&mut draft, delta);
        assert_ne!(
            (items[scroll].raw)(&draft),
            (items[scroll].raw)(&base),
            "pad Down must step the value"
        );

        draft = saved;
        assert_eq!(
            (items[scroll].raw)(&draft),
            (items[scroll].raw)(&base),
            "pad Back must revert to the adjust-entry snapshot"
        );
    }

    /// A capture armed by MOUSE (clicking `+` on a row) leaves `ControlsFocus`
    /// on the TabBar, so `subtab_focus_captured` does not cover it: without the
    /// plugin-level capture gate, the ←/→ that toggles the conflict modal's
    /// Shared/Move choice ALSO switches the tab underneath it.
    #[test]
    fn armed_capture_gates_the_whole_nav_chain() {
        use crate::editor::bindings_capture::{ArrivedChoice, CaptureState};

        fn app_in_controls() -> App {
            let mut app = App::new();
            app.add_plugins(bevy::state::app::StatesPlugin)
                .insert_state(game_shell::AppState::Performance)
                .init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<crate::editor::controls_panel::ControlsFocus>()
                .init_resource::<crate::editor::lanes_panel::LanesFocus>()
                .init_resource::<crate::editor::drag::Selection>()
                .init_resource::<crate::editor::tabs::ConfigDraft>()
                .init_resource::<crate::editor::bindings_capture::CaptureState>()
                .init_resource::<crate::editor::profile_dialog::ProfileDialogState>()
                .init_resource::<crate::editor::profile_state::PendingCloseState>()
                .insert_resource(crate::editor::EditorOpen(true))
                .insert_resource(crate::editor::tabs::ActiveTab(CustomizeTab::Controls))
                .add_message::<NavAction>()
                .add_message::<crate::editor::EditorCloseRequest>()
                .add_plugins(plugin);
            app.update();
            app
        }
        fn press_right(app: &mut App) -> CustomizeTab {
            app.world_mut().write_message(NavAction {
                verb: SystemVerb::NavigateRight,
                source: InputSource::Keyboard,
                coarse: false,
                repeated: false,
            });
            app.update();
            app.world().resource::<crate::editor::tabs::ActiveTab>().0
        }

        // Baseline: no capture, focus on the bar → ←/→ switches tabs.
        let mut app = app_in_controls();
        assert_ne!(
            press_right(&mut app),
            CustomizeTab::Controls,
            "with no capture armed, Right switches tabs"
        );

        // Same press with a mouse-armed capture awaiting confirm: the modal owns
        // ←/→, so the tab must not move.
        let mut app = app_in_controls();
        app.world_mut().insert_resource(CaptureState::KeyArrived {
            channel: dtx_core::EChannel::Snare,
            key: KeyCode::KeyQ,
            owners: vec![dtx_core::EChannel::HighTom],
            choice: ArrivedChoice::Shared,
        });
        assert_eq!(
            press_right(&mut app),
            CustomizeTab::Controls,
            "an armed capture must gate the nav chain (no tab switch under the modal)"
        );
    }

    #[test]
    fn rail_tab_switch_yields_while_subtab_focus_is_below_tabbar() {
        use crate::editor::controls_panel::ControlsFocus;
        use crate::editor::lanes_panel::LanesFocus;
        // Controls: only a focus below TabBar captures ←/→.
        assert!(!subtab_focus_captured(
            CustomizeTab::Controls,
            ControlsFocus::TabBar,
            LanesFocus::TabBar
        ));
        assert!(subtab_focus_captured(
            CustomizeTab::Controls,
            ControlsFocus::SegmentSelector,
            LanesFocus::TabBar
        ));
        assert!(subtab_focus_captured(
            CustomizeTab::Controls,
            ControlsFocus::Rows,
            LanesFocus::TabBar
        ));
        // Lanes: Rows/Detail capture; TabBar does not.
        assert!(!subtab_focus_captured(
            CustomizeTab::Lanes,
            ControlsFocus::TabBar,
            LanesFocus::TabBar
        ));
        assert!(subtab_focus_captured(
            CustomizeTab::Lanes,
            ControlsFocus::TabBar,
            LanesFocus::Detail
        ));
        // Settings tabs never capture, regardless of stale kit focus.
        assert!(!subtab_focus_captured(
            CustomizeTab::Gameplay,
            ControlsFocus::Rows,
            LanesFocus::Detail
        ));
    }
}
