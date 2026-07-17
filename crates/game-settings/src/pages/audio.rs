use dtx_config::settings::SettingId;

use crate::model::SettingsRow;

use super::{config_rows, PageContext};

pub const AUDIO_SETTINGS: &[SettingId] = &[
    SettingId::BgmSound,
    SettingId::DrumHitSound,
    SettingId::MasterVolume,
    SettingId::BgmVolume,
    SettingId::DrumVolume,
];

pub fn rows(context: &PageContext<'_>) -> Vec<SettingsRow> {
    config_rows(AUDIO_SETTINGS, &context.draft.config.draft)
}
