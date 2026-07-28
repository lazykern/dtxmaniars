//! Responsive chrome and pointer parity for chart-independent Settings.

use bevy::{ecs::system::SystemParam, prelude::*, ui::UiSystems, window::PrimaryWindow};
use dtx_config::settings::SettingId;
use dtx_ui::{
    widget::nav_legend::{
        MouseGesture, PromptAction, PromptBar, PromptBarBundle, PromptBarUpdateSet,
        PromptProfileOverride, PromptSpec, PromptTrigger,
    },
    SemanticText, StateMarker, Theme, ThemeResource, TypographyRole,
};
use game_shell::{InputSource, MouseIntent, NavAction, NavRouterSet, SystemVerb};

use crate::{
    model::{RowAvailability, RowId, SettingsPage, SettingsRow, SettingsRowSource},
    navigation::{reduce_navigation, SettingsNavEffect},
    state::{SettingsFocus, SettingsState},
    SettingsEntity,
};

const CATEGORY_SCROLL_BREAKPOINT: f32 = 1280.0;
const REVEAL_INSET: f32 = 10.0;

/// Width policy for the fixed-order category strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CategoryLayout {
    SingleLine,
    HorizontalScroll,
}

/// Select the category strip policy using logical window pixels.
pub fn category_layout(logical_width: f32) -> CategoryLayout {
    if logical_width < CATEGORY_SCROLL_BREAKPOINT {
        CategoryLayout::HorizontalScroll
    } else {
        CategoryLayout::SingleLine
    }
}

/// Return the smallest clamped scroll offset that reveals a tab.
pub fn reveal_offset(
    current: f32,
    viewport_width: f32,
    tab_start: f32,
    tab_end: f32,
    max_offset: f32,
) -> f32 {
    let next = if tab_start < current {
        tab_start
    } else if tab_end > current + viewport_width {
        tab_end - viewport_width
    } else {
        current
    };
    next.clamp(0.0, max_offset.max(0.0))
}

#[derive(Component)]
struct SettingsCategoryViewport;

#[derive(Component)]
pub(super) struct SettingsRoot;

#[derive(Component)]
struct SettingsCategoryStrip;

#[derive(Component)]
struct SettingsPageContent {
    page: SettingsPage,
    readiness: dtx_input::InputReadiness,
}

#[derive(Component)]
struct SettingsDescription;

/// Non-interactive startup recovery notice rendered outside the settings row
/// and search models.
#[derive(Component)]
struct SettingsRecoveryBanner;

/// Reserved for PR6 transaction status without implementing transactions.
#[derive(Component)]
pub struct SettingsDirtyBarSlot;

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct SettingsTabButton(SettingsPage);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct SettingsTabLabel(SettingsPage);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct SettingsRowButton(usize);

/// Stable row identity attached to each rendered row entity.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsRowEntity(pub RowId);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct SettingsRowLabel {
    index: usize,
    id: RowId,
    disabled: bool,
}

#[derive(Component)]
struct SettingsPromptBar;

#[derive(Component)]
struct DirtyExitOverlay;

#[derive(Component)]
struct ProfileWorkflowOverlay;

#[derive(Component)]
struct KitWorkflowOverlay;

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct KitWorkflowButton(crate::kit::KitModalAction);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct ProfileWorkflowButton(crate::pages::controls::ProfileModalAction);

#[derive(Component)]
struct BindingCaptureOverlay;

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct BindingCaptureButton(crate::capture::CaptureModalAction);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct DirtyExitButton(crate::exit::DirtyExitChoice);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct DirtyExitButtonLabel(crate::exit::DirtyExitChoice);

fn dirty_exit_choice_index(choice: crate::exit::DirtyExitChoice) -> usize {
    match choice {
        crate::exit::DirtyExitChoice::KeepEditing => 0,
        crate::exit::DirtyExitChoice::DiscardChanges => 1,
        crate::exit::DirtyExitChoice::ApplyChanges => 2,
    }
}

fn dirty_exit_choice_text(
    choice: crate::exit::DirtyExitChoice,
    selected: usize,
    apply_waiting: bool,
) -> String {
    let label = match choice {
        crate::exit::DirtyExitChoice::KeepEditing => "Keep Editing",
        crate::exit::DirtyExitChoice::DiscardChanges => "Discard Changes",
        crate::exit::DirtyExitChoice::ApplyChanges if apply_waiting => "Applying…",
        crate::exit::DirtyExitChoice::ApplyChanges => "Apply Changes",
    };
    if dirty_exit_choice_index(choice) == selected {
        format!("{} {label}", StateMarker::Focus.label())
    } else {
        label.into()
    }
}

/// Binding-aware prompts for the active semantic focus level.
pub fn prompt_spec(focus: SettingsFocus) -> PromptSpec {
    match focus {
        SettingsFocus::Tabs => PromptSpec::new(vec![
            PromptAction::new(
                "Category",
                [
                    PromptTrigger::Verb(SystemVerb::NavigateLeft),
                    PromptTrigger::Verb(SystemVerb::NavigateRight),
                ],
            ),
            PromptAction::new(
                "Open",
                [
                    PromptTrigger::Verb(SystemVerb::Confirm),
                    PromptTrigger::Mouse(MouseGesture::Click),
                ],
            ),
            PromptAction::new("Search", [PromptTrigger::Key(KeyCode::Slash)]),
            PromptAction::new("Home", [PromptTrigger::Verb(SystemVerb::Back)]),
        ]),
        SettingsFocus::Rows { .. } => PromptSpec::new(vec![
            PromptAction::new(
                "Move",
                [
                    PromptTrigger::Verb(SystemVerb::NavigateUp),
                    PromptTrigger::Verb(SystemVerb::NavigateDown),
                ],
            ),
            PromptAction::new(
                "Open",
                [
                    PromptTrigger::Verb(SystemVerb::Confirm),
                    PromptTrigger::Mouse(MouseGesture::Click),
                ],
            ),
            PromptAction::new("Search", [PromptTrigger::Key(KeyCode::Slash)]),
            PromptAction::new("Categories", [PromptTrigger::Verb(SystemVerb::Back)]),
        ]),
        SettingsFocus::Edit { .. } => PromptSpec::new(vec![
            PromptAction::new(
                "Adjust",
                [
                    // NavigateLeft/Right also adjust while editing (see
                    // `reduce_navigation`); listing them first keeps the chip
                    // honest (←/→) when Decrease/Increase are unbound.
                    PromptTrigger::Verb(SystemVerb::NavigateLeft),
                    PromptTrigger::Verb(SystemVerb::NavigateRight),
                    PromptTrigger::Verb(SystemVerb::Decrease),
                    PromptTrigger::Verb(SystemVerb::Increase),
                ],
            ),
            PromptAction::new(
                "Keep",
                [
                    PromptTrigger::Verb(SystemVerb::Confirm),
                    PromptTrigger::Mouse(MouseGesture::Click),
                ],
            ),
            PromptAction::new("Cancel", [PromptTrigger::Verb(SystemVerb::Back)]),
        ]),
    }
}

fn mouse_action(verb: SystemVerb) -> NavAction {
    NavAction {
        verb,
        source: InputSource::Mouse,
        coarse: false,
        repeated: false,
    }
}

fn apply_row_click(
    state: &mut SettingsState,
    rows: &[SettingsRow],
    index: usize,
) -> SettingsNavEffect {
    let Some(row) = rows.get(index) else {
        return SettingsNavEffect::None;
    };
    if row.availability != RowAvailability::Enabled {
        return SettingsNavEffect::None;
    }
    if state.focus != (SettingsFocus::Edit { index }) {
        state.focus = SettingsFocus::Rows { index };
    }
    reduce_navigation(state, rows, mouse_action(SystemVerb::Confirm))
}

fn apply_row_click_with_draft(
    state: &mut SettingsState,
    rows: &[SettingsRow],
    index: usize,
    draft: &mut crate::draft::SettingsDraft,
    snapshot: &mut crate::rows::SettingsEditSnapshot,
    deep_link: &mut crate::model::SettingsDeepLink,
) -> Option<crate::rows::PreviewChanged> {
    let clicked = rows.get(index)?;
    if clicked.availability != RowAvailability::Enabled {
        return None;
    }
    if let SettingsFocus::Edit { index: editing } = state.focus {
        if editing != index {
            accept_pointer_edit(state, rows, draft, snapshot, deep_link);
        }
    }
    let effect = apply_row_click(state, rows, index);
    crate::navigation::dispatch_settings_effect(state, rows, effect, draft, snapshot, deep_link)
}

fn accept_pointer_edit(
    state: &mut SettingsState,
    rows: &[SettingsRow],
    draft: &mut crate::draft::SettingsDraft,
    snapshot: &mut crate::rows::SettingsEditSnapshot,
    deep_link: &mut crate::model::SettingsDeepLink,
) -> Option<crate::rows::PreviewChanged> {
    let SettingsFocus::Edit { index } = state.focus else {
        return None;
    };
    let Some(row) = rows.get(index) else {
        snapshot.clear();
        return None;
    };
    crate::navigation::dispatch_settings_effect(
        state,
        rows,
        SettingsNavEffect::AcceptEdit(row.id),
        draft,
        snapshot,
        deep_link,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_settings_shell(
    mut commands: Commands,
    state: Res<SettingsState>,
    theme: Option<Res<ThemeResource>>,
    readiness: Option<Res<dtx_input::InputReadiness>>,
    draft: Option<Res<crate::draft::SettingsDraft>>,
    access: Option<Res<crate::session::SettingsAccess>>,
    banners: Option<Res<crate::session::SettingsBanners>>,
    draft_profiles: Option<Res<crate::model::SettingsDraftProfiles>>,
    runtime: crate::pages::PageRuntimeSignals,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    let theme = theme.as_deref().copied().unwrap_or_default().0;
    let readiness = readiness.as_deref().cloned().unwrap_or_default();
    let fallback_draft_profiles = crate::model::SettingsDraftProfiles::default();
    let draft_profiles = draft_profiles
        .as_deref()
        .unwrap_or(&fallback_draft_profiles);
    let width = windows
        .single()
        .map_or(CATEGORY_SCROLL_BREAKPOINT, Window::width);
    let layout = category_layout(width);

    commands
        .spawn((
            SettingsEntity,
            SettingsRoot,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(24.0)),
                row_gap: Val::Px(14.0),
                ..default()
            },
            BackgroundColor(theme.bg_bottom),
        ))
        .with_children(|root| {
            root.spawn((
                Text::new("SETTINGS"),
                Theme::font(36.0),
                SemanticText(TypographyRole::Title),
                TextColor(theme.text_primary),
            ));
            if let Some(banners) = banners.as_deref() {
                spawn_recovery_banners(root, &theme, banners);
            }
            spawn_category_bar(root, &theme, state.page, state.focus, layout);
            root.spawn((
                SettingsPageContent {
                    page: state.page,
                    readiness: readiness.clone(),
                },
                ScrollPosition::default(),
                Node {
                    width: Val::Percent(100.0),
                    flex_grow: 1.0,
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(8.0),
                    padding: UiRect::all(Val::Px(16.0)),
                    overflow: Overflow::scroll_y(),
                    ..default()
                },
                BackgroundColor(theme.panel_bg),
            ))
            .with_children(|content| {
                spawn_page_rows(
                    content,
                    &theme,
                    &state,
                    &readiness,
                    draft.as_deref(),
                    access.as_deref(),
                    runtime.view(),
                );
            });
            root.spawn((
                SettingsDescription,
                Text::new(description_text(
                    &state,
                    &readiness,
                    draft.as_deref(),
                    access.as_deref(),
                    runtime.view(),
                )),
                Theme::font(16.0),
                SemanticText(TypographyRole::Body),
                TextColor(theme.text_secondary),
                Node {
                    min_height: Val::Px(44.0),
                    ..default()
                },
            ));
            root.spawn((
                SettingsDirtyBarSlot,
                Text::new("0 unsaved domains"),
                Theme::font(14.0),
                SemanticText(TypographyRole::Body),
                TextColor(theme.text_secondary),
                Node {
                    width: Val::Percent(100.0),
                    min_height: Val::Px(1.0),
                    ..default()
                },
            ));
            root.spawn((
                SettingsPromptBar,
                PromptBarBundle::new(prompt_spec(state.focus)),
                PromptProfileOverride(dtx_input::ActiveInputProfiles {
                    keyboard: draft_profiles.keyboard.clone(),
                    midi: draft_profiles.midi.clone(),
                }),
            ));
        });
}

fn spawn_recovery_banners(
    root: &mut ChildSpawnerCommands,
    theme: &Theme,
    banners: &crate::session::SettingsBanners,
) {
    for banner in &banners.0 {
        root.spawn((
            SettingsRecoveryBanner,
            Text::new(format!(
                "Recovery notice — {}\n{}",
                banner.path.display(),
                banner.message
            )),
            Theme::font(15.0),
            SemanticText(TypographyRole::Body),
            TextColor(theme.select_yellow),
            Node {
                width: Val::Percent(100.0),
                padding: UiRect::all(Val::Px(10.0)),
                ..default()
            },
            BackgroundColor(theme.stage_panel_bg),
        ));
    }
}

fn spawn_category_bar(
    root: &mut ChildSpawnerCommands,
    theme: &Theme,
    selected: SettingsPage,
    focus: SettingsFocus,
    layout: CategoryLayout,
) {
    root.spawn((
        SettingsCategoryViewport,
        ScrollPosition::default(),
        Node {
            width: Val::Percent(100.0),
            overflow: category_overflow(layout),
            ..default()
        },
    ))
    .with_children(|viewport| {
        viewport
            .spawn((
                SettingsCategoryStrip,
                Node {
                    min_width: Val::Px(1_032.0),
                    flex_direction: FlexDirection::Row,
                    flex_wrap: FlexWrap::NoWrap,
                    column_gap: Val::Px(8.0),
                    ..default()
                },
            ))
            .with_children(|strip| {
                for page in SettingsPage::ALL {
                    strip
                        .spawn((
                            Button,
                            SettingsTabButton(page),
                            Node {
                                min_width: Val::Px(122.0),
                                height: Val::Px(48.0),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                padding: UiRect::horizontal(Val::Px(12.0)),
                                border: UiRect::all(Val::Px(2.0)),
                                ..default()
                            },
                            BackgroundColor(theme.stage_panel_bg),
                            BorderColor::all(if page == selected {
                                theme.accent
                            } else {
                                theme.stage_panel_border
                            }),
                        ))
                        .with_children(|button| {
                            button.spawn((
                                SettingsTabLabel(page),
                                Text::new(tab_text(page, selected, focus)),
                                Theme::font(16.0),
                                SemanticText(TypographyRole::Label),
                                TextColor(theme.text_primary),
                            ));
                        });
                }
            });
    });
}

const fn category_overflow(layout: CategoryLayout) -> Overflow {
    match layout {
        CategoryLayout::SingleLine => Overflow::visible(),
        CategoryLayout::HorizontalScroll => Overflow::scroll_x(),
    }
}

fn tab_text(page: SettingsPage, selected: SettingsPage, focus: SettingsFocus) -> String {
    let label = page.label().to_ascii_uppercase();
    if page != selected {
        return label;
    }
    if focus == SettingsFocus::Tabs {
        format!(
            "{} {} {label}",
            StateMarker::Focus.label(),
            StateMarker::Selected.label()
        )
    } else {
        format!("{} {label}", StateMarker::Selected.label())
    }
}

fn row_text(row: &SettingsRow, index: usize, focus: SettingsFocus) -> String {
    if matches!(focus, SettingsFocus::Rows { index: focused } | SettingsFocus::Edit { index: focused } if focused == index)
    {
        format!("{} {}", StateMarker::Focus.label(), row.label)
    } else if row.availability != RowAvailability::Enabled {
        format!("{} {}", StateMarker::Disabled.label(), row.label)
    } else {
        row.label.clone()
    }
}

fn spawn_page_rows(
    content: &mut ChildSpawnerCommands,
    theme: &Theme,
    state: &SettingsState,
    readiness: &dtx_input::InputReadiness,
    draft: Option<&crate::draft::SettingsDraft>,
    access: Option<&crate::session::SettingsAccess>,
    runtime: crate::pages::PageRuntime<'_>,
) {
    let rows = crate::pages::runtime_rows(state.page, readiness, draft, access, runtime);
    if rows.is_empty() {
        content.spawn((
            Text::new(state.page.empty_message()),
            Theme::font(16.0),
            SemanticText(TypographyRole::Body),
            TextColor(theme.text_secondary),
        ));
        return;
    }

    let mut current_section = None;
    for (index, row) in rows.iter().enumerate() {
        let section = row_section(state.page, row);
        if section != current_section {
            if let Some(label) = section {
                content.spawn((
                    Text::new(label),
                    Theme::font(14.0),
                    SemanticText(TypographyRole::Label),
                    TextColor(theme.text_secondary),
                    Node {
                        margin: UiRect::new(
                            Val::Px(2.0),
                            Val::Px(2.0),
                            Val::Px(if current_section.is_some() { 14.0 } else { 2.0 }),
                            Val::Px(2.0),
                        ),
                        ..default()
                    },
                ));
            }
            current_section = section;
        }
        let disabled = row.availability != RowAvailability::Enabled;
        content
            .spawn((
                Button,
                SettingsRowButton(index),
                SettingsRowEntity(row.id),
                Node {
                    width: Val::Percent(100.0),
                    min_height: Val::Px(56.0),
                    // Never shrink below content height inside the scroll
                    // viewport; shrinking makes row text spill onto neighbors.
                    flex_shrink: 0.0,
                    flex_direction: FlexDirection::Column,
                    justify_content: JustifyContent::Center,
                    padding: UiRect::axes(Val::Px(14.0), Val::Px(8.0)),
                    border: UiRect::all(Val::Px(2.0)),
                    ..default()
                },
                BackgroundColor(theme.stage_panel_bg),
                BorderColor::all(theme.stage_panel_border),
            ))
            .with_children(|row_entity| {
                row_entity.spawn((
                    SettingsRowLabel {
                        index,
                        id: row.id,
                        disabled,
                    },
                    Text::new(row_text(row, index, state.focus)),
                    Theme::font(16.0),
                    SemanticText(TypographyRole::Label),
                    TextColor(if disabled {
                        theme.text_secondary
                    } else {
                        theme.text_primary
                    }),
                ));
                if !row.value.is_empty() {
                    row_entity.spawn((
                        Text::new(row.value.clone()),
                        Theme::font(14.0),
                        SemanticText(TypographyRole::Body),
                        TextColor(theme.text_secondary),
                    ));
                }
                if !row.description.is_empty() {
                    row_entity.spawn((
                        Text::new(row.description.clone()),
                        Theme::font(14.0),
                        SemanticText(TypographyRole::Body),
                        TextColor(theme.text_secondary),
                    ));
                }
                if let RowAvailability::Disabled { reason } = &row.availability {
                    row_entity.spawn((
                        Text::new(reason.clone()),
                        Theme::font(14.0),
                        SemanticText(TypographyRole::Hint),
                        TextColor(theme.text_secondary),
                    ));
                }
            });
    }
}

/// Stable in-category grouping. Categories remain the public information
/// architecture; these headings reduce scan cost without creating another
/// navigation level.
fn row_section(page: SettingsPage, row: &SettingsRow) -> Option<&'static str> {
    let id = row.id.0;
    match page {
        SettingsPage::Controls => {
            if id == "controls.banner" || id.starts_with("controls.profile") {
                Some("KEYBOARD PROFILE")
            } else if id.starts_with("controls.lane.") {
                Some("DRUM LANES")
            } else if id.starts_with("controls.system.") {
                Some("MENU & LIVE COMMANDS")
            } else {
                Some("BINDING POLICY")
            }
        }
        SettingsPage::Kit => {
            if id.starts_with("kit.status") || id == "kit.port" {
                Some("DEVICE")
            } else if id.starts_with("kit.profile.") {
                Some("MIDI PROFILE")
            } else if id == "kit.threshold" || id == "kit.live-hit" {
                Some("INPUT RESPONSE")
            } else if id.starts_with("kit.lane.") {
                Some("DRUM LANES")
            } else if id.starts_with("kit.system.") {
                Some("MENU & LIVE COMMANDS")
            } else if id.starts_with("kit.throne.") {
                Some("THRONE READINESS")
            } else {
                None
            }
        }
        SettingsPage::Gameplay => match row.source {
            SettingsRowSource::Config(
                SettingId::ScrollSpeed
                | SettingId::InputOffset
                | SettingId::BgmOffset
                | SettingId::PlaySpeed,
            ) => Some("TIMING & SPEED"),
            SettingsRowSource::Config(
                SettingId::FailMode | SettingId::DamageSeverity | SettingId::Metronome,
            ) => Some("RUN RULES"),
            SettingsRowSource::Config(_) => Some("DRUM BEHAVIOR"),
            _ => None,
        },
        _ => None,
    }
}

fn description_text(
    state: &SettingsState,
    readiness: &dtx_input::InputReadiness,
    draft: Option<&crate::draft::SettingsDraft>,
    access: Option<&crate::session::SettingsAccess>,
    runtime: crate::pages::PageRuntime<'_>,
) -> String {
    let rows = crate::pages::runtime_rows(state.page, readiness, draft, access, runtime);
    let index = match state.focus {
        SettingsFocus::Rows { index } | SettingsFocus::Edit { index } => Some(index),
        SettingsFocus::Tabs => None,
    };
    index.and_then(|index| rows.get(index)).map_or_else(
        || format!("{} settings.", state.page.label()),
        |row| row.description.clone(),
    )
}

#[derive(SystemParam)]
struct PointerActionWriters<'w> {
    captures: Option<MessageWriter<'w, crate::capture::BeginBindingCapture>>,
    profile_actions: Option<MessageWriter<'w, crate::pages::controls::ActivateProfileRow>>,
    kit_actions: Option<MessageWriter<'w, crate::kit::ActivateKitRow>>,
    library_actions: Option<MessageWriter<'w, crate::pages::library::ActivateLibraryRow>>,
    exits: Option<MessageWriter<'w, crate::exit::SettingsExitRequest>>,
}

#[allow(clippy::too_many_arguments)]
fn pointer_input(
    mut state: ResMut<SettingsState>,
    stack: Option<Res<game_shell::NavContextStack>>,
    readiness: Option<Res<dtx_input::InputReadiness>>,
    tabs: Query<(&Interaction, &SettingsTabButton), Changed<Interaction>>,
    rows: Query<(&Interaction, &SettingsRowButton), Changed<Interaction>>,
    mut mouse_intents: MessageWriter<MouseIntent>,
    mut draft: Option<ResMut<crate::draft::SettingsDraft>>,
    mut snapshot: Option<ResMut<crate::rows::SettingsEditSnapshot>>,
    mut deep_link: Option<ResMut<crate::model::SettingsDeepLink>>,
    mut previews: Option<MessageWriter<crate::rows::PreviewChanged>>,
    access: Option<Res<crate::session::SettingsAccess>>,
    mut action_writers: PointerActionWriters,
    runtime: crate::pages::PageRuntimeSignals,
) {
    if let Some(stack) = stack {
        if !matches!(
            stack.top(),
            Some(
                game_shell::NavContext::SettingsTabs
                    | game_shell::NavContext::SettingsRows
                    | game_shell::NavContext::SettingsEdit
            )
        ) {
            return;
        }
    }
    let fallback = dtx_input::InputReadiness::default();
    let readiness = readiness.as_deref().unwrap_or(&fallback);
    let mut pressed = false;

    for (interaction, tab) in &tabs {
        if *interaction != Interaction::Pressed {
            continue;
        }
        pressed = true;
        let current_rows = crate::pages::runtime_rows(
            state.page,
            readiness,
            draft.as_deref(),
            access.as_deref(),
            runtime.view(),
        );
        if matches!(state.focus, SettingsFocus::Edit { .. }) {
            if let (Some(draft), Some(snapshot), Some(deep_link)) = (
                draft.as_deref_mut(),
                snapshot.as_deref_mut(),
                deep_link.as_deref_mut(),
            ) {
                if let Some(preview) =
                    accept_pointer_edit(&mut state, &current_rows, draft, snapshot, deep_link)
                {
                    if let Some(previews) = previews.as_mut() {
                        previews.write(preview);
                    }
                }
            }
        }
        state.focus = SettingsFocus::Tabs;
        while state.page != tab.0 {
            let current_rows = crate::pages::runtime_rows(
                state.page,
                readiness,
                draft.as_deref(),
                access.as_deref(),
                runtime.view(),
            );
            reduce_navigation(
                &mut state,
                &current_rows,
                mouse_action(SystemVerb::NavigateRight),
            );
        }
    }

    for (interaction, row) in &rows {
        if *interaction != Interaction::Pressed {
            continue;
        }
        pressed = true;
        let current_rows = crate::pages::runtime_rows(
            state.page,
            readiness,
            draft.as_deref(),
            access.as_deref(),
            runtime.view(),
        );
        if let Some(target) = current_rows.get(row.0).and_then(|candidate| {
            (candidate.availability == RowAvailability::Enabled)
                .then_some(candidate.source)
                .and_then(|source| match source {
                    crate::model::SettingsRowSource::Navigation(target) => Some(target),
                    _ => None,
                })
        }) {
            let target_rows = crate::pages::runtime_rows(
                target.page,
                readiness,
                draft.as_deref(),
                access.as_deref(),
                runtime.view(),
            );
            if let Some(deep_link) = deep_link.as_deref_mut() {
                crate::navigation::focus_settings_target(
                    &mut state,
                    deep_link,
                    target,
                    &target_rows,
                );
            }
            continue;
        }
        if let Some(binding_row) = current_rows
            .get(row.0)
            .filter(|candidate| candidate.availability == RowAvailability::Enabled)
        {
            if binding_row.id == crate::editor::FULL_LAYOUT_ROW_ID {
                if let Some(exits) = action_writers.exits.as_mut() {
                    exits.write(crate::exit::SettingsExitRequest(
                        crate::exit::SettingsExitTarget::FullLayoutEditor,
                    ));
                }
                continue;
            }
            if binding_row.id.0.starts_with("kit.throne.") {
                if let Some(kit_actions) = action_writers.kit_actions.as_mut() {
                    kit_actions.write(crate::kit::ActivateKitRow(binding_row.id));
                }
            } else {
                if let Some(target) = crate::rows::binding_target(binding_row) {
                    if let Some(captures) = action_writers.captures.as_mut() {
                        captures.write(crate::capture::BeginBindingCapture {
                            target,
                            row: binding_row.id,
                        });
                    }
                }
            }
            if matches!(binding_row.source, crate::model::SettingsRowSource::Action(action) if action.starts_with("controls.profile."))
            {
                if let Some(profile_actions) = action_writers.profile_actions.as_mut() {
                    profile_actions
                        .write(crate::pages::controls::ActivateProfileRow(binding_row.id));
                }
            }
            if matches!(binding_row.source, crate::model::SettingsRowSource::Action(action) if action.starts_with("kit."))
            {
                if let Some(kit_actions) = action_writers.kit_actions.as_mut() {
                    kit_actions.write(crate::kit::ActivateKitRow(binding_row.id));
                }
            }
            if let Some(action) = crate::pages::library::activation(binding_row) {
                if let Some(library_actions) = action_writers.library_actions.as_mut() {
                    library_actions.write(action);
                }
            }
        }
        if let (Some(draft), Some(snapshot), Some(deep_link)) = (
            draft.as_deref_mut(),
            snapshot.as_deref_mut(),
            deep_link.as_deref_mut(),
        ) {
            if let Some(preview) = apply_row_click_with_draft(
                &mut state,
                &current_rows,
                row.0,
                draft,
                snapshot,
                deep_link,
            ) {
                if let Some(previews) = previews.as_mut() {
                    previews.write(preview);
                }
            }
        } else {
            apply_row_click(&mut state, &current_rows, row.0);
        }
    }

    if pressed {
        mouse_intents.write(MouseIntent);
    }
}

fn sync_dirty_exit_overlay(
    mut commands: Commands,
    modal: Res<crate::exit::DirtyExitModal>,
    roots: Query<Entity, With<SettingsRoot>>,
    overlays: Query<Entity, With<DirtyExitOverlay>>,
    theme: Option<Res<ThemeResource>>,
) {
    if !modal.is_changed() {
        return;
    }
    if !modal.open {
        for entity in &overlays {
            commands.entity(entity).despawn();
        }
        return;
    }
    if !overlays.is_empty() {
        return;
    }
    let Ok(root) = roots.single() else {
        return;
    };
    let theme = theme.as_deref().copied().unwrap_or_default().0;
    commands.entity(root).with_children(|parent| {
        parent
            .spawn((
                DirtyExitOverlay,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    right: Val::Px(0.0),
                    top: Val::Px(0.0),
                    bottom: Val::Px(0.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.72)),
            ))
            .with_children(|overlay| {
                overlay
                    .spawn((
                        Node {
                            width: Val::Px(520.0),
                            max_width: Val::Percent(90.0),
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(12.0),
                            padding: UiRect::all(Val::Px(24.0)),
                            ..default()
                        },
                        BackgroundColor(theme.panel_bg),
                    ))
                    .with_children(|dialog| {
                        dialog.spawn((
                            Text::new("Unsaved settings"),
                            Theme::font(24.0),
                            SemanticText(TypographyRole::Title),
                            TextColor(theme.text_primary),
                        ));
                        dialog.spawn((
                            Text::new("Apply changes, discard them, or keep editing."),
                            Theme::font(16.0),
                            SemanticText(TypographyRole::Body),
                            TextColor(theme.text_secondary),
                        ));
                        for choice in [
                            crate::exit::DirtyExitChoice::KeepEditing,
                            crate::exit::DirtyExitChoice::DiscardChanges,
                            crate::exit::DirtyExitChoice::ApplyChanges,
                        ] {
                            dialog
                                .spawn((
                                    Button,
                                    DirtyExitButton(choice),
                                    Node {
                                        min_height: Val::Px(48.0),
                                        padding: UiRect::all(Val::Px(12.0)),
                                        ..default()
                                    },
                                    BackgroundColor(theme.stage_panel_bg),
                                ))
                                .with_children(|button| {
                                    button.spawn((
                                        DirtyExitButtonLabel(choice),
                                        Text::new(dirty_exit_choice_text(
                                            choice,
                                            modal.selected,
                                            modal.apply_waiting,
                                        )),
                                        Theme::font(16.0),
                                        SemanticText(TypographyRole::Label),
                                        TextColor(theme.text_primary),
                                    ));
                                });
                        }
                    });
            });
    });
}

fn sync_dirty_exit_focus(
    modal: Res<crate::exit::DirtyExitModal>,
    mut labels: Query<(&DirtyExitButtonLabel, &mut Text)>,
) {
    if !modal.is_changed() {
        return;
    }
    for (label, mut text) in &mut labels {
        let next = dirty_exit_choice_text(label.0, modal.selected, modal.apply_waiting);
        if text.0 != next {
            text.0 = next;
        }
    }
}

fn dirty_exit_pointer(
    buttons: Query<(&Interaction, &DirtyExitButton), Changed<Interaction>>,
    stack: Res<game_shell::NavContextStack>,
    mut modal: ResMut<crate::exit::DirtyExitModal>,
    mut choices: MessageWriter<crate::exit::DirtyExitChoice>,
    mut mouse_intents: MessageWriter<MouseIntent>,
) {
    let handles_pointer = stack.top() == Some(game_shell::NavContext::ModalDialog)
        && modal.open
        && !modal.apply_waiting;
    let mut pressed = None;
    for (interaction, choice) in &buttons {
        if handles_pointer && pressed.is_none() && *interaction == Interaction::Pressed {
            pressed = Some(choice.0);
        }
    }
    if let Some(choice) = pressed {
        modal.selected = dirty_exit_choice_index(choice);
        choices.write(choice);
        mouse_intents.write(MouseIntent);
    }
}

fn overlay_panel(parent: &mut ChildSpawnerCommands, theme: &Theme) -> Entity {
    parent
        .spawn((
            Node {
                width: Val::Px(560.0),
                max_width: Val::Percent(92.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(12.0),
                padding: UiRect::all(Val::Px(24.0)),
                ..default()
            },
            BackgroundColor(theme.panel_bg),
        ))
        .id()
}

fn modal_overlay_node() -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: Val::Px(0.0),
        right: Val::Px(0.0),
        top: Val::Px(0.0),
        bottom: Val::Px(0.0),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    }
}

fn spawn_modal_button<A: Component + Copy>(
    parent: &mut ChildSpawnerCommands,
    action: A,
    label: impl Into<String>,
    theme: &Theme,
) {
    parent
        .spawn((
            Button,
            action,
            Node {
                min_height: Val::Px(44.0),
                padding: UiRect::all(Val::Px(10.0)),
                ..default()
            },
            BackgroundColor(theme.stage_panel_bg),
        ))
        .with_child((
            Text::new(label),
            Theme::font(16.0),
            SemanticText(TypographyRole::Label),
            TextColor(theme.text_primary),
        ));
}

fn sync_profile_workflow_overlay(
    mut commands: Commands,
    workflow: Res<crate::pages::controls::ProfileWorkflowState>,
    roots: Query<Entity, With<SettingsRoot>>,
    overlays: Query<Entity, With<ProfileWorkflowOverlay>>,
    theme: Option<Res<ThemeResource>>,
) {
    if !workflow.is_changed() {
        return;
    }
    for overlay in &overlays {
        commands.entity(overlay).despawn();
    }
    let Some(mode) = workflow.mode else { return };
    let Ok(root) = roots.single() else { return };
    let theme = theme.as_deref().copied().unwrap_or_default().0;
    commands.entity(root).with_children(|root| {
        root.spawn((
            ProfileWorkflowOverlay,
            modal_overlay_node(),
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.76)),
        ))
        .with_children(|overlay| {
            let panel = overlay_panel(overlay, &theme);
            overlay.commands().entity(panel).with_children(|dialog| {
                let (title, instructions) = match mode {
                    crate::pages::controls::ProfileWorkflowMode::Select => (
                        "Select keyboard profile",
                        "Choose the profile used by the draft.",
                    ),
                    crate::pages::controls::ProfileWorkflowMode::Create => (
                        "Create keyboard profile",
                        "Type a unique profile name, then confirm.",
                    ),
                    crate::pages::controls::ProfileWorkflowMode::Rename => (
                        "Rename keyboard profile",
                        "Edit the profile name, then confirm.",
                    ),
                    crate::pages::controls::ProfileWorkflowMode::Delete => (
                        "Delete keyboard profile",
                        "This removes only the active user profile.",
                    ),
                };
                dialog.spawn((
                    Text::new(title),
                    Theme::font(24.0),
                    SemanticText(TypographyRole::Title),
                    TextColor(theme.text_primary),
                ));
                dialog.spawn((
                    Text::new(instructions),
                    Theme::font(16.0),
                    SemanticText(TypographyRole::Body),
                    TextColor(theme.text_secondary),
                ));
                match mode {
                    crate::pages::controls::ProfileWorkflowMode::Select => {
                        for (index, name) in workflow.choices.iter().enumerate() {
                            let marker = if index == workflow.selected {
                                format!("{} ", StateMarker::Focus.label())
                            } else {
                                String::new()
                            };
                            spawn_modal_button(
                                dialog,
                                ProfileWorkflowButton(
                                    crate::pages::controls::ProfileModalAction::Choose(index),
                                ),
                                format!("{marker}{name}"),
                                &theme,
                            );
                        }
                    }
                    crate::pages::controls::ProfileWorkflowMode::Create
                    | crate::pages::controls::ProfileWorkflowMode::Rename => {
                        dialog.spawn((
                            Text::new(format!("Name: {}", workflow.input)),
                            Theme::font(18.0),
                            SemanticText(TypographyRole::Label),
                            TextColor(theme.text_primary),
                        ));
                    }
                    crate::pages::controls::ProfileWorkflowMode::Delete => {
                        dialog.spawn((
                            Text::new(format!(
                                "Delete {}? Safe default: {}",
                                workflow.active_name, workflow.fallback_name
                            )),
                            Theme::font(18.0),
                            SemanticText(TypographyRole::Body),
                            TextColor(theme.text_primary),
                        ));
                    }
                }
                if let Some(error) = &workflow.error {
                    dialog.spawn((
                        Text::new(error.clone()),
                        Theme::font(15.0),
                        SemanticText(TypographyRole::Hint),
                        TextColor(theme.judgment_miss),
                    ));
                }
                if mode != crate::pages::controls::ProfileWorkflowMode::Select {
                    spawn_modal_button(
                        dialog,
                        ProfileWorkflowButton(crate::pages::controls::ProfileModalAction::Confirm),
                        "Confirm",
                        &theme,
                    );
                }
                spawn_modal_button(
                    dialog,
                    ProfileWorkflowButton(crate::pages::controls::ProfileModalAction::Cancel),
                    "Cancel",
                    &theme,
                );
            });
        });
    });
}

fn profile_workflow_pointer(
    buttons: Query<(&Interaction, &ProfileWorkflowButton), Changed<Interaction>>,
    workflow: Res<crate::pages::controls::ProfileWorkflowState>,
    stack: Res<game_shell::NavContextStack>,
    mut actions: MessageWriter<crate::pages::controls::ProfileModalAction>,
    mut mouse: MessageWriter<MouseIntent>,
) {
    if !workflow.is_open() || stack.top() != Some(game_shell::NavContext::ModalDialog) {
        return;
    }
    if let Some(action) = buttons.iter().find_map(|(interaction, action)| {
        (*interaction == Interaction::Pressed).then_some(action.0)
    }) {
        actions.write(action);
        mouse.write(MouseIntent);
    }
}

fn sync_kit_workflow_overlay(
    mut commands: Commands,
    workflow: Res<crate::kit::KitWorkflowState>,
    guided: Res<crate::kit::GuidedThroneState>,
    roots: Query<Entity, With<SettingsRoot>>,
    overlays: Query<Entity, With<KitWorkflowOverlay>>,
    theme: Option<Res<ThemeResource>>,
) {
    if !workflow.is_changed() && !guided.is_changed() {
        return;
    }
    for overlay in &overlays {
        commands.entity(overlay).despawn();
    }
    let Some(mode) = workflow.mode else { return };
    let Ok(root) = roots.single() else { return };
    let theme = theme.as_deref().copied().unwrap_or_default().0;
    commands.entity(root).with_children(|root| {
        root.spawn((KitWorkflowOverlay, modal_overlay_node(), BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.76))))
            .with_children(|overlay| {
                let panel = overlay_panel(overlay, &theme);
                overlay.commands().entity(panel).with_children(|dialog| {
                    let title = match mode {
                        crate::kit::KitWorkflowMode::Port => "Select MIDI input port",
                        crate::kit::KitWorkflowMode::ProfileSelect => "Select MIDI profile",
                        crate::kit::KitWorkflowMode::ProfileCreate => "Create MIDI profile",
                        crate::kit::KitWorkflowMode::ProfileRename => "Rename MIDI profile",
                        crate::kit::KitWorkflowMode::ProfileDelete => "Delete MIDI profile",
                        crate::kit::KitWorkflowMode::Threshold => "Velocity threshold",
                        crate::kit::KitWorkflowMode::Guided => "Guided throne test",
                    };
                    dialog.spawn((Text::new(title), Theme::font(24.0), SemanticText(TypographyRole::Title), TextColor(theme.text_primary)));
                    if matches!(mode, crate::kit::KitWorkflowMode::Port | crate::kit::KitWorkflowMode::ProfileSelect) {
                        for (index, choice) in workflow.choices.iter().enumerate() {
                            let marker = if workflow.selected == index { format!("{} ", StateMarker::Focus.label()) } else { String::new() };
                            spawn_modal_button(dialog, KitWorkflowButton(crate::kit::KitModalAction::Choose(index)), format!("{marker}{choice}"), &theme);
                        }
                    } else {
                        let copy = match mode {
                            crate::kit::KitWorkflowMode::ProfileDelete => format!("Delete {}? Safe default: {}", workflow.active_name, workflow.fallback_name),
                            crate::kit::KitWorkflowMode::Threshold => format!("Value: {} (0–127)", workflow.input),
                            crate::kit::KitWorkflowMode::Guided => "Strike the requested MIDI note. Rebind and Clear use the same exclusive capture policy as Kit bindings.".to_owned(),
                            _ => format!("Name: {}", workflow.input),
                        };
                        dialog.spawn((Text::new(copy), Theme::font(18.0), SemanticText(TypographyRole::Body), TextColor(theme.text_primary)));
                        if mode == crate::kit::KitWorkflowMode::Threshold {
                            spawn_modal_button(dialog, KitWorkflowButton(crate::kit::KitModalAction::Adjust(-1)), "Decrease", &theme);
                            spawn_modal_button(dialog, KitWorkflowButton(crate::kit::KitModalAction::Adjust(1)), "Increase", &theme);
                        }
                        if mode == crate::kit::KitWorkflowMode::Guided {
                            let status = match (&guided.expected, &guided.last_outcome) {
                                (Some(verb), Some(outcome)) => format!("Expected: {} · Last result: {}", verb.label(), crate::kit::guided_outcome_copy(outcome)),
                                (Some(verb), None) => format!("Expected: {}", verb.label()),
                                (None, Some(outcome)) => format!("Complete · Last result: {}", crate::kit::guided_outcome_copy(outcome)),
                                (None, None) => "Not active".into(),
                            };
                            dialog.spawn((Text::new(status), Theme::font(16.0), SemanticText(TypographyRole::Hint), TextColor(theme.text_secondary)));
                            if crate::kit::guided_mutations_available(&guided) {
                                spawn_modal_button(dialog, KitWorkflowButton(crate::kit::KitModalAction::Rebind), "Rebind", &theme);
                                spawn_modal_button(dialog, KitWorkflowButton(crate::kit::KitModalAction::Clear), "Clear", &theme);
                            }
                        }
                    }
                    if let Some(error) = &workflow.error {
                        dialog.spawn((Text::new(error.clone()), Theme::font(15.0), SemanticText(TypographyRole::Hint), TextColor(theme.judgment_miss)));
                    }
                    if !matches!(mode, crate::kit::KitWorkflowMode::Port | crate::kit::KitWorkflowMode::ProfileSelect | crate::kit::KitWorkflowMode::Guided) {
                        spawn_modal_button(dialog, KitWorkflowButton(crate::kit::KitModalAction::Confirm), "Confirm", &theme);
                    }
                    spawn_modal_button(dialog, KitWorkflowButton(crate::kit::KitModalAction::Cancel), "Cancel", &theme);
                });
            });
    });
}

fn kit_workflow_pointer(
    buttons: Query<(&Interaction, &KitWorkflowButton), Changed<Interaction>>,
    workflow: Res<crate::kit::KitWorkflowState>,
    stack: Res<game_shell::NavContextStack>,
    mut actions: MessageWriter<crate::kit::KitModalAction>,
    mut mouse: MessageWriter<MouseIntent>,
) {
    if !workflow.is_open() || stack.top() != Some(game_shell::NavContext::ModalDialog) {
        return;
    }
    if let Some(action) = buttons.iter().find_map(|(interaction, action)| {
        (*interaction == Interaction::Pressed).then_some(action.0)
    }) {
        actions.write(action);
        mouse.write(MouseIntent);
    }
}

fn sync_binding_capture_overlay(
    mut commands: Commands,
    capture: Res<crate::capture::BindingCaptureState>,
    roots: Query<Entity, With<SettingsRoot>>,
    overlays: Query<Entity, With<BindingCaptureOverlay>>,
    theme: Option<Res<ThemeResource>>,
) {
    if !capture.is_changed() {
        return;
    }
    for overlay in &overlays {
        commands.entity(overlay).despawn();
    }
    let Some(target) = capture.target else { return };
    let Ok(root) = roots.single() else { return };
    let theme = theme.as_deref().copied().unwrap_or_default().0;
    commands.entity(root).with_children(|root| {
        root.spawn((BindingCaptureOverlay, modal_overlay_node(), BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.76))))
            .with_children(|overlay| {
                let panel = overlay_panel(overlay, &theme);
                overlay.commands().entity(panel).with_children(|dialog| {
                    let device = if matches!(target, crate::rows::BindingTarget::KeyboardLane(_) | crate::rows::BindingTarget::KeyboardSystem(_)) { "keyboard key" } else { "MIDI note" };
                    let target_label = match target {
                        crate::rows::BindingTarget::KeyboardLane(lane) => format!("{} keyboard binding", crate::pages::controls::lane_label(lane)),
                        crate::rows::BindingTarget::KeyboardSystem(verb) => format!("{} keyboard shortcut", verb.label()),
                        crate::rows::BindingTarget::MidiLane(lane) => format!("{} MIDI binding", crate::pages::controls::lane_label(lane)),
                        crate::rows::BindingTarget::MidiSystem(verb) => format!("{} MIDI shortcut", verb.label()),
                    };
                    dialog.spawn((Text::new("Binding capture"), Theme::font(24.0), SemanticText(TypographyRole::Title), TextColor(theme.text_primary)));
                    dialog.spawn((Text::new(format!("Target: {target_label}\nPress a {device}. Escape cancels; Delete clears only this binding.")), Theme::font(16.0), SemanticText(TypographyRole::Body), TextColor(theme.text_secondary)));
                    if let Some(candidate) = capture.candidate {
                        dialog.spawn((Text::new(format!("Pending candidate: {}", crate::capture::capture_candidate_label(candidate))), Theme::font(17.0), SemanticText(TypographyRole::Label), TextColor(theme.text_primary)));
                        if capture.confirmation_required() {
                            spawn_modal_button(dialog, BindingCaptureButton(crate::capture::CaptureModalAction::Confirm), "Confirm replacement", &theme);
                        }
                    }
                    if let Some(error) = &capture.error {
                        dialog.spawn((Text::new(error.clone()), Theme::font(15.0), SemanticText(TypographyRole::Hint), TextColor(theme.judgment_miss)));
                    }
                    spawn_modal_button(dialog, BindingCaptureButton(crate::capture::CaptureModalAction::Clear), "Clear binding", &theme);
                    spawn_modal_button(dialog, BindingCaptureButton(crate::capture::CaptureModalAction::Cancel), "Cancel", &theme);
                });
            });
    });
}

fn binding_capture_pointer(
    buttons: Query<(&Interaction, &BindingCaptureButton), Changed<Interaction>>,
    capture: Res<crate::capture::BindingCaptureState>,
    stack: Res<game_shell::NavContextStack>,
    mut actions: MessageWriter<crate::capture::CaptureModalAction>,
    mut mouse: MessageWriter<MouseIntent>,
) {
    if !capture.is_open() || stack.top() != Some(game_shell::NavContext::BindingCapture) {
        return;
    }
    if let Some(action) = buttons.iter().find_map(|(interaction, action)| {
        (*interaction == Interaction::Pressed).then_some(action.0)
    }) {
        actions.write(action);
        mouse.write(MouseIntent);
    }
}

fn suppress_underlay_prompt_during_input_workflow(
    workflow: Res<crate::pages::controls::ProfileWorkflowState>,
    kit_workflow: Res<crate::kit::KitWorkflowState>,
    capture: Res<crate::capture::BindingCaptureState>,
    mut prompts: Query<&mut Node, With<SettingsPromptBar>>,
) {
    let display = if workflow.is_open() || kit_workflow.is_open() || capture.is_open() {
        Display::None
    } else {
        Display::Flex
    };
    for mut node in &mut prompts {
        if node.display != display {
            node.display = display;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_focus_markers(
    state: Res<SettingsState>,
    theme: Option<Res<ThemeResource>>,
    readiness: Option<Res<dtx_input::InputReadiness>>,
    draft: Option<Res<crate::draft::SettingsDraft>>,
    access: Option<Res<crate::session::SettingsAccess>>,
    runtime: crate::pages::PageRuntimeSignals,
    mut tab_buttons: Query<(&SettingsTabButton, &mut BorderColor)>,
    mut tabs: Query<(&SettingsTabLabel, &mut Text), Without<SettingsRowLabel>>,
    mut rows: Query<(&SettingsRowLabel, &mut Text), Without<SettingsTabLabel>>,
) {
    let theme = theme.as_deref().copied().unwrap_or_default().0;
    let fallback = dtx_input::InputReadiness::default();
    let readiness = readiness.as_deref().unwrap_or(&fallback);
    let page_rows = crate::pages::runtime_rows(
        state.page,
        readiness,
        draft.as_deref(),
        access.as_deref(),
        runtime.view(),
    );
    for (tab, mut text) in &mut tabs {
        let next = tab_text(tab.0, state.page, state.focus);
        if text.0 != next {
            text.0 = next;
        }
    }
    for (tab, mut border) in &mut tab_buttons {
        border.set_all(if tab.0 == state.page {
            theme.accent
        } else {
            theme.stage_panel_border
        });
    }
    for (label, mut text) in &mut rows {
        let Some(row) = page_rows.get(label.index).filter(|row| row.id == label.id) else {
            continue;
        };
        debug_assert_eq!(label.disabled, row.availability != RowAvailability::Enabled);
        let next = row_text(row, label.index, state.focus);
        if text.0 != next {
            text.0 = next;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_page_content(
    mut commands: Commands,
    state: Res<SettingsState>,
    theme: Option<Res<ThemeResource>>,
    readiness: Option<Res<dtx_input::InputReadiness>>,
    draft: Option<Res<crate::draft::SettingsDraft>>,
    access: Option<Res<crate::session::SettingsAccess>>,
    runtime: crate::pages::PageRuntimeSignals,
    mut content: Query<(Entity, &mut SettingsPageContent, &mut ScrollPosition)>,
    mut descriptions: Query<&mut Text, With<SettingsDescription>>,
) {
    let theme = theme.as_deref().copied().unwrap_or_default().0;
    let readiness = readiness.as_deref().cloned().unwrap_or_default();
    for (entity, mut rendered, mut scroll) in &mut content {
        let draft_changed = draft.as_ref().is_some_and(|draft| draft.is_changed());
        let access_changed = access.as_ref().is_some_and(|access| access.is_changed());
        if rendered.page == state.page
            && rendered.readiness == readiness
            && !draft_changed
            && !access_changed
            && !runtime.is_changed()
        {
            continue;
        }
        if rendered.page != state.page && scroll.0 != Vec2::ZERO {
            // A new tab starts at the top; keeping the previous tab's offset
            // opens mid-list with the first cards clipped above the viewport.
            scroll.0 = Vec2::ZERO;
        }
        rendered.page = state.page;
        rendered.readiness = readiness.clone();
        commands
            .entity(entity)
            .despawn_children()
            .with_children(|parent| {
                spawn_page_rows(
                    parent,
                    &theme,
                    &state,
                    &readiness,
                    draft.as_deref(),
                    access.as_deref(),
                    runtime.view(),
                );
            });
    }
    for mut text in &mut descriptions {
        let next = description_text(
            &state,
            &readiness,
            draft.as_deref(),
            access.as_deref(),
            runtime.view(),
        );
        if text.0 != next {
            text.0 = next;
        }
    }
}

fn sync_prompt(
    state: Res<SettingsState>,
    mut prompts: Query<&mut PromptBar, With<SettingsPromptBar>>,
) {
    if !state.is_changed() {
        return;
    }
    let spec = prompt_spec(state.focus);
    for mut prompt in &mut prompts {
        if prompt.spec != spec {
            prompt.spec = spec.clone();
        }
    }
}

fn sync_prompt_draft_profiles(
    profiles: Res<crate::model::SettingsDraftProfiles>,
    mut overrides: Query<&mut PromptProfileOverride, With<SettingsPromptBar>>,
) {
    if !profiles.is_changed() {
        return;
    }
    let next = dtx_input::ActiveInputProfiles {
        keyboard: profiles.keyboard.clone(),
        midi: profiles.midi.clone(),
    };
    for mut profile_override in &mut overrides {
        if profile_override.0.keyboard != next.keyboard || profile_override.0.midi != next.midi {
            profile_override.0 = next.clone();
        }
    }
}

fn sync_category_layout(
    windows: Query<&Window, (With<PrimaryWindow>, Changed<Window>)>,
    mut viewports: Query<&mut Node, With<SettingsCategoryViewport>>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let overflow = category_overflow(category_layout(window.width()));
    for node in &mut viewports {
        set_category_overflow(node, overflow);
    }
}

fn set_category_overflow(mut node: Mut<'_, Node>, overflow: Overflow) {
    if node.as_ref().overflow == overflow {
        return;
    }
    node.overflow = overflow;
}

fn reveal_selected_tab(
    state: Res<SettingsState>,
    mut viewports: Query<
        (
            &ComputedNode,
            &bevy::ui::UiGlobalTransform,
            &mut ScrollPosition,
        ),
        With<SettingsCategoryViewport>,
    >,
    tabs: Query<(
        &SettingsTabButton,
        &ComputedNode,
        &bevy::ui::UiGlobalTransform,
    )>,
) {
    let Some((_, tab_node, tab_transform)) = tabs.iter().find(|(tab, _, _)| tab.0 == state.page)
    else {
        return;
    };
    for (viewport_node, viewport_transform, mut scroll) in &mut viewports {
        let viewport_inv = viewport_node.inverse_scale_factor();
        let viewport_width = viewport_node.size().x * viewport_inv;
        if viewport_width <= 0.0 {
            continue;
        }
        let viewport_left = viewport_transform.translation.x * viewport_inv - viewport_width / 2.0;
        let tab_inv = tab_node.inverse_scale_factor();
        let tab_width = tab_node.size().x * tab_inv;
        let tab_left = tab_transform.translation.x * tab_inv - tab_width / 2.0;
        let tab_start = scroll.0.x + tab_left - viewport_left;
        let tab_end = tab_start + tab_width;
        let max_offset =
            (viewport_node.content_size().x - viewport_node.size().x).max(0.0) * viewport_inv;
        let next = reveal_offset(scroll.0.x, viewport_width, tab_start, tab_end, max_offset);
        if scroll.0.x != next {
            scroll.0.x = next;
        }
    }
}

fn reveal_selected_row(
    state: Res<SettingsState>,
    mut last_followed: Local<Option<(SettingsPage, usize)>>,
    mut viewports: Query<
        (
            &ComputedNode,
            &bevy::ui::UiGlobalTransform,
            &mut ScrollPosition,
        ),
        With<SettingsPageContent>,
    >,
    rows: Query<(
        &SettingsRowButton,
        &ComputedNode,
        &bevy::ui::UiGlobalTransform,
    )>,
) {
    let focused = match state.focus {
        SettingsFocus::Rows { index } | SettingsFocus::Edit { index } => index,
        SettingsFocus::Tabs => return,
    };
    // Scroll-follow only when the followed row changes; running every frame
    // would snap the viewport back and fight mouse-wheel scrolling.
    let key = (state.page, focused);
    if *last_followed == Some(key) {
        return;
    }
    let Some((_, row_node, row_transform)) = rows.iter().find(|(row, _, _)| row.0 == focused)
    else {
        return;
    };
    *last_followed = Some(key);
    for (viewport_node, viewport_transform, mut scroll) in &mut viewports {
        let viewport_inv = viewport_node.inverse_scale_factor();
        let viewport_height = viewport_node.size().y * viewport_inv;
        if viewport_height <= 0.0 {
            continue;
        }
        let viewport_top = viewport_transform.translation.y * viewport_inv - viewport_height / 2.0;
        let row_inv = row_node.inverse_scale_factor();
        let row_height = row_node.size().y * row_inv;
        let row_top = row_transform.translation.y * row_inv - row_height / 2.0;
        let row_start = scroll.0.y + row_top - viewport_top - REVEAL_INSET;
        let row_end = row_start + row_height + REVEAL_INSET * 2.0;
        let max_offset =
            (viewport_node.content_size().y - viewport_node.size().y).max(0.0) * viewport_inv;
        let next = reveal_offset(scroll.0.y, viewport_height, row_start, row_end, max_offset);
        if scroll.0.y != next {
            scroll.0.y = next;
        }
    }
}

/// Mouse-wheel scrolling for the rows viewport. Bevy clamps `ScrollPosition`
/// to the content bounds during layout, so only the lower bound needs
/// guarding here (same convention as game-results `scroll_result`).
fn scroll_rows_wheel(
    mut wheel: MessageReader<bevy::input::mouse::MouseWheel>,
    mut viewports: Query<&mut ScrollPosition, With<SettingsPageContent>>,
    mut mouse_intents: MessageWriter<MouseIntent>,
) {
    let delta: f32 = wheel.read().map(|event| event.y * 48.0).sum();
    if delta == 0.0 {
        return;
    }
    if !viewports.is_empty() {
        mouse_intents.write(MouseIntent);
    }
    for mut scroll in &mut viewports {
        scroll.0.y = (scroll.0.y - delta).max(0.0);
    }
}

fn sync_dirty_bar(
    draft: Option<Res<crate::draft::SettingsDraft>>,
    status: Option<Res<crate::persistence::SettingsSaveStatus>>,
    mut bars: Query<&mut Text, With<SettingsDirtyBarSlot>>,
) {
    let Some(draft) = draft else {
        return;
    };
    let copy = status.as_deref().map_or_else(
        || crate::persistence::unsaved_domains_copy(&draft),
        |status| crate::persistence::save_status_copy(&draft, status),
    );
    for mut text in &mut bars {
        if text.0 != copy {
            text.0.clone_from(&copy);
        }
    }
}

pub(super) fn plugin(app: &mut App) {
    app.add_message::<MouseIntent>()
        // Idempotent with InputPlugin; keeps plugin-only test apps valid.
        .add_message::<bevy::input::mouse::MouseWheel>()
        .add_systems(
            Update,
            (
                dirty_exit_pointer,
                profile_workflow_pointer,
                kit_workflow_pointer,
                binding_capture_pointer,
                pointer_input,
                scroll_rows_wheel,
            )
                .before(NavRouterSet)
                .run_if(in_state(game_shell::AppState::Settings)),
        )
        .add_systems(
            Update,
            (
                sync_page_content,
                sync_focus_markers,
                sync_prompt,
                sync_prompt_draft_profiles.after(crate::pages::controls::refresh_draft_profiles),
                sync_category_layout,
                sync_dirty_bar,
                sync_dirty_exit_overlay,
                sync_dirty_exit_focus,
                sync_profile_workflow_overlay,
                sync_kit_workflow_overlay,
                sync_binding_capture_overlay,
            )
                .chain()
                .after(crate::navigation::consume_settings_navigation)
                .after(crate::pages::library::LibraryActionSet)
                .after(crate::pages::library_import::LibraryImportPollSet)
                .after(crate::persistence::apply_settings_messages)
                .before(PromptBarUpdateSet)
                .run_if(in_state(game_shell::AppState::Settings)),
        )
        .add_systems(
            Update,
            suppress_underlay_prompt_during_input_workflow
                .after(PromptBarUpdateSet)
                .run_if(in_state(game_shell::AppState::Settings)),
        )
        .add_systems(
            PostUpdate,
            (reveal_selected_tab, reveal_selected_row)
                .after(UiSystems::Layout)
                .run_if(in_state(game_shell::AppState::Settings)),
        );
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    use bevy::prelude::*;
    use dtx_ui::widget::nav_legend::{render_prompt_items, PromptBar, PromptDevice};
    use game_shell::{MouseIntent, NavAction};

    use super::*;
    use crate::{
        model::{RowAvailability, RowId, SettingsPage, SettingsRow, SettingsRowKind},
        navigation::SettingsNavEffect,
        state::{SettingsFocus, SettingsState},
    };

    #[test]
    fn category_bar_fits_reference_widths_and_scrolls_narrow_widths() {
        assert_eq!(category_layout(1280.0), CategoryLayout::SingleLine);
        assert_eq!(category_layout(1920.0), CategoryLayout::SingleLine);
        assert_eq!(category_layout(900.0), CategoryLayout::HorizontalScroll);
    }

    #[test]
    fn category_labels_are_exact_uppercase_and_stably_ordered() {
        assert_eq!(
            SettingsPage::ALL.map(|page| page.label().to_ascii_uppercase()),
            [
                "SETUP",
                "CONTROLS",
                "KIT",
                "AUDIO",
                "GAMEPLAY",
                "VISUALS",
                "LIBRARY",
                "ACCESSIBILITY",
            ]
        );
    }

    #[test]
    fn reveal_offset_clamps_and_moves_only_when_selected_tab_is_hidden() {
        assert_eq!(reveal_offset(0.0, 400.0, 40.0, 120.0, 600.0), 0.0);
        assert_eq!(reveal_offset(0.0, 400.0, 430.0, 510.0, 600.0), 110.0);
        assert_eq!(reveal_offset(350.0, 400.0, 280.0, 340.0, 600.0), 280.0);
        assert_eq!(reveal_offset(590.0, 400.0, 950.0, 1050.0, 600.0), 600.0);
    }

    #[test]
    fn tab_change_resets_rows_scroll_to_top() {
        let mut app = App::new();
        app.insert_resource(SettingsState::default())
            .add_systems(Update, sync_page_content);
        let viewport = app
            .world_mut()
            .spawn((
                SettingsPageContent {
                    page: SettingsState::default().page,
                    readiness: dtx_input::InputReadiness::default(),
                },
                ScrollPosition(Vec2::new(0.0, 240.0)),
            ))
            .id();
        // Same page: the offset survives repeated syncs.
        app.update();
        assert_eq!(
            app.world().get::<ScrollPosition>(viewport).unwrap().0.y,
            240.0
        );
        // Tab switch: the new page opens at the top.
        app.world_mut().resource_mut::<SettingsState>().page = SettingsPage::Accessibility;
        app.update();
        assert_eq!(
            app.world().get::<ScrollPosition>(viewport).unwrap().0,
            Vec2::ZERO
        );
    }

    #[test]
    fn prompts_match_each_semantic_focus_level() {
        let labels = |focus| {
            prompt_spec(focus)
                .actions
                .into_iter()
                .map(|action| action.text)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            labels(SettingsFocus::Tabs),
            ["Category", "Open", "Search", "Home"]
        );
        assert_eq!(
            labels(SettingsFocus::Rows { index: 0 }),
            ["Move", "Open", "Search", "Categories"]
        );
        assert_eq!(
            labels(SettingsFocus::Edit { index: 0 }),
            ["Adjust", "Keep", "Cancel"]
        );
    }

    #[test]
    fn edit_adjust_prompt_never_renders_unbound_as_a_key_chip() {
        let profiles = dtx_input::ActiveInputProfiles::default();
        let items = render_prompt_items(
            &prompt_spec(SettingsFocus::Edit { index: 0 }),
            PromptDevice::Keyboard,
            &profiles,
        );
        let adjust = items
            .iter()
            .find(|item| item.text == "Adjust")
            .expect("Adjust prompt");
        assert_ne!(adjust.binding, "Unbound");
        assert!(adjust.binding.contains('←') && adjust.binding.contains('→'));
    }

    #[test]
    fn every_focus_level_has_an_honest_mouse_click_prompt() {
        let profiles = dtx_input::ActiveInputProfiles::default();
        for (focus, expected) in [
            (SettingsFocus::Tabs, "Open"),
            (SettingsFocus::Rows { index: 0 }, "Open"),
            (SettingsFocus::Edit { index: 0 }, "Keep"),
        ] {
            let items = render_prompt_items(&prompt_spec(focus), PromptDevice::Mouse, &profiles);
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].binding, "Click");
            assert_eq!(items[0].text, expected);
        }
    }

    #[test]
    fn draft_prompt_override_changes_labels_without_touching_committed_profiles() {
        let mut committed = dtx_input::ActiveInputProfiles::default();
        committed
            .keyboard
            .system
            .insert(SystemVerb::Confirm, vec![dtx_input::KeyCode::KeyQ]);
        let committed_snapshot = committed.clone();
        let mut app = App::new();
        app.insert_resource(committed)
            .init_resource::<crate::model::SettingsDraftProfiles>()
            .add_systems(Update, sync_prompt_draft_profiles)
            .world_mut()
            .spawn((
                SettingsPromptBar,
                PromptProfileOverride(dtx_input::ActiveInputProfiles::default()),
            ));
        app.world_mut()
            .resource_mut::<crate::model::SettingsDraftProfiles>()
            .keyboard
            .system
            .insert(SystemVerb::Confirm, vec![dtx_input::KeyCode::KeyW]);

        app.update();

        let profile_override = app
            .world_mut()
            .query_filtered::<&PromptProfileOverride, With<SettingsPromptBar>>()
            .single(app.world())
            .expect("Settings prompt override exists");
        let rendered = render_prompt_items(
            &PromptSpec::new(vec![PromptAction::new(
                "Open",
                [PromptTrigger::Verb(SystemVerb::Confirm)],
            )]),
            PromptDevice::Keyboard,
            &profile_override.0,
        );
        assert_eq!(rendered[0].binding, "W");
        assert_eq!(
            app.world()
                .resource::<dtx_input::ActiveInputProfiles>()
                .keyboard
                .system,
            committed_snapshot.keyboard.system
        );
    }

    #[test]
    fn disabled_or_missing_row_click_cannot_normalize_into_a_neighbor() {
        let enabled = |id| SettingsRow::action(RowId(id), id);
        let mut disabled = SettingsRow::action(RowId("disabled"), "disabled");
        disabled.availability = RowAvailability::Disabled {
            reason: "Unavailable".into(),
        };
        let rows = [enabled("before"), disabled, enabled("after")];

        for index in [1, usize::MAX] {
            let mut state = SettingsState {
                page: SettingsPage::Controls,
                focus: SettingsFocus::Tabs,
            };
            assert_eq!(
                apply_row_click(&mut state, &rows, index),
                SettingsNavEffect::None
            );
            assert_eq!(state.focus, SettingsFocus::Tabs);
        }
    }

    #[test]
    fn clicking_the_current_edit_row_accepts_instead_of_reopening() {
        let mut row = SettingsRow::action(RowId("toggle"), "toggle");
        row.kind = SettingsRowKind::Toggle;
        let rows = [row, SettingsRow::action(RowId("audio.other"), "Other row")];
        let mut state = SettingsState {
            page: SettingsPage::Controls,
            focus: SettingsFocus::Edit { index: 0 },
        };

        assert_eq!(
            apply_row_click(&mut state, &rows, 0),
            SettingsNavEffect::AcceptEdit(RowId("toggle"))
        );
        assert_eq!(state.focus, SettingsFocus::Rows { index: 0 });
    }

    #[test]
    fn pointer_accept_clears_snapshot_and_later_cancel_restores_the_accepted_value() {
        let descriptor =
            dtx_config::settings::descriptor(dtx_config::settings::SettingId::MasterVolume);
        let row = SettingsRow {
            id: RowId(descriptor.id.key()),
            label: descriptor.label.into(),
            value: String::new(),
            description: String::new(),
            keywords: Vec::new(),
            kind: SettingsRowKind::Slider,
            availability: RowAvailability::Enabled,
            source: crate::model::SettingsRowSource::Config(descriptor.id),
            preview_effect: crate::model::PreviewEffect::Volume,
        };
        let rows = [row, SettingsRow::action(RowId("audio.other"), "Other row")];
        let mut draft = crate::draft::SettingsDraft::from_entries(
            dtx_config::Config::default(),
            dtx_input::profiles::keyboard_registry(),
            dtx_input::profiles::midi_registry(),
        );
        let mut snapshot = crate::rows::SettingsEditSnapshot::default();
        let mut deep_link = crate::model::SettingsDeepLink::default();
        let mut state = SettingsState {
            page: SettingsPage::Audio,
            focus: SettingsFocus::Edit { index: 0 },
        };
        snapshot.begin(rows[0].id, &draft);
        crate::rows::dispatch_row_command_with_snapshot(
            &rows[0],
            crate::rows::RowCommand::Adjust {
                delta: -1,
                coarse: false,
            },
            &mut draft,
            &mut snapshot,
        )
        .expect("keyboard adjust succeeds");
        let accepted = draft.config.draft.audio.master_volume;

        apply_row_click_with_draft(
            &mut state,
            &rows,
            0,
            &mut draft,
            &mut snapshot,
            &mut deep_link,
        );
        assert!(snapshot.is_empty());

        snapshot.begin(rows[0].id, &draft);
        crate::rows::dispatch_row_command_with_snapshot(
            &rows[0],
            crate::rows::RowCommand::Adjust {
                delta: -1,
                coarse: false,
            },
            &mut draft,
            &mut snapshot,
        )
        .expect("second adjust succeeds");
        crate::rows::dispatch_row_command_with_snapshot(
            &rows[0],
            crate::rows::RowCommand::CancelEdit,
            &mut draft,
            &mut snapshot,
        )
        .expect("cancel succeeds");
        assert_eq!(draft.config.draft.audio.master_volume, accepted);

        state.focus = SettingsFocus::Edit { index: 0 };
        snapshot.begin(rows[0].id, &draft);
        crate::rows::dispatch_row_command_with_snapshot(
            &rows[0],
            crate::rows::RowCommand::Adjust {
                delta: -1,
                coarse: false,
            },
            &mut draft,
            &mut snapshot,
        )
        .expect("other-row adjustment succeeds");
        let accepted_by_other_row = draft.config.draft.audio.master_volume;
        apply_row_click_with_draft(
            &mut state,
            &rows,
            1,
            &mut draft,
            &mut snapshot,
            &mut deep_link,
        );
        assert!(snapshot.is_empty());
        assert_eq!(
            draft.config.draft.audio.master_volume,
            accepted_by_other_row
        );

        state.focus = SettingsFocus::Edit { index: 0 };
        snapshot.begin(rows[0].id, &draft);
        crate::rows::dispatch_row_command_with_snapshot(
            &rows[0],
            crate::rows::RowCommand::Adjust {
                delta: -1,
                coarse: false,
            },
            &mut draft,
            &mut snapshot,
        )
        .expect("tab adjustment succeeds");
        let accepted_by_tab = draft.config.draft.audio.master_volume;
        accept_pointer_edit(&mut state, &rows, &mut draft, &mut snapshot, &mut deep_link);
        assert!(snapshot.is_empty());
        assert_eq!(draft.config.draft.audio.master_volume, accepted_by_tab);
    }

    #[test]
    fn disabled_or_missing_pointer_click_preserves_active_edit_for_keyboard_cancel() {
        let descriptor =
            dtx_config::settings::descriptor(dtx_config::settings::SettingId::MasterVolume);
        let editable = SettingsRow {
            id: RowId(descriptor.id.key()),
            label: descriptor.label.into(),
            value: String::new(),
            description: String::new(),
            keywords: Vec::new(),
            kind: SettingsRowKind::Slider,
            availability: RowAvailability::Enabled,
            source: crate::model::SettingsRowSource::Config(descriptor.id),
            preview_effect: crate::model::PreviewEffect::Volume,
        };
        let mut disabled = SettingsRow::action(RowId("audio.disabled"), "Disabled");
        disabled.availability = RowAvailability::Disabled {
            reason: "Unavailable".into(),
        };
        let rows = [editable, disabled];

        for clicked in [1, usize::MAX] {
            let mut draft = crate::draft::SettingsDraft::from_entries(
                dtx_config::Config::default(),
                dtx_input::profiles::keyboard_registry(),
                dtx_input::profiles::midi_registry(),
            );
            let pre_edit = draft.config.draft.audio.master_volume;
            let mut snapshot = crate::rows::SettingsEditSnapshot::default();
            snapshot.begin(rows[0].id, &draft);
            crate::rows::dispatch_row_command_with_snapshot(
                &rows[0],
                crate::rows::RowCommand::Adjust {
                    delta: -1,
                    coarse: false,
                },
                &mut draft,
                &mut snapshot,
            )
            .expect("adjust succeeds");
            let mut state = SettingsState {
                page: SettingsPage::Audio,
                focus: SettingsFocus::Edit { index: 0 },
            };
            let mut deep_link = crate::model::SettingsDeepLink::default();
            let before = (state.focus, draft.clone(), snapshot.clone(), deep_link);

            assert_eq!(
                apply_row_click_with_draft(
                    &mut state,
                    &rows,
                    clicked,
                    &mut draft,
                    &mut snapshot,
                    &mut deep_link,
                ),
                None
            );
            assert_eq!(
                (state.focus, draft.clone(), snapshot.clone(), deep_link),
                before
            );

            crate::rows::dispatch_row_command_with_snapshot(
                &rows[0],
                crate::rows::RowCommand::CancelEdit,
                &mut draft,
                &mut snapshot,
            )
            .expect("cancel succeeds");
            assert_eq!(draft.config.draft.audio.master_volume, pre_edit);
        }
    }

    #[test]
    fn modal_pointer_selects_pressed_choice_and_waiting_or_hover_is_inert() {
        let mut app = App::new();
        let mut stack = game_shell::NavContextStack::default();
        stack.push(game_shell::NavContext::ModalDialog);
        app.insert_resource(stack)
            .insert_resource(crate::exit::DirtyExitModal {
                open: true,
                apply_waiting: false,
                selected: 0,
            })
            .add_message::<crate::exit::DirtyExitChoice>()
            .add_message::<MouseIntent>()
            .add_systems(Update, dirty_exit_pointer);
        let button = app
            .world_mut()
            .spawn((
                DirtyExitButton(crate::exit::DirtyExitChoice::ApplyChanges),
                Interaction::Hovered,
            ))
            .id();
        app.update();
        assert_eq!(
            app.world()
                .resource::<crate::exit::DirtyExitModal>()
                .selected,
            0
        );
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<MouseIntent>>()
                .drain()
                .count(),
            0
        );

        app.world_mut()
            .entity_mut(button)
            .insert(Interaction::Pressed);
        app.update();
        assert_eq!(
            app.world()
                .resource::<crate::exit::DirtyExitModal>()
                .selected,
            2
        );
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<MouseIntent>>()
                .drain()
                .count(),
            1
        );
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<crate::exit::DirtyExitChoice>>()
                .drain()
                .collect::<Vec<_>>(),
            vec![crate::exit::DirtyExitChoice::ApplyChanges]
        );

        app.world_mut()
            .resource_mut::<crate::exit::DirtyExitModal>()
            .apply_waiting = true;
        app.world_mut().entity_mut(button).insert(Interaction::None);
        app.update();
        app.world_mut()
            .entity_mut(button)
            .insert(Interaction::Pressed);
        app.update();
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<crate::exit::DirtyExitChoice>>()
                .drain()
                .count(),
            0
        );
    }

    #[test]
    fn hovered_tab_is_inert_but_pressed_tab_commits_once_with_text_markers() {
        let mut app = App::new();
        app.insert_resource(SettingsState::default())
            .add_message::<MouseIntent>()
            .add_message::<NavAction>()
            .add_systems(Update, (pointer_input, sync_focus_markers).chain());
        let button = app
            .world_mut()
            .spawn((
                SettingsTabButton(SettingsPage::Controls),
                Interaction::Hovered,
            ))
            .id();
        let label = app
            .world_mut()
            .spawn((
                SettingsTabLabel(SettingsPage::Controls),
                Text::new("CONTROLS"),
            ))
            .id();

        app.update();

        assert_eq!(
            app.world().resource::<SettingsState>().page,
            SettingsPage::Setup
        );
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<MouseIntent>>()
                .drain()
                .count(),
            0
        );

        app.world_mut()
            .entity_mut(button)
            .insert(Interaction::Pressed);
        app.update();

        assert_eq!(
            *app.world().resource::<SettingsState>(),
            SettingsState {
                page: SettingsPage::Controls,
                focus: SettingsFocus::Tabs,
            }
        );
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<MouseIntent>>()
                .drain()
                .count(),
            1
        );
        let expected = format!(
            "{} {} CONTROLS",
            dtx_ui::StateMarker::Focus.label(),
            dtx_ui::StateMarker::Selected.label()
        );
        assert_eq!(
            app.world().get::<Text>(label).map(|text| &text.0),
            Some(&expected)
        );
    }

    #[test]
    fn pressed_disabled_rows_coalesce_intent_and_keep_tabs_focus() {
        let mut app = App::new();
        app.insert_resource(SettingsState::default())
            .add_message::<MouseIntent>()
            .add_message::<NavAction>()
            .add_systems(Update, pointer_input);
        app.world_mut()
            .spawn((SettingsRowButton(0), Interaction::Pressed));
        app.world_mut()
            .spawn((SettingsRowButton(1), Interaction::Pressed));

        app.update();

        assert_eq!(
            app.world().resource::<SettingsState>().focus,
            SettingsFocus::Tabs
        );
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<MouseIntent>>()
                .drain()
                .count(),
            1
        );
    }

    #[test]
    fn pointer_confirm_emits_the_same_typed_library_activation() {
        let mut app = App::new();
        app.insert_resource(SettingsState {
            page: SettingsPage::Library,
            focus: SettingsFocus::Rows { index: 2 },
        })
        .insert_resource(dtx_library::SongDb {
            scan_root: Some(std::path::PathBuf::from("/missing/library")),
            ..Default::default()
        })
        .add_message::<MouseIntent>()
        .add_message::<crate::pages::library::ActivateLibraryRow>()
        .add_systems(Update, pointer_input);
        app.world_mut()
            .spawn((SettingsRowButton(2), Interaction::Pressed));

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

    #[test]
    fn pointer_full_layout_action_emits_only_dirty_exit_request() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "settings-editor-pointer-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("create temp root");
        let chart = root.join("chart.dtx");
        fs::write(&chart, "#TITLE:Chart\n").expect("create chart");
        let mut config = dtx_config::Config::default();
        config.gameplay.last_played = Some(chart);
        let draft = crate::draft::SettingsDraft::from_entries(
            config,
            dtx_input::profiles::keyboard_registry(),
            dtx_input::profiles::midi_registry(),
        );
        let readiness = dtx_input::InputReadiness::default();
        let rows = crate::pages::runtime_rows(
            SettingsPage::Visuals,
            &readiness,
            Some(&draft),
            None,
            crate::pages::PageRuntime::default(),
        );
        let index = rows
            .iter()
            .position(|row| row.id == RowId("edit-full-layout"))
            .expect("full layout action");
        let mut stack = game_shell::NavContextStack::default();
        stack.push(game_shell::NavContext::SettingsRows);
        let mut app = App::new();
        app.insert_resource(SettingsState {
            page: SettingsPage::Visuals,
            focus: SettingsFocus::Rows { index },
        })
        .insert_resource(stack)
        .insert_resource(readiness)
        .insert_resource(draft)
        .add_message::<MouseIntent>()
        .add_message::<crate::exit::SettingsExitRequest>()
        .add_message::<game_shell::TransitionRequest>()
        .add_systems(Update, pointer_input);
        app.world_mut()
            .spawn((SettingsRowButton(index), Interaction::Pressed));

        app.update();

        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<crate::exit::SettingsExitRequest>>()
                .drain()
                .collect::<Vec<_>>(),
            vec![crate::exit::SettingsExitRequest(
                crate::exit::SettingsExitTarget::FullLayoutEditor
            )]
        );
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<game_shell::TransitionRequest>>()
                .drain()
                .count(),
            0
        );
        fs::remove_dir_all(root).expect("remove temp root");
    }

    #[test]
    fn pressing_guided_row_arms_guide_without_starting_capture() {
        let mut draft = crate::draft::SettingsDraft::from_entries(
            dtx_config::Config::default(),
            dtx_input::profiles::keyboard_registry(),
            dtx_input::profiles::midi_registry(),
        );
        crate::pages::kit::apply_midi_profile_action(
            &mut draft,
            crate::pages::kit::MidiProfileAction::Duplicate,
        )
        .expect("editable MIDI profile");
        let access = crate::session::SettingsAccess {
            keyboard: crate::session::RegistryAccess::Writable,
            midi: crate::session::RegistryAccess::Writable,
        };
        let readiness = dtx_input::InputReadiness::default();
        let rows = crate::pages::runtime_rows(
            SettingsPage::Kit,
            &readiness,
            Some(&draft),
            Some(&access),
            crate::pages::PageRuntime::default(),
        );
        let index = rows
            .iter()
            .position(|row| row.id == RowId("kit.throne.navigate-up"))
            .expect("guided row");
        let mut stack = game_shell::NavContextStack::default();
        stack.push(game_shell::NavContext::SettingsRows);
        let mut app = App::new();
        app.insert_resource(SettingsState {
            page: SettingsPage::Kit,
            focus: SettingsFocus::Rows { index },
        })
        .insert_resource(stack)
        .insert_resource(readiness)
        .insert_resource(draft)
        .insert_resource(access)
        .add_message::<MouseIntent>()
        .add_message::<crate::kit::ActivateKitRow>()
        .add_message::<crate::capture::BeginBindingCapture>()
        .add_systems(Update, pointer_input);
        app.world_mut()
            .spawn((SettingsRowButton(index), Interaction::Pressed));

        app.update();

        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<crate::kit::ActivateKitRow>>()
                .drain()
                .collect::<Vec<_>>(),
            vec![crate::kit::ActivateKitRow(RowId("kit.throne.navigate-up"))]
        );
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<crate::capture::BeginBindingCapture>>()
                .drain()
                .count(),
            0
        );
    }

    #[test]
    fn pointer_setup_links_focus_live_kit_target_and_stale_library_fallback() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<game_shell::NavContextStack>()
            .add_message::<game_shell::NavAction>()
            .add_message::<game_shell::TransitionRequest>()
            .add_plugins(crate::GameSettingsPlugin);
        app.update();

        for (setup_row, page, expected_row) in [
            (
                "setup.complete-throne",
                SettingsPage::Kit,
                Some("kit.throne.navigate-up"),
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
            app.world_mut()
                .spawn((SettingsRowButton(setup_index), Interaction::Pressed));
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
        }
    }

    #[test]
    fn settings_shell_spawns_without_window_theme_or_readiness() {
        let mut app = App::new();
        app.insert_resource(SettingsState::default())
            .add_systems(Startup, spawn_settings_shell);

        app.update();

        assert_eq!(
            app.world_mut()
                .query_filtered::<Entity, With<crate::SettingsEntity>>()
                .iter(app.world())
                .count(),
            1
        );
        let prompt = app
            .world_mut()
            .query::<&PromptBar>()
            .iter(app.world())
            .next();
        assert!(prompt.is_some());
        let visible_text = app
            .world_mut()
            .query::<&Text>()
            .iter(app.world())
            .map(|text| text.0.as_str())
            .collect::<Vec<_>>();
        assert!(visible_text.contains(&"Ready"));
        assert!(visible_text.contains(&"No device configured"));
        assert!(visible_text.contains(&"No connected MIDI device"));
        assert!(visible_text.contains(&"No song database loaded"));
        assert!(visible_text.contains(&"Manage controls"));
    }

    #[test]
    fn settings_shell_persistently_renders_config_and_registry_recovery_notices() {
        let config_path = std::path::PathBuf::from("/tmp/recovered-config.toml");
        let registry_path = std::path::PathBuf::from("/tmp/keyboard-profiles.toml");
        let mut app = App::new();
        app.insert_resource(SettingsState::default())
            .insert_resource(crate::session::SettingsBanners(vec![
                crate::session::SettingsBanner {
                    path: config_path.clone(),
                    message: "config parse failed; defaults loaded".into(),
                },
                crate::session::SettingsBanner {
                    path: registry_path.clone(),
                    message: "registry parse failed; built-ins are read-only".into(),
                },
            ]))
            .add_systems(Startup, spawn_settings_shell);

        app.update();

        let rendered = app
            .world_mut()
            .query_filtered::<&Text, With<SettingsRecoveryBanner>>()
            .iter(app.world())
            .map(|text| text.0.clone())
            .collect::<Vec<_>>();
        assert_eq!(rendered.len(), 2);
        assert!(rendered.iter().any(|text| {
            text.contains(&config_path.display().to_string())
                && text.contains("config parse failed; defaults loaded")
        }));
        assert!(rendered.iter().any(|text| {
            text.contains(&registry_path.display().to_string())
                && text.contains("registry parse failed; built-ins are read-only")
        }));

        app.world_mut().resource_mut::<SettingsState>().page = SettingsPage::Controls;
        app.update();
        assert_eq!(
            app.world_mut()
                .query_filtered::<&Text, With<SettingsRecoveryBanner>>()
                .iter(app.world())
                .count(),
            2
        );
    }

    #[test]
    fn recovery_notices_are_not_search_edit_or_navigation_targets() {
        let message = "unique startup recovery notice";
        let path = std::path::PathBuf::from("/tmp/unique-recovery.toml");
        let mut app = App::new();
        app.insert_resource(SettingsState::default())
            .insert_resource(crate::session::SettingsBanners(vec![
                crate::session::SettingsBanner {
                    path: path.clone(),
                    message: message.into(),
                },
            ]))
            .add_systems(Startup, spawn_settings_shell);

        app.update();

        let banner = app
            .world_mut()
            .query_filtered::<Entity, With<SettingsRecoveryBanner>>()
            .single(app.world())
            .expect("one recovery notice");
        assert!(!app.world().entity(banner).contains::<Button>());
        assert!(!app.world().entity(banner).contains::<SettingsRowEntity>());
        assert!(!app.world().entity(banner).contains::<SettingsRowButton>());

        let catalog = crate::search::search_catalog(&dtx_input::InputReadiness::default());
        assert!(catalog.iter().all(|entry| {
            !entry.label.contains(message)
                && !entry.description.contains(message)
                && !entry.label.contains(&path.display().to_string())
                && !entry.description.contains(&path.display().to_string())
        }));
    }

    #[test]
    fn profile_overlay_shows_details_and_pointer_choose_cancel_are_pressed_only() {
        use crate::pages::controls::{
            ProfileModalAction, ProfileWorkflowMode, ProfileWorkflowState,
        };

        let mut stack = game_shell::NavContextStack::default();
        stack.push(game_shell::NavContext::ModalDialog);
        let mut workflow = ProfileWorkflowState::default();
        workflow.mode = Some(ProfileWorkflowMode::Create);
        workflow.input = "Default".into();
        workflow.error = Some("profile name already exists".into());
        let mut app = App::new();
        app.insert_resource(workflow)
            .init_resource::<crate::capture::BindingCaptureState>()
            .init_resource::<crate::kit::KitWorkflowState>()
            .insert_resource(stack)
            .add_message::<ProfileModalAction>()
            .add_message::<MouseIntent>()
            .add_systems(
                Update,
                (
                    profile_workflow_pointer,
                    sync_profile_workflow_overlay,
                    suppress_underlay_prompt_during_input_workflow,
                )
                    .chain(),
            );
        app.world_mut().spawn(SettingsRoot);
        let prompt = app
            .world_mut()
            .spawn((SettingsPromptBar, Node::default()))
            .id();

        app.update();
        let visible_text = app
            .world_mut()
            .query::<&Text>()
            .iter(app.world())
            .map(|text| text.0.clone())
            .collect::<Vec<_>>();
        assert!(visible_text
            .iter()
            .any(|text| text == "Create keyboard profile"));
        assert!(visible_text.iter().any(|text| text == "Name: Default"));
        assert!(visible_text
            .iter()
            .any(|text| text == "profile name already exists"));
        assert_eq!(
            app.world().get::<Node>(prompt).map(|node| node.display),
            Some(Display::None)
        );

        {
            let mut workflow = app.world_mut().resource_mut::<ProfileWorkflowState>();
            *workflow = ProfileWorkflowState::default();
            workflow.mode = Some(ProfileWorkflowMode::Select);
            workflow.choices = vec!["Default".into(), "Studio".into()];
            workflow.selected = 1;
        }
        app.update();
        app.update();
        let buttons = app
            .world_mut()
            .query::<(Entity, &ProfileWorkflowButton)>()
            .iter(app.world())
            .map(|(entity, action)| (entity, action.0))
            .collect::<Vec<_>>();
        let choose = buttons
            .iter()
            .find_map(|(entity, action)| {
                (*action == ProfileModalAction::Choose(1)).then_some(*entity)
            })
            .expect("Studio choice is visible");
        let cancel = buttons
            .iter()
            .find_map(|(entity, action)| (*action == ProfileModalAction::Cancel).then_some(*entity))
            .expect("Cancel is visible");

        app.world_mut()
            .entity_mut(choose)
            .insert(Interaction::Hovered);
        app.update();
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<ProfileModalAction>>()
                .drain()
                .count(),
            0
        );
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<MouseIntent>>()
                .drain()
                .count(),
            0
        );

        app.world_mut()
            .entity_mut(choose)
            .insert(Interaction::Pressed);
        app.update();
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<ProfileModalAction>>()
                .drain()
                .collect::<Vec<_>>(),
            vec![ProfileModalAction::Choose(1)]
        );
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<MouseIntent>>()
                .drain()
                .count(),
            1
        );

        app.world_mut()
            .entity_mut(cancel)
            .insert(Interaction::Pressed);
        app.update();
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<ProfileModalAction>>()
                .drain()
                .collect::<Vec<_>>(),
            vec![ProfileModalAction::Cancel]
        );
    }

    #[test]
    fn capture_overlay_shows_pending_conflict_and_every_pointer_action_is_pressed_only() {
        use crate::{
            capture::{BindingCaptureState, CaptureCandidate, CaptureModalAction},
            rows::BindingTarget,
        };

        let mut stack = game_shell::NavContextStack::default();
        stack.push(game_shell::NavContext::BindingCapture);
        let mut capture = BindingCaptureState::default();
        capture.target = Some(BindingTarget::KeyboardLane(dtx_core::EChannel::Snare));
        capture.candidate = Some(CaptureCandidate::Key(dtx_input::KeyCode::KeyQ));
        capture.confirmation_required = true;
        capture.error = Some("Pause replacement requires confirmation".into());
        let mut app = App::new();
        app.insert_resource(capture)
            .init_resource::<crate::pages::controls::ProfileWorkflowState>()
            .init_resource::<crate::kit::KitWorkflowState>()
            .insert_resource(stack)
            .add_message::<CaptureModalAction>()
            .add_message::<MouseIntent>()
            .add_systems(
                Update,
                (
                    binding_capture_pointer,
                    sync_binding_capture_overlay,
                    suppress_underlay_prompt_during_input_workflow,
                )
                    .chain(),
            );
        app.world_mut().spawn(SettingsRoot);
        let prompt = app
            .world_mut()
            .spawn((SettingsPromptBar, Node::default()))
            .id();

        app.update();
        app.update();
        let visible_text = app
            .world_mut()
            .query::<&Text>()
            .iter(app.world())
            .map(|text| text.0.clone())
            .collect::<Vec<_>>();
        for expected in [
            "Binding capture",
            "Pending candidate: Key Q",
            "Pause replacement requires confirmation",
            "Confirm replacement",
            "Clear binding",
            "Cancel",
        ] {
            assert!(
                visible_text.iter().any(|text| text == expected),
                "missing {expected}"
            );
        }
        assert_eq!(
            app.world().get::<Node>(prompt).map(|node| node.display),
            Some(Display::None)
        );

        let buttons = app
            .world_mut()
            .query::<(Entity, &BindingCaptureButton)>()
            .iter(app.world())
            .map(|(entity, action)| (entity, action.0))
            .collect::<Vec<_>>();
        for action in [
            CaptureModalAction::Confirm,
            CaptureModalAction::Clear,
            CaptureModalAction::Cancel,
        ] {
            let entity = buttons
                .iter()
                .find_map(|(entity, candidate)| (*candidate == action).then_some(*entity))
                .expect("capture action is visible");
            app.world_mut()
                .entity_mut(entity)
                .insert(Interaction::Hovered);
            app.update();
            assert_eq!(
                app.world_mut()
                    .resource_mut::<Messages<CaptureModalAction>>()
                    .drain()
                    .count(),
                0
            );
            app.world_mut()
                .entity_mut(entity)
                .insert(Interaction::Pressed);
            app.update();
            assert_eq!(
                app.world_mut()
                    .resource_mut::<Messages<CaptureModalAction>>()
                    .drain()
                    .collect::<Vec<_>>(),
                vec![action]
            );
            assert_eq!(
                app.world_mut()
                    .resource_mut::<Messages<MouseIntent>>()
                    .drain()
                    .count(),
                1
            );
            app.world_mut().entity_mut(entity).insert(Interaction::None);
            app.update();
        }

        {
            let mut capture = app.world_mut().resource_mut::<BindingCaptureState>();
            capture.confirmation_required = false;
            capture.error = Some("Snare already owns this source".into());
        }
        app.update();
        app.update();
        assert!(app
            .world_mut()
            .query::<&BindingCaptureButton>()
            .iter(app.world())
            .all(|button| button.0 != CaptureModalAction::Confirm));
        assert!(app
            .world_mut()
            .query::<&Text>()
            .iter(app.world())
            .any(|text| text.0 == "Snare already owns this source"));
    }

    #[test]
    fn category_sync_changes_node_ticks_only_when_overflow_changes() {
        let mut app = App::new();
        app.add_systems(Update, sync_category_layout);
        let window = app
            .world_mut()
            .spawn((
                Window {
                    resolution: (900, 720).into(),
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        let viewport = app
            .world_mut()
            .spawn((
                Node {
                    overflow: Overflow::scroll_x(),
                    ..default()
                },
                SettingsCategoryViewport,
            ))
            .id();
        app.update();

        let before_same = app
            .world()
            .entity(viewport)
            .get_change_ticks::<Node>()
            .expect("test viewport exists")
            .changed;
        app.world_mut()
            .get_mut::<Window>(window)
            .expect("test primary window exists")
            .resolution
            .set(950.0, 720.0);
        app.update();
        let after_same = app
            .world()
            .entity(viewport)
            .get_change_ticks::<Node>()
            .expect("test viewport exists")
            .changed;
        assert_eq!(after_same, before_same);

        app.world_mut()
            .get_mut::<Window>(window)
            .expect("test primary window exists")
            .resolution
            .set(1280.0, 720.0);
        app.update();
        let after_change = app
            .world()
            .entity(viewport)
            .get_change_ticks::<Node>()
            .expect("test viewport exists")
            .changed;
        assert_ne!(after_change, after_same);
        assert_eq!(
            app.world().get::<Node>(viewport).map(|node| node.overflow),
            Some(Overflow::visible())
        );
    }
}
