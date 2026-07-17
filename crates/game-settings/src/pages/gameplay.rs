use dtx_config::settings::SettingId;

use crate::model::SettingsRow;

use super::{config_rows, PageContext};

pub const GAMEPLAY_SETTINGS: &[SettingId] = &[
    SettingId::ScrollSpeed,
    SettingId::InputOffset,
    SettingId::BgmOffset,
    SettingId::PlaySpeed,
    SettingId::FailMode,
    SettingId::DamageSeverity,
    SettingId::Metronome,
    SettingId::CyRdGroup,
    SettingId::HhGroup,
    SettingId::FtGroup,
    SettingId::BdGroup,
    SettingId::CymbalFree,
    SettingId::MutingLp,
    SettingId::HhPriority,
    SettingId::FtPriority,
    SettingId::CyPriority,
    SettingId::LpPriority,
    SettingId::PolyphonicSounds,
];

pub fn rows(context: &PageContext<'_>) -> Vec<SettingsRow> {
    config_rows(GAMEPLAY_SETTINGS, &context.draft.config.draft)
}
