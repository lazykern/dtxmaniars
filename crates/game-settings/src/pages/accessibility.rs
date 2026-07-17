use dtx_config::settings::SettingId;

use crate::model::SettingsRow;

use super::{config_rows, PageContext};

pub const ACCESSIBILITY_SETTINGS: &[SettingId] = &[
    SettingId::TextScale,
    SettingId::ReduceMotion,
    SettingId::ReduceFlashes,
    SettingId::BackgroundMotion,
    SettingId::PromptSource,
];

pub fn rows(context: &PageContext<'_>) -> Vec<SettingsRow> {
    config_rows(ACCESSIBILITY_SETTINGS, &context.draft.config.draft)
}
