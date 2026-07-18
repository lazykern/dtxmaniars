use std::path::{Path, PathBuf};

use bevy::prelude::*;
use dtx_library::SongInfo;
use dtx_ui::{Notification, NotificationQueue};
use game_shell::{
    request_transition, AppState, CustomizeTab, EditorReturnTo, EditorSession, PendingCustomizeTab,
    SelectedSong, TransitionRequest,
};

use crate::{
    draft::SettingsDraft,
    exit::{SettingsExitApproved, SettingsExitTarget},
};

pub const FULL_LAYOUT_REQUIRED_REASON: &str = "A chart is required for full-layout preview.";
pub const FULL_LAYOUT_ROW_ID: crate::model::RowId = crate::model::RowId("edit-full-layout");

pub fn select_editor_chart(
    last: Option<&Path>,
    songs: &[SongInfo],
    valid: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    last.filter(|path| valid(path))
        .map(Path::to_path_buf)
        .or_else(|| songs.first().map(|song| song.path.clone()))
}

/// Last launch failure shown while Settings remains active.
#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub struct FullLayoutEditorStatus(pub Option<String>);

pub fn available_editor_chart(
    draft: &SettingsDraft,
    songs: Option<&dtx_library::SongDb>,
) -> Option<PathBuf> {
    let songs = songs.map_or(&[][..], |db| db.songs.as_slice());
    select_editor_chart(
        draft.config.entry.gameplay.last_played.as_deref(),
        songs,
        Path::exists,
    )
    .filter(|path| path.exists())
}

/// Arm the chart-backed full layout editor and request its existing loading
/// path. Visuals is the sole caller; the editor always opens on Widgets and
/// returns to Settings when it closes.
pub fn request_full_layout_editor(
    chart: PathBuf,
    selected: &mut SelectedSong,
    pending: &mut PendingCustomizeTab,
    session: &mut EditorSession,
    return_to: &mut EditorReturnTo,
    transitions: &mut MessageWriter<TransitionRequest>,
) {
    selected.0 = Some(chart);
    pending.0 = Some(CustomizeTab::Widgets);
    session.0 = true;
    *return_to = EditorReturnTo::Settings;
    request_transition(transitions, AppState::SongLoading);
}

#[allow(clippy::too_many_arguments)]
fn launch_approved_editor(
    mut approved: MessageReader<SettingsExitApproved>,
    draft: Option<Res<SettingsDraft>>,
    songs: Option<Res<dtx_library::SongDb>>,
    mut pending: Option<ResMut<PendingCustomizeTab>>,
    mut session: Option<ResMut<EditorSession>>,
    mut return_to: Option<ResMut<EditorReturnTo>>,
    mut selected: Option<ResMut<SelectedSong>>,
    mut status: ResMut<FullLayoutEditorStatus>,
    mut notifications: Option<ResMut<NotificationQueue>>,
    mut transitions: MessageWriter<TransitionRequest>,
) {
    for approval in approved.read() {
        if approval.0 != SettingsExitTarget::FullLayoutEditor {
            continue;
        }
        let chart = draft
            .as_deref()
            .and_then(|draft| available_editor_chart(draft, songs.as_deref()));
        let Some(chart) = chart else {
            status.0 = Some(FULL_LAYOUT_REQUIRED_REASON.into());
            if let Some(notifications) = notifications.as_deref_mut() {
                notifications.push(Notification::warning(FULL_LAYOUT_REQUIRED_REASON));
            }
            continue;
        };

        let (Some(pending), Some(session), Some(return_to), Some(selected)) = (
            pending.as_deref_mut(),
            session.as_deref_mut(),
            return_to.as_deref_mut(),
            selected.as_deref_mut(),
        ) else {
            continue;
        };

        status.0 = None;
        request_full_layout_editor(
            chart,
            selected,
            pending,
            session,
            return_to,
            &mut transitions,
        );
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<FullLayoutEditorStatus>().add_systems(
        Update,
        launch_approved_editor
            .after(crate::exit::SettingsExitArbitrationSet)
            .run_if(in_state(AppState::Settings)),
    );
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    use bevy::prelude::*;
    use dtx_config::Config;
    use dtx_input::profiles::{keyboard_registry, midi_registry};
    use game_shell::{
        AppState, CustomizeTab, EditorReturnTo, EditorSession, PendingCustomizeTab, SelectedSong,
        TransitionRequest,
    };

    use crate::{
        draft::SettingsDraft,
        exit::{
            DirtyExitChoice, DirtyExitModal, PendingSettingsExit, SettingsExitApproved,
            SettingsExitRequest, SettingsExitTarget,
        },
        persistence::{ApplySettings, SettingsSaveStatus},
        rows::{PreviewChanged, SettingsEditSnapshot},
    };

    use super::*;

    fn song(path: &str) -> SongInfo {
        SongInfo {
            path: path.into(),
            title: "Chart".into(),
            artist: String::new(),
            bpm: None,
            dlevel: None,
            bgm_path: None,
            preview_path: None,
            preview_is_loopable: false,
            preimage_path: None,
        }
    }

    #[test]
    fn last_valid_then_first_chart_then_none() {
        let songs = vec![song("/songs/first.dtx")];
        let last = PathBuf::from("/songs/last.dtx");
        assert_eq!(
            select_editor_chart(Some(&last), &songs, |path| path == last),
            Some(last)
        );
        assert_eq!(
            select_editor_chart(Some(Path::new("/missing")), &songs, |_| false),
            Some("/songs/first.dtx".into())
        );
        assert_eq!(select_editor_chart(None, &[], |_| false), None);
    }

    fn editor_app(chart: &Path) -> App {
        let mut config = Config::default();
        config.gameplay.last_played = Some(chart.to_path_buf());
        let mut app = App::new();
        app.insert_resource(SettingsDraft::from_entries(
            config,
            keyboard_registry(),
            midi_registry(),
        ))
        .insert_resource(dtx_library::SongDb::default())
        .init_resource::<PendingCustomizeTab>()
        .init_resource::<EditorSession>()
        .init_resource::<EditorReturnTo>()
        .init_resource::<SelectedSong>()
        .add_message::<SettingsExitApproved>()
        .add_message::<TransitionRequest>()
        .init_resource::<FullLayoutEditorStatus>()
        .add_systems(Update, launch_approved_editor);
        app
    }

    fn arbitration_app(chart: &Path, dirty: bool) -> App {
        let mut config = Config::default();
        config.gameplay.last_played = Some(chart.to_path_buf());
        let mut draft = SettingsDraft::from_entries(config, keyboard_registry(), midi_registry());
        if dirty {
            draft.config.draft.audio.master_volume = 0.25;
        }
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(AppState::Settings)
            .insert_resource(draft)
            .insert_resource(dtx_library::SongDb::default())
            .init_resource::<game_shell::NavContextStack>()
            .init_resource::<SettingsEditSnapshot>()
            .init_resource::<SettingsSaveStatus>()
            .init_resource::<PendingCustomizeTab>()
            .init_resource::<EditorSession>()
            .init_resource::<EditorReturnTo>()
            .init_resource::<SelectedSong>()
            .add_message::<ApplySettings>()
            .add_message::<PreviewChanged>()
            .add_message::<game_shell::NavAction>()
            .add_message::<TransitionRequest>();
        crate::exit::plugin(&mut app);
        plugin(&mut app);
        app
    }

    #[test]
    fn approved_launch_uses_first_existing_fallback_and_sets_editor_handoff() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "settings-editor-launch-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("create temp root");
        let chart = root.join("chart.dtx");
        fs::write(&chart, "#TITLE:Chart\n").expect("create chart");
        let mut app = editor_app(Path::new("/missing/last-played.dtx"));
        app.world_mut().resource_mut::<dtx_library::SongDb>().songs = vec![song(
            chart.to_str().expect("temporary chart path is valid UTF-8"),
        )];
        app.world_mut()
            .write_message(SettingsExitApproved(SettingsExitTarget::FullLayoutEditor));
        app.update();

        assert_eq!(
            app.world().resource::<PendingCustomizeTab>().0,
            Some(CustomizeTab::Widgets)
        );
        assert!(app.world().resource::<EditorSession>().0);
        assert_eq!(
            *app.world().resource::<EditorReturnTo>(),
            EditorReturnTo::Settings
        );
        assert_eq!(
            app.world().resource::<SelectedSong>().0.as_deref(),
            Some(chart.as_path())
        );
        assert_eq!(
            app.world()
                .resource::<Messages<TransitionRequest>>()
                .iter_current_update_messages()
                .map(|request| request.0)
                .collect::<Vec<_>>(),
            vec![AppState::SongLoading]
        );
        fs::remove_dir_all(root).expect("remove temp root");
    }

    #[test]
    fn visuals_adapter_opens_widgets_and_returns_to_settings() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "settings-visuals-adapter-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("create temp root");
        let chart = root.join("chart.dtx");
        fs::write(&chart, "#TITLE:Chart\n").expect("create chart");
        let mut app = editor_app(&chart);
        app.world_mut()
            .write_message(SettingsExitApproved(SettingsExitTarget::FullLayoutEditor));

        app.update();

        assert_eq!(
            app.world().resource::<PendingCustomizeTab>().0,
            Some(CustomizeTab::Widgets)
        );
        assert_eq!(
            *app.world().resource::<EditorReturnTo>(),
            EditorReturnTo::Settings
        );
        fs::remove_dir_all(root).expect("remove temp root");
    }

    #[test]
    fn chart_vanished_before_approval_stays_in_settings_and_surfaces_reason() {
        let missing = PathBuf::from("/missing/settings-editor-chart.dtx");
        let mut app = editor_app(&missing);
        app.world_mut().resource_mut::<dtx_library::SongDb>().songs = vec![song(
            missing
                .to_str()
                .expect("missing test chart path is valid UTF-8"),
        )];
        app.init_resource::<dtx_ui::NotificationQueue>();
        app.world_mut()
            .write_message(SettingsExitApproved(SettingsExitTarget::FullLayoutEditor));
        app.update();

        assert!(!app.world().resource::<EditorSession>().0);
        assert_eq!(app.world().resource::<SelectedSong>().0, None);
        assert_eq!(
            app.world()
                .resource::<Messages<TransitionRequest>>()
                .iter_current_update_messages()
                .count(),
            0
        );
        assert_eq!(app.world().resource::<dtx_ui::NotificationQueue>().len(), 1);
        assert_eq!(
            app.world()
                .resource::<FullLayoutEditorStatus>()
                .0
                .as_deref(),
            Some(FULL_LAYOUT_REQUIRED_REASON)
        );
    }

    #[test]
    fn clean_exit_launches_but_dirty_exit_waits_for_approval() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "settings-editor-exit-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("create temp root");
        let chart = root.join("chart.dtx");
        fs::write(&chart, "#TITLE:Chart\n").expect("create chart");

        let mut clean = arbitration_app(&chart, false);
        clean
            .world_mut()
            .write_message(SettingsExitRequest(SettingsExitTarget::FullLayoutEditor));
        clean.update();
        assert_eq!(
            clean
                .world()
                .resource::<Messages<TransitionRequest>>()
                .iter_current_update_messages()
                .map(|request| request.0)
                .collect::<Vec<_>>(),
            vec![AppState::SongLoading]
        );

        let mut dirty = arbitration_app(&chart, true);
        dirty
            .world_mut()
            .write_message(SettingsExitRequest(SettingsExitTarget::FullLayoutEditor));
        dirty.update();
        assert_eq!(
            dirty.world().resource::<PendingSettingsExit>().0,
            Some(SettingsExitTarget::FullLayoutEditor)
        );
        assert!(dirty.world().resource::<DirtyExitModal>().open);
        assert_eq!(
            dirty
                .world()
                .resource::<Messages<TransitionRequest>>()
                .iter_current_update_messages()
                .count(),
            0
        );

        dirty
            .world_mut()
            .write_message(DirtyExitChoice::DiscardChanges);
        dirty.update();
        assert_eq!(
            dirty
                .world()
                .resource::<Messages<TransitionRequest>>()
                .iter_current_update_messages()
                .map(|request| request.0)
                .collect::<Vec<_>>(),
            vec![AppState::SongLoading]
        );
        fs::remove_dir_all(root).expect("remove temp root");
    }
}
