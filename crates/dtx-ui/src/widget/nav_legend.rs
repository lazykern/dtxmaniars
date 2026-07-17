//! Binding-aware navigation prompts.
//!
//! `spawn_legacy_nav_legend` exists solely for the PR8 layout-editor
//! router/chrome migration.

use bevy::prelude::*;
use dtx_core::EChannel;
use dtx_input::{
    effective_keyboard_sources, effective_midi_sources, ActiveInputProfiles, KeyCode, SystemVerb,
};

use crate::theme::Theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PromptDevice {
    Keyboard,
    Mouse,
    MidiKit,
    Gamepad,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseGesture {
    Click,
    Wheel,
    Drag,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptTrigger {
    Verb(SystemVerb),
    ShiftVerb(SystemVerb),
    Key(KeyCode),
    ShiftKey(KeyCode),
    Mouse(MouseGesture),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PromptDevices(u8);

impl PromptDevices {
    pub const KEYBOARD: Self = Self(1);
    pub const MOUSE: Self = Self(2);
    pub const MIDI_KIT: Self = Self(4);
    pub const GAMEPAD: Self = Self(8);
    pub const ALL: Self = Self(15);

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub const fn contains(self, device: PromptDevice) -> bool {
        let flag = match device {
            PromptDevice::Keyboard => Self::KEYBOARD.0,
            PromptDevice::Mouse => Self::MOUSE.0,
            PromptDevice::MidiKit => Self::MIDI_KIT.0,
            PromptDevice::Gamepad => Self::GAMEPAD.0,
        };
        self.0 & flag != 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptAction {
    pub triggers: Vec<PromptTrigger>,
    pub text: &'static str,
    pub enabled: bool,
    pub devices: PromptDevices,
}

impl PromptAction {
    pub fn new(text: &'static str, triggers: impl IntoIterator<Item = PromptTrigger>) -> Self {
        Self {
            triggers: triggers.into_iter().collect(),
            text,
            enabled: true,
            devices: PromptDevices::ALL,
        }
    }

    pub const fn with_devices(mut self, devices: PromptDevices) -> Self {
        self.devices = devices;
        self
    }

    pub const fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PromptSpec {
    pub actions: Vec<PromptAction>,
}

impl PromptSpec {
    pub const fn new(actions: Vec<PromptAction>) -> Self {
        Self { actions }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedPrompt {
    pub binding: String,
    pub text: &'static str,
    pub enabled: bool,
}

impl RenderedPrompt {
    pub fn enabled(binding: impl Into<String>, text: &'static str) -> Self {
        Self {
            binding: binding.into(),
            text,
            enabled: true,
        }
    }
}

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct PromptBar {
    pub spec: PromptSpec,
    pub device: PromptDevice,
}

/// Per-bar profile snapshot for transactional surfaces. When absent, prompt
/// rendering continues to use the committed global profiles.
#[derive(Component, Debug, Clone, Default)]
pub struct PromptProfileOverride(pub ActiveInputProfiles);

#[derive(Bundle)]
pub struct PromptBarBundle {
    pub prompt: PromptBar,
    pub node: Node,
}

impl PromptBarBundle {
    pub fn new(spec: PromptSpec) -> Self {
        Self {
            prompt: PromptBar {
                spec,
                device: PromptDevice::Keyboard,
            },
            node: Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                column_gap: Val::Px(12.0),
                row_gap: Val::Px(6.0),
                padding: UiRect::all(Val::Px(7.0)),
                margin: UiRect::top(Val::Px(6.0)),
                ..default()
            },
        }
    }
}

#[derive(Component)]
pub struct PromptBarContent;

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct PromptBarUpdateSet;

// A Bevy system's query tuple is its explicit dependency list.
#[allow(clippy::type_complexity)]
pub(crate) fn refresh_prompt_bars(
    mut commands: Commands,
    profiles: Option<Res<ActiveInputProfiles>>,
    theme: Res<crate::ThemeResource>,
    mut bars: Query<(
        Entity,
        Ref<PromptBar>,
        Option<Ref<PromptProfileOverride>>,
        &mut Node,
        Option<&Children>,
    )>,
    content: Query<(), With<PromptBarContent>>,
) {
    let profiles_changed = profiles
        .as_ref()
        .is_some_and(|profiles| profiles.is_changed());
    let default_profiles = ActiveInputProfiles::default();
    let profiles = profiles.as_deref().unwrap_or(&default_profiles);

    for (entity, prompt, profile_override, mut node, children) in &mut bars {
        let override_changed = profile_override
            .as_ref()
            .is_some_and(|profile_override| profile_override.is_changed());
        if !prompt.is_changed()
            && !override_changed
            && (profile_override.is_some() || !profiles_changed)
        {
            continue;
        }

        if let Some(children) = children {
            for child in children {
                if content.contains(*child) {
                    commands.entity(*child).despawn();
                }
            }
        }

        let bar_profiles = profile_override
            .as_deref()
            .map_or(profiles, |profile_override| &profile_override.0);
        let items = render_prompt_items(&prompt.spec, prompt.device, bar_profiles);
        if items.is_empty() {
            node.display = Display::None;
            continue;
        }

        node.display = Display::Flex;
        commands
            .entity(entity)
            .with_children(|parent| spawn_prompt_content(parent, &theme.0, &items));
    }
}

fn spawn_prompt_content(
    parent: &mut ChildSpawnerCommands,
    theme: &Theme,
    items: &[RenderedPrompt],
) {
    parent
        .spawn((
            PromptBarContent,
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                column_gap: Val::Px(12.0),
                row_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .with_children(|content| {
            for item in items {
                let text_color = if item.enabled {
                    theme.text_primary
                } else {
                    theme.text_secondary
                };
                let chip_color = if item.enabled {
                    Color::srgb(0.18, 0.18, 0.24)
                } else {
                    Color::srgba(0.18, 0.18, 0.24, 0.5)
                };
                content
                    .spawn(Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(4.0),
                        ..default()
                    })
                    .with_children(|cell| {
                        cell.spawn((
                            Node {
                                padding: UiRect::axes(Val::Px(5.0), Val::Px(1.0)),
                                ..default()
                            },
                            BackgroundColor(chip_color),
                            children![(
                                Text::new(item.binding.clone()),
                                Theme::font(10.0),
                                crate::SemanticText(crate::TypographyRole::Hint),
                                TextColor(text_color),
                            )],
                        ));
                        cell.spawn((
                            Text::new(item.text),
                            Theme::font(10.0),
                            crate::SemanticText(crate::TypographyRole::Hint),
                            TextColor(text_color),
                        ));
                    });
            }
        });
}

pub fn render_prompt_items(
    spec: &PromptSpec,
    device: PromptDevice,
    profiles: &ActiveInputProfiles,
) -> Vec<RenderedPrompt> {
    spec.actions
        .iter()
        .filter(|action| action.devices.contains(device))
        .filter_map(|action| {
            let mut applicable = false;
            let mut labels = Vec::new();
            for trigger in &action.triggers {
                match (device, trigger) {
                    (
                        PromptDevice::Keyboard,
                        PromptTrigger::Verb(verb) | PromptTrigger::ShiftVerb(verb),
                    ) => {
                        applicable = true;
                        let shifted = matches!(trigger, PromptTrigger::ShiftVerb(_));
                        for key in effective_keyboard_sources(&profiles.keyboard, *verb) {
                            let label = format_key_label(key);
                            push_unique(
                                &mut labels,
                                if shifted {
                                    format!("Shift+{label}")
                                } else {
                                    label
                                },
                            );
                        }
                    }
                    (
                        PromptDevice::Keyboard,
                        PromptTrigger::Key(key) | PromptTrigger::ShiftKey(key),
                    ) => {
                        applicable = true;
                        let label = format_key_label(*key);
                        push_unique(
                            &mut labels,
                            if matches!(trigger, PromptTrigger::ShiftKey(_)) {
                                format!("Shift+{label}")
                            } else {
                                label
                            },
                        );
                    }
                    (PromptDevice::MidiKit, PromptTrigger::Verb(verb)) => {
                        applicable = true;
                        for note in effective_midi_sources(&profiles.midi, *verb) {
                            push_unique(&mut labels, format_midi_note(profiles, note));
                        }
                    }
                    (PromptDevice::Mouse, PromptTrigger::Mouse(gesture)) => {
                        applicable = true;
                        push_unique(&mut labels, format_mouse_gesture(*gesture).to_owned());
                    }
                    (PromptDevice::Gamepad, PromptTrigger::Verb(_)) => {
                        applicable = true;
                    }
                    _ => {}
                }
            }
            applicable.then(|| RenderedPrompt {
                binding: if labels.is_empty() {
                    "Unbound".to_owned()
                } else {
                    collapse_arrow_labels(&mut labels);
                    labels.join("/")
                },
                text: action.text,
                enabled: action.enabled,
            })
        })
        .collect()
}

fn push_unique(labels: &mut Vec<String>, label: String) {
    if !labels.contains(&label) {
        labels.push(label);
    }
}

fn collapse_arrow_labels(labels: &mut Vec<String>) {
    const ARROWS: [&str; 4] = ["↑", "↓", "←", "→"];
    if !ARROWS
        .into_iter()
        .all(|arrow| labels.iter().any(|label| label == arrow))
    {
        return;
    }

    let first_arrow = labels
        .iter()
        .position(|label| ARROWS.contains(&label.as_str()))
        .unwrap_or(labels.len());
    labels.retain(|label| !ARROWS.contains(&label.as_str()));
    labels.insert(first_arrow.min(labels.len()), "Arrows".to_owned());
}

fn format_midi_note(profiles: &ActiveInputProfiles, note: u8) -> String {
    profiles
        .midi
        .note_owner(note)
        .and_then(EChannel::short_name)
        .map_or_else(|| format!("N{note}"), str::to_owned)
}

/// Compact user-facing label for a physical keyboard key.
pub fn format_key_label(key: KeyCode) -> String {
    match key {
        KeyCode::ArrowUp => "↑".to_owned(),
        KeyCode::ArrowDown => "↓".to_owned(),
        KeyCode::ArrowLeft => "←".to_owned(),
        KeyCode::ArrowRight => "→".to_owned(),
        KeyCode::Escape => "Esc".to_owned(),
        KeyCode::Enter => "Enter".to_owned(),
        KeyCode::Tab => "Tab".to_owned(),
        KeyCode::PageUp => "PageUp".to_owned(),
        KeyCode::PageDown => "PageDown".to_owned(),
        KeyCode::Space => "Space".to_owned(),
        KeyCode::Backspace => "Backspace".to_owned(),
        _ => {
            let named = format!("{key:?}");
            for prefix in ["Key", "Digit"] {
                if let Some(compact) = named.strip_prefix(prefix) {
                    if compact.chars().count() == 1 {
                        return compact.to_owned();
                    }
                }
            }
            named
        }
    }
}

const fn format_mouse_gesture(gesture: MouseGesture) -> &'static str {
    match gesture {
        MouseGesture::Click => "Click",
        MouseGesture::Wheel => "Wheel",
        MouseGesture::Drag => "Drag",
    }
}

/// Marks a legend bar so surfaces can despawn and rebuild it on level change.
#[derive(Component)]
pub struct NavLegend;

/// One `(pad, verb)` cell, e.g. `("HH", "up")`.
pub type LegendItem<'a> = (&'a str, &'a str);

/// Spawn the layout editor's legacy raw-pair legend.
pub fn spawn_legacy_nav_legend(
    parent: &mut ChildSpawnerCommands,
    theme: &Theme,
    items: &[LegendItem<'_>],
) {
    parent
        .spawn((
            NavLegend,
            Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                column_gap: Val::Px(12.0),
                padding: UiRect::all(Val::Px(7.0)),
                margin: UiRect::top(Val::Px(6.0)),
                ..default()
            },
        ))
        .with_children(|bar| {
            for (pad, verb) in items {
                bar.spawn(Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(4.0),
                    ..default()
                })
                .with_children(|cell| {
                    cell.spawn((
                        Node {
                            padding: UiRect::axes(Val::Px(5.0), Val::Px(1.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgb(0.18, 0.18, 0.24)),
                        children![(
                            Text::new(*pad),
                            Theme::font(10.0),
                            crate::SemanticText(crate::TypographyRole::Hint),
                            TextColor(theme.text_primary),
                        )],
                    ));
                    cell.spawn((
                        Text::new(*verb),
                        Theme::font(10.0),
                        crate::SemanticText(crate::TypographyRole::Hint),
                        TextColor(theme.text_secondary),
                    ));
                });
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use dtx_input::{ActiveInputProfiles, KeyCode, SystemVerb};

    #[test]
    fn keyboard_prompt_uses_configured_binding_without_midi() {
        let mut profiles = ActiveInputProfiles::default();
        profiles
            .keyboard
            .system
            .insert(SystemVerb::Confirm, vec![KeyCode::KeyQ]);
        profiles.midi.system.clear();
        let spec = PromptSpec::new(vec![PromptAction::new(
            "Confirm",
            [PromptTrigger::Verb(SystemVerb::Confirm)],
        )]);

        assert_eq!(
            render_prompt_items(&spec, PromptDevice::Keyboard, &profiles),
            vec![RenderedPrompt::enabled("Q", "Confirm")],
        );
    }

    #[test]
    fn midi_prompt_uses_lane_name_then_spare_note_number() {
        let mut profiles = ActiveInputProfiles::default();
        profiles
            .midi
            .system
            .insert(SystemVerb::NavigateUp, vec![42]);
        profiles
            .midi
            .system
            .insert(SystemVerb::OpenSystemMenu, vec![37]);
        let spec = PromptSpec::new(vec![
            PromptAction::new("Move", [PromptTrigger::Verb(SystemVerb::NavigateUp)]),
            PromptAction::new("Pause", [PromptTrigger::Verb(SystemVerb::OpenSystemMenu)]),
        ]);

        assert_eq!(
            render_prompt_items(&spec, PromptDevice::MidiKit, &profiles),
            vec![
                RenderedPrompt::enabled("HH", "Move"),
                RenderedPrompt::enabled("N37", "Pause"),
            ],
        );
    }

    #[test]
    fn unbound_advertised_verb_is_safe() {
        let mut profiles = ActiveInputProfiles::default();
        profiles
            .keyboard
            .system
            .insert(SystemVerb::Pause, Vec::new());
        profiles.midi.system.insert(SystemVerb::Pause, Vec::new());
        let spec = PromptSpec::new(vec![PromptAction::new(
            "Pause",
            [PromptTrigger::Verb(SystemVerb::Pause)],
        )]);

        assert_eq!(
            render_prompt_items(&spec, PromptDevice::Keyboard, &profiles),
            vec![RenderedPrompt::enabled("Unbound", "Pause")],
        );
    }

    #[test]
    fn source_specific_triggers_do_not_leak_to_other_devices() {
        let profiles = ActiveInputProfiles::default();
        let spec = PromptSpec::new(vec![
            PromptAction::new("Rescan", [PromptTrigger::Key(KeyCode::F5)]),
            PromptAction::new("Select", [PromptTrigger::Mouse(MouseGesture::Click)]),
        ]);

        assert_eq!(
            render_prompt_items(&spec, PromptDevice::Keyboard, &profiles),
            vec![RenderedPrompt::enabled("F5", "Rescan")],
        );
        assert_eq!(
            render_prompt_items(&spec, PromptDevice::Mouse, &profiles),
            vec![RenderedPrompt::enabled("Click", "Select")],
        );
    }

    #[test]
    fn all_four_arrows_collapse_to_one_label() {
        let profiles = ActiveInputProfiles::default();
        let spec = PromptSpec::new(vec![PromptAction::new(
            "Move",
            [
                PromptTrigger::Key(KeyCode::ArrowUp),
                PromptTrigger::Key(KeyCode::ArrowDown),
                PromptTrigger::Key(KeyCode::ArrowLeft),
                PromptTrigger::Key(KeyCode::ArrowRight),
            ],
        )]);

        assert_eq!(
            render_prompt_items(&spec, PromptDevice::Keyboard, &profiles),
            vec![RenderedPrompt::enabled("Arrows", "Move")],
        );
    }

    #[test]
    fn duplicate_midi_lane_labels_are_removed_in_source_order() {
        let mut profiles = ActiveInputProfiles::default();
        profiles.midi.map.insert(EChannel::HiHatClose, vec![42, 44]);
        profiles
            .midi
            .system
            .insert(SystemVerb::NavigateUp, vec![42, 44, 42, 37]);
        let spec = PromptSpec::new(vec![PromptAction::new(
            "Move",
            [PromptTrigger::Verb(SystemVerb::NavigateUp)],
        )]);

        assert_eq!(
            render_prompt_items(&spec, PromptDevice::MidiKit, &profiles),
            vec![RenderedPrompt::enabled("HH/N37", "Move")],
        );
    }

    #[test]
    fn shifted_verb_uses_the_configured_keyboard_binding() {
        let mut profiles = ActiveInputProfiles::default();
        profiles
            .keyboard
            .system
            .insert(SystemVerb::Confirm, vec![KeyCode::KeyQ]);
        let spec = PromptSpec::new(vec![PromptAction::new(
            "Practice",
            [PromptTrigger::ShiftVerb(SystemVerb::Confirm)],
        )]);

        assert_eq!(
            render_prompt_items(&spec, PromptDevice::Keyboard, &profiles),
            vec![RenderedPrompt::enabled("Shift+Q", "Practice")],
        );
    }

    #[test]
    fn disabled_action_preserves_binding_and_styling_state() {
        let profiles = ActiveInputProfiles::default();
        let spec = PromptSpec::new(vec![PromptAction::new(
            "Unavailable",
            [PromptTrigger::Key(KeyCode::Enter)],
        )
        .disabled()]);

        assert_eq!(
            render_prompt_items(&spec, PromptDevice::Keyboard, &profiles),
            vec![RenderedPrompt {
                binding: "Enter".to_owned(),
                text: "Unavailable",
                enabled: false,
            }],
        );
    }

    #[test]
    fn semantic_gamepad_verb_is_safely_unbound() {
        let profiles = ActiveInputProfiles::default();
        let spec = PromptSpec::new(vec![PromptAction::new(
            "Confirm",
            [PromptTrigger::Verb(SystemVerb::Confirm)],
        )]);

        assert_eq!(
            render_prompt_items(&spec, PromptDevice::Gamepad, &profiles),
            vec![RenderedPrompt::enabled("Unbound", "Confirm")],
        );
    }

    #[test]
    fn compact_key_labels_cover_named_and_digit_keys() {
        let profiles = ActiveInputProfiles::default();
        let spec = PromptSpec::new(vec![PromptAction::new(
            "Keys",
            [
                PromptTrigger::Key(KeyCode::Escape),
                PromptTrigger::Key(KeyCode::Enter),
                PromptTrigger::Key(KeyCode::Tab),
                PromptTrigger::Key(KeyCode::PageUp),
                PromptTrigger::Key(KeyCode::PageDown),
                PromptTrigger::Key(KeyCode::Space),
                PromptTrigger::Key(KeyCode::Backspace),
                PromptTrigger::Key(KeyCode::Digit1),
                PromptTrigger::Key(KeyCode::F5),
            ],
        )]);

        assert_eq!(
            render_prompt_items(&spec, PromptDevice::Keyboard, &profiles),
            vec![RenderedPrompt::enabled(
                "Esc/Enter/Tab/PageUp/PageDown/Space/Backspace/1/F5",
                "Keys",
            )],
        );
    }

    #[test]
    fn prompt_text_uses_xlarge_semantic_hint_typography() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .insert_resource(crate::AccessibilityPolicy::from(
                &dtx_config::AccessibilityConfig {
                    text_scale: dtx_config::TextScale::XLarge,
                    ..Default::default()
                },
            ))
            .add_plugins(crate::plugin);
        app.world_mut()
            .spawn(PromptBarBundle::new(PromptSpec::new(vec![
                PromptAction::new("Confirm", [PromptTrigger::Verb(SystemVerb::Confirm)]),
            ])));

        app.update();

        let prompt_text = app
            .world_mut()
            .query::<(&Text, &crate::SemanticText, &TextFont)>()
            .iter(app.world())
            .filter(|(text, semantic, _)| {
                matches!(text.0.as_str(), "Enter" | "Confirm")
                    && **semantic == crate::SemanticText(crate::TypographyRole::Hint)
            })
            .map(|(text, _, font)| (text.0.clone(), font.font_size))
            .collect::<Vec<_>>();

        assert_eq!(prompt_text.len(), 2);
        assert!(prompt_text
            .iter()
            .all(|(_, size)| *size == bevy::text::FontSize::Px(21.0)));
    }

    #[test]
    fn profile_change_replaces_only_stale_prompt_content() {
        #[derive(Component)]
        struct PreservedChild;

        let mut profiles = ActiveInputProfiles::default();
        profiles
            .keyboard
            .system
            .insert(SystemVerb::Confirm, vec![KeyCode::KeyQ]);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .insert_resource(profiles)
            .add_plugins(crate::plugin);
        let bar = app
            .world_mut()
            .spawn(PromptBarBundle::new(PromptSpec::new(vec![
                PromptAction::new("Confirm", [PromptTrigger::Verb(SystemVerb::Confirm)]),
            ])))
            .id();
        let preserved = app.world_mut().spawn(PreservedChild).id();
        app.world_mut().entity_mut(bar).add_child(preserved);

        app.update();
        app.world_mut()
            .resource_mut::<ActiveInputProfiles>()
            .keyboard
            .system
            .insert(SystemVerb::Confirm, vec![KeyCode::KeyW]);
        app.update();

        let prompt_text = app
            .world_mut()
            .query_filtered::<&Text, With<crate::SemanticText>>()
            .iter(app.world())
            .map(|text| text.0.clone())
            .collect::<Vec<_>>();
        assert_eq!(prompt_text, vec!["W", "Confirm"]);
        assert!(app.world().get_entity(preserved).is_ok());
        assert_eq!(
            app.world_mut()
                .query_filtered::<Entity, With<PromptBarContent>>()
                .iter(app.world())
                .count(),
            1,
        );
    }

    #[test]
    fn local_profile_override_wins_without_mutating_global_profiles() {
        let mut global = ActiveInputProfiles::default();
        global
            .keyboard
            .system
            .insert(SystemVerb::Confirm, vec![KeyCode::KeyQ]);
        let global_snapshot = global.clone();
        let mut local = ActiveInputProfiles::default();
        local
            .keyboard
            .system
            .insert(SystemVerb::Confirm, vec![KeyCode::KeyW]);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .insert_resource(global)
            .add_plugins(crate::plugin);
        app.world_mut().spawn((
            PromptBarBundle::new(PromptSpec::new(vec![PromptAction::new(
                "Confirm",
                [PromptTrigger::Verb(SystemVerb::Confirm)],
            )])),
            PromptProfileOverride(local),
        ));

        app.update();

        let prompt_text = app
            .world_mut()
            .query_filtered::<&Text, With<crate::SemanticText>>()
            .iter(app.world())
            .map(|text| text.0.clone())
            .collect::<Vec<_>>();
        assert_eq!(prompt_text, vec!["W", "Confirm"]);
        assert_eq!(
            app.world().resource::<ActiveInputProfiles>().keyboard.map,
            global_snapshot.keyboard.map
        );
        assert_eq!(
            app.world()
                .resource::<ActiveInputProfiles>()
                .keyboard
                .system,
            global_snapshot.keyboard.system
        );
    }

    #[test]
    fn inserting_profiles_replaces_the_default_prompt_binding_next_update() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_plugins(crate::plugin);
        app.world_mut()
            .spawn(PromptBarBundle::new(PromptSpec::new(vec![
                PromptAction::new("Confirm", [PromptTrigger::Verb(SystemVerb::Confirm)]),
            ])));

        app.update();
        let prompt_text = |app: &mut App| {
            app.world_mut()
                .query_filtered::<&Text, With<crate::SemanticText>>()
                .iter(app.world())
                .map(|text| text.0.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(prompt_text(&mut app), vec!["Enter", "Confirm"]);

        let mut profiles = ActiveInputProfiles::default();
        profiles
            .keyboard
            .system
            .insert(SystemVerb::Confirm, vec![KeyCode::KeyQ]);
        app.insert_resource(profiles);
        app.update();

        assert_eq!(prompt_text(&mut app), vec!["Q", "Confirm"]);
    }

    #[test]
    fn bar_hides_when_no_action_applies_to_the_device() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_plugins(crate::plugin);
        let bar = app
            .world_mut()
            .spawn(PromptBarBundle::new(PromptSpec::new(vec![
                PromptAction::new("Select", [PromptTrigger::Mouse(MouseGesture::Click)]),
            ])))
            .id();

        app.update();

        assert_eq!(
            app.world().get::<Node>(bar).map(|node| node.display),
            Some(Display::None)
        );
    }
}
