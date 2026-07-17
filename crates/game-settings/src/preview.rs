use bevy::{
    asset::Assets,
    prelude::*,
    window::{PresentMode, PrimaryWindow},
};
use bevy_kira_audio::AudioInstance;
use game_shell::PromptSourcePreference;

use crate::{model::PreviewEffect, rows::PreviewChanged};

/// Last gain accepted by the Volume preview arm. This private probe keeps the
/// branch observable without exposing or mocking the audio backend.
#[derive(Resource, Debug, Default)]
pub(super) struct PreviewVolumeState {
    last_gain: Option<f32>,
}

pub(crate) fn bgm_gain(config: &dtx_config::Config) -> f32 {
    config.audio.master_volume * config.audio.bgm_volume
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_preview_messages(
    mut previews: MessageReader<PreviewChanged>,
    mut policy: Option<ResMut<dtx_ui::AccessibilityPolicy>>,
    mut prompt: Option<ResMut<PromptSourcePreference>>,
    bgm: Option<Res<dtx_audio::BgmHandle>>,
    mut instances: Option<ResMut<Assets<AudioInstance>>>,
    mut volume_state: Option<ResMut<PreviewVolumeState>>,
    mut bga: Option<ResMut<dtx_bga::BgaSettings>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    for preview in previews.read() {
        match preview.effect {
            PreviewEffect::None => {}
            PreviewEffect::Accessibility => {
                if let Some(policy) = policy.as_deref_mut() {
                    *policy = dtx_ui::AccessibilityPolicy::from(&preview.config.accessibility);
                }
                if let Some(bga) = bga.as_deref_mut() {
                    bga.motion_enabled = preview.config.accessibility.background_motion;
                    bga.movie_enabled = preview.config.system.movie_enabled
                        && preview.config.accessibility.background_motion;
                }
            }
            PreviewEffect::PromptSource => {
                if let Some(prompt) = prompt.as_deref_mut() {
                    *prompt =
                        PromptSourcePreference::from(preview.config.accessibility.prompt_source);
                }
            }
            PreviewEffect::Volume => {
                let gain = bgm_gain(&preview.config);
                if let Some(volume_state) = volume_state.as_deref_mut() {
                    volume_state.last_gain = Some(gain);
                }
                if let (Some(bgm), Some(instances)) = (bgm.as_deref(), instances.as_deref_mut()) {
                    dtx_audio::set_bgm_volume(bgm, instances, gain);
                }
            }
            PreviewEffect::VisualOpacity => {
                if let Some(bga) = bga.as_deref_mut() {
                    bga.image_alpha = preview.config.system.bg_alpha as f32 / 255.0;
                    bga.movie_alpha = preview.config.system.movie_alpha as f32 / 255.0;
                }
            }
            PreviewEffect::Presentation => {
                if let Ok(mut window) = windows.single_mut() {
                    window.present_mode = if preview.config.system.vsync {
                        PresentMode::AutoVsync
                    } else {
                        PresentMode::AutoNoVsync
                    };
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::{
        asset::Assets,
        prelude::*,
        window::{PresentMode, PrimaryWindow},
    };
    use bevy_kira_audio::AudioInstance;
    use dtx_config::{PromptSourceMode, TextScale};
    use game_shell::{InputSource, PromptSourcePreference};

    use crate::{
        draft::SettingsDraft,
        model::PreviewEffect,
        rows::{restore_entry_previews, PreviewChanged},
    };

    use super::*;

    #[test]
    fn carried_preview_config_applies_and_entry_restore_reverts_every_domain() {
        let mut entry = dtx_config::Config::default();
        entry.audio.master_volume = 0.8;
        entry.audio.bgm_volume = 0.5;
        entry.system.bg_alpha = 153;
        entry.system.movie_alpha = 102;
        entry.system.vsync = false;
        entry.system.movie_enabled = true;
        entry.accessibility.text_scale = TextScale::Large;
        entry.accessibility.reduce_motion = true;
        entry.accessibility.reduce_flashes = true;
        entry.accessibility.background_motion = false;
        entry.accessibility.prompt_source = PromptSourceMode::Keyboard;

        let mut draft = SettingsDraft::from_entries(
            entry.clone(),
            dtx_input::profiles::keyboard_registry(),
            dtx_input::profiles::midi_registry(),
        );
        draft.config.draft.audio.master_volume = 0.25;
        draft.config.draft.audio.bgm_volume = 0.4;

        let mut app = App::new();
        app.add_message::<PreviewChanged>()
            .insert_resource(dtx_audio::BgmHandle::default())
            .insert_resource(Assets::<AudioInstance>::default())
            .insert_resource(PreviewVolumeState::default())
            .insert_resource(dtx_bga::BgaSettings::default())
            .insert_resource(dtx_ui::AccessibilityPolicy::default())
            .insert_resource(PromptSourcePreference::Automatic)
            .add_systems(Update, apply_preview_messages);
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();

        app.world_mut().write_message(PreviewChanged {
            effect: PreviewEffect::Volume,
            config: draft.config.draft.clone(),
        });
        app.update();
        assert_eq!(
            app.world().resource::<PreviewVolumeState>().last_gain,
            Some(0.1)
        );

        app.world_mut()
            .write_message_batch(restore_entry_previews(&draft));
        app.update();

        assert_eq!(
            app.world().resource::<PreviewVolumeState>().last_gain,
            Some(0.4)
        );
        assert_eq!(
            *app.world().resource::<dtx_ui::AccessibilityPolicy>(),
            dtx_ui::AccessibilityPolicy::from(&entry.accessibility)
        );
        assert_eq!(
            *app.world().resource::<PromptSourcePreference>(),
            PromptSourcePreference::Always(InputSource::Keyboard)
        );
        let bga = app.world().resource::<dtx_bga::BgaSettings>();
        assert!(!bga.motion_enabled);
        assert!(!bga.movie_enabled);
        assert_eq!(bga.image_alpha, 153.0 / 255.0);
        assert_eq!(bga.movie_alpha, 102.0 / 255.0);
        assert_eq!(
            app.world()
                .get::<Window>(window)
                .map(|window| window.present_mode),
            Some(PresentMode::AutoNoVsync)
        );
    }
}
