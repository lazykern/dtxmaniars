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
    let mut rows = config_rows(VISUAL_SETTINGS, &context.draft.config.draft);
    let mut editor = SettingsRow::action(crate::editor::FULL_LAYOUT_ROW_ID, "Edit full layout");
    editor.description = "Open the chart-backed full-layout preview.".into();
    if crate::editor::available_editor_chart(context.draft, context.song_db).is_none() {
        editor.availability = crate::model::RowAvailability::Disabled {
            reason: crate::editor::FULL_LAYOUT_REQUIRED_REASON.into(),
        };
    }
    rows.push(editor);
    rows
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    use dtx_input::{ActiveInputIdentity, InputReadiness, LastMidiHit};

    use super::*;
    use crate::{
        draft::SettingsDraft,
        model::RowAvailability,
        session::{RegistryAccess, SettingsAccess},
    };

    fn draft() -> SettingsDraft {
        SettingsDraft::from_entries(
            dtx_config::Config::default(),
            dtx_input::profiles::keyboard_registry(),
            dtx_input::profiles::midi_registry(),
        )
    }

    #[test]
    fn full_layout_action_uses_stable_id_and_exact_unavailable_reason() {
        let draft = draft();
        let access = SettingsAccess {
            keyboard: RegistryAccess::Writable,
            midi: RegistryAccess::Writable,
        };
        let readiness = InputReadiness::default();
        let identity = ActiveInputIdentity::default();
        let last = LastMidiHit::default();
        let rows = rows(&PageContext {
            draft: &draft,
            access: &access,
            readiness: &readiness,
            identity: &identity,
            midi_connected: false,
            last_midi_hit: &last,
            song_db: None,
            ports: &[],
            guided: None,
        });
        let action = rows
            .iter()
            .find(|row| row.id == crate::editor::FULL_LAYOUT_ROW_ID)
            .expect("full layout action");
        assert_eq!(
            action.availability,
            RowAvailability::Disabled {
                reason: crate::editor::FULL_LAYOUT_REQUIRED_REASON.into()
            }
        );
    }

    #[test]
    fn full_layout_availability_uses_entry_selection_and_existing_file() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("settings-editor-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&root).expect("create temp root");
        let chart = root.join("chart.dtx");
        fs::write(&chart, "#TITLE:Chart\n").expect("create chart");
        let mut draft = draft();
        draft.config.entry.gameplay.last_played = Some(chart.clone());
        let db = dtx_library::SongDb::default();
        let access = SettingsAccess {
            keyboard: RegistryAccess::Writable,
            midi: RegistryAccess::Writable,
        };
        let readiness = InputReadiness::default();
        let identity = ActiveInputIdentity::default();
        let last = LastMidiHit::default();
        let rows = rows(&PageContext {
            draft: &draft,
            access: &access,
            readiness: &readiness,
            identity: &identity,
            midi_connected: false,
            last_midi_hit: &last,
            song_db: Some(&db),
            ports: &[],
            guided: None,
        });
        let action = rows
            .iter()
            .find(|row| row.id == crate::editor::FULL_LAYOUT_ROW_ID)
            .expect("full layout action");
        assert_eq!(action.availability, RowAvailability::Enabled);
        fs::remove_dir_all(root).expect("remove temp root");
    }
}
