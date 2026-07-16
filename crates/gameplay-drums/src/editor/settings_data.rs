//! Narrow legacy Customize adapter over the pure settings descriptor table.

use dtx_config::settings::{SettingDescriptor, SETTING_DESCRIPTORS};
use game_shell::CustomizeTab;

/// Rows for a settings tab. Non-settings tabs (Controls/Lanes/Widgets) have no
/// persisted config descriptor rows.
pub fn settings_items(tab: CustomizeTab) -> &'static [SettingDescriptor] {
    match tab {
        CustomizeTab::System => &SETTING_DESCRIPTORS[..7],
        CustomizeTab::Accessibility => &SETTING_DESCRIPTORS[7..12],
        CustomizeTab::Gameplay => &SETTING_DESCRIPTORS[12..19],
        CustomizeTab::Audio => &SETTING_DESCRIPTORS[19..24],
        CustomizeTab::Drums => &SETTING_DESCRIPTORS[24..],
        CustomizeTab::Controls | CustomizeTab::Lanes | CustomizeTab::Widgets => &[],
    }
}

/// Legacy Customize section heading. Page placement remains a Game-layer
/// presentation concern rather than pure descriptor metadata.
pub fn legacy_section(id: dtx_config::settings::SettingId) -> &'static str {
    use dtx_config::settings::SettingId;

    match id {
        SettingId::Vsync | SettingId::PerfInfo => "DISPLAY",
        SettingId::Metronome => "GAMEPLAY",
        SettingId::BgaImages
        | SettingId::ChartMovie
        | SettingId::BgaOpacity
        | SettingId::MovieOpacity => "VISUALS",
        SettingId::TextScale => "READABILITY",
        SettingId::ReduceMotion
        | SettingId::ReduceFlashes
        | SettingId::BackgroundMotion
        | SettingId::PromptSource => "EFFECTS",
        SettingId::ScrollSpeed | SettingId::InputOffset | SettingId::BgmOffset => "FEEL",
        SettingId::PlaySpeed | SettingId::BgmSound | SettingId::DrumHitSound => "",
        SettingId::FailMode | SettingId::DamageSeverity | SettingId::LaneDisplay => "RULES",
        SettingId::MasterVolume | SettingId::BgmVolume | SettingId::DrumVolume => "LEVELS",
        SettingId::CyRdGroup
        | SettingId::HhGroup
        | SettingId::FtGroup
        | SettingId::BdGroup
        | SettingId::CymbalFree
        | SettingId::MutingLp => "GROUPING",
        SettingId::HhPriority
        | SettingId::FtPriority
        | SettingId::CyPriority
        | SettingId::LpPriority => "PRIORITY",
        SettingId::PolyphonicSounds => "PLAYBACK",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessibility_rows_are_independent() {
        let items = settings_items(CustomizeTab::Accessibility);
        assert_eq!(
            items.iter().map(|item| item.label).collect::<Vec<_>>(),
            [
                "Text Scale",
                "Reduce Motion",
                "Reduce Flashes",
                "Background Motion",
                "Prompt Source"
            ]
        );
        let mut config = dtx_config::Config::default();
        (items[1].adjust)(&mut config, 1);
        assert!(config.accessibility.reduce_motion);
        assert!(!config.accessibility.reduce_flashes);
        assert!(config.accessibility.background_motion);
    }

    #[test]
    fn prompt_source_cycles_and_resets_independently() {
        let item = dtx_config::settings::descriptor(dtx_config::settings::SettingId::PromptSource);
        let defaults = dtx_config::Config::default();
        let mut config = defaults.clone();

        (item.adjust)(&mut config, 1);
        assert_eq!(
            config.accessibility.prompt_source,
            dtx_config::PromptSourceMode::Keyboard
        );
        config.accessibility.reduce_motion = true;
        (item.reset)(&mut config, &defaults);
        assert_eq!(
            config.accessibility.prompt_source,
            dtx_config::PromptSourceMode::Automatic
        );
        assert!(config.accessibility.reduce_motion);
    }

    #[test]
    fn legacy_settings_tabs_keep_exact_label_order() {
        let cases: &[(CustomizeTab, &[&str])] = &[
            (
                CustomizeTab::System,
                &[
                    "VSync",
                    "Perf Info",
                    "Metronome",
                    "BGA Images",
                    "Chart Movie",
                    "BGA Opacity",
                    "Movie Opacity",
                ],
            ),
            (
                CustomizeTab::Gameplay,
                &[
                    "Scroll Speed",
                    "Input Offset",
                    "BGM Offset",
                    "Play Speed",
                    "Fail Mode",
                    "Damage Severity",
                    "Lane Display",
                ],
            ),
            (
                CustomizeTab::Audio,
                &[
                    "BGM Sound",
                    "Drum Hit Sound",
                    "Master Volume",
                    "BGM Volume",
                    "Drum Volume",
                ],
            ),
            (
                CustomizeTab::Drums,
                &[
                    "CY/RD Group",
                    "HH Group",
                    "FT Group",
                    "BD Group",
                    "Cymbal Free",
                    "Muting LP",
                    "HH Priority",
                    "FT Priority",
                    "CY Priority",
                    "LP Priority",
                    "Polyphonic Sounds",
                ],
            ),
            (
                CustomizeTab::Accessibility,
                &[
                    "Text Scale",
                    "Reduce Motion",
                    "Reduce Flashes",
                    "Background Motion",
                    "Prompt Source",
                ],
            ),
        ];

        for (tab, labels) in cases {
            assert_eq!(
                settings_items(*tab)
                    .iter()
                    .map(|item| item.label)
                    .collect::<Vec<_>>(),
                *labels,
                "{tab:?} label order changed"
            );
        }
    }

    #[test]
    fn fail_mode_is_separate_from_three_damage_severities() {
        let fail_mode = dtx_config::settings::descriptor(dtx_config::settings::SettingId::FailMode);
        let severity =
            dtx_config::settings::descriptor(dtx_config::settings::SettingId::DamageSeverity);
        let mut config = dtx_config::Config::default();

        (fail_mode.adjust)(&mut config, 1);
        assert_eq!(config.gameplay.fail_mode(), dtx_config::FailMode::NoFail);
        for _ in 0..6 {
            (severity.adjust)(&mut config, 1);
            assert_ne!(config.gameplay.damage_level, dtx_config::DamageLevel::None);
        }
    }

    #[test]
    fn all_settings_tabs_have_rows() {
        for tab in CustomizeTab::SETTINGS {
            assert!(!settings_items(tab).is_empty(), "{tab:?} has no rows");
        }
    }

    #[test]
    fn scroll_speed_adjust_changes_value() {
        let mut config = dtx_config::Config::default();
        let scroll = dtx_config::settings::descriptor(dtx_config::settings::SettingId::ScrollSpeed);
        let before = (scroll.value)(&config);
        (scroll.adjust)(&mut config, 1);
        assert_ne!(before, (scroll.value)(&config));
    }

    #[test]
    fn vsync_toggle_round_trips() {
        let mut config = dtx_config::Config::default();
        let vsync = dtx_config::settings::descriptor(dtx_config::settings::SettingId::Vsync);
        let start = (vsync.value)(&config);
        (vsync.adjust)(&mut config, 1);
        (vsync.adjust)(&mut config, 1);
        assert_eq!(start, (vsync.value)(&config));
    }

    #[test]
    fn slider_set_and_raw_round_trip() {
        let mut config = dtx_config::Config::default();
        let scroll = dtx_config::settings::descriptor(dtx_config::settings::SettingId::ScrollSpeed);
        (scroll.set_raw)(&mut config, 4.0);
        assert_eq!((scroll.raw)(&config), 4.0);
    }

    #[test]
    fn reset_restores_default() {
        let defaults = dtx_config::Config::default();
        let mut config = defaults.clone();
        let scroll = dtx_config::settings::descriptor(dtx_config::settings::SettingId::ScrollSpeed);
        (scroll.adjust)(&mut config, 1);
        assert_ne!((scroll.value)(&config), (scroll.value)(&defaults));
        (scroll.reset)(&mut config, &defaults);
        assert_eq!((scroll.value)(&config), (scroll.value)(&defaults));
    }

    #[test]
    fn system_has_all_four_visual_rows() {
        let items = settings_items(CustomizeTab::System);
        for label in ["BGA Images", "Chart Movie", "BGA Opacity", "Movie Opacity"] {
            assert!(
                items.iter().any(|item| item.label == label),
                "missing System row {label}"
            );
        }
    }

    #[test]
    fn visual_toggles_mutate_expected_bools() {
        let mut config = dtx_config::Config::default();
        let bga = dtx_config::settings::descriptor(dtx_config::settings::SettingId::BgaImages);
        let before = config.system.bga_enabled;
        (bga.adjust)(&mut config, 1);
        assert_ne!(config.system.bga_enabled, before);

        let movie = dtx_config::settings::descriptor(dtx_config::settings::SettingId::ChartMovie);
        let before = config.system.movie_enabled;
        (movie.adjust)(&mut config, 1);
        assert_ne!(config.system.movie_enabled, before);
    }

    #[test]
    fn opacity_sliders_clamp_and_round_to_u8() {
        let mut config = dtx_config::Config::default();
        let opacity = dtx_config::settings::descriptor(dtx_config::settings::SettingId::BgaOpacity);
        (opacity.set_raw)(&mut config, 300.0);
        assert_eq!(config.system.bg_alpha, 255);
        (opacity.set_raw)(&mut config, 127.6);
        assert_eq!(config.system.bg_alpha, 128);
        assert_eq!((opacity.raw)(&config), 128.0);
    }
}
