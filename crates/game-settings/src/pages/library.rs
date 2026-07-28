use std::{path::PathBuf, time::Duration};

use bevy::prelude::*;
use dtx_library::{ScanError, ScanProblemKind, ScanReport, SongDb};

use crate::model::{RowId, SettingsRow};

/// Transient Library-page feedback that is not persisted in application config.
#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryPageState {
    pub last_error: Option<String>,
    pub notices: Vec<super::library_import::LibraryNotice>,
}

/// Typed activation shared by semantic navigation and pointer input.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActivateLibraryRow(pub RowId);

/// Deterministic application point after every Settings activation publisher.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct LibraryActionSet;

/// One non-fatal problem reported by the latest completed library scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryDiagnostic {
    pub location: String,
    pub kind: ScanProblemKind,
    pub detail: String,
}

fn diagnostic_kind_label(kind: &ScanProblemKind) -> &'static str {
    match kind {
        ScanProblemKind::Open => "File could not be opened",
        ScanProblemKind::Parse => "Chart syntax",
        ScanProblemKind::ParserWarning => "Chart warning",
        ScanProblemKind::MissingPreview => "Preview missing",
        ScanProblemKind::UnsupportedPreview => "Preview format unsupported",
        ScanProblemKind::RejectedFormat => "Chart format unsupported",
    }
}

fn player_diagnostic(diagnostic: &LibraryDiagnostic, root: &std::path::Path) -> String {
    let location_path = std::path::Path::new(&diagnostic.location);
    let location = location_path
        .strip_prefix(root)
        .unwrap_or(location_path)
        .display();
    format!(
        "{location}: {} — {}",
        diagnostic_kind_label(&diagnostic.kind),
        diagnostic.detail
    )
}

/// Player-facing snapshot of the latest completed library scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryStatus {
    pub root: PathBuf,
    pub summary: String,
    pub elapsed: Duration,
    pub directories: usize,
    pub discovered: usize,
    pub parsed: usize,
    pub skipped: usize,
    pub diagnostics: Vec<LibraryDiagnostic>,
}

impl LibraryStatus {
    pub fn from_report(root: PathBuf, report: &ScanReport) -> Self {
        let parsed = report.parsed();
        let skipped = report.skipped();
        let summary = if *report == ScanReport::default() {
            "Not scanned in this session".into()
        } else {
            format!(
                "{parsed} parsed, {skipped} skipped, {} directories in {}ms",
                report.directories,
                report.elapsed.as_millis()
            )
        };
        let diagnostics = report
            .problems
            .iter()
            .map(|problem| {
                let mut location = problem.path.display().to_string();
                if let Some(line) = problem.line {
                    location.push(':');
                    location.push_str(&line.to_string());
                }
                LibraryDiagnostic {
                    location,
                    kind: problem.kind.clone(),
                    detail: problem.detail.clone(),
                }
            })
            .collect();
        Self {
            root,
            summary,
            elapsed: report.elapsed,
            directories: report.directories,
            discovered: report.discovered,
            parsed,
            skipped,
            diagnostics,
        }
    }
}

/// Prefer the live database's last scan root over the environment default.
pub fn resolved_library_root(db: &SongDb) -> PathBuf {
    db.scan_root
        .clone()
        .unwrap_or_else(dtx_library::default_song_dir)
}

/// Build the Library page from the latest completed scan, if available.
pub fn rows(db: Option<&SongDb>, state: &LibraryPageState) -> Vec<SettingsRow> {
    let has_live_db = db.is_some();
    let fallback_db = SongDb::default();
    let db = db.unwrap_or(&fallback_db);
    let status = LibraryStatus::from_report(resolved_library_root(db), &db.latest_scan);

    let mut directory = SettingsRow::status(RowId("library.directory"), "Directory");
    directory.value = status.root.display().to_string();
    directory.description = "Resolved song-library root".into();

    let mut scan = SettingsRow::status(RowId("library.status"), "Status");
    scan.value = status.summary.clone();
    // The scan summary renders once as the row value; details carry only
    // diagnostics, errors, and import notices.
    let mut details = status
        .diagnostics
        .iter()
        .map(|diagnostic| player_diagnostic(diagnostic, &status.root))
        .collect::<Vec<_>>();
    if !details.is_empty() {
        details.insert(
            0,
            format!(
                "{} chart issue{} found. Fix the affected files, then rescan.",
                details.len(),
                if details.len() == 1 { "" } else { "s" }
            ),
        );
    }
    if let Some(error) = &state.last_error {
        details.push(error.clone());
    }
    details.extend(state.notices.iter().map(|notice| notice.text.clone()));
    scan.description = details.join("\n");

    let mut rescan = SettingsRow::action(RowId("library.rescan"), "Rescan library");
    rescan.description = "Scan the resolved library directory again".into();
    if !has_live_db {
        rescan.availability = crate::model::RowAvailability::Disabled {
            reason: "Song database is unavailable".into(),
        };
    }
    let mut import = SettingsRow::action(RowId("library.import"), "Import archive");
    import.description = "Import a ZIP, 7z, or RAR song archive".into();

    vec![directory, scan, rescan, import]
}

/// Map an enabled row invocation to the Library controller's typed message.
pub fn activation(row: &SettingsRow) -> Option<ActivateLibraryRow> {
    matches!(
        row.source,
        crate::model::SettingsRowSource::Action("library.rescan" | "library.import")
    )
    .then_some(ActivateLibraryRow(row.id))
}

pub(crate) fn rescan_replacement(root: &std::path::Path) -> Result<SongDb, ScanError> {
    let mut replacement = SongDb::default();
    replacement.rescan(root)?;
    Ok(replacement)
}

fn complete_rescan(
    live: &mut SongDb,
    state: &mut LibraryPageState,
    root: &std::path::Path,
    result: Result<SongDb, ScanError>,
) {
    match result {
        Ok(replacement) => {
            *live = replacement;
            state.last_error = None;
        }
        Err(error) => {
            state.last_error = Some(format!("Rescan failed for {}: {error}", root.display()));
        }
    }
}

fn handle_library_actions(
    mut actions: MessageReader<ActivateLibraryRow>,
    mut db: Option<ResMut<SongDb>>,
    mut page: ResMut<LibraryPageState>,
) {
    for action in actions.read() {
        if action.0 != RowId("library.rescan") {
            continue;
        }
        let Some(db) = db.as_deref_mut() else {
            page.last_error = Some("Rescan failed: song database unavailable".into());
            continue;
        };
        let root = resolved_library_root(db);
        let result = rescan_replacement(&root);
        complete_rescan(db, &mut page, &root, result);
    }
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<LibraryPageState>()
        .add_message::<ActivateLibraryRow>()
        .add_systems(
            Update,
            handle_library_actions
                .in_set(LibraryActionSet)
                .after(crate::navigation::consume_settings_navigation)
                .run_if(in_state(game_shell::AppState::Settings)),
        );
}

#[cfg(test)]
mod tests {
    use std::{
        fs, io,
        path::PathBuf,
        time::{Duration, SystemTime, UNIX_EPOCH},
    };

    use dtx_library::{
        ScanError, ScanProblem, ScanProblemKind, ScanReport, SongDb, SongInfo, SortMode,
    };

    use crate::{
        model::SettingsPage,
        state::{SettingsFocus, SettingsState},
    };

    use super::*;

    #[test]
    fn resolved_root_prefers_song_db_root() {
        let db = SongDb {
            scan_root: Some(PathBuf::from("/music/dtx")),
            ..Default::default()
        };

        assert_eq!(resolved_library_root(&db), PathBuf::from("/music/dtx"));
    }

    #[test]
    fn diagnostics_keep_path_line_kind_and_timing() {
        let report = ScanReport {
            elapsed: Duration::from_millis(125),
            directories: 4,
            discovered: 3,
            loaded: 2,
            problems: vec![ScanProblem {
                path: "/music/bad.dtx".into(),
                line: Some(17),
                kind: ScanProblemKind::Parse,
                detail: "invalid measure".into(),
            }],
        };

        let status = LibraryStatus::from_report(PathBuf::from("/music"), &report);

        assert_eq!(
            status.summary,
            "2 parsed, 1 skipped, 4 directories in 125ms"
        );
        assert_eq!(status.discovered, 3);
        assert_eq!(status.parsed, 2);
        assert_eq!(status.skipped, 1);
        assert_eq!(status.elapsed, Duration::from_millis(125));
        assert_eq!(status.diagnostics[0].location, "/music/bad.dtx:17");
        assert_eq!(status.diagnostics[0].kind, ScanProblemKind::Parse);
        assert_eq!(status.diagnostics[0].detail, "invalid measure");
    }

    #[test]
    fn zero_report_is_truthful_about_session_scan() {
        let status = LibraryStatus::from_report(PathBuf::from("/music"), &ScanReport::default());

        assert_eq!(status.summary, "Not scanned in this session");
        assert!(status.diagnostics.is_empty());
    }

    #[test]
    fn rows_have_stable_ids_and_render_every_diagnostic_field() {
        let db = SongDb {
            scan_root: Some(PathBuf::from("/music")),
            latest_scan: ScanReport {
                elapsed: Duration::from_millis(9),
                directories: 2,
                discovered: 2,
                loaded: 1,
                problems: vec![
                    ScanProblem {
                        path: "/music/no-line.dtx".into(),
                        line: None,
                        kind: ScanProblemKind::Open,
                        detail: "permission denied".into(),
                    },
                    ScanProblem {
                        path: "/music/line.dtx".into(),
                        line: Some(4),
                        kind: ScanProblemKind::ParserWarning,
                        detail: "unknown tag".into(),
                    },
                ],
            },
            ..Default::default()
        };

        let rows = rows(Some(&db), &LibraryPageState::default());

        assert_eq!(
            rows.iter().map(|row| row.id.0).collect::<Vec<_>>(),
            [
                "library.directory",
                "library.status",
                "library.rescan",
                "library.import",
            ]
        );
        assert_eq!(rows[0].value, "/music");
        assert_eq!(rows[1].value, "1 parsed, 1 skipped, 2 directories in 9ms");
        assert!(
            !rows[1].description.contains("parsed"),
            "summary must not repeat in the details"
        );
        assert!(rows[1]
            .description
            .contains("no-line.dtx: File could not be opened — permission denied"));
        assert!(rows[1]
            .description
            .contains("line.dtx:4: Chart warning — unknown tag"));
    }

    #[test]
    fn rows_without_song_db_use_a_truthful_fallback() {
        let rows = rows(None, &LibraryPageState::default());

        assert_eq!(rows[1].value, "Not scanned in this session");
        assert!(!rows[0].value.is_empty());
        assert_eq!(
            rows[2].availability,
            crate::model::RowAvailability::Disabled {
                reason: "Song database is unavailable".into()
            }
        );
    }

    #[test]
    fn library_notices_render_in_the_status_details() {
        let state = LibraryPageState {
            last_error: None,
            notices: vec![crate::pages::library_import::LibraryNotice {
                text: "Imported \"Pack\"".into(),
                tone: crate::pages::library_import::LibraryNoticeTone::Success,
            }],
        };

        let rows = rows(None, &state);

        assert!(rows[1].description.contains("Imported \"Pack\""));
    }

    fn song(path: &str, title: &str) -> SongInfo {
        SongInfo {
            path: path.into(),
            title: title.into(),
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
    fn failed_rescan_preserves_every_live_database_field_and_sets_context() {
        let root = PathBuf::from("/missing/library");
        let mut live = SongDb {
            songs: vec![song("/old/chart.dtx", "Old")],
            sort_mode: SortMode::ByArtist,
            scan_root: Some(PathBuf::from("/old")),
            latest_scan: ScanReport {
                elapsed: Duration::from_millis(88),
                directories: 7,
                discovered: 6,
                loaded: 5,
                problems: Vec::new(),
            },
        };
        let before = live.clone();
        let mut state = LibraryPageState::default();
        let error = ScanError::Io {
            path: root.clone(),
            source: io::Error::new(io::ErrorKind::NotFound, "gone"),
        };

        complete_rescan(&mut live, &mut state, &root, Err(error));

        assert_eq!(live.songs, before.songs);
        assert_eq!(live.sort_mode, before.sort_mode);
        assert_eq!(live.scan_root, before.scan_root);
        assert_eq!(live.latest_scan, before.latest_scan);
        assert_eq!(
            state.last_error.as_deref(),
            Some("Rescan failed for /missing/library: I/O error reading directory /missing/library: gone")
        );
    }

    #[test]
    fn successful_rescan_replaces_database_and_clears_prior_error() {
        let root = PathBuf::from("/new");
        let mut live = SongDb {
            songs: vec![song("/old/chart.dtx", "Old")],
            ..Default::default()
        };
        let replacement = SongDb {
            songs: vec![song("/new/chart.dtx", "New")],
            sort_mode: SortMode::Default,
            scan_root: Some(root.clone()),
            latest_scan: ScanReport {
                directories: 1,
                discovered: 1,
                loaded: 1,
                ..Default::default()
            },
        };
        let mut state = LibraryPageState {
            last_error: Some("old error".into()),
            notices: Vec::new(),
        };

        complete_rescan(&mut live, &mut state, &root, Ok(replacement));

        assert_eq!(live.songs, vec![song("/new/chart.dtx", "New")]);
        assert_eq!(live.scan_root, Some(root));
        assert_eq!(state.last_error, None);
    }

    #[test]
    fn library_actions_map_to_the_typed_library_activation() {
        let rescan = SettingsRow::action(RowId("library.rescan"), "Rescan");
        let import = SettingsRow::action(RowId("library.import"), "Import");

        assert_eq!(
            activation(&rescan),
            Some(ActivateLibraryRow(RowId("library.rescan")))
        );
        assert_eq!(
            activation(&import),
            Some(ActivateLibraryRow(RowId("library.import")))
        );
    }

    fn controller_app(db: SongDb) -> App {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .insert_resource(SettingsState {
                page: SettingsPage::Library,
                focus: SettingsFocus::Rows { index: 2 },
            })
            .insert_resource(db)
            .add_plugins(plugin);
        app
    }

    fn temp_root(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "dtxmaniars-library-{label}-{}-{nonce}",
            std::process::id()
        ))
    }

    #[test]
    fn controller_failure_keeps_database_page_focus_and_app_state() {
        let root = temp_root("missing");
        let db = SongDb {
            songs: vec![song("/old/chart.dtx", "Old")],
            sort_mode: SortMode::ByTitle,
            scan_root: Some(root.clone()),
            latest_scan: ScanReport {
                elapsed: Duration::from_millis(45),
                directories: 3,
                discovered: 2,
                loaded: 1,
                problems: Vec::new(),
            },
        };
        let before = db.clone();
        let mut app = controller_app(db);
        app.update();

        app.world_mut()
            .write_message(ActivateLibraryRow(RowId("library.rescan")));
        app.update();

        let live = app.world().resource::<SongDb>();
        assert_eq!(live.songs, before.songs);
        assert_eq!(live.sort_mode, before.sort_mode);
        assert_eq!(live.scan_root, before.scan_root);
        assert_eq!(live.latest_scan, before.latest_scan);
        assert!(app
            .world()
            .resource::<LibraryPageState>()
            .last_error
            .as_deref()
            .is_some_and(
                |error| error.starts_with(&format!("Rescan failed for {}:", root.display()))
            ));
        assert_eq!(
            app.world().resource::<SettingsState>(),
            &SettingsState {
                page: SettingsPage::Library,
                focus: SettingsFocus::Rows { index: 2 },
            }
        );
        assert_eq!(
            app.world().resource::<State<game_shell::AppState>>().get(),
            &game_shell::AppState::Settings
        );
    }

    #[test]
    fn controller_success_replaces_database_without_leaving_library() {
        let root = temp_root("success");
        fs::create_dir_all(&root).expect("create scan root");
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../dtx-core/tests/fixtures/minimal.dtx");
        fs::copy(fixture, root.join("chart.dtx")).expect("copy chart fixture");
        let db = SongDb {
            songs: vec![song("/old/chart.dtx", "Old")],
            scan_root: Some(root.clone()),
            ..Default::default()
        };
        let mut app = controller_app(db);
        app.update();

        app.world_mut()
            .write_message(ActivateLibraryRow(RowId("library.rescan")));
        app.update();

        let live = app.world().resource::<SongDb>();
        assert_eq!(live.scan_root.as_ref(), Some(&root));
        assert_eq!(live.latest_scan.loaded, 1);
        assert_eq!(live.songs.len(), 1);
        assert_ne!(live.songs[0].title, "Old");
        assert_eq!(
            app.world().resource::<SettingsState>().page,
            SettingsPage::Library
        );
        assert_eq!(
            app.world().resource::<SettingsState>().focus,
            SettingsFocus::Rows { index: 2 }
        );
        assert_eq!(
            app.world().resource::<State<game_shell::AppState>>().get(),
            &game_shell::AppState::Settings
        );
        assert_eq!(app.world().resource::<LibraryPageState>().last_error, None);

        fs::remove_dir_all(root).expect("remove scan root");
    }

    #[test]
    fn full_plugin_rescan_is_applied_and_rendered_in_activation_update() {
        let root = temp_root("ordered-success");
        fs::create_dir_all(&root).expect("create scan root");
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../dtx-core/tests/fixtures/minimal.dtx");
        fs::copy(fixture, root.join("chart.dtx")).expect("copy chart fixture");
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Settings)
            .init_resource::<game_shell::NavContextStack>()
            .add_message::<game_shell::NavAction>()
            .add_message::<game_shell::TransitionRequest>()
            .insert_resource(SongDb {
                songs: vec![song("/old/chart.dtx", "Old")],
                scan_root: Some(root.clone()),
                ..Default::default()
            })
            .add_plugins(crate::GameSettingsPlugin);
        app.update();
        *app.world_mut().resource_mut::<SettingsState>() = SettingsState {
            page: SettingsPage::Library,
            focus: SettingsFocus::Rows { index: 2 },
        };
        app.update();
        app.world_mut().write_message(game_shell::NavAction {
            verb: game_shell::SystemVerb::Confirm,
            source: game_shell::InputSource::Keyboard,
            coarse: false,
            repeated: false,
        });

        app.update();

        assert_eq!(app.world().resource::<SongDb>().latest_scan.loaded, 1);
        let status_entity = app
            .world_mut()
            .query::<(Entity, &crate::ui::SettingsRowEntity)>()
            .iter(app.world())
            .find_map(|(entity, row)| (row.0 == RowId("library.status")).then_some(entity))
            .expect("rendered Library status row");
        let rendered = app
            .world()
            .get::<Children>(status_entity)
            .into_iter()
            .flatten()
            .filter_map(|child| app.world().get::<Text>(*child))
            .any(|text| text.0.starts_with("1 parsed, 0 skipped, 1 directories in "));
        assert!(rendered, "rescan summary rendered in activation update");

        fs::remove_dir_all(root).expect("remove scan root");
    }
}
