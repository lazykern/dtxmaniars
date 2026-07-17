//! Deterministic search across semantic Settings rows.

use bevy::{
    input::keyboard::{Key, KeyboardInput},
    prelude::*,
};
use dtx_ui::{SemanticText, StateMarker, Theme, ThemeResource, TypographyRole};
use game_shell::{
    InputSource, MouseIntent, NavAction, NavContext, NavContextStack, NavRouterSet,
    NavStackRefineSet, SystemVerb,
};

use crate::{
    model::{resolve_target, SettingsDeepLink, SettingsPage, SettingsRow, SettingsTarget},
    state::{SettingsFocus, SettingsState},
};

/// One searchable semantic Settings row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchEntry {
    pub target: SettingsTarget,
    pub stable_id: &'static str,
    pub label: String,
    pub description: String,
    pub keywords: Vec<&'static str>,
    pub category_path: String,
    pub current_value: String,
    pub ordinal: usize,
}

/// Ephemeral query and selection state for the Settings search modal.
#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub struct SearchState {
    pub open: bool,
    pub query: String,
    pub selected: usize,
}

/// Build the catalog in stable page/row order from semantic row data only.
pub fn search_catalog(readiness: &dtx_input::InputReadiness) -> Vec<SearchEntry> {
    search_catalog_with_context(readiness, None, None, crate::pages::PageRuntime::default())
}

pub fn search_catalog_with_context(
    readiness: &dtx_input::InputReadiness,
    draft: Option<&crate::draft::SettingsDraft>,
    access: Option<&crate::session::SettingsAccess>,
    runtime: crate::pages::PageRuntime<'_>,
) -> Vec<SearchEntry> {
    let mut ordinal = 0;
    let mut entries = Vec::new();
    for page in SettingsPage::ALL {
        for row in crate::pages::runtime_rows(page, readiness, draft, access, runtime) {
            if row.id.0.ends_with(".banner") {
                continue;
            }
            entries.push(entry_from_row(page, &row, ordinal));
            ordinal += 1;
        }
    }
    entries
}

fn entry_from_row(page: SettingsPage, row: &SettingsRow, ordinal: usize) -> SearchEntry {
    SearchEntry {
        target: SettingsTarget {
            page,
            row: Some(row.id),
        },
        stable_id: row.id.0,
        label: row.label.clone(),
        description: row.description.clone(),
        keywords: row.keywords.clone(),
        category_path: page.label().into(),
        current_value: row.value.clone(),
        ordinal,
    }
}

/// Rank matching entries by semantic relevance and stable catalog ordinal.
pub fn rank_search<'a>(query: &str, entries: &'a [SearchEntry]) -> Vec<&'a SearchEntry> {
    let query = normalize(query);
    if query.is_empty() {
        let mut all = entries.iter().collect::<Vec<_>>();
        all.sort_by_key(|entry| entry.ordinal);
        return all;
    }
    let mut scored = entries
        .iter()
        .filter_map(|entry| score(&query, entry).map(|score| (score, entry)))
        .collect::<Vec<_>>();
    scored.sort_by(|(left_score, left), (right_score, right)| {
        right_score
            .cmp(left_score)
            .then_with(|| left.ordinal.cmp(&right.ordinal))
    });
    scored.into_iter().map(|(_, entry)| entry).collect()
}

fn normalize(value: &str) -> String {
    value
        .chars()
        .flat_map(char::to_lowercase)
        .map(|character| {
            if character.is_alphanumeric() {
                character
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn score(query: &str, entry: &SearchEntry) -> Option<u16> {
    let stable_id = normalize(entry.stable_id);
    let label = normalize(&entry.label);
    let category = normalize(&entry.category_path);
    let description = normalize(&entry.description);
    if stable_id == query || label == query {
        Some(100)
    } else if label.starts_with(query) {
        Some(80)
    } else if label.contains(query) {
        Some(60)
    } else if entry
        .keywords
        .iter()
        .map(|keyword| normalize(keyword))
        .any(|keyword| keyword == query || keyword.contains(query))
    {
        Some(50)
    } else if category.contains(query) {
        Some(40)
    } else if description.contains(query) {
        Some(20)
    } else {
        None
    }
}

fn search_owns_modal(
    search: &SearchState,
    stack: &NavContextStack,
    dirty: Option<&crate::exit::DirtyExitModal>,
) -> bool {
    search.open
        && stack.top() == Some(NavContext::ModalDialog)
        && !dirty.is_some_and(|modal| modal.open)
}

fn open_search(
    search: &mut SearchState,
    stack: &mut NavContextStack,
    raw: &mut dtx_input::RawInputOwned,
) {
    search.open = true;
    search.query.clear();
    search.selected = 0;
    stack.push(NavContext::ModalDialog);
    raw.0 = true;
}

fn close_search(
    search: &mut SearchState,
    stack: &mut NavContextStack,
    raw: &mut dtx_input::RawInputOwned,
    dirty: Option<&crate::exit::DirtyExitModal>,
) {
    search.open = false;
    search.query.clear();
    search.selected = 0;
    raw.0 = false;
    if !dirty.is_some_and(|modal| modal.open) {
        stack.pop(NavContext::ModalDialog);
    }
}

fn move_selection(search: &mut SearchState, result_count: usize, delta: isize) {
    if result_count == 0 {
        search.selected = 0;
        return;
    }
    search.selected = (search.selected as isize + delta).rem_euclid(result_count as isize) as usize;
}

fn focus_search_target(
    target: SettingsTarget,
    rows: &[SettingsRow],
    state: &mut SettingsState,
    deep_link: &mut SettingsDeepLink,
) {
    let target = SettingsTarget {
        page: target.page,
        row: resolve_target(target, rows),
    };
    state.page = target.page;
    state.focus = target
        .row
        .and_then(|row| rows.iter().position(|candidate| candidate.id == row))
        .map_or(SettingsFocus::Tabs, |index| SettingsFocus::Rows { index });
    deep_link.0 = Some(target);
}

#[allow(clippy::too_many_arguments)]
fn activate_selected(
    search: &mut SearchState,
    catalog: &[SearchEntry],
    readiness: &dtx_input::InputReadiness,
    draft: Option<&crate::draft::SettingsDraft>,
    access: Option<&crate::session::SettingsAccess>,
    runtime: crate::pages::PageRuntime<'_>,
    state: &mut SettingsState,
    deep_link: &mut SettingsDeepLink,
    stack: &mut NavContextStack,
    raw: &mut dtx_input::RawInputOwned,
    dirty: Option<&crate::exit::DirtyExitModal>,
) -> bool {
    let ranked = rank_search(&search.query, catalog);
    let Some(entry) = ranked.get(search.selected).copied() else {
        return false;
    };
    let rows = crate::pages::runtime_rows(entry.target.page, readiness, draft, access, runtime);
    activate_selected_with_rows(search, entry, &rows, state, deep_link, stack, raw, dirty)
}

#[allow(clippy::too_many_arguments)]
fn activate_selected_with_rows(
    search: &mut SearchState,
    entry: &SearchEntry,
    rows: &[SettingsRow],
    state: &mut SettingsState,
    deep_link: &mut SettingsDeepLink,
    stack: &mut NavContextStack,
    raw: &mut dtx_input::RawInputOwned,
    dirty: Option<&crate::exit::DirtyExitModal>,
) -> bool {
    focus_search_target(entry.target, rows, state, deep_link);
    close_search(search, stack, raw, dirty);
    true
}

#[allow(clippy::too_many_arguments)]
fn raw_keyboard_input(
    mut input: MessageReader<KeyboardInput>,
    mut search: ResMut<SearchState>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<dtx_input::RawInputOwned>,
    dirty: Option<Res<crate::exit::DirtyExitModal>>,
    readiness: Option<Res<dtx_input::InputReadiness>>,
    mut settings: ResMut<SettingsState>,
    mut deep_link: ResMut<SettingsDeepLink>,
    draft: Option<Res<crate::draft::SettingsDraft>>,
    access: Option<Res<crate::session::SettingsAccess>>,
    runtime: crate::pages::PageRuntimeSignals,
) {
    let fallback = dtx_input::InputReadiness::default();
    let readiness = readiness.as_deref().unwrap_or(&fallback);
    let catalog = search_catalog_with_context(
        readiness,
        draft.as_deref(),
        access.as_deref(),
        runtime.view(),
    );
    for event in input.read() {
        if !event.state.is_pressed() {
            continue;
        }
        if !search.open {
            let may_open = matches!(
                settings.focus,
                SettingsFocus::Tabs | SettingsFocus::Rows { .. }
            ) && matches!(
                stack.top(),
                Some(NavContext::SettingsTabs | NavContext::SettingsRows)
            ) && !dirty.as_deref().is_some_and(|modal| modal.open);
            let printable = match &event.logical_key {
                Key::Character(value) => value.chars().any(|character| !character.is_control()),
                Key::Space => true,
                _ => false,
            };
            if !may_open || !printable {
                continue;
            }
            open_search(&mut search, &mut stack, &mut raw);
        }
        if !search_owns_modal(&search, &stack, dirty.as_deref()) {
            continue;
        }
        match &event.logical_key {
            Key::Character(value) => {
                for character in value.chars().filter(|character| !character.is_control()) {
                    search.query.push(character);
                }
                search.selected = 0;
            }
            Key::Space => {
                search.query.push(' ');
                search.selected = 0;
            }
            Key::Backspace => {
                search.query.pop();
                search.selected = 0;
            }
            Key::ArrowDown => {
                let count = rank_search(&search.query, &catalog).len();
                move_selection(&mut search, count, 1);
            }
            Key::ArrowUp => {
                let count = rank_search(&search.query, &catalog).len();
                move_selection(&mut search, count, -1);
            }
            Key::Enter => {
                activate_selected(
                    &mut search,
                    &catalog,
                    readiness,
                    draft.as_deref(),
                    access.as_deref(),
                    runtime.view(),
                    &mut settings,
                    &mut deep_link,
                    &mut stack,
                    &mut raw,
                    dirty.as_deref(),
                );
            }
            Key::Escape => close_search(&mut search, &mut stack, &mut raw, dirty.as_deref()),
            _ => {}
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn midi_navigation(
    mut actions: MessageReader<NavAction>,
    mut search: ResMut<SearchState>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<dtx_input::RawInputOwned>,
    dirty: Option<Res<crate::exit::DirtyExitModal>>,
    readiness: Option<Res<dtx_input::InputReadiness>>,
    mut settings: ResMut<SettingsState>,
    mut deep_link: ResMut<SettingsDeepLink>,
    draft: Option<Res<crate::draft::SettingsDraft>>,
    access: Option<Res<crate::session::SettingsAccess>>,
    runtime: crate::pages::PageRuntimeSignals,
) {
    let fallback = dtx_input::InputReadiness::default();
    let readiness = readiness.as_deref().unwrap_or(&fallback);
    let catalog = search_catalog_with_context(
        readiness,
        draft.as_deref(),
        access.as_deref(),
        runtime.view(),
    );
    for action in actions.read() {
        if action.source != InputSource::MidiKit
            || !search_owns_modal(&search, &stack, dirty.as_deref())
        {
            continue;
        }
        let ranked = rank_search(&search.query, &catalog);
        let selected = ranked.get(search.selected).copied();
        let activation_rows = selected
            .map(|entry| {
                crate::pages::runtime_rows(
                    entry.target.page,
                    readiness,
                    draft.as_deref(),
                    access.as_deref(),
                    runtime.view(),
                )
            })
            .unwrap_or_default();
        apply_midi_search_verb(
            action.verb,
            selected,
            ranked.len(),
            &activation_rows,
            &mut search,
            &mut settings,
            &mut deep_link,
            &mut stack,
            &mut raw,
            dirty.as_deref(),
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_midi_search_verb(
    verb: SystemVerb,
    selected: Option<&SearchEntry>,
    result_count: usize,
    activation_rows: &[SettingsRow],
    search: &mut SearchState,
    settings: &mut SettingsState,
    deep_link: &mut SettingsDeepLink,
    stack: &mut NavContextStack,
    raw: &mut dtx_input::RawInputOwned,
    dirty: Option<&crate::exit::DirtyExitModal>,
) {
    match verb {
        SystemVerb::NavigateDown => move_selection(search, result_count, 1),
        SystemVerb::NavigateUp => move_selection(search, result_count, -1),
        SystemVerb::Confirm => {
            if let Some(entry) = selected {
                activate_selected_with_rows(
                    search,
                    entry,
                    activation_rows,
                    settings,
                    deep_link,
                    stack,
                    raw,
                    dirty,
                );
            }
        }
        SystemVerb::Back => close_search(search, stack, raw, dirty),
        _ => {}
    }
}

fn publish_search_context(
    search: Res<SearchState>,
    dirty: Option<Res<crate::exit::DirtyExitModal>>,
    mut stack: ResMut<NavContextStack>,
) {
    if search.open
        && !dirty.as_deref().is_some_and(|modal| modal.open)
        && matches!(
            stack.top(),
            Some(
                NavContext::SettingsTabs
                    | NavContext::SettingsRows
                    | NavContext::SettingsEdit
                    | NavContext::ModalDialog
            )
        )
    {
        stack.push(NavContext::ModalDialog);
    }
}

#[derive(Component)]
struct SearchOverlay {
    query: String,
    selected: usize,
    readiness: dtx_input::InputReadiness,
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct SearchResultButton(usize);

fn result_text(entry: &SearchEntry, selected: bool) -> String {
    let marker = if selected {
        format!("{} ", StateMarker::Focus.label())
    } else {
        String::new()
    };
    let value = if entry.current_value.is_empty() {
        String::new()
    } else {
        format!(" — {}", entry.current_value)
    };
    format!(
        "{marker}{}  ·  {}{value}\n{}",
        entry.label, entry.category_path, entry.description
    )
}

fn spawn_search_contents(
    parent: &mut ChildSpawnerCommands,
    theme: &Theme,
    state: &SearchState,
    catalog: &[SearchEntry],
) {
    parent.spawn((
        Text::new(if state.query.is_empty() {
            "Type to search settings…".into()
        } else {
            format!("Search: {}", state.query)
        }),
        Theme::font(20.0),
        SemanticText(TypographyRole::Title),
        TextColor(theme.text_primary),
    ));
    let ranked = rank_search(&state.query, catalog);
    if ranked.is_empty() {
        parent.spawn((
            Text::new("No settings match."),
            Theme::font(16.0),
            SemanticText(TypographyRole::Body),
            TextColor(theme.text_secondary),
        ));
        return;
    }
    for (index, entry) in ranked.into_iter().enumerate() {
        parent.spawn((
            Button,
            SearchResultButton(index),
            Text::new(result_text(entry, index == state.selected)),
            Theme::font(16.0),
            SemanticText(TypographyRole::Body),
            TextColor(theme.text_primary),
            Node {
                width: Val::Percent(100.0),
                min_height: Val::Px(54.0),
                padding: UiRect::all(Val::Px(10.0)),
                border: UiRect::all(Val::Px(2.0)),
                ..default()
            },
            BackgroundColor(theme.stage_panel_bg),
            BorderColor::all(if index == state.selected {
                theme.accent
            } else {
                theme.stage_panel_border
            }),
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_search_overlay(
    mut commands: Commands,
    search: Res<SearchState>,
    readiness: Option<Res<dtx_input::InputReadiness>>,
    theme: Option<Res<ThemeResource>>,
    roots: Query<Entity, With<crate::ui::SettingsRoot>>,
    mut overlays: Query<(Entity, &mut SearchOverlay)>,
    draft: Option<Res<crate::draft::SettingsDraft>>,
    access: Option<Res<crate::session::SettingsAccess>>,
    runtime: crate::pages::PageRuntimeSignals,
) {
    let fallback = dtx_input::InputReadiness::default();
    let readiness = readiness.as_deref().unwrap_or(&fallback);
    let catalog = search_catalog_with_context(
        readiness,
        draft.as_deref(),
        access.as_deref(),
        runtime.view(),
    );
    if !search.open {
        for (entity, _) in &mut overlays {
            commands.entity(entity).despawn();
        }
        return;
    }
    let theme = theme.as_deref().copied().unwrap_or_default().0;
    if let Ok((entity, mut rendered)) = overlays.single_mut() {
        if rendered.query == search.query
            && rendered.selected == search.selected
            && rendered.readiness == *readiness
            && !draft.as_ref().is_some_and(|value| value.is_changed())
            && !access.as_ref().is_some_and(|value| value.is_changed())
            && !runtime.is_changed()
        {
            return;
        }
        rendered.query.clone_from(&search.query);
        rendered.selected = search.selected;
        rendered.readiness.clone_from(readiness);
        commands
            .entity(entity)
            .despawn_children()
            .with_children(|parent| spawn_search_contents(parent, &theme, &search, &catalog));
        return;
    }
    let Ok(root) = roots.single() else {
        return;
    };
    commands.entity(root).with_children(|parent| {
        parent
            .spawn((
                SearchOverlay {
                    query: search.query.clone(),
                    selected: search.selected,
                    readiness: readiness.clone(),
                },
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    right: Val::Px(0.0),
                    top: Val::Px(0.0),
                    bottom: Val::Px(0.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(8.0),
                    padding: UiRect::all(Val::Px(48.0)),
                    overflow: Overflow::scroll_y(),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.02, 0.025, 0.04, 0.96)),
            ))
            .with_children(|overlay| spawn_search_contents(overlay, &theme, &search, &catalog));
    });
}

#[allow(clippy::too_many_arguments)]
fn search_pointer_input(
    buttons: Query<(&Interaction, &SearchResultButton), Changed<Interaction>>,
    mut search: ResMut<SearchState>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<dtx_input::RawInputOwned>,
    dirty: Option<Res<crate::exit::DirtyExitModal>>,
    readiness: Option<Res<dtx_input::InputReadiness>>,
    mut settings: ResMut<SettingsState>,
    mut deep_link: ResMut<SettingsDeepLink>,
    mut mouse: MessageWriter<MouseIntent>,
    draft: Option<Res<crate::draft::SettingsDraft>>,
    access: Option<Res<crate::session::SettingsAccess>>,
    runtime: crate::pages::PageRuntimeSignals,
) {
    if !search_owns_modal(&search, &stack, dirty.as_deref()) {
        return;
    }
    let Some(index) = buttons.iter().find_map(|(interaction, result)| {
        (*interaction == Interaction::Pressed).then_some(result.0)
    }) else {
        return;
    };
    let fallback = dtx_input::InputReadiness::default();
    let readiness = readiness.as_deref().unwrap_or(&fallback);
    let catalog = search_catalog_with_context(
        readiness,
        draft.as_deref(),
        access.as_deref(),
        runtime.view(),
    );
    search.selected = index;
    if activate_selected(
        &mut search,
        &catalog,
        readiness,
        draft.as_deref(),
        access.as_deref(),
        runtime.view(),
        &mut settings,
        &mut deep_link,
        &mut stack,
        &mut raw,
        dirty.as_deref(),
    ) {
        mouse.write(MouseIntent);
    }
}

pub(super) fn cleanup_search(
    mut search: ResMut<SearchState>,
    mut stack: ResMut<NavContextStack>,
    mut raw: ResMut<dtx_input::RawInputOwned>,
    dirty: Option<Res<crate::exit::DirtyExitModal>>,
) {
    close_search(&mut search, &mut stack, &mut raw, dirty.as_deref());
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<SearchState>()
        .init_resource::<dtx_input::RawInputOwned>()
        .add_message::<KeyboardInput>()
        .add_systems(
            Update,
            publish_search_context
                .in_set(NavStackRefineSet)
                .after(crate::navigation::publish_settings_context)
                .run_if(in_state(game_shell::AppState::Settings)),
        )
        .add_systems(
            Update,
            raw_keyboard_input
                .after(NavStackRefineSet)
                .before(NavRouterSet)
                .run_if(in_state(game_shell::AppState::Settings)),
        )
        .add_systems(
            Update,
            midi_navigation
                .after(crate::navigation::consume_settings_navigation)
                .run_if(in_state(game_shell::AppState::Settings)),
        )
        .add_systems(
            Update,
            search_pointer_input
                .before(NavRouterSet)
                .run_if(in_state(game_shell::AppState::Settings)),
        )
        .add_systems(
            Update,
            sync_search_overlay
                .after(raw_keyboard_input)
                .after(midi_navigation)
                .run_if(in_state(game_shell::AppState::Settings)),
        );
}

#[cfg(test)]
mod tests {
    use bevy::input::ButtonState;
    use game_shell::{InputSource, NavAction, NavContext, NavContextStack, SystemVerb};

    use crate::model::{RowId, SettingsPage, SettingsTarget};

    use super::*;

    #[derive(Resource, Default)]
    struct UnderlyingFallthroughs(usize);

    #[derive(Message)]
    struct ExtraUnderlyingAction;

    fn enabled_underlying_row_probe(
        mut actions: MessageReader<NavAction>,
        stack: Res<NavContextStack>,
        mut fallthroughs: ResMut<UnderlyingFallthroughs>,
        mut extras: MessageWriter<ExtraUnderlyingAction>,
    ) {
        let mut row = SettingsRow::action(RowId("kit.enabled-choice"), "Enabled choice");
        row.kind = crate::model::SettingsRowKind::Choice;
        let rows = [row];
        let mut underlying = SettingsState {
            page: SettingsPage::Kit,
            focus: SettingsFocus::Rows { index: 0 },
        };
        for action in actions.read() {
            if !matches!(
                stack.top(),
                Some(
                    NavContext::SettingsTabs | NavContext::SettingsRows | NavContext::SettingsEdit
                )
            ) {
                continue;
            }
            fallthroughs.0 += 1;
            let _ = crate::navigation::reduce_navigation(&mut underlying, &rows, *action);
            extras.write(ExtraUnderlyingAction);
        }
    }

    fn fixture_catalog() -> Vec<SearchEntry> {
        vec![
            SearchEntry {
                target: SettingsTarget::row(SettingsPage::Kit, "kit.guided-throne"),
                stable_id: "kit.guided-throne",
                label: "Guided Throne Setup".into(),
                description: "Configure pad navigation.".into(),
                keywords: vec!["throne", "midi"],
                category_path: "Kit".into(),
                current_value: String::new(),
                ordinal: 0,
            },
            SearchEntry {
                target: SettingsTarget::row(SettingsPage::Controls, "controls.system.pause"),
                stable_id: "controls.system.pause",
                label: "Pause".into(),
                description: "Bind the pause command.".into(),
                keywords: vec!["system", "pause"],
                category_path: "Controls".into(),
                current_value: "P".into(),
                ordinal: 1,
            },
            SearchEntry {
                target: SettingsTarget::row(SettingsPage::Kit, "kit.port"),
                stable_id: "kit.port",
                label: "Port".into(),
                description: "Select the MIDI input port.".into(),
                keywords: vec!["device", "midi"],
                category_path: "Kit".into(),
                current_value: "First available".into(),
                ordinal: 2,
            },
        ]
    }

    fn ids(entries: Vec<&SearchEntry>) -> Vec<RowId> {
        entries
            .into_iter()
            .filter_map(|entry| entry.target.row)
            .collect()
    }

    fn test_app() -> App {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<NavContextStack>()
            .init_resource::<SettingsState>()
            .init_resource::<SettingsDeepLink>()
            .add_message::<KeyboardInput>()
            .add_message::<NavAction>()
            .add_message::<MouseIntent>()
            .add_plugins(plugin);
        app.world_mut()
            .resource_mut::<NavContextStack>()
            .push(NavContext::SettingsTabs);
        app
    }

    fn full_test_app() -> App {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<NavContextStack>()
            .add_message::<NavAction>()
            .add_message::<game_shell::TransitionRequest>()
            .add_plugins(crate::GameSettingsPlugin);
        app.update();
        app
    }

    fn press_logical(app: &mut App, logical_key: Key) {
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::Unidentified(bevy::input::keyboard::NativeKeyCode::Unidentified),
            logical_key,
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }

    fn midi_action(app: &mut App, verb: SystemVerb) {
        app.world_mut().write_message(NavAction {
            verb,
            source: InputSource::MidiKit,
            coarse: false,
            repeated: false,
        });
        app.update();
    }

    #[test]
    fn search_uses_semantic_fields_and_stable_ties() {
        let entries = fixture_catalog();
        assert_eq!(
            ids(rank_search("throne", &entries)),
            vec![RowId("kit.guided-throne")]
        );
        assert_eq!(
            ids(rank_search("pause", &entries)),
            vec![RowId("controls.system.pause")]
        );
        assert_eq!(ids(rank_search("kit port", &entries))[0], RowId("kit.port"));
    }

    #[test]
    fn empty_search_and_equal_scores_preserve_catalog_order() {
        let mut entries = fixture_catalog();
        entries[0].label = "First match".into();
        entries[1].label = "Second match".into();
        entries[2].label = "Third match".into();
        assert_eq!(
            ids(rank_search("", &entries)),
            vec![
                RowId("kit.guided-throne"),
                RowId("controls.system.pause"),
                RowId("kit.port"),
            ]
        );
        assert_eq!(
            ids(rank_search("match", &entries)),
            vec![
                RowId("kit.guided-throne"),
                RowId("controls.system.pause"),
                RowId("kit.port"),
            ]
        );
    }

    #[test]
    fn score_precedence_matches_the_public_contract() {
        let entry = &fixture_catalog()[0];
        assert_eq!(score(&normalize("KIT GUIDED THRONE"), entry), Some(100));
        assert_eq!(score("guided", entry), Some(80));
        assert_eq!(score("throne setup", entry), Some(60));
        assert_eq!(score("midi", entry), Some(50));
        assert_eq!(score("kit", entry), Some(40));
        assert_eq!(score("configure", entry), Some(20));
    }

    #[test]
    fn catalog_indexes_only_semantic_fields_in_stable_page_order() {
        let entries = search_catalog(&dtx_input::InputReadiness::default());
        assert_eq!(
            entries
                .iter()
                .map(|entry| (entry.stable_id, entry.ordinal))
                .collect::<Vec<_>>(),
            [
                ("setup.keyboard", 0),
                ("setup.midi-gameplay", 1),
                ("setup.throne", 2),
                ("controls.profile.select", 3),
                ("controls.profile.create", 4),
                ("controls.profile.rename", 5),
                ("controls.profile.duplicate", 6),
                ("controls.profile.delete", 7),
                ("controls.lane.HH", 8),
                ("controls.lane.SD", 9),
                ("controls.lane.BD", 10),
                ("controls.lane.HT", 11),
                ("controls.lane.LT", 12),
                ("controls.lane.FT", 13),
                ("controls.lane.CY", 14),
                ("controls.lane.HHO", 15),
                ("controls.lane.RD", 16),
                ("controls.lane.LC", 17),
                ("controls.lane.LP", 18),
                ("controls.lane.LBD", 19),
                ("controls.system.navigate-up", 20),
                ("controls.system.navigate-down", 21),
                ("controls.system.navigate-left", 22),
                ("controls.system.navigate-right", 23),
                ("controls.system.confirm", 24),
                ("controls.system.back", 25),
                ("controls.system.previous-tab", 26),
                ("controls.system.next-tab", 27),
                ("controls.system.previous-page", 28),
                ("controls.system.next-page", 29),
                ("controls.system.decrease", 30),
                ("controls.system.increase", 31),
                ("controls.system.preview", 32),
                ("controls.system.open-system-menu", 33),
                ("controls.system.pause", 34),
                ("controls.system.restart", 35),
                ("controls.conflicts", 36),
                ("controls.recovery", 37),
                ("controls.mouse-policy", 38),
            ]
        );
        assert!(entries.iter().all(|entry| {
            !entry.stable_id.contains("runtime")
                && !entry.stable_id.contains("debug")
                && !entry.label.to_ascii_lowercase().contains("runtime")
                && !entry
                    .description
                    .to_ascii_lowercase()
                    .contains("diagnostic")
        }));
        assert!(rank_search("status only", &entries).is_empty());
        assert!(rank_search("input profiles", &entries)
            .iter()
            .all(|entry| entry.stable_id != "controls.banner"));
        assert!(rank_search("first available", &fixture_catalog()).is_empty());
    }

    #[test]
    fn printable_keyboard_opens_modal_and_raw_keys_navigate_close_and_activate() {
        let mut app = test_app();

        press_logical(&mut app, Key::Character("t".into()));

        assert_eq!(app.world().resource::<SearchState>().query, "t");
        assert!(app.world().resource::<SearchState>().open);
        assert!(app.world().resource::<dtx_input::RawInputOwned>().0);
        assert_eq!(
            app.world().resource::<NavContextStack>().top(),
            Some(NavContext::ModalDialog)
        );

        press_logical(&mut app, Key::ArrowDown);
        assert_eq!(app.world().resource::<SearchState>().selected, 1);
        press_logical(&mut app, Key::Backspace);
        assert_eq!(app.world().resource::<SearchState>().query, "");
        press_logical(&mut app, Key::Escape);
        assert!(!app.world().resource::<SearchState>().open);
        assert!(!app.world().resource::<dtx_input::RawInputOwned>().0);
        assert_eq!(
            app.world().resource::<NavContextStack>().top(),
            Some(NavContext::SettingsTabs)
        );

        press_logical(&mut app, Key::Space);
        press_logical(&mut app, Key::Enter);
        assert!(!app.world().resource::<SearchState>().open);
        assert_eq!(
            app.world().resource::<SettingsDeepLink>().0,
            Some(SettingsTarget {
                page: SettingsPage::Setup,
                row: None,
            })
        );
    }

    #[test]
    fn printable_does_not_open_from_edit_dirty_or_another_overlay() {
        let mut app = test_app();
        app.world_mut().resource_mut::<SettingsState>().focus = SettingsFocus::Edit { index: 0 };
        app.world_mut()
            .resource_mut::<NavContextStack>()
            .push(NavContext::SettingsEdit);
        press_logical(&mut app, Key::Character("x".into()));
        assert!(!app.world().resource::<SearchState>().open);

        app.world_mut().resource_mut::<SettingsState>().focus = SettingsFocus::Tabs;
        app.world_mut()
            .resource_mut::<NavContextStack>()
            .push(NavContext::BindingCapture);
        press_logical(&mut app, Key::Character("x".into()));
        assert!(!app.world().resource::<SearchState>().open);

        app.world_mut()
            .insert_resource(crate::exit::DirtyExitModal {
                open: true,
                apply_waiting: false,
                selected: 0,
            });
        app.world_mut()
            .resource_mut::<NavContextStack>()
            .push(NavContext::ModalDialog);
        press_logical(&mut app, Key::Character("x".into()));
        assert!(!app.world().resource::<SearchState>().open);
    }

    #[test]
    fn midi_moves_and_activates_but_keyboard_actions_are_drained_and_ignored() {
        let mut app = test_app();
        midi_action(&mut app, SystemVerb::NavigateDown);
        press_logical(&mut app, Key::Space);
        assert_eq!(app.world().resource::<SearchState>().selected, 0);

        app.world_mut().write_message(NavAction {
            verb: SystemVerb::NavigateDown,
            source: InputSource::Keyboard,
            coarse: false,
            repeated: false,
        });
        app.update();
        assert_eq!(app.world().resource::<SearchState>().selected, 0);

        midi_action(&mut app, SystemVerb::NavigateDown);
        assert_eq!(app.world().resource::<SearchState>().selected, 1);
        midi_action(&mut app, SystemVerb::Confirm);
        assert!(!app.world().resource::<SearchState>().open);
        assert!(app.world().resource::<SettingsDeepLink>().0.is_some());

        press_logical(&mut app, Key::Space);
        assert_eq!(
            app.world().resource::<SearchState>().selected,
            0,
            "actions read while closed or raw-owned must not replay"
        );
    }

    #[test]
    fn result_press_activates_once_and_hover_is_inert() {
        let mut app = test_app();
        press_logical(&mut app, Key::Space);
        let button = app
            .world_mut()
            .spawn((Interaction::Hovered, SearchResultButton(1)))
            .id();
        app.update();
        assert_eq!(app.world().resource::<SearchState>().selected, 0);
        assert!(app.world().resource::<SearchState>().open);
        assert_eq!(
            app.world()
                .resource::<Messages<MouseIntent>>()
                .iter_current_update_messages()
                .count(),
            0
        );

        *app.world_mut()
            .get_mut::<Interaction>(button)
            .expect("test button has interaction") = Interaction::Pressed;
        app.update();
        assert!(!app.world().resource::<SearchState>().open);
        assert_eq!(
            app.world()
                .resource::<Messages<MouseIntent>>()
                .iter_current_update_messages()
                .count(),
            1
        );
    }

    #[test]
    fn closing_search_never_pops_a_dirty_exit_modal() {
        let mut search = SearchState {
            open: true,
            query: "pause".into(),
            selected: 2,
        };
        let mut stack = NavContextStack::default();
        stack.push(NavContext::SettingsTabs);
        stack.push(NavContext::ModalDialog);
        let mut raw = dtx_input::RawInputOwned(true);
        let dirty = crate::exit::DirtyExitModal {
            open: true,
            apply_waiting: false,
            selected: 0,
        };

        close_search(&mut search, &mut stack, &mut raw, Some(&dirty));

        assert!(!search.open);
        assert!(!raw.0);
        assert_eq!(stack.top(), Some(NavContext::ModalDialog));
    }

    #[test]
    fn midi_confirm_on_enabled_result_closes_search_and_focuses_without_edit_or_invoke() {
        let mut row = SettingsRow::action(RowId("kit.port"), "Port");
        row.kind = crate::model::SettingsRowKind::Choice;
        let rows = [row];
        let mut state = SettingsState::default();
        let mut deep_link = SettingsDeepLink::default();
        let catalog = fixture_catalog();
        let selected = rank_search("kit port", &catalog)[0];
        let mut search = SearchState {
            open: true,
            query: "kit port".into(),
            selected: 0,
        };
        let mut stack = NavContextStack::default();
        stack.push(NavContext::SettingsRows);
        stack.push(NavContext::ModalDialog);
        let mut raw = dtx_input::RawInputOwned(true);

        apply_midi_search_verb(
            SystemVerb::Confirm,
            Some(selected),
            1,
            &rows,
            &mut search,
            &mut state,
            &mut deep_link,
            &mut stack,
            &mut raw,
            None,
        );

        assert!(!search.open);
        assert!(!raw.0);
        assert_eq!(stack.top(), Some(NavContext::SettingsRows));
        assert_eq!(state.page, SettingsPage::Kit);
        assert_eq!(state.focus, SettingsFocus::Rows { index: 0 });
        assert_eq!(
            deep_link.0,
            Some(SettingsTarget::row(SettingsPage::Kit, "kit.port"))
        );
    }

    #[test]
    fn midi_confirm_cannot_reach_the_underlying_enabled_row_window() {
        let mut app = full_test_app();
        app.init_resource::<UnderlyingFallthroughs>()
            .add_message::<ExtraUnderlyingAction>()
            .add_systems(
                Update,
                enabled_underlying_row_probe
                    .after(crate::navigation::consume_settings_navigation)
                    .before(midi_navigation),
            );
        press_logical(&mut app, Key::Space);

        midi_action(&mut app, SystemVerb::Confirm);

        assert!(!app.world().resource::<SearchState>().open);
        assert_eq!(app.world().resource::<UnderlyingFallthroughs>().0, 0);
        assert_eq!(
            app.world()
                .resource::<Messages<ExtraUnderlyingAction>>()
                .iter_current_update_messages()
                .count(),
            0,
            "Confirm must focus the search result without beginning edit or invoking underneath"
        );
    }

    #[test]
    fn midi_back_closes_only_search_without_falling_through_or_replaying() {
        let mut app = full_test_app();
        app.world_mut().resource_mut::<SettingsState>().page = SettingsPage::Kit;
        let before = app.world().resource::<SettingsState>().focus;
        press_logical(&mut app, Key::Space);

        midi_action(&mut app, SystemVerb::Back);

        assert!(!app.world().resource::<SearchState>().open);
        assert_eq!(
            app.world().resource::<SettingsState>().page,
            SettingsPage::Kit
        );
        assert_eq!(app.world().resource::<SettingsState>().focus, before);
        assert_eq!(
            app.world()
                .resource::<Messages<crate::exit::SettingsExitRequest>>()
                .iter_current_update_messages()
                .count(),
            0
        );
        assert_eq!(
            app.world()
                .resource::<Messages<game_shell::TransitionRequest>>()
                .iter_current_update_messages()
                .count(),
            0
        );

        app.update();
        assert_eq!(
            app.world()
                .resource::<Messages<crate::exit::SettingsExitRequest>>()
                .iter_current_update_messages()
                .count(),
            0,
            "the drained Back action must not replay on an idle frame"
        );
        assert_eq!(
            app.world().resource::<SettingsState>().page,
            SettingsPage::Kit
        );
        assert_eq!(app.world().resource::<SettingsState>().focus, before);
    }
}
