use std::{
    path::{Path, PathBuf},
    sync::{
        mpsc::{channel, Receiver, Sender},
        Mutex,
    },
};

use bevy::{ecs::system::NonSendMarker, prelude::*, window::FileDragAndDrop};
use dtx_library::{
    import::{import_archive, ImportError, ImportOutcome},
    ScanError, SongDb,
};
use game_shell::AppState;

use crate::{
    model::{RowId, SettingsPage},
    state::SettingsState,
};

const MAX_LIBRARY_NOTICES: usize = 5;

type ImportResult = Result<(PathBuf, ImportOutcome), ImportError>;

#[derive(Message, Debug, Clone, PartialEq, Eq)]
pub struct ImportRequest {
    pub archive: PathBuf,
    pub root: PathBuf,
}

#[derive(Message, Debug, Clone, PartialEq, Eq)]
struct OpenImportPicker {
    root: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryNoticeTone {
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryNotice {
    pub text: String,
    pub tone: LibraryNoticeTone,
}

impl LibraryNotice {
    fn success(text: String) -> Self {
        Self {
            text,
            tone: LibraryNoticeTone::Success,
        }
    }

    fn warning(text: String) -> Self {
        Self {
            text,
            tone: LibraryNoticeTone::Warning,
        }
    }

    fn error(text: String) -> Self {
        Self {
            text,
            tone: LibraryNoticeTone::Error,
        }
    }
}

#[derive(Resource)]
struct ImportChannel {
    tx: Sender<ImportResult>,
    rx: Mutex<Receiver<ImportResult>>,
}

impl Default for ImportChannel {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            tx,
            rx: Mutex::new(rx),
        }
    }
}

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct LibraryImportCollectSet;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct LibraryImportPickerSet;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct LibraryImportWorkerSet;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct LibraryImportPollSet;

pub const fn accepts_import_input(app_state: AppState, page: SettingsPage) -> bool {
    matches!(app_state, AppState::Settings) && matches!(page, SettingsPage::Library)
}

/// Archive drag-drops import from every screen; only active gameplay defers
/// them (queued in [`DeferredDrops`], flushed after Performance exits).
pub const fn accepts_dropped_archives(app_state: AppState) -> bool {
    !matches!(app_state, AppState::Performance)
}

/// Archive drops received during gameplay, imported after leaving Performance.
#[derive(Resource, Default)]
struct DeferredDrops(Vec<PathBuf>);

fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn supported_archive(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("zip")
                || extension.eq_ignore_ascii_case("7z")
                || extension.eq_ignore_ascii_case("rar")
        })
}

fn resolved_root(db: Option<&SongDb>) -> PathBuf {
    db.map(crate::pages::library::resolved_library_root)
        .unwrap_or_else(dtx_library::default_song_dir)
}

fn start_import(tx: Sender<ImportResult>, request: ImportRequest) {
    std::thread::spawn(move || {
        let result =
            import_archive(&request.archive, &request.root).map(|outcome| (request.root, outcome));
        let _ = tx.send(result);
    });
}

/// Collect archive drag-drops from every screen. Unsupported files produce an
/// error notice instead of silence; drops during gameplay are queued with a
/// notice and imported once Performance exits. The reader is always drained
/// fully — no early return leaves messages to replay next frame.
fn dropped_files(
    app_state: Res<State<AppState>>,
    db: Option<Res<SongDb>>,
    mut events: MessageReader<FileDragAndDrop>,
    mut deferred: ResMut<DeferredDrops>,
    mut requests: MessageWriter<ImportRequest>,
    mut page: ResMut<super::library::LibraryPageState>,
) {
    let mut archives = Vec::new();
    let mut notices = Vec::new();
    for event in events.read() {
        let FileDragAndDrop::DroppedFile { path_buf, .. } = event else {
            continue;
        };
        if supported_archive(path_buf) {
            archives.push(path_buf.clone());
        } else {
            notices.push(LibraryNotice::error(format!(
                "Cannot import \"{}\": drop a .zip or .7z song archive",
                file_label(path_buf)
            )));
        }
    }
    if accepts_dropped_archives(*app_state.get()) {
        if !deferred.0.is_empty() {
            let mut queued = std::mem::take(&mut deferred.0);
            queued.append(&mut archives);
            archives = queued;
        }
        if !archives.is_empty() {
            let root = resolved_root(db.as_deref());
            for archive in archives {
                notices.push(LibraryNotice::success(format!(
                    "Importing \"{}\"…",
                    file_label(&archive)
                )));
                requests.write(ImportRequest {
                    archive,
                    root: root.clone(),
                });
            }
        }
    } else {
        for archive in archives {
            notices.push(LibraryNotice::warning(format!(
                "\"{}\" queued; it will import when you leave gameplay",
                file_label(&archive)
            )));
            deferred.0.push(archive);
        }
    }
    if !notices.is_empty() {
        append_notices(&mut page.notices, notices);
    }
}

fn collect_picker_intents(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    app_state: Res<State<AppState>>,
    settings: Res<SettingsState>,
    db: Option<Res<SongDb>>,
    mut actions: MessageReader<super::library::ActivateLibraryRow>,
    mut intents: MessageWriter<OpenImportPicker>,
) {
    let mut button = false;
    for action in actions.read() {
        if action.0 == RowId("library.import") {
            button = true;
        }
    }
    if !accepts_import_input(*app_state.get(), settings.page) {
        return;
    }
    if !button
        && !keys
            .as_ref()
            .is_some_and(|keys| keys.just_pressed(KeyCode::F6))
    {
        return;
    }
    intents.write(OpenImportPicker {
        root: resolved_root(db.as_deref()),
    });
}

fn open_import_picker(
    mut intents: MessageReader<OpenImportPicker>,
    mut requests: MessageWriter<ImportRequest>,
    _main_thread: NonSendMarker,
) {
    for intent in intents.read() {
        let Some(paths) = rfd::FileDialog::new()
            .add_filter("chart archives", &["zip", "7z", "rar"])
            .pick_files()
        else {
            continue;
        };
        for archive in paths.into_iter().filter(|path| supported_archive(path)) {
            requests.write(ImportRequest {
                archive,
                root: intent.root.clone(),
            });
        }
    }
}

fn start_import_workers(channel: Res<ImportChannel>, mut requests: MessageReader<ImportRequest>) {
    for request in requests.read() {
        start_import(channel.tx.clone(), request.clone());
    }
}

fn notices_for_success(outcome: &ImportOutcome) -> Vec<LibraryNotice> {
    let mut notices = outcome
        .rejected
        .iter()
        .map(|diagnostic| {
            LibraryNotice::warning(format!(
                "Chart format diagnostic: {} — {}",
                diagnostic.path.display(),
                diagnostic.detail
            ))
        })
        .chain(outcome.media_diagnostics.iter().map(|diagnostic| {
            LibraryNotice::warning(format!(
                "Media diagnostic: {} — {}",
                diagnostic.path.display(),
                diagnostic.detail
            ))
        }))
        .collect::<Vec<_>>();
    notices.push(LibraryNotice::success(format!(
        "Imported \"{}\" ({} chart{}: {} DTX, {} GDA, {} G2D)",
        outcome.dest_name,
        outcome.chart_count,
        if outcome.chart_count == 1 { "" } else { "s" },
        outcome.formats.dtx,
        outcome.formats.gda,
        outcome.formats.g2d
    )));
    notices
}

fn notice_for_error(error: &ImportError) -> LibraryNotice {
    match error {
        ImportError::UnsupportedFormat(format) => LibraryNotice::error(format!(
            "Unsupported archive format: {format}; extract it manually"
        )),
        ImportError::NoCharts => {
            LibraryNotice::error("No supported DTX, GDA, or G2D charts found in archive".into())
        }
        ImportError::UnsafePath => {
            LibraryNotice::error("Archive rejected because it contains unsafe paths".into())
        }
        ImportError::AlreadyImported(name) => {
            LibraryNotice::warning(format!("Already imported: \"{name}\""))
        }
        ImportError::Io(error) => LibraryNotice::error(format!("Import failed: {error}")),
    }
}

fn append_notices(
    notices: &mut Vec<LibraryNotice>,
    incoming: impl IntoIterator<Item = LibraryNotice>,
) {
    notices.extend(incoming);
    if notices.len() > MAX_LIBRARY_NOTICES {
        let remove = notices.len() - MAX_LIBRARY_NOTICES;
        notices.drain(..remove);
    }
}

fn complete_successful_import(
    live: &mut SongDb,
    notices: &mut Vec<LibraryNotice>,
    root: &Path,
    outcome: &ImportOutcome,
    rescan: Result<SongDb, ScanError>,
) {
    let mut incoming = notices_for_success(outcome);
    match rescan {
        Ok(replacement) => *live = replacement,
        Err(error) => incoming.push(LibraryNotice::error(format!(
            "Rescan failed for {} after importing \"{}\": {error}",
            root.display(),
            outcome.dest_name
        ))),
    }
    append_notices(notices, incoming);
}

fn poll_imports(
    channel: Res<ImportChannel>,
    mut db: Option<ResMut<SongDb>>,
    mut page: ResMut<super::library::LibraryPageState>,
) {
    let receiver = match channel.rx.lock() {
        Ok(receiver) => receiver,
        Err(poisoned) => poisoned.into_inner(),
    };
    while let Ok(result) = receiver.try_recv() {
        match result {
            Ok((root, outcome)) => {
                if let Some(db) = db.as_deref_mut() {
                    let rescan = crate::pages::library::rescan_replacement(&root);
                    if rescan.is_ok() {
                        page.last_error = None;
                    }
                    complete_successful_import(db, &mut page.notices, &root, &outcome, rescan);
                } else {
                    let mut incoming = notices_for_success(&outcome);
                    incoming.push(LibraryNotice::error(format!(
                        "Rescan failed for {} after importing \"{}\": song database unavailable",
                        root.display(),
                        outcome.dest_name
                    )));
                    append_notices(&mut page.notices, incoming);
                }
            }
            Err(error) => append_notices(&mut page.notices, [notice_for_error(&error)]),
        }
    }
}

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<ImportChannel>()
        .init_resource::<DeferredDrops>()
        .add_message::<FileDragAndDrop>()
        .add_message::<ImportRequest>()
        .add_message::<OpenImportPicker>()
        .configure_sets(
            Update,
            (
                LibraryImportCollectSet.after(crate::navigation::consume_settings_navigation),
                LibraryImportPickerSet.after(LibraryImportCollectSet),
                LibraryImportWorkerSet.after(LibraryImportPickerSet),
                LibraryImportPollSet.after(LibraryImportWorkerSet),
            ),
        )
        .add_systems(
            Update,
            (dropped_files, collect_picker_intents).in_set(LibraryImportCollectSet),
        )
        .add_systems(Update, open_import_picker.in_set(LibraryImportPickerSet))
        .add_systems(Update, start_import_workers.in_set(LibraryImportWorkerSet))
        .add_systems(Update, poll_imports.in_set(LibraryImportPollSet));
}

#[cfg(test)]
mod tests {
    use std::{
        fs, io,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::*;
    use crate::model::SettingsPage;
    use dtx_library::{
        import::{ChartFormatCounts, ImportChartDiagnostic, ImportError, ImportOutcome},
        ScanError, SongDb, SongInfo, SortMode,
    };

    #[test]
    fn import_request_captures_resolved_root() {
        let request = ImportRequest {
            archive: "pack.zip".into(),
            root: "/songs".into(),
        };
        assert_eq!(request.root, PathBuf::from("/songs"));
    }

    #[test]
    fn picker_input_is_library_only() {
        assert!(accepts_import_input(
            AppState::Settings,
            SettingsPage::Library
        ));
        assert!(!accepts_import_input(
            AppState::Settings,
            SettingsPage::Audio
        ));
        assert!(!accepts_import_input(
            AppState::SongSelect,
            SettingsPage::Library
        ));
    }

    #[test]
    fn drops_are_accepted_everywhere_except_active_gameplay() {
        for app_state in [
            AppState::Startup,
            AppState::Title,
            AppState::Settings,
            AppState::SongSelect,
            AppState::SongLoading,
            AppState::StageClear,
            AppState::StageFailed,
            AppState::Result,
        ] {
            assert!(accepts_dropped_archives(app_state), "{app_state:?}");
        }
        assert!(!accepts_dropped_archives(AppState::Performance));
    }

    #[test]
    fn archive_filter_accepts_zip_7z_and_rar_case_insensitively() {
        for path in ["pack.zip", "pack.7Z", "pack.Rar"] {
            assert!(supported_archive(Path::new(path)), "{path}");
        }
        assert!(!supported_archive(Path::new("chart.dtx")));
        assert!(!supported_archive(Path::new("archive")));
    }

    fn outcome() -> ImportOutcome {
        ImportOutcome {
            dest_name: "Pack".into(),
            chart_count: 3,
            formats: ChartFormatCounts {
                dtx: 1,
                gda: 1,
                g2d: 1,
            },
            rejected: vec![ImportChartDiagnostic {
                path: "keys.bms".into(),
                detail: "Unsupported chart format: BMS/BME is not supported".into(),
            }],
            media_diagnostics: vec![ImportChartDiagnostic {
                path: "chart.dtx".into(),
                detail: "unsupported audio format: flac".into(),
            }],
        }
    }

    fn song(path: &str) -> SongInfo {
        SongInfo {
            path: path.into(),
            title: "Old".into(),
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
    fn success_notices_report_formats_and_media_diagnostics() {
        let notices = notices_for_success(&outcome());
        let copy = notices
            .iter()
            .map(|notice| notice.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");

        assert!(copy.contains("1 DTX, 1 GDA, 1 G2D"));
        assert!(copy.contains("keys.bms"));
        assert!(copy.contains("unsupported audio format: flac"));
    }

    #[test]
    fn every_import_error_has_truthful_library_copy() {
        let cases = [
            (
                ImportError::UnsupportedFormat("rar".into()),
                "Unsupported archive format: rar; extract it manually",
            ),
            (
                ImportError::NoCharts,
                "No supported DTX, GDA, or G2D charts found in archive",
            ),
            (
                ImportError::UnsafePath,
                "Archive rejected because it contains unsafe paths",
            ),
            (
                ImportError::AlreadyImported("Pack".into()),
                "Already imported: \"Pack\"",
            ),
            (
                ImportError::Io(io::Error::new(io::ErrorKind::PermissionDenied, "denied")),
                "Import failed: denied",
            ),
        ];

        for (error, expected) in cases {
            assert_eq!(notice_for_error(&error).text, expected);
        }
    }

    #[test]
    fn notices_are_a_rolling_five_line_window() {
        let mut notices = Vec::new();
        let incoming = (0..8).map(|index| LibraryNotice::success(format!("notice {index}")));

        append_notices(&mut notices, incoming);

        assert_eq!(notices.len(), 5);
        assert_eq!(
            notices.first().map(|notice| notice.text.as_str()),
            Some("notice 3")
        );
        assert_eq!(
            notices.last().map(|notice| notice.text.as_str()),
            Some("notice 7")
        );
    }

    #[test]
    fn successful_import_plus_failed_rescan_preserves_db_and_reports_both() {
        let root = PathBuf::from("/missing/captured-root");
        let mut db = SongDb {
            songs: vec![song("/old/chart.dtx")],
            sort_mode: SortMode::ByArtist,
            scan_root: Some(PathBuf::from("/old")),
            ..Default::default()
        };
        let before = db.clone();
        let mut notices = Vec::new();
        let error = ScanError::Io {
            path: root.clone(),
            source: io::Error::new(io::ErrorKind::NotFound, "gone"),
        };

        complete_successful_import(&mut db, &mut notices, &root, &outcome(), Err(error));

        assert_eq!(db.songs, before.songs);
        assert_eq!(db.sort_mode, before.sort_mode);
        assert_eq!(db.scan_root, before.scan_root);
        assert!(notices
            .iter()
            .any(|notice| notice.text.contains("Imported \"Pack\"")));
        assert!(notices.iter().any(|notice| {
            notice.text.contains("Rescan failed") && notice.text.contains("/missing/captured-root")
        }));
        assert!(notices.len() <= 5);
    }

    fn drop_app(app_state: AppState, root: &str) -> App {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(app_state)
            .insert_resource(SongDb {
                scan_root: Some(root.into()),
                ..Default::default()
            })
            .init_resource::<DeferredDrops>()
            .init_resource::<super::super::library::LibraryPageState>()
            .add_message::<FileDragAndDrop>()
            .add_message::<ImportRequest>()
            .add_systems(Update, dropped_files);
        app
    }

    fn drained_requests(app: &mut App) -> Vec<ImportRequest> {
        app.world_mut()
            .resource_mut::<Messages<ImportRequest>>()
            .drain()
            .collect()
    }

    fn page_notices(app: &App) -> &Vec<LibraryNotice> {
        &app.world()
            .resource::<super::super::library::LibraryPageState>()
            .notices
    }

    fn drop_archive(app: &mut App, path: &str) {
        app.world_mut().write_message(FileDragAndDrop::DroppedFile {
            window: Entity::PLACEHOLDER,
            path_buf: path.into(),
        });
    }

    #[test]
    fn title_drop_imports_immediately_with_a_start_notice() {
        let mut app = drop_app(AppState::Title, "/songs");
        drop_archive(&mut app, "pack.zip");

        app.update();

        assert_eq!(
            drained_requests(&mut app),
            vec![ImportRequest {
                archive: "pack.zip".into(),
                root: "/songs".into(),
            }]
        );
        assert!(page_notices(&app)
            .iter()
            .any(|notice| notice.text.contains("Importing \"pack.zip\"")));
    }

    #[test]
    fn unsupported_drop_is_rejected_with_a_notice_naming_the_file() {
        let mut app = drop_app(AppState::SongSelect, "/songs");
        drop_archive(&mut app, "/downloads/notes.txt");

        app.update();

        assert_eq!(drained_requests(&mut app), vec![]);
        assert!(page_notices(&app).iter().any(|notice| {
            notice.tone == LibraryNoticeTone::Error
                && notice.text.contains("notes.txt")
                && notice.text.contains(".zip")
        }));
    }

    #[test]
    fn performance_drop_is_queued_then_imported_after_leaving_gameplay() {
        let mut app = drop_app(AppState::Performance, "/songs");
        drop_archive(&mut app, "pack.zip");

        app.update();
        assert_eq!(drained_requests(&mut app), vec![]);
        assert!(page_notices(&app)
            .iter()
            .any(|notice| notice.tone == LibraryNoticeTone::Warning
                && notice.text.contains("pack.zip")
                && notice.text.contains("queued")));

        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Result);
        app.update();
        assert_eq!(
            drained_requests(&mut app),
            vec![ImportRequest {
                archive: "pack.zip".into(),
                root: "/songs".into(),
            }]
        );
    }

    #[test]
    fn library_drop_emits_request_with_root_captured_before_later_mutation() {
        let mut app = drop_app(AppState::Settings, "/captured");
        drop_archive(&mut app, "pack.zip");

        app.update();
        app.world_mut().resource_mut::<SongDb>().scan_root = Some("/later".into());
        let requests = app
            .world_mut()
            .resource_mut::<Messages<ImportRequest>>()
            .drain()
            .collect::<Vec<_>>();

        assert_eq!(
            requests,
            vec![ImportRequest {
                archive: "pack.zip".into(),
                root: "/captured".into(),
            }]
        );
    }

    fn picker_collector_app() -> App {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(AppState::Settings)
            .insert_resource(SettingsState {
                page: SettingsPage::Library,
                focus: crate::state::SettingsFocus::Tabs,
            })
            .insert_resource(SongDb {
                scan_root: Some("/captured".into()),
                ..Default::default()
            })
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<super::super::library::ActivateLibraryRow>()
            .add_message::<OpenImportPicker>()
            .add_systems(Update, collect_picker_intents);
        app
    }

    #[test]
    fn library_button_emits_picker_intent_with_captured_root_without_dialog() {
        let mut app = picker_collector_app();
        app.world_mut()
            .write_message(super::super::library::ActivateLibraryRow(RowId(
                "library.import",
            )));

        app.update();

        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<OpenImportPicker>>()
                .drain()
                .collect::<Vec<_>>(),
            vec![OpenImportPicker {
                root: "/captured".into()
            }]
        );
    }

    #[test]
    fn library_f6_emits_picker_intent_with_captured_root_without_dialog() {
        let mut app = picker_collector_app();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F6);

        app.update();

        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<OpenImportPicker>>()
                .drain()
                .collect::<Vec<_>>(),
            vec![OpenImportPicker {
                root: "/captured".into()
            }]
        );
    }

    fn temp_root(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "dtxmaniars-library-import-{label}-{}-{nonce}",
            std::process::id()
        ))
    }

    fn import_plugin_app(app_state: AppState, db: Option<SongDb>) -> App {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(app_state)
            .insert_resource(SettingsState {
                page: SettingsPage::Library,
                focus: crate::state::SettingsFocus::Tabs,
            })
            .init_resource::<super::super::library::LibraryPageState>()
            .add_message::<super::super::library::ActivateLibraryRow>()
            .add_plugins(plugin);
        if let Some(db) = db {
            app.insert_resource(db);
        }
        app
    }

    #[test]
    fn injected_success_is_polled_and_rescanned_outside_settings() {
        for app_state in [AppState::Title, AppState::SongSelect] {
            let root = temp_root(match app_state {
                AppState::Title => "title",
                _ => "song-select",
            });
            fs::create_dir_all(&root).expect("create captured root");
            let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../dtx-core/tests/fixtures/minimal.dtx");
            fs::copy(fixture, root.join("chart.dtx")).expect("copy chart fixture");
            let mut app = import_plugin_app(
                app_state,
                Some(SongDb {
                    songs: vec![song("/old/chart.dtx")],
                    scan_root: Some("/old".into()),
                    ..Default::default()
                }),
            );
            let tx = app.world().resource::<ImportChannel>().tx.clone();
            tx.send(Ok((root.clone(), outcome())))
                .expect("inject worker result");

            app.update();

            let db = app.world().resource::<SongDb>();
            assert_eq!(db.scan_root.as_ref(), Some(&root));
            assert_eq!(db.latest_scan.loaded, 1);
            assert!(app
                .world()
                .resource::<super::super::library::LibraryPageState>()
                .notices
                .iter()
                .any(|notice| notice.text.contains("Imported \"Pack\"")));
            fs::remove_dir_all(root).expect("remove captured root");
        }
    }

    #[test]
    fn injected_success_without_song_db_reports_library_only_rescan_failure() {
        let mut app = import_plugin_app(AppState::Title, None);
        let tx = app.world().resource::<ImportChannel>().tx.clone();
        tx.send(Ok((PathBuf::from("/captured"), outcome())))
            .expect("inject worker result");

        app.update();

        assert!(app.world().get_resource::<SongDb>().is_none());
        let notices = &app
            .world()
            .resource::<super::super::library::LibraryPageState>()
            .notices;
        assert!(notices
            .iter()
            .any(|notice| notice.text.contains("Imported \"Pack\"")));
        assert!(notices
            .iter()
            .any(|notice| notice.text.contains("song database unavailable")));
        assert!(notices.len() <= MAX_LIBRARY_NOTICES);
    }

    #[test]
    fn settings_library_poll_refreshes_rendered_status_in_the_same_update() {
        let root = temp_root("same-update-ui");
        fs::create_dir_all(&root).expect("create captured root");
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../dtx-core/tests/fixtures/minimal.dtx");
        fs::copy(fixture, root.join("chart.dtx")).expect("copy chart fixture");
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(AppState::Settings)
            .init_resource::<game_shell::NavContextStack>()
            .add_message::<game_shell::NavAction>()
            .add_message::<game_shell::TransitionRequest>()
            .insert_resource(SongDb {
                songs: vec![song("/old/chart.dtx")],
                scan_root: Some("/old".into()),
                ..Default::default()
            })
            .add_plugins(crate::GameSettingsPlugin);
        app.update();
        *app.world_mut().resource_mut::<SettingsState>() = SettingsState {
            page: SettingsPage::Library,
            focus: crate::state::SettingsFocus::Tabs,
        };
        app.update();
        let tx = app.world().resource::<ImportChannel>().tx.clone();
        tx.send(Ok((root.clone(), outcome())))
            .expect("inject worker result");

        app.update();

        let status_entity = app
            .world_mut()
            .query::<(Entity, &crate::ui::SettingsRowEntity)>()
            .iter(app.world())
            .find_map(|(entity, row)| (row.0 == RowId("library.status")).then_some(entity))
            .expect("rendered Library status row");
        assert!(
            app.world()
                .get::<Children>(status_entity)
                .into_iter()
                .flatten()
                .filter_map(|child| app.world().get::<Text>(*child))
                .any(|text| text.0.starts_with("1 parsed, 0 skipped")),
            "poll result must refresh Library status in the same update"
        );
        fs::remove_dir_all(root).expect("remove captured root");
    }
}
