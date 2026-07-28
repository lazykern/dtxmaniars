use bevy::prelude::*;
use dtx_ui::motion::EnterChoreo;
use dtx_ui::widget::nav_legend::{
    MouseGesture, PromptAction, PromptBarBundle, PromptSpec, PromptTrigger,
};
use dtx_ui::widget::stage_background::spawn_stage_background;
use dtx_ui::{Theme, ThemeResource};
use game_settings::model::{SettingsDeepLink, SettingsPage, SettingsTarget};
use game_shell::{
    AppState, MouseIntent, NavAction, SystemVerb, TransitionRequest, despawn_stage,
    request_transition,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HomeItem {
    #[default]
    Play,
    Settings,
    Exit,
}

impl HomeItem {
    const ALL: [Self; 3] = [Self::Play, Self::Settings, Self::Exit];

    fn step(self, delta: i32) -> Self {
        let index = Self::ALL.iter().position(|item| *item == self).unwrap_or(0) as i32;
        Self::ALL[(index + delta).rem_euclid(Self::ALL.len() as i32) as usize]
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ExitChoice {
    #[default]
    Closed,
    Cancel,
    Exit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeInput {
    Previous,
    Next,
    Confirm,
    Back,
}

#[derive(Message, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HomeCommand {
    #[default]
    None,
    Play,
    Settings,
    OpenSettings(SettingsTarget),
    Exit,
}

/// One compact Home status and its stable Settings destination.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct HomeReadinessRow {
    pub label: &'static str,
    pub status: String,
    pub ready: bool,
    pub target: SettingsTarget,
}

#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
struct HomeReadinessPanel(Vec<HomeReadinessRow>);

/// Build the four non-blocking Home statuses in stable presentation order.
pub fn home_readiness_rows(
    readiness: &dtx_input::InputReadiness,
    latency_adjusted: bool,
    library_ready: bool,
) -> Vec<HomeReadinessRow> {
    let kit_ready = readiness.midi_gameplay == dtx_input::MidiGameplay::Ready
        && readiness.throne == dtx_input::ThroneStatus::Ready;
    let kit_target = match (&readiness.midi_gameplay, &readiness.throne) {
        (
            dtx_input::MidiGameplay::Ready,
            dtx_input::ThroneStatus::Incomplete { missing },
        ) if missing.contains(&SystemVerb::OpenSystemMenu) =>
        {
            SettingsTarget::row(SettingsPage::Kit, "kit.throne.open-system-menu")
        }
        _ => SettingsTarget::row(SettingsPage::Kit, "kit.port"),
    };
    let kit_status = match (&readiness.midi_gameplay, &readiness.throne) {
        (dtx_input::MidiGameplay::Ready, dtx_input::ThroneStatus::Ready) => "Ready",
        (dtx_input::MidiGameplay::NoDevice, _) => "No MIDI device",
        (dtx_input::MidiGameplay::DeviceUnavailable, _) => "Device unavailable",
        (dtx_input::MidiGameplay::NoProfileLanes, _) => "Gameplay lanes unbound — bind pads in MANAGE",
        (
            _,
            dtx_input::ThroneStatus::Incomplete { missing },
        ) if missing.contains(&SystemVerb::OpenSystemMenu) => {
            "Pause / System Menu unbound — configure kit controls"
        }
        (_, dtx_input::ThroneStatus::Incomplete { .. }) => "Kit navigation controls incomplete",
        (_, dtx_input::ThroneStatus::NoMidi) => "Kit navigation unavailable",
    };
    vec![
        HomeReadinessRow {
            label: "Controls",
            status: if readiness.keyboard_ready {
                "Keyboard ready"
            } else {
                "Keyboard unavailable"
            }
            .into(),
            ready: readiness.keyboard_ready,
            target: SettingsTarget::row(SettingsPage::Controls, "controls.profile"),
        },
        HomeReadinessRow {
            label: "Kit",
            status: kit_status.into(),
            ready: kit_ready,
            target: kit_target,
        },
        HomeReadinessRow {
            label: "Latency",
            status: if latency_adjusted {
                "Input offset adjusted"
            } else {
                "Default input offset"
            }
            .into(),
            ready: true,
            target: SettingsTarget::row(SettingsPage::Gameplay, "gameplay.input-offset"),
        },
        HomeReadinessRow {
            label: "Library",
            status: if library_ready {
                "Charts available"
            } else {
                "No charts found"
            }
            .into(),
            ready: library_ready,
            target: SettingsTarget::row(SettingsPage::Library, "library.directory"),
        },
    ]
}

#[derive(Component)]
pub struct HomeEntity;

#[derive(Component)]
struct HomeMenuButton(HomeItem);

#[derive(Component)]
struct HomeMenuLabel;

#[derive(Component)]
struct HomeReadinessButton(usize);

#[derive(Component)]
struct HomeReadinessDot(usize);

#[derive(Component)]
struct HomeReadinessStatus(usize);

#[derive(Component)]
struct ExitDialogRoot;

#[derive(Component)]
struct ExitDialogButton(ExitChoice);

#[derive(Component)]
struct ExitDialogLabel;

pub fn plugin(app: &mut App) {
    app.init_resource::<HomeState>()
        .init_resource::<HomeReadinessPanel>()
        .init_resource::<SettingsDeepLink>()
        .add_message::<HomeCommand>()
        .add_systems(
            OnEnter(AppState::Title),
            (
                push_home_context,
                reset_home_state,
                refresh_home_readiness,
                spawn_home,
            )
                .chain(),
        )
        .add_systems(
            OnExit(AppState::Title),
            (pop_home_context, despawn_stage::<HomeEntity>).chain(),
        )
        .add_systems(
            Update,
            home_pointer_input
                .before(game_shell::NavRouterSet)
                .run_if(in_state(AppState::Title)),
        )
        .add_systems(
            Update,
            (
                refresh_home_readiness_live,
                sync_home_readiness,
                home_input,
                execute_home_commands,
                render_home_state,
            )
                .chain()
                .after(game_shell::NavRouterSet)
                .run_if(in_state(AppState::Title)),
        );
}

fn push_home_context(mut stack: ResMut<game_shell::NavContextStack>) {
    stack.push(game_shell::NavContext::Home);
}

fn pop_home_context(mut stack: ResMut<game_shell::NavContextStack>) {
    stack.pop(game_shell::NavContext::Home);
}

fn reset_home_state(mut state: ResMut<HomeState>) {
    *state = HomeState::default();
}

fn refresh_home_readiness(
    cached_readiness: Option<Res<dtx_input::InputReadiness>>,
    profiles: Option<Res<dtx_input::ActiveInputProfiles>>,
    identity: Option<Res<dtx_input::ActiveInputIdentity>>,
    song_db: Option<Res<dtx_library::SongDb>>,
    mut panel: ResMut<HomeReadinessPanel>,
) {
    panel.0 = build_home_readiness_panel(
        cached_readiness.as_deref(),
        profiles.as_deref(),
        identity.as_deref(),
        song_db.as_deref(),
    );
}

fn build_home_readiness_panel(
    cached_readiness: Option<&dtx_input::InputReadiness>,
    profiles: Option<&dtx_input::ActiveInputProfiles>,
    identity: Option<&dtx_input::ActiveInputIdentity>,
    song_db: Option<&dtx_library::SongDb>,
) -> Vec<HomeReadinessRow> {
    let fallback = dtx_input::InputReadiness::default();
    let assessed = profiles
        .zip(identity)
        .map(|(profiles, identity)| {
            dtx_input::assess_input_readiness(
                &profiles.keyboard,
                &profiles.midi,
                identity.connected_midi_port.as_deref(),
            )
        });
    let readiness = assessed
        .as_ref()
        .or(cached_readiness)
        .unwrap_or(&fallback);
    let config = dtx_config::load(&dtx_config::default_path());
    home_readiness_rows(
        readiness,
        config.gameplay.input_offset_ms != 0,
        song_db.is_some_and(|db| !db.is_empty()),
    )
}

fn refresh_home_readiness_live(
    cached_readiness: Option<Res<dtx_input::InputReadiness>>,
    profiles: Option<Res<dtx_input::ActiveInputProfiles>>,
    identity: Option<Res<dtx_input::ActiveInputIdentity>>,
    song_db: Option<Res<dtx_library::SongDb>>,
    mut panel: ResMut<HomeReadinessPanel>,
) {
    let changed = cached_readiness.as_ref().is_some_and(|value| value.is_changed())
        || profiles.as_ref().is_some_and(|value| value.is_changed())
        || identity.as_ref().is_some_and(|value| value.is_changed())
        || song_db.as_ref().is_some_and(|value| value.is_changed());
    if !changed {
        return;
    }
    let rows = build_home_readiness_panel(
        cached_readiness.as_deref(),
        profiles.as_deref(),
        identity.as_deref(),
        song_db.as_deref(),
    );
    if panel.0 != rows {
        panel.0 = rows;
    }
}

fn home_prompt_spec() -> PromptSpec {
    PromptSpec::new(vec![
        PromptAction::new(
            "Move",
            [
                PromptTrigger::Verb(SystemVerb::NavigateUp),
                PromptTrigger::Verb(SystemVerb::NavigateDown),
            ],
        ),
        PromptAction::new(
            "Select",
            [
                PromptTrigger::Verb(SystemVerb::Confirm),
                PromptTrigger::Mouse(MouseGesture::Click),
            ],
        ),
        PromptAction::new("Exit", [PromptTrigger::Verb(SystemVerb::Back)]),
    ])
}

fn exit_dialog_prompt_spec() -> PromptSpec {
    PromptSpec::new(vec![
        PromptAction::new(
            "Move",
            [
                PromptTrigger::Verb(SystemVerb::NavigateLeft),
                PromptTrigger::Verb(SystemVerb::NavigateRight),
            ],
        ),
        PromptAction::new(
            "Select",
            [
                PromptTrigger::Verb(SystemVerb::Confirm),
                PromptTrigger::Mouse(MouseGesture::Click),
            ],
        ),
        PromptAction::new("Cancel", [PromptTrigger::Verb(SystemVerb::Back)]),
    ])
}

fn spawn_home(mut commands: Commands, theme: Res<ThemeResource>, panel: Res<HomeReadinessPanel>) {
    let t = theme.0;
    commands
        .spawn((
            HomeEntity,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(34.0),
                ..default()
            },
        ))
        .with_children(|root| {
            spawn_stage_background(root, &t);
            root.spawn((
                Text::new("DTXMANIARS"),
                Theme::font(56.0),
                dtx_ui::SemanticText(dtx_ui::TypographyRole::Display),
                TextColor(t.text_primary),
                UiTransform::default(),
                EnterChoreo::slide(Vec2::new(0.0, -100.0), 0.0, 360.0),
            ));
            root.spawn((
                Node {
                    width: Val::Px(360.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(12.0),
                    ..default()
                },
                UiTransform::default(),
                EnterChoreo::slide(Vec2::new(0.0, 70.0), 100.0, 280.0),
            ))
            .with_children(|menu| {
                for (item, label) in [
                    (HomeItem::Play, "PLAY"),
                    (HomeItem::Settings, "SETTINGS"),
                    (HomeItem::Exit, "EXIT"),
                ] {
                    menu.spawn((
                        Button,
                        HomeMenuButton(item),
                        Node {
                            width: Val::Percent(100.0),
                            height: Val::Px(64.0),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::Center,
                            border: UiRect::all(Val::Px(2.0)),
                            ..default()
                        },
                        BackgroundColor(t.stage_panel_bg),
                        BorderColor::all(t.stage_panel_border),
                        UiTransform::default(),
                    ))
                    .with_children(|button| {
                        button.spawn((
                            HomeMenuLabel,
                            Text::new(label),
                            Theme::font(25.0),
                            dtx_ui::SemanticText(dtx_ui::TypographyRole::Heading),
                            TextColor(t.text_primary),
                        ));
                    });
                }
            });
            root.spawn((
                Node {
                    width: Val::Px(460.0),
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(6.0),
                    padding: UiRect::all(Val::Px(10.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(t.stage_panel_bg.with_alpha(0.72)),
                BorderColor::all(t.stage_panel_border),
                UiTransform::default(),
                EnterChoreo::slide(Vec2::new(0.0, 50.0), 150.0, 240.0),
            ))
            .with_children(|status_panel| {
                for (index, row) in panel.0.iter().enumerate() {
                    status_panel
                        .spawn((
                            Button,
                            HomeReadinessButton(index),
                            row.clone(),
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Px(36.0),
                                align_items: AlignItems::Center,
                                column_gap: Val::Px(9.0),
                                padding: UiRect::horizontal(Val::Px(9.0)),
                                border: UiRect::all(Val::Px(1.0)),
                                ..default()
                            },
                            BackgroundColor(Color::NONE),
                            BorderColor::all(Color::NONE),
                            UiTransform::default(),
                        ))
                        .with_children(|link| {
                            link.spawn((
                                HomeReadinessDot(index),
                                Node {
                                    width: Val::Px(9.0),
                                    height: Val::Px(9.0),
                                    ..default()
                                },
                                BackgroundColor(if row.ready {
                                    t.clear_green
                                } else {
                                    t.text_secondary
                                }),
                            ));
                            link.spawn((
                                HomeReadinessStatus(index),
                                Text::new(format!("{} · {}", row.label, row.status)),
                                Theme::font(14.0),
                                dtx_ui::SemanticText(dtx_ui::TypographyRole::Body),
                                TextColor(t.text_secondary),
                                Node {
                                    flex_grow: 1.0,
                                    ..default()
                                },
                            ));
                            link.spawn((
                                Text::new("MANAGE"),
                                Theme::font(13.0),
                                dtx_ui::SemanticText(dtx_ui::TypographyRole::Hint),
                                TextColor(t.select_yellow),
                            ));
                        });
                }
            });
            root.spawn((
                Text::new(format!("v{}", env!("CARGO_PKG_VERSION"))),
                Theme::font(12.0),
                dtx_ui::SemanticText(dtx_ui::TypographyRole::Hint),
                TextColor(t.text_secondary),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(20.0),
                    bottom: Val::Px(12.0),
                    ..default()
                },
            ));
            let mut prompts = PromptBarBundle::new(home_prompt_spec());
            prompts.node.position_type = PositionType::Absolute;
            prompts.node.bottom = Val::Px(12.0);
            root.spawn(prompts);
            spawn_exit_dialog(root, &t);
        });
}

fn spawn_exit_dialog(root: &mut ChildSpawnerCommands, t: &Theme) {
    root.spawn((
        ExitDialogRoot,
        Node {
            display: Display::None,
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.78)),
        GlobalZIndex(20),
    ))
    .with_children(|scrim| {
        scrim
            .spawn((
                Node {
                    width: Val::Px(520.0),
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: Val::Px(28.0),
                    padding: UiRect::all(Val::Px(30.0)),
                    border: UiRect::all(Val::Px(2.0)),
                    ..default()
                },
                BackgroundColor(t.stage_panel_bg),
                BorderColor::all(t.stage_panel_border),
            ))
            .with_children(|card| {
                card.spawn((
                    Text::new("EXIT DTXMANIARS?"),
                    Theme::font(30.0),
                    dtx_ui::SemanticText(dtx_ui::TypographyRole::Heading),
                    TextColor(t.text_primary),
                ));
                card.spawn(Node {
                    flex_direction: FlexDirection::Row,
                    column_gap: Val::Px(18.0),
                    ..default()
                })
                .with_children(|actions| {
                    for (choice, label) in
                        [(ExitChoice::Cancel, "CANCEL"), (ExitChoice::Exit, "EXIT")]
                    {
                        actions
                            .spawn((
                                Button,
                                ExitDialogButton(choice),
                                Node {
                                    width: Val::Px(180.0),
                                    height: Val::Px(54.0),
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    border: UiRect::all(Val::Px(2.0)),
                                    ..default()
                                },
                                BackgroundColor(t.stage_panel_bg),
                                BorderColor::all(t.stage_panel_border),
                                UiTransform::default(),
                            ))
                            .with_children(|button| {
                                button.spawn((
                                    ExitDialogLabel,
                                    Text::new(label),
                                    Theme::font(18.0),
                                    dtx_ui::AccessibleText,
                                    TextColor(t.text_primary),
                                ));
                            });
                    }
                });
                card.spawn(PromptBarBundle::new(exit_dialog_prompt_spec()));
            });
    });
}

fn home_input(
    mut actions: MessageReader<NavAction>,
    mut state: ResMut<HomeState>,
    mut commands: MessageWriter<HomeCommand>,
    panel: Res<HomeReadinessPanel>,
) {
    for action in actions.read() {
        let dialog_open = state.exit_dialog != ExitChoice::Closed;
        let input = match action.verb {
            SystemVerb::NavigateUp => Some(HomeInput::Previous),
            SystemVerb::NavigateDown => Some(HomeInput::Next),
            // The exit dialog is horizontal: Left/Right move between choices.
            SystemVerb::NavigateLeft if dialog_open => Some(HomeInput::Previous),
            SystemVerb::NavigateRight if dialog_open => Some(HomeInput::Next),
            SystemVerb::Confirm => Some(HomeInput::Confirm),
            SystemVerb::Back => Some(HomeInput::Back),
            _ => None,
        };
        if let Some(input) = input {
            emit_home_command(state.apply_with_readiness(input, &panel.0), &mut commands);
        }
    }
}

fn home_pointer_input(
    mut state: ResMut<HomeState>,
    mut commands: MessageWriter<HomeCommand>,
    mut mouse_intents: MessageWriter<MouseIntent>,
    menu: Query<(&Interaction, &HomeMenuButton), Changed<Interaction>>,
    dialog: Query<(&Interaction, &ExitDialogButton), Changed<Interaction>>,
    readiness: Query<(&Interaction, &HomeReadinessButton, &HomeReadinessRow), Changed<Interaction>>,
) {
    let mut mouse_pressed = false;
    for (interaction, button) in &menu {
        if state.exit_dialog != ExitChoice::Closed {
            continue;
        }
        if matches!(*interaction, Interaction::Hovered | Interaction::Pressed) {
            state.focused = button.0;
            state.readiness_focused = None;
        }
        if *interaction == Interaction::Pressed {
            mouse_pressed = true;
            emit_home_command(state.apply(HomeInput::Confirm), &mut commands);
        }
    }
    for (interaction, button, row) in &readiness {
        if state.exit_dialog != ExitChoice::Closed {
            continue;
        }
        if matches!(*interaction, Interaction::Hovered | Interaction::Pressed) {
            state.readiness_focused = Some(button.0);
        }
        if *interaction == Interaction::Pressed {
            mouse_pressed = true;
            emit_home_command(HomeCommand::OpenSettings(row.target), &mut commands);
        }
    }
    for (interaction, button) in &dialog {
        if *interaction == Interaction::Pressed && state.exit_dialog != ExitChoice::Closed {
            mouse_pressed = true;
            state.exit_dialog = button.0;
            emit_home_command(state.apply(HomeInput::Confirm), &mut commands);
        }
    }
    if mouse_pressed {
        mouse_intents.write(MouseIntent);
    }
}

fn emit_home_command(command: HomeCommand, commands: &mut MessageWriter<HomeCommand>) {
    if command != HomeCommand::None {
        commands.write(command);
    }
}

fn execute_home_commands(
    mut commands: MessageReader<HomeCommand>,
    mut requests: MessageWriter<TransitionRequest>,
    mut deep_link: Option<ResMut<SettingsDeepLink>>,
) {
    for command in commands.read() {
        match command {
            HomeCommand::Play => request_transition(&mut requests, AppState::SongSelect),
            HomeCommand::Settings => {
                if let Some(deep_link) = deep_link.as_deref_mut() {
                    deep_link.take();
                }
                request_transition(&mut requests, AppState::Settings);
            }
            HomeCommand::OpenSettings(target) => {
                if let Some(deep_link) = deep_link.as_deref_mut() {
                    deep_link.request(*target);
                }
                request_transition(&mut requests, AppState::Settings);
            }
            HomeCommand::Exit => request_transition(&mut requests, AppState::End),
            HomeCommand::None => {}
        }
    }
}

fn sync_home_readiness(
    panel: Res<HomeReadinessPanel>,
    theme: Res<ThemeResource>,
    mut buttons: Query<(&HomeReadinessButton, &mut HomeReadinessRow)>,
    mut dots: Query<(&HomeReadinessDot, &mut BackgroundColor)>,
    mut statuses: Query<(&HomeReadinessStatus, &mut Text)>,
) {
    if !panel.is_changed() {
        return;
    }
    for (index, mut current) in &mut buttons {
        if let Some(row) = panel.0.get(index.0)
            && *current != *row
        {
            *current = row.clone();
        }
    }
    for (index, mut color) in &mut dots {
        if let Some(row) = panel.0.get(index.0) {
            color.0 = if row.ready {
                theme.0.clear_green
            } else {
                theme.0.text_secondary
            };
        }
    }
    for (index, mut text) in &mut statuses {
        if let Some(row) = panel.0.get(index.0) {
            let value = format!("{} · {}", row.label, row.status);
            if text.0 != value {
                *text = Text::new(value);
            }
        }
    }
}

fn render_home_state(
    state: Res<HomeState>,
    theme: Res<ThemeResource>,
    mut menu: Query<
        (
            &HomeMenuButton,
            &mut BorderColor,
            &mut BackgroundColor,
            &mut UiTransform,
        ),
        Without<ExitDialogButton>,
    >,
    mut dialog_root: Query<&mut Node, With<ExitDialogRoot>>,
    mut dialog: Query<
        (
            &ExitDialogButton,
            &mut BorderColor,
            &mut BackgroundColor,
            &mut UiTransform,
        ),
        Without<HomeMenuButton>,
    >,
    mut readiness: Query<
        (&HomeReadinessButton, &mut BorderColor, &mut BackgroundColor),
        (Without<HomeMenuButton>, Without<ExitDialogButton>),
    >,
) {
    if !state.is_changed() {
        return;
    }
    let t = theme.0;
    for (button, mut border, mut bg, mut transform) in &mut menu {
        let focused = state.exit_dialog == ExitChoice::Closed
            && state.readiness_focused.is_none()
            && state.focused == button.0;
        border.set_all(if focused {
            t.select_yellow
        } else {
            t.stage_panel_border
        });
        bg.0 = if focused {
            t.selection_highlight
        } else {
            t.stage_panel_bg
        };
        transform.scale = if focused {
            Vec2::splat(1.04)
        } else {
            Vec2::ONE
        };
    }
    for mut node in &mut dialog_root {
        node.display = if state.exit_dialog == ExitChoice::Closed {
            Display::None
        } else {
            Display::Flex
        };
    }
    for (button, mut border, mut bg, mut transform) in &mut dialog {
        let focused = state.exit_dialog == button.0;
        let focus_color = if button.0 == ExitChoice::Exit {
            t.judgment_miss
        } else {
            t.select_yellow
        };
        border.set_all(if focused {
            focus_color
        } else {
            t.stage_panel_border
        });
        bg.0 = if focused {
            focus_color.with_alpha(0.18)
        } else {
            t.stage_panel_bg
        };
        transform.scale = if focused {
            Vec2::splat(1.04)
        } else {
            Vec2::ONE
        };
    }
    for (button, mut border, mut bg) in &mut readiness {
        let focused =
            state.exit_dialog == ExitChoice::Closed && state.readiness_focused == Some(button.0);
        border.set_all(if focused {
            t.select_yellow
        } else {
            Color::NONE
        });
        bg.0 = if focused {
            t.selection_highlight
        } else {
            Color::NONE
        };
    }
}

#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HomeState {
    pub focused: HomeItem,
    pub exit_dialog: ExitChoice,
    pub readiness_focused: Option<usize>,
}

impl HomeState {
    pub fn apply_with_readiness(
        &mut self,
        input: HomeInput,
        rows: &[HomeReadinessRow],
    ) -> HomeCommand {
        if self.exit_dialog != ExitChoice::Closed || rows.is_empty() {
            return self.apply(input);
        }
        match input {
            HomeInput::Previous => match self.readiness_focused {
                Some(0) => {
                    self.readiness_focused = None;
                    self.focused = HomeItem::Exit;
                }
                Some(index) => self.readiness_focused = Some(index - 1),
                None if self.focused == HomeItem::Play => {
                    self.readiness_focused = Some(rows.len() - 1);
                }
                None => self.focused = self.focused.step(-1),
            },
            HomeInput::Next => match self.readiness_focused {
                Some(index) if index + 1 < rows.len() => {
                    self.readiness_focused = Some(index + 1);
                }
                Some(_) => {
                    self.readiness_focused = None;
                    self.focused = HomeItem::Play;
                }
                None if self.focused == HomeItem::Exit => self.readiness_focused = Some(0),
                None => self.focused = self.focused.step(1),
            },
            HomeInput::Confirm => {
                if let Some(row) = self.readiness_focused.and_then(|index| rows.get(index)) {
                    return HomeCommand::OpenSettings(row.target);
                }
                return self.apply(input);
            }
            HomeInput::Back => return self.apply(input),
        }
        HomeCommand::None
    }

    pub fn apply(&mut self, input: HomeInput) -> HomeCommand {
        if self.exit_dialog != ExitChoice::Closed {
            match input {
                HomeInput::Previous | HomeInput::Next => {
                    self.exit_dialog = match self.exit_dialog {
                        ExitChoice::Cancel => ExitChoice::Exit,
                        ExitChoice::Exit => ExitChoice::Cancel,
                        ExitChoice::Closed => ExitChoice::Cancel,
                    };
                }
                HomeInput::Back => self.exit_dialog = ExitChoice::Closed,
                HomeInput::Confirm => match self.exit_dialog {
                    ExitChoice::Cancel => self.exit_dialog = ExitChoice::Closed,
                    ExitChoice::Exit => return HomeCommand::Exit,
                    ExitChoice::Closed => {}
                },
            }
            return HomeCommand::None;
        }

        match input {
            HomeInput::Previous => self.focused = self.focused.step(-1),
            HomeInput::Next => self.focused = self.focused.step(1),
            HomeInput::Back => self.exit_dialog = ExitChoice::Cancel,
            HomeInput::Confirm => match self.focused {
                HomeItem::Play => return HomeCommand::Play,
                HomeItem::Settings => return HomeCommand::Settings,
                HomeItem::Exit => self.exit_dialog = ExitChoice::Cancel,
            },
        }
        HomeCommand::None
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use dtx_ui::widget::nav_legend::{PromptSpec, PromptTrigger};

    use super::*;

    #[test]
    fn nav_context_home_lifecycle_pops_only_home() {
        let mut app = App::new();
        app.init_resource::<game_shell::NavContextStack>()
            .add_systems(Update, pop_home_context);
        {
            let mut stack = app
                .world_mut()
                .resource_mut::<game_shell::NavContextStack>();
            stack.push(game_shell::NavContext::Home);
            stack.push(game_shell::NavContext::ModalDialog);
        }
        app.update();
        assert_eq!(
            app.world().resource::<game_shell::NavContextStack>().top(),
            Some(game_shell::NavContext::ModalDialog)
        );
    }

    #[test]
    fn readiness_rows_never_remove_or_disable_play() {
        let state = HomeState::default();
        let readiness = dtx_input::InputReadiness {
            keyboard_ready: true,
            midi_gameplay: dtx_input::MidiGameplay::NoDevice,
            throne: dtx_input::ThroneStatus::NoMidi,
        };

        let rows = home_readiness_rows(&readiness, false, false);

        assert_eq!(HomeItem::ALL[0], HomeItem::Play);
        assert_eq!(state.focused, HomeItem::Play);
        assert!(rows.iter().any(|row| {
            row.target
                == game_settings::model::SettingsTarget::row(
                    game_settings::model::SettingsPage::Kit,
                    "kit.port",
                )
        }));
    }

    #[test]
    fn kit_ready_requires_a_bound_pause_system_menu_without_gating_play() {
        let readiness = dtx_input::InputReadiness {
            keyboard_ready: true,
            midi_gameplay: dtx_input::MidiGameplay::Ready,
            throne: dtx_input::ThroneStatus::Incomplete {
                missing: vec![SystemVerb::OpenSystemMenu],
            },
        };

        let rows = home_readiness_rows(&readiness, false, true);

        assert_eq!(HomeItem::ALL[0], HomeItem::Play);
        assert!(!rows[1].ready);
        assert_eq!(
            rows[1].status,
            "Pause / System Menu unbound — configure kit controls"
        );
        assert_eq!(
            rows[1].target,
            SettingsTarget::row(SettingsPage::Kit, "kit.throne.open-system-menu")
        );
    }

    #[test]
    fn complete_statuses_still_offer_manage_links() {
        let readiness = dtx_input::InputReadiness {
            keyboard_ready: true,
            midi_gameplay: dtx_input::MidiGameplay::Ready,
            throne: dtx_input::ThroneStatus::Ready,
        };

        let rows = home_readiness_rows(&readiness, true, true);

        assert_eq!(rows.len(), 4);
        assert!(rows.iter().all(|row| !row.label.is_empty()));
        assert_eq!(
            rows.iter().map(|row| row.target).collect::<Vec<_>>(),
            [
                game_settings::model::SettingsTarget::row(
                    game_settings::model::SettingsPage::Controls,
                    "controls.profile",
                ),
                game_settings::model::SettingsTarget::row(
                    game_settings::model::SettingsPage::Kit,
                    "kit.port",
                ),
                game_settings::model::SettingsTarget::row(
                    game_settings::model::SettingsPage::Gameplay,
                    "gameplay.input-offset",
                ),
                game_settings::model::SettingsTarget::row(
                    game_settings::model::SettingsPage::Library,
                    "library.directory",
                ),
            ]
        );
    }

    #[test]
    fn home_entry_prefers_fresh_committed_profiles_over_stale_cached_readiness() {
        let mut midi = dtx_input::profiles::MidiProfile {
            port: Some("TD-17".into()),
            ..Default::default()
        };
        midi.map.clear();
        midi.map.insert(dtx_core::EChannel::Snare, vec![38]);
        midi.system.clear();
        for (index, verb) in dtx_input::THRONE_VERBS.into_iter().enumerate() {
            midi.bind_system_note(verb, 80 + index as u8);
        }
        let mut world = World::new();
        world.insert_resource(dtx_input::InputReadiness {
            keyboard_ready: true,
            midi_gameplay: dtx_input::MidiGameplay::NoDevice,
            throne: dtx_input::ThroneStatus::NoMidi,
        });
        world.insert_resource(dtx_input::ActiveInputProfiles {
            keyboard: dtx_input::profiles::KeyboardProfile::default(),
            midi,
        });
        world.insert_resource(dtx_input::ActiveInputIdentity {
            connected_midi_port: Some("Roland TD-17 MIDI".into()),
            ..Default::default()
        });
        world.init_resource::<HomeReadinessPanel>();

        world
            .run_system_once(refresh_home_readiness)
            .expect("Home readiness refresh runs");

        let panel = world.resource::<HomeReadinessPanel>();
        assert_eq!(panel.0[1].status, "Ready");
        assert!(panel.0[1].ready);
    }

    #[test]
    fn semantic_navigation_can_activate_a_readiness_link() {
        let readiness = dtx_input::InputReadiness::default();
        let rows = home_readiness_rows(&readiness, false, false);
        let mut state = HomeState::default();

        state.apply_with_readiness(HomeInput::Previous, &rows);
        assert_eq!(state.readiness_focused, Some(rows.len() - 1));
        assert_eq!(
            state.apply_with_readiness(HomeInput::Confirm, &rows),
            HomeCommand::OpenSettings(rows[rows.len() - 1].target),
        );
    }

    fn advertises(spec: &PromptSpec, verb: SystemVerb, text: &str) -> bool {
        spec.actions.iter().any(|action| {
            action.text == text && action.triggers.contains(&PromptTrigger::Verb(verb))
        })
    }

    fn advertises_mouse_click(spec: &PromptSpec, text: &str) -> bool {
        spec.actions.iter().any(|action| {
            action.text == text
                && action
                    .triggers
                    .contains(&PromptTrigger::Mouse(MouseGesture::Click))
        })
    }

    #[test]
    fn home_prompt_declares_move_select_and_exit_semantics() {
        let spec = home_prompt_spec();
        assert!(advertises(&spec, SystemVerb::NavigateUp, "Move"));
        assert!(advertises(&spec, SystemVerb::NavigateDown, "Move"));
        assert!(advertises(&spec, SystemVerb::Confirm, "Select"));
        assert!(advertises_mouse_click(&spec, "Select"));
        assert!(advertises(&spec, SystemVerb::Back, "Exit"));
    }

    #[test]
    fn exit_dialog_prompt_declares_horizontal_confirm_and_cancel() {
        let spec = exit_dialog_prompt_spec();
        assert!(advertises(&spec, SystemVerb::NavigateLeft, "Move"));
        assert!(advertises(&spec, SystemVerb::NavigateRight, "Move"));
        assert!(advertises(&spec, SystemVerb::Confirm, "Select"));
        assert!(advertises_mouse_click(&spec, "Select"));
        assert!(advertises(&spec, SystemVerb::Back, "Cancel"));
    }

    #[test]
    fn home_defaults_to_play_and_closed_modal() {
        let state = HomeState::default();
        assert_eq!(state.focused, HomeItem::Play);
        assert_eq!(state.exit_dialog, ExitChoice::Closed);
    }

    #[test]
    fn home_focus_wraps_across_exactly_three_items() {
        let mut state = HomeState::default();
        assert_eq!(state.apply(HomeInput::Previous), HomeCommand::None);
        assert_eq!(state.focused, HomeItem::Exit);
        assert_eq!(state.apply(HomeInput::Next), HomeCommand::None);
        assert_eq!(state.focused, HomeItem::Play);
    }

    #[test]
    fn back_opens_exit_dialog_with_cancel_focused() {
        let mut state = HomeState::default();
        assert_eq!(state.apply(HomeInput::Back), HomeCommand::None);
        assert_eq!(state.exit_dialog, ExitChoice::Cancel);
    }

    #[test]
    fn exit_dialog_can_cancel_or_request_end() {
        let mut state = HomeState::default();
        state.apply(HomeInput::Back);
        assert_eq!(state.apply(HomeInput::Confirm), HomeCommand::None);
        assert_eq!(state.exit_dialog, ExitChoice::Closed);

        state.apply(HomeInput::Back);
        state.apply(HomeInput::Next);
        assert_eq!(state.exit_dialog, ExitChoice::Exit);
        assert_eq!(state.apply(HomeInput::Confirm), HomeCommand::Exit);
    }

    #[test]
    fn activating_each_home_item_emits_its_command() {
        let mut state = HomeState::default();
        assert_eq!(state.apply(HomeInput::Confirm), HomeCommand::Play);
        state.apply(HomeInput::Next);
        assert_eq!(state.apply(HomeInput::Confirm), HomeCommand::Settings);
        state.apply(HomeInput::Next);
        assert_eq!(state.apply(HomeInput::Confirm), HomeCommand::None);
        assert_eq!(state.exit_dialog, ExitChoice::Cancel);
    }

    #[test]
    fn settings_requests_chart_independent_settings_without_mutating_editor_state() {
        let mut world = World::new();
        world.init_resource::<Messages<HomeCommand>>();
        world.init_resource::<Messages<TransitionRequest>>();
        world.insert_resource(SettingsDeepLink(Some(SettingsTarget::row(
            SettingsPage::Kit,
            "kit.port",
        ))));
        world.init_resource::<dtx_library::SongDb>();
        world.insert_resource(game_shell::EditorSession(false));
        world.insert_resource(game_shell::PendingCustomizeTab(None));
        world.insert_resource(game_shell::SelectedSong(None));
        world
            .resource_mut::<Messages<HomeCommand>>()
            .write(HomeCommand::Settings);

        world
            .run_system_once(execute_home_commands)
            .expect("Home command execution succeeds");

        let requests = world
            .resource_mut::<Messages<TransitionRequest>>()
            .drain()
            .map(|request| request.0)
            .collect::<Vec<_>>();
        assert_eq!(requests, vec![AppState::Settings]);
        assert_eq!(world.resource::<SettingsDeepLink>().0, None);
        assert!(!world.resource::<game_shell::EditorSession>().0);
        assert_eq!(world.resource::<game_shell::PendingCustomizeTab>().0, None);
        assert_eq!(world.resource::<game_shell::SelectedSong>().0, None);
    }

    #[test]
    fn home_pointer_press_emits_one_mouse_intent_without_changing_the_command() {
        let mut world = World::new();
        world.init_resource::<HomeState>();
        world.init_resource::<Messages<HomeCommand>>();
        world.init_resource::<Messages<game_shell::MouseIntent>>();
        let button = world
            .spawn((Interaction::Hovered, HomeMenuButton(HomeItem::Play)))
            .id();

        world
            .run_system_once(home_pointer_input)
            .expect("pointer system runs for hover");
        assert_eq!(
            world
                .resource_mut::<Messages<game_shell::MouseIntent>>()
                .drain()
                .count(),
            0,
        );
        assert_eq!(
            world
                .resource_mut::<Messages<HomeCommand>>()
                .drain()
                .collect::<Vec<_>>(),
            Vec::<HomeCommand>::new(),
        );

        world.entity_mut(button).insert(Interaction::Pressed);
        world
            .run_system_once(home_pointer_input)
            .expect("pointer system runs for press");
        assert_eq!(
            world
                .resource_mut::<Messages<game_shell::MouseIntent>>()
                .drain()
                .count(),
            1,
        );
        assert_eq!(
            world
                .resource_mut::<Messages<HomeCommand>>()
                .drain()
                .collect::<Vec<_>>(),
            vec![HomeCommand::Play],
        );
    }

    #[test]
    fn readiness_pointer_press_requests_exact_deep_link_and_settings_transition() {
        let mut world = World::new();
        world.init_resource::<HomeState>();
        world.init_resource::<SettingsDeepLink>();
        world.init_resource::<Messages<HomeCommand>>();
        world.init_resource::<Messages<TransitionRequest>>();
        world.init_resource::<Messages<MouseIntent>>();
        let target = SettingsTarget::row(SettingsPage::Kit, "kit.port");
        world.spawn((
            Interaction::Pressed,
            HomeReadinessButton(0),
            HomeReadinessRow {
                label: "Kit",
                status: "No MIDI device".into(),
                ready: false,
                target,
            },
        ));

        world
            .run_system_once(home_pointer_input)
            .expect("readiness pointer input runs");
        world
            .run_system_once(execute_home_commands)
            .expect("readiness command executes");

        assert_eq!(world.resource::<SettingsDeepLink>().0, Some(target));
        assert_eq!(
            world
                .resource_mut::<Messages<TransitionRequest>>()
                .drain()
                .map(|request| request.0)
                .collect::<Vec<_>>(),
            [AppState::Settings]
        );
        assert_eq!(
            world
                .resource_mut::<Messages<MouseIntent>>()
                .drain()
                .count(),
            1
        );
    }

    #[test]
    fn home_plugin_spawns_three_items_without_system_conflicts() {
        let mut app = App::new();
        app.add_plugins((bevy::MinimalPlugins, bevy::state::app::StatesPlugin));
        app.init_state::<AppState>()
            .add_plugins(game_shell::navigation::plugin)
            .add_message::<dtx_input::SystemVerbHit>()
            .add_message::<NavAction>()
            .add_message::<MouseIntent>()
            .add_message::<TransitionRequest>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ThemeResource>();
        plugin(&mut app);
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Title);

        app.update();

        let count = app
            .world_mut()
            .query::<&HomeMenuButton>()
            .iter(app.world())
            .count();
        assert_eq!(count, 3);
        assert_eq!(app.world().resource::<HomeState>().focused, HomeItem::Play);

        let exit = {
            let world = app.world_mut();
            let mut buttons = world.query::<(Entity, &HomeMenuButton)>();
            buttons
                .iter(world)
                .find_map(|(entity, button)| (button.0 == HomeItem::Exit).then_some(entity))
                .expect("Exit button exists")
        };
        app.world_mut()
            .entity_mut(exit)
            .insert(Interaction::Pressed);

        app.update();

        assert_eq!(
            app.world().resource::<HomeState>().exit_dialog,
            ExitChoice::Cancel,
            "the accepted click opens the dialog in the same update",
        );
        let prompt_devices = app
            .world_mut()
            .query::<&dtx_ui::widget::nav_legend::PromptBar>()
            .iter(app.world())
            .map(|prompt| prompt.device)
            .collect::<Vec<_>>();
        assert!(
            !prompt_devices.is_empty()
                && prompt_devices
                    .iter()
                    .all(|device| *device == dtx_ui::widget::nav_legend::PromptDevice::Mouse),
            "the accepted click reaches prompt-source sync in the same update",
        );
    }
}
