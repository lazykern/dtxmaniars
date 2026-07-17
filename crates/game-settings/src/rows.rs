use bevy::prelude::*;
use dtx_config::{
    settings::{descriptor, SettingKind},
    Config,
};
use dtx_core::EChannel;
use dtx_input::SystemVerb;
use dtx_ui::AccessibilityPolicy;
use game_shell::PromptSourcePreference;

use crate::{
    draft::SettingsDraft,
    model::{
        PreviewEffect, RowAvailability, RowId, SettingsRow, SettingsRowSource, SettingsTarget,
    },
};

/// A binding slot whose next source is captured by the exclusive capture flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingTarget {
    KeyboardLane(EChannel),
    KeyboardSystem(SystemVerb),
    MidiLane(EChannel),
    MidiSystem(SystemVerb),
}

/// Semantic command delivered to the owner of a stable row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowCommand {
    Activate,
    Adjust { delta: i32, coarse: bool },
    AcceptEdit,
    CancelEdit,
}

/// Typed effect produced without coupling navigation to page implementations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowOutcome {
    None,
    Preview(PreviewEffect),
    Navigate(SettingsTarget),
    Invoke(&'static str),
    BeginCapture(BindingTarget),
}

/// Runtime-safe preview payload. Consumers must use the carried snapshot.
#[derive(Message, Debug, Clone, PartialEq)]
pub struct PreviewChanged {
    pub effect: PreviewEffect,
    pub config: Config,
}

/// Same-frame application point for reversible Settings previews.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SettingsPreviewApplySet;

/// Exact transaction snapshot for one ordinary row-edit interaction.
#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct SettingsEditSnapshot {
    row: Option<RowId>,
    before: Option<SettingsDraft>,
}

impl SettingsEditSnapshot {
    pub fn begin(&mut self, row: RowId, draft: &SettingsDraft) {
        if self.row != Some(row) || self.before.is_none() {
            self.row = Some(row);
            self.before = Some(draft.clone());
        }
    }

    pub fn clear(&mut self) {
        self.row = None;
        self.before = None;
    }

    pub fn is_empty(&self) -> bool {
        self.before.is_none()
    }

    fn restore(&mut self, row: RowId, draft: &mut SettingsDraft) {
        if self.row == Some(row) {
            if let Some(before) = self.before.take() {
                *draft = before;
            }
        }
        self.clear();
    }
}

/// Dispatch a command whose exact edit snapshot is managed by the caller.
pub fn dispatch_row_command(
    row: &SettingsRow,
    command: RowCommand,
    draft: &mut SettingsDraft,
) -> Result<RowOutcome, String> {
    dispatch_enabled_row(row, command, draft)
}

/// Dispatch a command and restore/clear the exact interaction snapshot on
/// Cancel/Accept. Navigation uses this variant; the three-argument function is
/// kept useful for page-owner commands and focused tests.
pub fn dispatch_row_command_with_snapshot(
    row: &SettingsRow,
    command: RowCommand,
    draft: &mut SettingsDraft,
    snapshot: &mut SettingsEditSnapshot,
) -> Result<RowOutcome, String> {
    match command {
        RowCommand::CancelEdit => {
            snapshot.restore(row.id, draft);
            Ok(preview_outcome(row.preview_effect))
        }
        RowCommand::AcceptEdit => {
            snapshot.clear();
            Ok(RowOutcome::None)
        }
        _ => dispatch_enabled_row(row, command, draft),
    }
}

fn dispatch_enabled_row(
    row: &SettingsRow,
    command: RowCommand,
    draft: &mut SettingsDraft,
) -> Result<RowOutcome, String> {
    if let RowAvailability::Disabled { reason } = &row.availability {
        return Err(reason.clone());
    }

    match command {
        RowCommand::Activate => activate_source(row.source),
        RowCommand::Adjust { delta, coarse } => {
            let SettingsRowSource::Config(id) = row.source else {
                return Ok(RowOutcome::None);
            };
            let item = descriptor(id);
            match item.kind {
                SettingKind::Stepper {
                    min,
                    max,
                    coarse_step,
                    ..
                }
                | SettingKind::Slider {
                    min,
                    max,
                    coarse_step,
                    ..
                } if coarse => {
                    let next = ((item.raw)(&draft.config.draft) + coarse_step * delta as f32)
                        .clamp(min, max);
                    (item.set_raw)(&mut draft.config.draft, next);
                }
                _ => (item.adjust)(&mut draft.config.draft, delta),
            }
            Ok(preview_outcome(row.preview_effect))
        }
        RowCommand::AcceptEdit | RowCommand::CancelEdit => Ok(RowOutcome::None),
    }
}

fn activate_source(source: SettingsRowSource) -> Result<RowOutcome, String> {
    let outcome = match source {
        SettingsRowSource::Navigation(target) => RowOutcome::Navigate(target),
        SettingsRowSource::Action(action) => RowOutcome::Invoke(action),
        SettingsRowSource::KeyboardBinding {
            lane: Some(lane),
            verb: None,
        } => RowOutcome::BeginCapture(BindingTarget::KeyboardLane(lane)),
        SettingsRowSource::KeyboardBinding {
            lane: None,
            verb: Some(verb),
        } => RowOutcome::BeginCapture(BindingTarget::KeyboardSystem(verb)),
        SettingsRowSource::MidiBinding {
            lane: Some(lane),
            verb: None,
        } => RowOutcome::BeginCapture(BindingTarget::MidiLane(lane)),
        SettingsRowSource::MidiBinding {
            lane: None,
            verb: Some(verb),
        } => RowOutcome::BeginCapture(BindingTarget::MidiSystem(verb)),
        SettingsRowSource::KeyboardBinding { .. } | SettingsRowSource::MidiBinding { .. } => {
            return Err("Binding row must own exactly one lane or system verb".into());
        }
        SettingsRowSource::Config(_) | SettingsRowSource::RuntimeStatus(_) => RowOutcome::None,
    };
    Ok(outcome)
}

/// Return the typed capture target owned by a binding row.
pub fn binding_target(row: &SettingsRow) -> Option<BindingTarget> {
    match row.source {
        SettingsRowSource::KeyboardBinding {
            lane: Some(lane),
            verb: None,
        } => Some(BindingTarget::KeyboardLane(lane)),
        SettingsRowSource::KeyboardBinding {
            lane: None,
            verb: Some(verb),
        } => Some(BindingTarget::KeyboardSystem(verb)),
        SettingsRowSource::MidiBinding {
            lane: Some(lane),
            verb: None,
        } => Some(BindingTarget::MidiLane(lane)),
        SettingsRowSource::MidiBinding {
            lane: None,
            verb: Some(verb),
        } => Some(BindingTarget::MidiSystem(verb)),
        _ => None,
    }
}

const fn preview_outcome(effect: PreviewEffect) -> RowOutcome {
    if matches!(effect, PreviewEffect::None) {
        RowOutcome::None
    } else {
        RowOutcome::Preview(effect)
    }
}

pub fn preview_for_draft(effect: PreviewEffect, draft: &SettingsDraft) -> PreviewChanged {
    PreviewChanged {
        effect,
        config: draft.config.draft.clone(),
    }
}

/// Restore every safe preview domain from its persisted entry snapshot.
pub fn restore_entry_previews(draft: &SettingsDraft) -> Vec<PreviewChanged> {
    [
        PreviewEffect::Accessibility,
        PreviewEffect::PromptSource,
        PreviewEffect::Volume,
        PreviewEffect::VisualOpacity,
        PreviewEffect::Presentation,
    ]
    .into_iter()
    .map(|effect| PreviewChanged {
        effect,
        config: draft.config.entry.clone(),
    })
    .collect()
}

/// PR6 owns only policy and prompt preview resources. PR7 adds audio, BGA,
/// window-presentation, and other presentation consumers.
pub fn apply_pr6_preview(
    preview: &PreviewChanged,
    policy: &mut AccessibilityPolicy,
    prompt: &mut PromptSourcePreference,
) {
    match preview.effect {
        PreviewEffect::Accessibility => {
            *policy = AccessibilityPolicy::from(&preview.config.accessibility);
        }
        PreviewEffect::PromptSource => {
            *prompt = PromptSourcePreference::from(preview.config.accessibility.prompt_source);
        }
        PreviewEffect::None
        | PreviewEffect::Volume
        | PreviewEffect::VisualOpacity
        | PreviewEffect::Presentation => {}
    }
}

pub(super) fn apply_preview_messages(
    mut previews: MessageReader<PreviewChanged>,
    mut policy: Option<ResMut<AccessibilityPolicy>>,
    mut prompt: Option<ResMut<PromptSourcePreference>>,
) {
    for preview in previews.read() {
        if let (Some(policy), Some(prompt)) = (policy.as_deref_mut(), prompt.as_deref_mut()) {
            apply_pr6_preview(preview, policy, prompt);
        } else if let Some(policy) = policy.as_deref_mut() {
            if preview.effect == PreviewEffect::Accessibility {
                *policy = AccessibilityPolicy::from(&preview.config.accessibility);
            }
        } else if let Some(prompt) = prompt.as_deref_mut() {
            if preview.effect == PreviewEffect::PromptSource {
                *prompt = PromptSourcePreference::from(preview.config.accessibility.prompt_source);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use dtx_config::{settings::SettingId, Config, PromptSourceMode};
    use dtx_input::profiles::{keyboard_registry, midi_registry};
    use dtx_ui::AccessibilityPolicy;
    use game_shell::{InputSource, PromptSourcePreference};

    use crate::{
        draft::SettingsDraft,
        model::{
            PreviewEffect, RowAvailability, RowId, SettingsPage, SettingsRow, SettingsRowSource,
            SettingsTarget,
        },
    };

    use super::*;

    fn fixture_draft() -> SettingsDraft {
        SettingsDraft::from_entries(Config::default(), keyboard_registry(), midi_registry())
    }

    fn config_row(id: SettingId, effect: PreviewEffect) -> SettingsRow {
        let descriptor = dtx_config::settings::descriptor(id);
        SettingsRow {
            id: RowId(descriptor.id.key()),
            label: descriptor.label.into(),
            value: (descriptor.value)(&Config::default()),
            description: descriptor.description.into(),
            keywords: descriptor.keywords.to_vec(),
            kind: crate::model::SettingsRowKind::Slider,
            availability: RowAvailability::Enabled,
            source: SettingsRowSource::Config(id),
            preview_effect: effect,
        }
    }

    #[test]
    fn config_adjust_requests_typed_preview_and_uses_descriptor_steps() {
        let row = config_row(SettingId::MasterVolume, PreviewEffect::Volume);
        let mut draft = fixture_draft();
        let before = draft.config.draft.audio.master_volume;

        assert_eq!(
            dispatch_row_command(
                &row,
                RowCommand::Adjust {
                    delta: -1,
                    coarse: false,
                },
                &mut draft,
            ),
            Ok(RowOutcome::Preview(PreviewEffect::Volume))
        );
        assert!(draft.config.draft.audio.master_volume < before);

        let normal = draft.config.draft.audio.master_volume;
        assert_eq!(
            dispatch_row_command(
                &row,
                RowCommand::Adjust {
                    delta: 1,
                    coarse: true,
                },
                &mut draft,
            ),
            Ok(RowOutcome::Preview(PreviewEffect::Volume))
        );
        assert!(draft.config.draft.audio.master_volume - normal > before - normal);
    }

    #[test]
    fn disabled_rows_are_rejected_with_their_exact_reason() {
        let mut row = SettingsRow::action(RowId("disabled"), "Disabled");
        row.availability = RowAvailability::Disabled {
            reason: "Registry at /readonly/input.toml: parse failed".into(),
        };

        assert_eq!(
            dispatch_row_command(&row, RowCommand::Activate, &mut fixture_draft()),
            Err("Registry at /readonly/input.toml: parse failed".into())
        );
    }

    #[test]
    fn stable_sources_dispatch_navigation_action_and_typed_capture() {
        let mut draft = fixture_draft();
        let target = SettingsTarget::row(SettingsPage::Kit, "kit.port");
        let mut navigation = SettingsRow::action(RowId("setup.kit"), "Kit");
        navigation.source = SettingsRowSource::Navigation(target);
        assert_eq!(
            dispatch_row_command(&navigation, RowCommand::Activate, &mut draft),
            Ok(RowOutcome::Navigate(target))
        );

        let action = SettingsRow::action(RowId("library.rescan"), "Rescan");
        assert_eq!(
            dispatch_row_command(&action, RowCommand::Activate, &mut draft),
            Ok(RowOutcome::Invoke("library.rescan"))
        );

        let mut capture = SettingsRow::action(RowId("controls.lane.snare"), "Snare");
        capture.source = SettingsRowSource::KeyboardBinding {
            lane: Some(dtx_core::EChannel::Snare),
            verb: None,
        };
        assert_eq!(
            dispatch_row_command(&capture, RowCommand::Activate, &mut draft),
            Ok(RowOutcome::BeginCapture(BindingTarget::KeyboardLane(
                dtx_core::EChannel::Snare
            )))
        );
    }

    #[test]
    fn edit_cancel_restores_exact_pre_edit_draft_and_accept_keeps_change() {
        let row = config_row(SettingId::MasterVolume, PreviewEffect::Volume);
        let mut draft = fixture_draft();
        draft.config.draft.audio.master_volume = 0.73;
        let mut snapshot = SettingsEditSnapshot::default();
        snapshot.begin(row.id, &draft);

        dispatch_row_command_with_snapshot(
            &row,
            RowCommand::Adjust {
                delta: -1,
                coarse: false,
            },
            &mut draft,
            &mut snapshot,
        )
        .expect("adjust succeeds");
        let cancel = dispatch_row_command_with_snapshot(
            &row,
            RowCommand::CancelEdit,
            &mut draft,
            &mut snapshot,
        )
        .expect("cancel succeeds");
        assert_eq!(cancel, RowOutcome::Preview(PreviewEffect::Volume));
        assert_eq!(draft.config.draft.audio.master_volume, 0.73);
        assert!(snapshot.is_empty());

        snapshot.begin(row.id, &draft);
        dispatch_row_command_with_snapshot(
            &row,
            RowCommand::Adjust {
                delta: -1,
                coarse: false,
            },
            &mut draft,
            &mut snapshot,
        )
        .expect("adjust succeeds");
        let adjusted = draft.config.draft.audio.master_volume;
        assert_eq!(
            dispatch_row_command_with_snapshot(
                &row,
                RowCommand::AcceptEdit,
                &mut draft,
                &mut snapshot,
            ),
            Ok(RowOutcome::None)
        );
        assert_eq!(draft.config.draft.audio.master_volume, adjusted);
        assert!(snapshot.is_empty());
    }

    #[test]
    fn preview_messages_carry_draft_or_entry_config_and_apply_only_pr6_effects() {
        let mut draft = fixture_draft();
        draft.config.entry.accessibility.reduce_motion = false;
        draft.config.entry.accessibility.prompt_source = PromptSourceMode::Automatic;
        draft.config.draft.accessibility.reduce_motion = true;
        draft.config.draft.accessibility.prompt_source = PromptSourceMode::Keyboard;

        let mut policy = AccessibilityPolicy::default();
        let mut prompt = PromptSourcePreference::Automatic;
        let draft_message = preview_for_draft(PreviewEffect::Accessibility, &draft);
        apply_pr6_preview(&draft_message, &mut policy, &mut prompt);
        assert_eq!(
            policy,
            AccessibilityPolicy::from(&draft_message.config.accessibility)
        );
        assert_eq!(prompt, PromptSourcePreference::Automatic);

        let prompt_message = preview_for_draft(PreviewEffect::PromptSource, &draft);
        apply_pr6_preview(&prompt_message, &mut policy, &mut prompt);
        assert_eq!(
            prompt,
            PromptSourcePreference::Always(InputSource::Keyboard)
        );

        let restored = restore_entry_previews(&draft);
        assert_eq!(restored.len(), 5);
        assert_eq!(
            restored
                .iter()
                .map(|message| message.effect)
                .collect::<Vec<_>>(),
            vec![
                PreviewEffect::Accessibility,
                PreviewEffect::PromptSource,
                PreviewEffect::Volume,
                PreviewEffect::VisualOpacity,
                PreviewEffect::Presentation,
            ]
        );
        for message in restored {
            assert_eq!(message.config, draft.config.entry);
            apply_pr6_preview(&message, &mut policy, &mut prompt);
        }
        assert_eq!(
            policy,
            AccessibilityPolicy::from(&draft.config.entry.accessibility)
        );
        assert_eq!(prompt, PromptSourcePreference::Automatic);
    }

    #[test]
    fn preview_updates_prompt_device_and_semantic_font_in_the_same_frame() {
        use bevy::text::FontSize;
        use dtx_ui::widget::nav_legend::{PromptBar, PromptDevice, PromptSpec};

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<game_shell::NavContextStack>()
            .init_resource::<ButtonInput<bevy::input::keyboard::KeyCode>>()
            .init_resource::<ButtonInput<bevy::input::mouse::MouseButton>>()
            .add_message::<dtx_input::SystemVerbHit>()
            .add_plugins(dtx_ui::plugin)
            .add_plugins(game_shell::navigation::plugin)
            .init_resource::<dtx_input::ActiveInputProfiles>()
            .add_message::<PreviewChanged>()
            .add_systems(
                Update,
                apply_preview_messages
                    .in_set(SettingsPreviewApplySet)
                    .before(game_shell::PromptSourceSyncSet)
                    .before(dtx_ui::widget::nav_legend::PromptBarUpdateSet)
                    .before(dtx_ui::SemanticTypographyUpdate),
            );
        let prompt = app
            .world_mut()
            .spawn(PromptBar {
                spec: PromptSpec::default(),
                device: PromptDevice::Keyboard,
            })
            .id();
        let label = app
            .world_mut()
            .spawn((
                TextFont::from_font_size(16.0),
                dtx_ui::SemanticText(dtx_ui::TypographyRole::Body),
            ))
            .id();
        let mut config = Config::default();
        config.accessibility.prompt_source = PromptSourceMode::Mouse;
        config.accessibility.text_scale = dtx_config::TextScale::Large;
        app.world_mut().write_message(PreviewChanged {
            effect: PreviewEffect::PromptSource,
            config: config.clone(),
        });
        app.world_mut().write_message(PreviewChanged {
            effect: PreviewEffect::Accessibility,
            config,
        });

        app.update();

        assert_eq!(
            app.world().get::<PromptBar>(prompt).map(|bar| bar.device),
            Some(PromptDevice::Mouse)
        );
        assert_eq!(
            app.world()
                .get::<TextFont>(label)
                .map(|font| font.font_size),
            Some(FontSize::Px(20.0))
        );
    }
}
