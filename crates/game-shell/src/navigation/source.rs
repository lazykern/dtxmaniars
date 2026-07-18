//! Last-intentional input source tracking and prompt-source preference.

use bevy::prelude::*;
use dtx_ui::widget::nav_legend::PromptBar;

/// Which device produced an accepted intentional action for routing and
/// binding-aware prompt selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputSource {
    /// Physical keyboard.
    Keyboard,
    /// Mouse click, wheel, or drag (never bare pointer motion).
    Mouse,
    /// MIDI kit pad/zone.
    MidiKit,
    /// Gamepad (reserved; no producer yet).
    Gamepad,
}

/// Last accepted intentional input source. Plain resource: survives every
/// AppState transition. Pointer motion must never write it.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct LastIntentionalInputSource(pub InputSource);

impl Default for LastIntentionalInputSource {
    fn default() -> Self {
        Self(InputSource::Keyboard)
    }
}

/// Screens report intentional mouse interactions (click/wheel/drag).
#[derive(Message, Debug, Clone, Copy)]
pub struct MouseIntent;

/// Accessibility: lock prompts to one source, or follow the last one.
/// Persisted as `AccessibilityConfig.prompt_source` in the Settings config
/// domain and converted into this runtime resource during load and Apply.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PromptSourcePreference {
    /// Prompts follow [`LastIntentionalInputSource`].
    #[default]
    Automatic,
    /// Prompts always render for this source.
    Always(InputSource),
}

impl PromptSourcePreference {
    /// Resolve the prompt source selected by this policy.
    pub fn effective(self, last: InputSource) -> InputSource {
        match self {
            Self::Automatic => last,
            Self::Always(source) => source,
        }
    }
}

impl From<dtx_config::PromptSourceMode> for PromptSourcePreference {
    fn from(mode: dtx_config::PromptSourceMode) -> Self {
        match mode {
            dtx_config::PromptSourceMode::Automatic => Self::Automatic,
            dtx_config::PromptSourceMode::Keyboard => Self::Always(InputSource::Keyboard),
            dtx_config::PromptSourceMode::Mouse => Self::Always(InputSource::Mouse),
            dtx_config::PromptSourceMode::MidiKit => Self::Always(InputSource::MidiKit),
            dtx_config::PromptSourceMode::Gamepad => Self::Always(InputSource::Gamepad),
        }
    }
}

impl From<InputSource> for dtx_ui::widget::nav_legend::PromptDevice {
    fn from(source: InputSource) -> Self {
        match source {
            InputSource::Keyboard => Self::Keyboard,
            InputSource::Mouse => Self::Mouse,
            InputSource::MidiKit => Self::MidiKit,
            InputSource::Gamepad => Self::Gamepad,
        }
    }
}

pub(super) fn sync_prompt_sources(
    last: Res<LastIntentionalInputSource>,
    preference: Res<PromptSourcePreference>,
    mut bars: Query<&mut PromptBar>,
) {
    let device = preference.effective(last.0).into();
    for mut bar in &mut bars {
        if bar.device != device {
            bar.device = device;
        }
    }
}

#[cfg(test)]
mod tests {
    use dtx_ui::widget::nav_legend::{PromptBar, PromptDevice, PromptSpec};

    use super::*;

    #[test]
    fn automatic_prompt_source_follows_last_intentional_source() {
        assert_eq!(
            PromptSourcePreference::Automatic.effective(InputSource::Mouse),
            InputSource::Mouse,
        );
    }

    #[test]
    fn locked_prompt_source_wins_over_last_intentional_source() {
        assert_eq!(
            PromptSourcePreference::Always(InputSource::MidiKit).effective(InputSource::Keyboard),
            InputSource::MidiKit,
        );
    }

    #[test]
    fn config_prompt_source_modes_map_to_runtime_preferences() {
        for (mode, preference) in [
            (
                dtx_config::PromptSourceMode::Automatic,
                PromptSourcePreference::Automatic,
            ),
            (
                dtx_config::PromptSourceMode::Keyboard,
                PromptSourcePreference::Always(InputSource::Keyboard),
            ),
            (
                dtx_config::PromptSourceMode::Mouse,
                PromptSourcePreference::Always(InputSource::Mouse),
            ),
            (
                dtx_config::PromptSourceMode::MidiKit,
                PromptSourcePreference::Always(InputSource::MidiKit),
            ),
            (
                dtx_config::PromptSourceMode::Gamepad,
                PromptSourcePreference::Always(InputSource::Gamepad),
            ),
        ] {
            assert_eq!(PromptSourcePreference::from(mode), preference);
        }
    }

    #[test]
    fn prompt_bars_follow_automatic_source_and_honor_locked_source() {
        let mut app = App::new();
        app.add_message::<dtx_input::SystemVerbHit>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(LastIntentionalInputSource(InputSource::Mouse))
            .insert_resource(PromptSourcePreference::Always(InputSource::Gamepad));
        super::super::plugin(&mut app);
        assert_eq!(
            *app.world().resource::<PromptSourcePreference>(),
            PromptSourcePreference::Always(InputSource::Gamepad),
        );
        app.world_mut()
            .insert_resource(PromptSourcePreference::Automatic);
        let bar = app
            .world_mut()
            .spawn(PromptBar {
                spec: PromptSpec::default(),
                device: PromptDevice::Keyboard,
            })
            .id();

        app.update();

        assert_eq!(
            app.world().entity(bar).get::<PromptBar>().unwrap().device,
            PromptDevice::Mouse,
        );

        app.world_mut()
            .insert_resource(PromptSourcePreference::Always(InputSource::MidiKit));
        app.update();

        assert_eq!(
            app.world().entity(bar).get::<PromptBar>().unwrap().device,
            PromptDevice::MidiKit,
        );
    }
}
