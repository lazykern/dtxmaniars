use dtx_config::settings::SettingId;

use crate::model::SettingsRow;

use super::{config_rows, PageContext};

pub const VISUAL_SETTINGS: &[SettingId] = &[
    SettingId::Vsync,
    SettingId::PerfInfo,
    SettingId::BgaImages,
    SettingId::ChartMovie,
    SettingId::BgaOpacity,
    SettingId::MovieOpacity,
    SettingId::LaneDisplay,
];

pub fn rows(context: &PageContext<'_>) -> Vec<SettingsRow> {
    config_rows(VISUAL_SETTINGS, &context.draft.config.draft)
}
