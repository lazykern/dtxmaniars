#![allow(clippy::type_complexity)]
//! CStageSongSelectionNew — song select screen (M5: real SongDb).
//!
//! GITADORA stage layout (2026-07-05 redesign): plain black stage,
//! left cluster (album art + skill/bpm badges), center column
//! (density graph + difficulty grid) and a right-side song wheel
//! that springs toward the selection. The visual layer sits on top
//! of the `dtx-ui` stage widgets (`stage_background`, `stage_panel`,
//! `density_graph`, `difficulty_grid`, `song_wheel`); this file wires
//! them to `SongSelectSelection`/`Selection` and the M5 song-list
//! logic below.
//!
//! Reference: `references/DTXmaniaNX/DTXMania/Stage/04.SongSelectionNew/CStageSongSelectionNew.cs`
//!
//! M5 ports the LOGIC: EReturnValue (Selected/ReturnToTitle/CallConfig),
//! arrow nav, BGM preview on row select (per CActSelectPresound.cs).
//!
//! ## M5 changes from M4
//!
//! - Removed hardcoded `m4_song_list()`. Now reads `Res<SongDb>` from
//!   `dtx-library`.
//! - On AppState::SongSelect OnEnter: if SongDb is empty, scan default dir.
//! - On row select change: trigger BGM preview via `dtx-audio::play_bgm`.
//! - On OnExit: stop BGM.
//! - TAB key (or clicking the SORT chip) cycles sort mode.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use bevy::image::{ImageFormatSetting, ImageLoaderSettings};
use bevy::prelude::*;
use bevy_kira_audio::prelude::*;
use dtx_audio::{
    BgmHandle, PreviewPlayer, PreviewSwapDirection, PreviewSwapEvent, get_or_load_audio_handle,
    stop_bgm_system,
};
use dtx_library::{LibraryPreferences, SongDb, SongInfo, SortMode};
use dtx_ui::ThemeResource;
use dtx_ui::motion::EnterChoreo;
use dtx_ui::theme::{REF_HEIGHT, REF_WIDTH, Theme};
use dtx_ui::widget::album_art::AlbumArt;
use dtx_ui::widget::density_graph::spawn_density_graph;
use dtx_ui::widget::difficulty_grid::{
    DifficultyGridData, DifficultySlot, DifficultySlotLabel, DifficultySlotLevel,
    DifficultySlotPanel, DifficultySlotScore, GRID_MAX_SLOTS, level_text, score_text,
    spawn_difficulty_grid,
};
use dtx_ui::widget::nav_legend::{
    MouseGesture, PromptAction, PromptBar, PromptBarBundle, PromptBarUpdateSet, PromptDevices,
    PromptSpec, PromptTrigger,
};
use dtx_ui::widget::play_history::{
    HISTORY_MAX_ROWS, HistoryEmptyText, HistoryRow, HistoryRowText, PlayHistoryData,
    format_unix_played_at, history_row_line, spawn_play_history,
};
use dtx_ui::widget::song_wheel::{SongWheel, VISIBLE_HALF, WheelRow, WheelSpring, row_geometry};
use dtx_ui::widget::stage_background::spawn_stage_background;
use dtx_ui::widget::stage_panel::{BadgeValueText, panel, set_panel_selected, spawn_badge_row};
use game_shell::{
    AppState, InputSource, MouseIntent, NavAction, ResultReturnState, ScoreStoreResource,
    SystemVerb, TransitionRequest, despawn_stage, request_transition,
};

use crate::discovery::{DiscoveryFilters, filtered_indices, random_candidate};

// ===== Layout constants =====

/// Album-art placeholder size (ADR-0015 followup). Real image
/// loading from `#PREIMAGE:` is a separate task; we render a tinted
/// panel of this size and crossfade its opacity.
pub const ALBUM_ART_W: f32 = 240.0;
pub const ALBUM_ART_H: f32 = 180.0;

/// CommandHistory buffer size (CommandHistory.cs:10).
pub const COMMAND_HISTORY_BUF: usize = 16;

/// Song wheel anchors inside the stage (REF units).
const WHEEL_TOP: f32 = 52.0;
const WHEEL_BOTTOM: f32 = 40.0;

/// Uniform stage scale plus the stage size (in REF units) that fills
/// the window edge-to-edge at that scale. Content never renders
/// smaller than the 1280×720 design; the stage grows in whichever
/// dimension the window has spare room (taller on 16:10, wider on
/// ultrawide) so there is no letterboxing.
fn stage_metrics(win_w: f32, win_h: f32) -> (f32, Vec2) {
    let s = (win_w / REF_WIDTH).min(win_h / REF_HEIGHT);
    (s, Vec2::new(win_w / s, win_h / s))
}

// ===== Resources (shared with other crates) =====

/// One folder's worth of DTX charts, deduplicated from `db.songs`.
/// One `SongFolderView` per row in the song-select list.
///
/// Corresponds to BocuD's per-song entry in `CActSelectSongList`
/// (folder containing `bsc.dtx`, `adv.dtx`, `ext.dtx`, `mas.dtx`,
/// `edit.dtx`). ←/→ picks chart inside folder (clamped, no wrap).
#[derive(Debug, Clone)]
pub struct SongFolderView {
    /// Folder path (parent directory of the DTX files).
    pub folder: PathBuf,
    /// Song title (taken from the first chart's metadata).
    pub title: String,
    /// Song artist (taken from the first chart's metadata).
    pub artist: String,
    /// Indices into `db.songs`, sorted by `dlevel` ascending so
    /// 0 = easiest, then Adv/Ext/Mas/Edit. Stable within ties.
    pub chart_indices: Vec<usize>,
}

impl SongFolderView {
    pub fn difficulty_count(&self) -> usize {
        self.chart_indices.len()
    }

    pub fn difficulty_label(difficulty: u8) -> &'static str {
        match difficulty {
            0 => "BASIC",
            1 => "ADV",
            2 => "EXT",
            3 => "MAS",
            4 => "EDIT",
            _ => "?",
        }
    }

    pub fn difficulty_label_for(path: &Path, ordinal: u8) -> String {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_ascii_lowercase);
        let set_difficulties = path
            .parent()
            .map(read_set_def_difficulties)
            .unwrap_or_default();
        if let Some(definition) = name.as_deref().and_then(|name| set_difficulties.get(name)) {
            return definition
                .label
                .clone()
                .unwrap_or_else(|| Self::difficulty_label(definition.slot as u8).to_string());
        }
        let filename_label = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(filename_difficulty_label);
        filename_label
            .unwrap_or_else(|| Self::difficulty_label(ordinal))
            .to_string()
    }
}

/// Currently selected folder + chart, search/sort state, and the
/// deduplicated visible list.
#[derive(Resource, Default, Debug, Clone)]
pub struct SongSelectSelection {
    /// Selected chart (`db.songs[idx]`), updated by `render_selected_song`.
    pub song: Option<SongInfo>,
    /// Difficulty within the current folder (mirrors `Selection.difficulty`).
    pub difficulty: u8,
    /// Active sort mode.
    pub sort_mode: SortMode,
    /// Search query (empty = no filter).
    pub search_query: String,
    /// Visible folders after sort + filter (one row per folder).
    pub visible: Vec<SongFolderView>,
    /// Set by callers after sort, search, or filter changes to trigger `recompute`.
    pub dirty: bool,
}

impl SongSelectSelection {
    pub fn matches_search(&self, song: &SongInfo) -> bool {
        if self.search_query.is_empty() {
            return true;
        }
        let q = self.search_query.to_lowercase();
        song.title.to_lowercase().contains(&q) || song.artist.to_lowercase().contains(&q)
    }

    /// Group charts by parent folder. If set.def exists, use its L1..L5
    /// chart order; otherwise sort within folder by display level.
    /// Top-level sort mode applies to the folder list.
    pub fn recompute(&mut self, all: &[SongInfo]) {
        self.recompute_filtered(all, None);
    }

    /// Recompute using source-chart indices already admitted by discovery.
    pub fn recompute_filtered(&mut self, all: &[SongInfo], allowed: Option<&[usize]>) {
        use std::collections::BTreeMap;
        let mut by_folder: BTreeMap<PathBuf, Vec<usize>> = BTreeMap::new();
        for (idx, song) in all.iter().enumerate() {
            if allowed.is_some_and(|indices| !indices.contains(&idx)) {
                continue;
            }
            if !self.matches_search(song) {
                continue;
            }
            let folder = song
                .path
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_else(|| PathBuf::from("."));
            by_folder.entry(folder).or_default().push(idx);
        }
        let mut v: Vec<SongFolderView> = by_folder
            .into_iter()
            .map(|(folder, mut indices)| {
                let set_difficulties = read_set_def_difficulties(&folder);
                indices.sort_by(|&a, &b| {
                    let oa = set_difficulty_for(&set_difficulties, &all[a].path)
                        .map(|definition| definition.slot);
                    let ob = set_difficulty_for(&set_difficulties, &all[b].path)
                        .map(|definition| definition.slot);
                    match (oa, ob) {
                        (Some(oa), Some(ob)) => oa.cmp(&ob).then_with(|| a.cmp(&b)),
                        (Some(_), None) => std::cmp::Ordering::Less,
                        (None, Some(_)) => std::cmp::Ordering::Greater,
                        (None, None) => display_level_key(&all[a])
                            .cmp(&display_level_key(&all[b]))
                            .then_with(|| a.cmp(&b)),
                    }
                });
                let title = all[indices[0]].title.clone();
                let artist = all[indices[0]].artist.clone();
                SongFolderView {
                    folder,
                    title,
                    artist,
                    chart_indices: indices,
                }
            })
            .collect();
        match self.sort_mode {
            SortMode::Default => {}
            SortMode::ByTitle => v.sort_by(|a, b| a.title.cmp(&b.title)),
            SortMode::ByArtist => v.sort_by(|a, b| a.artist.cmp(&b.artist)),
        }
        self.visible = v;
    }
}

/// Deterministic session state for Random Within Results.
#[derive(Resource, Debug, Clone, Copy)]
struct DiscoveryRandom(u64);

impl Default for DiscoveryRandom {
    fn default() -> Self {
        Self(0x4d54_584d_414e_4941)
    }
}

fn display_level_key(song: &SongInfo) -> u32 {
    song.dlevel
        .map(|v| (dtx_core::display_dlevel(v) * 100.0).round() as u32)
        .unwrap_or(u32::MAX)
}

#[derive(Debug, Clone)]
struct SetDefDifficulty {
    slot: usize,
    label: Option<String>,
}

fn set_difficulty_for<'a>(
    difficulties: &'a HashMap<String, SetDefDifficulty>,
    path: &Path,
) -> Option<&'a SetDefDifficulty> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    difficulties.get(&name)
}

/// Resolve a chart's true difficulty tier (0=BASIC..4=EDIT) for grid
/// placement, independent of its packed position in `chart_indices`.
fn resolve_difficulty_slot(
    set_difficulties: &HashMap<String, SetDefDifficulty>,
    path: &Path,
    ordinal: u8,
) -> usize {
    if let Some(definition) = set_difficulty_for(set_difficulties, path) {
        return definition.slot;
    }
    let filename_label = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .and_then(filename_difficulty_label);
    match filename_label {
        Some("BASIC") => 0,
        Some("ADV") => 1,
        Some("EXT") => 2,
        Some("MAS") => 3,
        Some("EDIT") => 4,
        _ => ordinal as usize,
    }
}

fn read_set_def_difficulties(folder: &Path) -> HashMap<String, SetDefDifficulty> {
    let Some(set_def_path) = find_set_def_path(folder) else {
        return HashMap::new();
    };
    let Ok(bytes) = std::fs::read(&set_def_path) else {
        return HashMap::new();
    };
    let text = decode_set_def(&bytes);
    let mut files = std::array::from_fn::<_, 5, _>(|_| None);
    let mut labels = std::array::from_fn::<_, 5, _>(|_| None);
    for line in text.lines().map(str::trim) {
        let upper = line.to_ascii_uppercase();
        for (slot, (file, label)) in files.iter_mut().zip(labels.iter_mut()).enumerate() {
            let file_key = format!("#L{}FILE", slot + 1);
            if upper.starts_with(&file_key) {
                let value = line[file_key.len()..].trim_matches([':', ' ', '\t']);
                let file_name = Path::new(value)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(value)
                    .to_ascii_lowercase();
                if !file_name.is_empty() {
                    *file = Some(file_name);
                }
            }
            let label_key = format!("#L{}LABEL", slot + 1);
            if upper.starts_with(&label_key) {
                let value = line[label_key.len()..].trim_matches([':', ' ', '\t']);
                if !value.is_empty() {
                    *label = Some(value.to_string());
                }
            }
        }
    }
    files
        .into_iter()
        .zip(labels)
        .enumerate()
        .filter_map(|(slot, (file, label))| {
            file.map(|file| (file, SetDefDifficulty { slot, label }))
        })
        .collect()
}

/// Locate a `set.def` file case-insensitively. Windows chart packs ship it as
/// `SET.def`, `set.def`, or `Set.def`; case-sensitive filesystems miss a
/// hard-coded `folder.join("set.def")`, so scan the directory entries instead.
/// Load a jacket image, sniffing the real format from magic bytes rather than
/// the file extension. DTX packs routinely ship a JPEG named `pre.png`, which
/// the extension-driven loader rejects with "Invalid PNG signature".
fn load_jacket(asset_server: &AssetServer, path: &Path) -> Handle<Image> {
    asset_server
        .load_builder()
        .with_settings(|settings: &mut ImageLoaderSettings| {
            settings.format = ImageFormatSetting::Guess
        })
        .load(path.to_string_lossy().to_string())
}

fn find_set_def_path(folder: &Path) -> Option<PathBuf> {
    let direct = folder.join("set.def");
    if direct.exists() {
        return Some(direct);
    }
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let path = entry.path();
        if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("set.def"))
        {
            return Some(path);
        }
    }
    None
}

fn filename_difficulty_label(stem: &str) -> Option<&'static str> {
    stem.split(|c: char| !c.is_ascii_alphanumeric())
        .next_back()
        .and_then(|part| match part.to_ascii_lowercase().as_str() {
            "bsc" | "bas" | "basic" => Some("BASIC"),
            "adv" | "advanced" => Some("ADV"),
            "ext" | "extreme" => Some("EXT"),
            "mas" | "mst" | "mstr" | "master" => Some("MAS"),
            "edit" => Some("EDIT"),
            _ => None,
        })
}

fn decode_set_def(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xff, 0xfe]) {
        let units = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect::<Vec<_>>();
        return String::from_utf16_lossy(&units);
    }
    if bytes.starts_with(&[0xfe, 0xff]) {
        let units = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect::<Vec<_>>();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

// ===== CommandHistory (CommandHistory.cs) =====

/// One pad command entry (CommandHistory.cs:11-15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandEntry {
    /// 0=Drums, 1=Guitar, 2=Bass.
    pub instrument: u8,
    /// Pad bitflag (1=LC, 2=HH, 4=SD, 8=BD, ...).
    pub pad: u16,
    /// Time of input (ms, audio clock).
    pub time_ms: i64,
}

/// 16-deep ring buffer of pad inputs (CommandHistory.cs:18-19, 33-46).
#[derive(Resource, Debug, Clone, Default)]
pub struct CommandHistory {
    entries: Vec<CommandEntry>,
}

impl CommandHistory {
    /// Append a new command. Removes oldest if at capacity (CommandHistory.cs:33-46).
    pub fn add(&mut self, instrument: u8, pad: u16, time_ms: i64) {
        if self.entries.len() >= COMMAND_HISTORY_BUF {
            self.entries.remove(0);
        }
        self.entries.push(CommandEntry {
            instrument,
            pad,
            time_ms,
        });
    }

    /// Returns true if `pattern` (sequence of pad flags) was just entered for
    /// `instrument` within the last 500ms (StatusPanel.cs:36-50 logic).
    pub fn check_command(&self, instrument: u8, pattern: &[u16], time_ms: i64) -> bool {
        if pattern.is_empty() || self.entries.len() < pattern.len() {
            return false;
        }
        let recent: Vec<&CommandEntry> = self
            .entries
            .iter()
            .rev()
            .take_while(|e| e.instrument == instrument && time_ms - e.time_ms <= 500)
            .collect();
        if recent.len() < pattern.len() {
            return false;
        }
        recent
            .iter()
            .rev()
            .zip(pattern.iter())
            .all(|(e, p)| e.pad == *p)
    }
}

// ===== Components =====

#[derive(Component)]
pub struct SongSelectEntity;

/// Content rebuilt whenever the visible song list changes.
#[derive(Component)]
struct SongWheelContent;

/// Latest library-import notice mirrored onto Song Select so archive
/// drag-drop feedback is visible outside Settings > Library.
#[derive(Component)]
struct ImportNoticeText;

/// The 1280×720 reference-space stage; scaled to fill the window by
/// `scale_song_select_stage`.
#[derive(Component)]
struct SongSelectStage;

/// Wheel row title text, tagged for per-frame updates.
#[derive(Component)]
struct WheelRowTitle;
/// Wheel row jacket thumbnail image.
#[derive(Component)]
struct WheelRowJacket;
/// Wheel row skill number text (yellow).
#[derive(Component)]
struct WheelRowSkill;
/// Wheel row progress-bar fill node (width driven at spawn).
#[derive(Component)]
struct WheelRowBar;
/// Left-cluster dynamic texts.
#[derive(Component)]
struct SearchText;
/// Bordered search field wrapping `SearchText` in the top bar.
#[derive(Component)]
struct SearchBox;
#[derive(Component)]
struct SortChipText;
/// Clickable SORT chip in the top bar: click cycles the sort mode, exactly
/// like the Tab / `NextTab` verb path.
#[derive(Component)]
struct SortChip;
/// Compact state of discovery filters and measured library work.
#[derive(Component)]
struct DiscoverySummary;
/// Big art panel in the left column.
#[derive(Component)]
struct BigAlbumArt;
#[derive(Component)]
struct DifficultyFocusRegion;
#[derive(Component)]
struct SongSelectFocusText;

/// Cursor into the song-select list. Two-level: which song folder,
/// which chart inside it (the latter is the difficulty index).
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct Selection {
    /// Index into `SongSelectSelection.visible` (one per folder).
    pub folder: usize,
    /// Index into the folder's `chart_indices` (0 = easiest).
    pub difficulty: u8,
}

impl Selection {
    /// Resolve the cursor to a concrete `db.songs` chart index, or
    /// `None` if the visible list is empty / out of bounds.
    pub fn chart_index(&self, sel: &SongSelectSelection) -> Option<usize> {
        sel.visible
            .get(self.folder)
            .and_then(|f| f.chart_indices.get(self.difficulty as usize))
            .copied()
    }

    /// Clamp folder + difficulty to whatever is currently visible.
    /// Called after `recompute` so a Tab/sort/rescan that shrinks the
    /// visible list can't leave the cursor dangling.
    pub fn clamp_to_visible(&mut self, sel: &SongSelectSelection) {
        if sel.visible.is_empty() {
            self.folder = 0;
            self.difficulty = 0;
            return;
        }
        if self.folder >= sel.visible.len() {
            self.folder = sel.visible.len() - 1;
        }
        let count = sel.visible[self.folder].difficulty_count();
        if count == 0 {
            self.difficulty = 0;
        } else if (self.difficulty as usize) >= count {
            self.difficulty = (count - 1) as u8;
        }
    }
}

/// Mark the entity holding the album art image (ADR-0015 item e).
/// Used by `update_album_art_image` to find the entity and request an
/// `AlbumArt` crossfade to the new jacket on selection change.
#[derive(Component, Debug, Clone, Copy)]
pub struct AlbumArtEntity;

/// Artist text shown directly under the big jacket.
#[derive(Component)]
struct SelectedArtistText;

// ===== Type-to-search (Task 12) =====

pub fn apply_search_char(query: &mut String, c: char) {
    if query.len() >= 64 || c.is_control() {
        return;
    }
    query.push(c);
}

pub fn apply_search_backspace(query: &mut String) {
    query.pop();
}

/// Esc on song select: a non-empty search clears first; only an empty
/// search backs out to the title.
fn esc_clears_search_first(query: &str) -> bool {
    !query.is_empty()
}

// ===== Plugin =====

pub fn plugin(app: &mut App) {
    app.init_resource::<SongSelectSelection>()
        .init_resource::<CommandHistory>()
        .init_resource::<Selection>()
        .init_resource::<SongSelectFocus>()
        .init_resource::<DiscoveryFilters>()
        .init_resource::<DiscoveryRandom>()
        .init_resource::<SearchEscConsumed>()
        .add_systems(
            OnEnter(AppState::SongSelect),
            (
                push_song_select_context,
                clear_result_return_state,
                ensure_song_db_loaded,
                reset_search,
                recompute_visible,
                restore_last_selection_on_enter,
                reset_wheel_spring,
                reset_song_select_focus,
                spawn_song_select,
                spawn_import_notice,
            )
                .chain(),
        )
        .add_systems(
            OnExit(AppState::SongSelect),
            (
                pop_song_select_contexts,
                stop_preview_system,
                stop_bgm_system,
                despawn_stage::<SongSelectEntity>,
            )
                .chain(),
        )
        .add_systems(
            Update,
            refine_song_select_context
                .in_set(game_shell::NavStackRefineSet)
                .run_if(in_state(AppState::SongSelect)),
        )
        .add_systems(
            Update,
            (
                (
                    maybe_recompute_visible,
                    respawn_wheel_on_change,
                    install_song_select_pointer_targets,
                    song_select_pointer_input,
                )
                    .chain()
                    .before(game_shell::NavRouterSet),
                (
                    search_esc_intercept,
                    song_select_nav_consumer,
                    song_select_hotkeys,
                    persist_hovered_selection,
                )
                    .chain()
                    .after(game_shell::NavRouterSet),
                sync_song_select_prompt
                    .after(song_select_nav_consumer)
                    .after(song_select_pointer_input)
                    .before(PromptBarUpdateSet),
                render_song_select_focus,
                sort_chip_hover_feedback,
                sync_import_notice,
                update_discovery_summary,
                (search_input, render_search_on_change).chain(),
                wheel_layout_system,
                update_left_cluster,
                render_difficulty_grid,
                render_play_history,
                bgm_preview_on_change,
                update_album_art_image,
                scale_song_select_stage,
            )
                .run_if(in_state(AppState::SongSelect)),
        );
}

fn push_song_select_context(mut stack: ResMut<game_shell::NavContextStack>) {
    stack.push(game_shell::NavContext::SongSelectSongs);
}

fn pop_song_select_contexts(mut stack: ResMut<game_shell::NavContextStack>) {
    stack.pop(game_shell::NavContext::SongSelectSongs);
    stack.pop(game_shell::NavContext::SongSelectDifficulty);
}

pub(crate) fn refine_song_select_context(
    focus: Res<SongSelectFocus>,
    mut stack: ResMut<game_shell::NavContextStack>,
) {
    use game_shell::NavContext;
    let desired = match *focus {
        SongSelectFocus::Songs => NavContext::SongSelectSongs,
        SongSelectFocus::Difficulty => NavContext::SongSelectDifficulty,
    };
    if matches!(
        stack.top(),
        Some(NavContext::SongSelectSongs | NavContext::SongSelectDifficulty)
    ) && stack.top() != Some(desired)
    {
        stack.pop(NavContext::SongSelectSongs);
        stack.pop(NavContext::SongSelectDifficulty);
        stack.push(desired);
    }
}

fn clear_result_return_state(mut state: ResMut<ResultReturnState>) {
    *state = ResultReturnState::default();
}

/// Scale the reference stage to fill the window edge-to-edge:
/// uniform `min(w/REF_W, h/REF_H)` scale (mirrors gameplay), with the
/// stage node stretched to `window / scale` REF units so no
/// letterbox bands remain.
fn scale_song_select_stage(
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut stage: Query<(&mut UiTransform, &mut Node), With<SongSelectStage>>,
) {
    let Ok(win) = windows.single() else {
        return;
    };
    let (s, size) = stage_metrics(win.width(), win.height());
    for (mut tf, mut node) in &mut stage {
        if tf.scale != Vec2::splat(s) {
            tf.scale = Vec2::splat(s);
        }
        if node.width != Val::Px(size.x) || node.height != Val::Px(size.y) {
            node.width = Val::Px(size.x);
            node.height = Val::Px(size.y);
        }
    }
}

// ===== M5: song list logic (OnEnter/OnExit) =====

/// Default song directory to scan when SongDb is empty.
/// Delegates to `dtx_library::default_song_dir` (XDG-aware, env-overridable).
fn default_song_dir() -> PathBuf {
    dtx_library::default_song_dir()
}

/// On entering SongSelect, scan the default dir if SongDb is empty.
fn ensure_song_db_loaded(mut db: ResMut<SongDb>) {
    if db.is_empty() {
        let dir = default_song_dir();
        info!("SongSelect: SongDb empty, scanning {}", dir.display());
        if let Err(e) = db.rescan(&dir) {
            warn!("SongSelect: scan failed: {}", e);
        }
    }
}

fn discovery_status_text(filters: &DiscoveryFilters) -> String {
    filters.active_description()
}

fn update_discovery_summary(
    filters: Res<DiscoveryFilters>,
    mut summaries: Query<&mut Text, With<DiscoverySummary>>,
) {
    if !filters.is_changed() {
        return;
    }
    let text = discovery_status_text(&filters);
    for mut summary in &mut summaries {
        *summary = Text::new(text.clone());
    }
}

/// Clear the search query on screen entry so a stale filter from a
/// previous visit doesn't hide songs. Runs before `recompute_visible`
/// so the cleared query is applied when the visible list is first
/// computed.
fn reset_search(mut sel: ResMut<SongSelectSelection>) {
    sel.search_query.clear();
    sel.dirty = true;
}

/// Reset the wheel spring to the (post-clamp) selected folder so the
/// wheel doesn't animate in from a stale position left over from the
/// previous visit to this screen.
fn reset_wheel_spring(selection: Res<Selection>, mut spring: ResMut<WheelSpring>) {
    spring.0 = dtx_ui::motion::SpringValue::wheel(selection.folder as f32);
}

fn restore_last_selection_on_enter(
    mut selection: ResMut<Selection>,
    selection_state: Res<SongSelectSelection>,
) {
    let cfg = dtx_config::load(&dtx_config::default_path());
    restore_last_selection(&mut selection, &selection_state, &cfg);
}

fn restore_last_selection(
    selection: &mut Selection,
    selection_state: &SongSelectSelection,
    cfg: &dtx_config::Config,
) {
    let Some(path) = cfg.gameplay.last_selected.as_ref() else {
        return;
    };
    let Some(folder) = path.parent() else {
        return;
    };
    let Some((folder_index, folder_view)) = selection_state
        .visible
        .iter()
        .enumerate()
        .find(|(_, view)| view.folder == folder)
    else {
        return;
    };
    selection.folder = folder_index;
    selection.difficulty = cfg.gameplay.last_selected_difficulty;
    if folder_view.difficulty_count() == 0 {
        selection.difficulty = 0;
    } else {
        selection.difficulty = selection
            .difficulty
            .min((folder_view.difficulty_count() - 1) as u8);
    }
}

fn persist_hovered_selection(
    selection: Res<Selection>,
    selection_state: Res<SongSelectSelection>,
    db: Res<SongDb>,
) {
    if !selection.is_changed() {
        return;
    }
    let Some(chart_idx) = selection.chart_index(&selection_state) else {
        return;
    };
    let Some(song) = db.songs.get(chart_idx) else {
        return;
    };
    let cfg_path = dtx_config::default_path();
    let mut cfg = dtx_config::load(&cfg_path);
    if cfg.gameplay.last_selected.as_ref() == Some(&song.path)
        && cfg.gameplay.last_selected_difficulty == selection.difficulty
    {
        return;
    }
    update_hovered_selection(&mut cfg, &song.path, selection.difficulty);
    if let Err(e) = dtx_config::save(&cfg_path, &cfg) {
        warn!("failed to persist last_selected: {e}");
    }
}

fn update_hovered_selection(cfg: &mut dtx_config::Config, path: &Path, difficulty: u8) {
    cfg.gameplay.last_selected = Some(path.to_path_buf());
    cfg.gameplay.last_selected_difficulty = difficulty;
}

fn spawn_song_select(
    mut commands: Commands,
    selection_state: Res<SongSelectSelection>,
    selection: Res<Selection>,
    db: Res<SongDb>,
    assets: Res<AssetServer>,
    theme: Res<ThemeResource>,
    filters: Res<DiscoveryFilters>,
    focus: Res<SongSelectFocus>,
) {
    let t = theme.0;
    commands
        .spawn((
            SongSelectEntity,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .with_children(|outer| {
            outer
                .spawn((
                    SongSelectStage,
                    Node {
                        width: Val::Px(REF_WIDTH),
                        height: Val::Px(REF_HEIGHT),
                        ..default()
                    },
                    UiTransform::default(),
                ))
                .with_children(|root| {
                    spawn_stage_background(root, &t);

                    // ---- top bar
                    root.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            top: Val::Px(0.0),
                            left: Val::Px(0.0),
                            width: Val::Percent(100.0),
                            height: Val::Px(52.0),
                            flex_direction: FlexDirection::Row,
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            padding: UiRect::horizontal(Val::Px(20.0)),
                            ..default()
                        },
                        UiTransform::default(),
                        EnterChoreo::slide(Vec2::new(0.0, -52.0), 0.0, 200.0),
                    ))
                    .with_children(|bar| {
                        bar.spawn((
                            Text::new("DTXMANIARS"),
                            Theme::font(22.0),
                            dtx_ui::SemanticText(dtx_ui::TypographyRole::Heading),
                            TextColor(t.text_primary),
                        ));
                        bar.spawn(Node {
                            flex_direction: FlexDirection::Row,
                            column_gap: Val::Px(8.0),
                            align_items: AlignItems::Center,
                            ..default()
                        })
                        .with_children(|chips| {
                            chips
                                .spawn((
                                    SearchBox,
                                    Node {
                                        flex_direction: FlexDirection::Row,
                                        align_items: AlignItems::Center,
                                        padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                                        border: UiRect::all(Val::Px(1.0)),
                                        ..default()
                                    },
                                    BackgroundColor(Color::NONE),
                                    BorderColor::all(Color::NONE),
                                ))
                                .with_children(|field| {
                                    field.spawn((
                                        SearchText,
                                        Text::new("TYPE TO SEARCH  /"),
                                        Theme::font(13.0),
                                        dtx_ui::SemanticText(dtx_ui::TypographyRole::Hint),
                                        TextColor(t.text_secondary),
                                    ));
                                });
                            chips
                                .spawn((
                                    SortChip,
                                    Button,
                                    Node {
                                        padding: UiRect::axes(Val::Px(10.0), Val::Px(3.0)),
                                        ..default()
                                    },
                                    BackgroundColor(t.select_yellow),
                                ))
                                .with_children(|c| {
                                    c.spawn((
                                        SortChipText,
                                        Text::new("SORT: DEFAULT"),
                                        Theme::font(12.0),
                                        dtx_ui::SemanticText(dtx_ui::TypographyRole::Hint),
                                        TextColor(Color::BLACK),
                                    ));
                                });
                        });
                    });

                    root.spawn((
                        DiscoverySummary,
                        Node {
                            position_type: PositionType::Absolute,
                            top: Val::Px(53.0),
                            left: Val::Px(20.0),
                            ..default()
                        },
                        Text::new(discovery_status_text(&filters)),
                        Theme::font(11.0),
                        dtx_ui::SemanticText(dtx_ui::TypographyRole::Hint),
                        TextColor(t.text_secondary),
                    ));

                    root.spawn((
                        SongSelectFocusText,
                        Node {
                            position_type: PositionType::Absolute,
                            top: Val::Px(76.0),
                            left: Val::Percent(51.0),
                            ..default()
                        },
                        Text::new("▶ SONGS"),
                        Theme::font(13.0),
                        dtx_ui::SemanticText(dtx_ui::TypographyRole::Label),
                        TextColor(t.select_yellow),
                    ));

                    // ---- far-left column: skill + bpm
                    root.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(20.0),
                            top: Val::Px(72.0),
                            width: Val::Px(180.0),
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(10.0),
                            ..default()
                        },
                        UiTransform::default(),
                        EnterChoreo::slide(Vec2::new(-340.0, 0.0), 30.0, 220.0),
                    ))
                    .with_children(|left| {
                        left.spawn(panel(
                            &t,
                            Node {
                                width: Val::Percent(100.0),
                                flex_direction: FlexDirection::Column,
                                ..default()
                            },
                        ))
                        .with_children(|p| {
                            spawn_badge_row(p, &t, "SKILL BY SONG", "0.00", true);
                        });
                        left.spawn(panel(
                            &t,
                            Node {
                                width: Val::Percent(100.0),
                                flex_direction: FlexDirection::Column,
                                ..default()
                            },
                        ))
                        .with_children(|p| {
                            spawn_badge_row(p, &t, "BPM", "---", false);
                        });
                        left.spawn(panel(
                            &t,
                            Node {
                                width: Val::Percent(100.0),
                                flex_direction: FlexDirection::Column,
                                ..default()
                            },
                        ))
                        .with_children(|p| {
                            spawn_play_history(p, &t);
                        });
                    });

                    // ---- center-top: big square jacket + artist
                    root.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(216.0),
                            top: Val::Px(68.0),
                            width: Val::Px(240.0),
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(6.0),
                            ..default()
                        },
                        UiTransform::default(),
                        EnterChoreo::slide(Vec2::new(-340.0, 0.0), 45.0, 220.0),
                    ))
                    .with_children(|mid| {
                        mid.spawn((
                            BigAlbumArt,
                            // 0.18 = faint placeholder wash when a song
                            // has no #PREIMAGE: jacket.
                            AlbumArt::with_placeholder_alpha(0.18),
                            AlbumArtEntity,
                            panel(
                                &t,
                                Node {
                                    width: Val::Px(240.0),
                                    height: Val::Px(240.0),
                                    ..default()
                                },
                            ),
                            ImageNode {
                                color: Color::WHITE.with_alpha(0.0),
                                ..default()
                            },
                        ));
                        mid.spawn((
                            SelectedArtistText,
                            Text::new(""),
                            Theme::font(14.0),
                            TextColor(t.text_secondary),
                        ));
                    });

                    // ---- center-bottom: density graph + difficulty ladder (side by side)
                    root.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(216.0),
                            top: Val::Px(344.0),
                            width: Val::Px(396.0),
                            // Reserve the prompt-bar row at the window
                            // bottom: at large Text Scale the difficulty
                            // ladder otherwise grows under the prompts.
                            bottom: Val::Px(44.0),
                            overflow: Overflow::clip_y(),
                            flex_direction: FlexDirection::Row,
                            column_gap: Val::Px(8.0),
                            ..default()
                        },
                        UiTransform::default(),
                        EnterChoreo::slide(Vec2::new(-340.0, 0.0), 60.0, 220.0),
                    ))
                    .with_children(|bottom| {
                        bottom
                            .spawn(panel(
                                &t,
                                Node {
                                    width: Val::Px(100.0),
                                    flex_direction: FlexDirection::Column,
                                    align_items: AlignItems::Center,
                                    padding: UiRect::all(Val::Px(8.0)),
                                    ..default()
                                },
                            ))
                            .with_children(|p| spawn_density_graph(p, &t));
                        bottom
                            .spawn((
                                DifficultyFocusRegion,
                                Node {
                                    flex_grow: 1.0,
                                    flex_direction: FlexDirection::Column,
                                    border: UiRect::all(Val::Px(1.0)),
                                    padding: UiRect::all(Val::Px(3.0)),
                                    ..default()
                                },
                                BorderColor::all(t.stage_panel_border),
                                UiTransform::default(),
                            ))
                            .with_children(|p| spawn_difficulty_grid(p, &t));
                    });

                    // ---- right: song wheel container (rows spawned separately)
                    root.spawn((
                        SongWheel,
                        Node {
                            position_type: PositionType::Absolute,
                            left: Val::Percent(51.0),
                            right: Val::Px(16.0),
                            top: Val::Px(WHEEL_TOP),
                            bottom: Val::Px(WHEEL_BOTTOM),
                            // Clip only vertically: rows scroll off the
                            // top/bottom, but the arc bulges the selected
                            // row leftward and must not be horizontally
                            // clipped (else its jacket gets cut off).
                            overflow: Overflow::clip_y(),
                            border: UiRect::all(Val::Px(1.0)),
                            ..default()
                        },
                        BorderColor::all(t.stage_panel_border),
                    ))
                    .with_children(|wheel| {
                        spawn_wheel_rows(
                            wheel,
                            &selection_state,
                            selection.folder,
                            &db,
                            &assets,
                            &t,
                            &filters,
                        );
                    });

                    let mut prompts = PromptBarBundle::new(song_select_prompt_spec(*focus));
                    prompts.node.position_type = PositionType::Absolute;
                    prompts.node.bottom = Val::Px(0.0);
                    prompts.node.left = Val::Px(0.0);
                    root.spawn((
                        SongSelectPromptBar,
                        prompts,
                        UiTransform::default(),
                        EnterChoreo::slide(Vec2::new(0.0, 34.0), 0.0, 200.0),
                    ));
                });
        });
}

/// Representative chart for a folder's wheel row: the highest-dlevel
/// chart present (falls back to the first). Returns the `db.songs`
/// index, or `None` for an empty folder.
fn folder_display_chart(folder: &SongFolderView, db: &SongDb) -> Option<usize> {
    folder
        .chart_indices
        .iter()
        .copied()
        .filter(|idx| db.songs.get(*idx).is_some())
        .max_by_key(|idx| db.songs[*idx].dlevel.unwrap_or(0))
        .or_else(|| folder.chart_indices.first().copied())
}

/// The small, bounded slice of rows needed to cover the visible wheel arc.
fn wheel_window(selected: usize, len: usize) -> Range<usize> {
    let radius = VISIBLE_HALF as usize + 2;
    let capacity = (radius * 2 + 1).min(len);
    let start = selected
        .saturating_sub(radius)
        .min(len.saturating_sub(capacity));
    start..start + capacity
}

/// Spawn only the bounded window of folders around the selection. Positions
/// are written every frame by `wheel_layout_system`; row indices stay absolute.
fn spawn_wheel_rows(
    wheel: &mut ChildSpawnerCommands,
    selection_state: &SongSelectSelection,
    selected: usize,
    db: &SongDb,
    assets: &AssetServer,
    t: &Theme,
    filters: &DiscoveryFilters,
) {
    if selection_state.visible.is_empty() {
        wheel.spawn((
            SongWheelContent,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(60.0),
                top: Val::Px(280.0),
                padding: UiRect::all(Val::Px(16.0)),
                ..default()
            },
            BackgroundColor(t.stage_panel_bg),
            Text::new(empty_result_text(
                filters,
                &game_settings::pages::library::resolved_library_root(db),
            )),
            Theme::font(16.0),
            dtx_ui::SemanticText(dtx_ui::TypographyRole::Body),
            TextColor(t.text_secondary),
        ));
        return;
    }
    let range = wheel_window(selected, selection_state.visible.len());
    for (i, folder) in selection_state
        .visible
        .iter()
        .enumerate()
        .skip(range.start)
        .take(range.len())
    {
        wheel
            .spawn((
                SongWheelContent,
                WheelRow { index: i },
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Percent(92.0),
                    height: Val::Px(dtx_ui::widget::song_wheel::ROW_H),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(12.0),
                    padding: UiRect::horizontal(Val::Px(14.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
                BackgroundColor(t.stage_panel_bg),
                BorderColor::all(t.stage_panel_border),
                BoxShadow::new(
                    Color::NONE,
                    Val::Px(0.0),
                    Val::Px(0.0),
                    Val::Px(0.0),
                    Val::Px(0.0),
                ),
                Visibility::Hidden,
            ))
            .with_children(|row| {
                // Jacket thumbnail (or tinted placeholder).
                let display = folder_display_chart(folder, db).and_then(|i| db.songs.get(i));
                let jacket_image = display
                    .and_then(|s| s.preimage_path.as_ref())
                    .map(|p| load_jacket(assets, p))
                    .unwrap_or_default();
                row.spawn((
                    WheelRowJacket,
                    Node {
                        width: Val::Px(58.0),
                        height: Val::Px(58.0),
                        ..default()
                    },
                    BackgroundColor(t.stage_panel_border),
                    ImageNode {
                        image: jacket_image,
                        ..default()
                    },
                ));
                // Right column: skill+bar row, then title.
                row.spawn(Node {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    row_gap: Val::Px(4.0),
                    ..default()
                })
                .with_children(|col| {
                    let (skill, ach) = display
                        .map(|s| {
                            let ini = dtx_scoring::score_ini::score_ini_path(&s.path);
                            let skill_rate = dtx_scoring::score_ini::read_best_skill(&ini)
                                .map(|b| b.performance_skill() as f32)
                                .unwrap_or(0.0);
                            (
                                crate::chart_stats::skill_points(s.dlevel, skill_rate),
                                skill_rate,
                            )
                        })
                        .unwrap_or((0.0, 0.0));
                    // Skill number + progress bar on one line.
                    col.spawn(Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(10.0),
                        ..default()
                    })
                    .with_children(|line| {
                        line.spawn((
                            WheelRowSkill,
                            Text::new(crate::chart_stats::row_skill_text(skill)),
                            Theme::font(15.0),
                            dtx_ui::SemanticText(dtx_ui::TypographyRole::Label),
                            TextColor(t.select_yellow),
                        ));
                        // Progress-bar track.
                        line.spawn((
                            Node {
                                flex_grow: 1.0,
                                height: Val::Px(6.0),
                                border: UiRect::all(Val::Px(1.0)),
                                ..default()
                            },
                            BackgroundColor(Color::NONE),
                            BorderColor::all(t.stage_panel_border),
                        ))
                        .with_children(|track| {
                            track.spawn((
                                WheelRowBar,
                                Node {
                                    width: Val::Percent(crate::chart_stats::bar_fill_pct(ach)),
                                    height: Val::Percent(100.0),
                                    ..default()
                                },
                                BackgroundColor(t.select_yellow),
                            ));
                        });
                    });
                    col.spawn((
                        WheelRowTitle,
                        Text::new(folder.title.clone()),
                        Theme::font(18.0),
                        dtx_ui::SemanticText(dtx_ui::TypographyRole::Body),
                        TextColor(t.text_primary),
                    ));
                });
            });
    }
}

/// Spawn the (initially empty) import-notice line for [`sync_import_notice`].
fn spawn_import_notice(mut commands: Commands, theme: Res<ThemeResource>) {
    commands.spawn((
        SongSelectEntity,
        ImportNoticeText,
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(60.0),
            bottom: Val::Px(96.0),
            max_width: Val::Px(720.0),
            ..default()
        },
        Text::new(String::new()),
        Theme::font(14.0),
        dtx_ui::SemanticText(dtx_ui::TypographyRole::Hint),
        TextColor(theme.0.text_secondary),
    ));
}

/// Mirror the newest library notice (import start/result, rejected drops)
/// onto Song Select. Text and color writes are equality-guarded: unconditional
/// per-frame writes re-shape text and leak glyph atlases (see the convention
/// in dtx-ui `typography.rs`).
fn sync_import_notice(
    library: Option<Res<game_settings::pages::library::LibraryPageState>>,
    theme: Res<ThemeResource>,
    mut labels: Query<(&mut Text, &mut TextColor), With<ImportNoticeText>>,
) {
    use game_settings::pages::library_import::LibraryNoticeTone;
    let Some(library) = library else {
        return;
    };
    let Ok((mut text, mut color)) = labels.single_mut() else {
        return;
    };
    let (latest, tone) = library
        .notices
        .last()
        .map(|notice| (notice.text.as_str(), notice.tone))
        .unwrap_or(("", LibraryNoticeTone::Success));
    let t = theme.0;
    let target = match tone {
        LibraryNoticeTone::Success => t.clear_green,
        LibraryNoticeTone::Warning => t.select_yellow,
        LibraryNoticeTone::Error => t.judgment_miss,
    };
    if text.0 != latest {
        latest.clone_into(&mut text.0);
    }
    if color.0 != target {
        color.0 = target;
    }
}

fn empty_result_text(filters: &DiscoveryFilters, song_dir: &Path) -> String {
    if filters == &DiscoveryFilters::default() {
        format!(
            "No songs found. Drop a .zip or .7z song archive anywhere in this window to import,\nor add song folders under {} and rescan in Settings > Library.",
            song_dir.display()
        )
    } else {
        format!(
            "no results for {}\npress Ctrl+0 to reset filters, or adjust search",
            filters.active_description()
        )
    }
}

/// Drive the wheel spring toward the selected index and lay out rows.
/// The selected row's yellow glow pulses in time with the previewed
/// song's BPM (audio-reactive, spec 2026-07-05). Under reduced motion the
/// wheel snaps straight to the target (selection still lands instantly) and
/// the glow holds steady; all per-frame writes are equality-guarded so a
/// settled wheel marks nothing `Changed`.
#[allow(clippy::too_many_arguments)]
fn wheel_layout_system(
    time: Res<Time>,
    selection: Res<Selection>,
    selection_state: Res<SongSelectSelection>,
    db: Res<SongDb>,
    theme: Res<ThemeResource>,
    policy: Option<Res<dtx_ui::AccessibilityPolicy>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut spring: ResMut<WheelSpring>,
    mut phase: Local<f32>,
    mut rows: Query<(
        &WheelRow,
        &mut Node,
        &mut Visibility,
        &mut BorderColor,
        &mut BoxShadow,
        &mut BackgroundColor,
    )>,
) {
    let t = theme.0;
    let reduced = policy
        .as_deref()
        .is_some_and(|policy| policy.motion_decision() == dtx_ui::MotionDecision::Reduced);
    let target = selection.folder as f32;
    if spring.0.target != target {
        spring.0.set_target(target);
    }
    if !spring.0.settled() {
        if reduced {
            // Snap: the selection change itself must land instantly; only the
            // decorative spring is dropped.
            spring.0.value = target;
            spring.0.velocity = 0.0;
        } else {
            spring.0.tick(time.delta_secs());
        }
    }
    let center = spring.0.value;

    // Advance the beat phase using the selected chart's BPM; frozen at the
    // glow baseline under reduced motion.
    let glow = if reduced {
        0.30
    } else {
        let bpm = selection
            .chart_index(&selection_state)
            .and_then(|i| db.songs.get(i))
            .and_then(|s| s.bpm)
            .unwrap_or(120.0)
            .max(1.0);
        *phase = (*phase + time.delta_secs() * bpm / 60.0).rem_euclid(1.0);
        0.30 + 0.25 * (1.0 - *phase).powi(2)
    };

    // Wheel container height in REF units (stage stretches to the
    // window, wheel stretches between its top/bottom anchors).
    let wheel_h = windows
        .single()
        .map(|w| stage_metrics(w.width(), w.height()).1.y)
        .unwrap_or(REF_HEIGHT)
        - WHEEL_TOP
        - WHEEL_BOTTOM;
    for (row, mut node, mut vis, mut border, mut shadow, mut bg) in &mut rows {
        let offset = row.index as f32 - center;
        if offset.abs() > (VISIBLE_HALF as f32 + 1.0) {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        vis.set_if_neq(Visibility::Visible);
        let g = row_geometry(offset);
        let top = Val::Px(wheel_h / 2.0 + g.center_y - g.height / 2.0);
        let left = Val::Px(g.indent);
        let height = Val::Px(g.height);
        if node.top != top {
            node.top = top;
        }
        if node.left != left {
            node.left = left;
        }
        if node.height != height {
            node.height = height;
        }
        let selected = offset.abs() < 0.5;
        if selected {
            let want_border = BorderColor::all(t.select_yellow);
            if *border != want_border {
                *border = want_border;
            }
            let want_shadow = BoxShadow::new(
                t.select_yellow.with_alpha(glow),
                Val::Px(0.0),
                Val::Px(0.0),
                Val::Px(2.0),
                Val::Px(14.0),
            );
            if *shadow != want_shadow {
                *shadow = want_shadow;
            }
        } else if *border != BorderColor::all(t.stage_panel_border) {
            // Border color proxies the whole unselected style (it is always
            // written together with the cleared shadow), so an already
            // unselected row writes nothing.
            set_panel_selected(&t, false, &mut border, &mut shadow);
        }
        let want_bg = t.stage_panel_bg.with_alpha(0.93 * g.alpha);
        if bg.0 != want_bg {
            bg.0 = want_bg;
        }
    }
}

/// Push selection → difficulty grid, skill/bpm badges, sort chip.
fn update_left_cluster(
    selection: Res<Selection>,
    selection_state: Res<SongSelectSelection>,
    db: Res<SongDb>,
    mut grid: ResMut<DifficultyGridData>,
    mut badge_texts: Query<(&BadgeValueText, &mut Text)>,
    mut sort_chip: Query<&mut Text, (With<SortChipText>, Without<BadgeValueText>)>,
    mut artist_text: Query<
        &mut Text,
        (
            With<SelectedArtistText>,
            Without<BadgeValueText>,
            Without<SortChipText>,
        ),
    >,
    store: Res<ScoreStoreResource>,
    mut history: ResMut<PlayHistoryData>,
) {
    if !selection.is_changed() && !selection_state.is_changed() {
        return;
    }
    // difficulty grid
    let mut data = DifficultyGridData::default();
    let mut selected_tier = selection.difficulty as usize;
    if let Some(folder) = selection_state.visible.get(selection.folder) {
        let set_difficulties = read_set_def_difficulties(&folder.folder);
        for (slot_i, chart_idx) in folder.chart_indices.iter().enumerate().take(GRID_MAX_SLOTS) {
            let Some(song) = db.songs.get(*chart_idx) else {
                continue;
            };
            let tier = resolve_difficulty_slot(&set_difficulties, &song.path, slot_i as u8)
                .min(GRID_MAX_SLOTS - 1);
            if slot_i == selection.difficulty as usize {
                selected_tier = tier;
            }
            let ini = dtx_scoring::score_ini::score_ini_path(&song.path);
            let best = dtx_scoring::score_ini::read_best(&ini);
            data.slots[tier] = DifficultySlot {
                present: true,
                label: format!(
                    "DRUM · {}",
                    SongFolderView::difficulty_label_for(&song.path, slot_i as u8)
                ),
                level: song.dlevel.map(dtx_core::display_dlevel),
                achievement: best.as_ref().map(|b| b.achievement_pct()),
                rank: best.as_ref().map(|b| b.rank.clone()),
            };
        }
    }
    data.selected = selected_tier;
    *grid = data;

    // skill + bpm badges
    let (skill, bpm) = selection
        .chart_index(&selection_state)
        .and_then(|i| db.songs.get(i))
        .map(|song| {
            let ini = dtx_scoring::score_ini::score_ini_path(&song.path);
            let skill_rate = dtx_scoring::score_ini::read_best_skill(&ini)
                .map(|b| b.performance_skill() as f32)
                .unwrap_or(0.0);
            (
                crate::chart_stats::skill_points(song.dlevel, skill_rate),
                song.bpm.unwrap_or(0.0),
            )
        })
        .unwrap_or((0.0, 0.0));
    for (badge, mut text) in &mut badge_texts {
        *text = Text::new(if badge.decimals {
            format!("{skill:.2}")
        } else if bpm > 0.0 {
            format!("{}", bpm.round() as i32)
        } else {
            "---".into()
        });
    }
    for mut text in &mut sort_chip {
        *text = Text::new(format!(
            "SORT: {}",
            match selection_state.sort_mode {
                SortMode::Default => "DEFAULT",
                SortMode::ByTitle => "TITLE",
                SortMode::ByArtist => "ARTIST",
            }
        ));
    }

    let artist = selection_state
        .visible
        .get(selection.folder)
        .map(|f| f.artist.clone())
        .unwrap_or_default();
    for mut text in &mut artist_text {
        *text = Text::new(artist.clone());
    }

    // play history for the selected chart, best score first
    let rows: Vec<HistoryRow> = selection
        .chart_index(&selection_state)
        .and_then(|i| db.songs.get(i))
        .map(|song| {
            store
                .history_for_path(&song.path, HISTORY_MAX_ROWS)
                .into_iter()
                .map(|e| HistoryRow {
                    rank: match e.rank {
                        dtx_scoring::Rank::Unknown => "--".into(),
                        ref r => r.to_string(),
                    },
                    score: e.score,
                    achievement_pct: e.achievement_pct(),
                    played_at: format_unix_played_at(e.played_at),
                    no_fail: e.no_fail,
                })
                .collect()
        })
        .unwrap_or_default();
    history.rows = rows;
}

/// Write grid slot data into the widget's text/border entities.
fn render_difficulty_grid(
    grid: Res<DifficultyGridData>,
    theme: Res<ThemeResource>,
    mut panels: Query<
        (
            &DifficultySlotPanel,
            &mut BorderColor,
            &mut BoxShadow,
            &mut BackgroundColor,
        ),
        Without<DifficultySlotLabel>,
    >,
    mut labels: Query<
        (&DifficultySlotLabel, &mut Text, &mut BackgroundColor),
        (
            Without<DifficultySlotLevel>,
            Without<DifficultySlotScore>,
            Without<DifficultySlotPanel>,
        ),
    >,
    mut levels: Query<
        (&DifficultySlotLevel, &mut Text, &mut TextColor),
        (Without<DifficultySlotLabel>, Without<DifficultySlotScore>),
    >,
    mut scores: Query<
        (&DifficultySlotScore, &mut Text),
        (Without<DifficultySlotLabel>, Without<DifficultySlotLevel>),
    >,
) {
    if !grid.is_changed() {
        return;
    }
    let t = theme.0;
    for (panel, mut border, mut shadow, mut bg) in &mut panels {
        let slot = &grid.slots[panel.0];
        let selected = slot.present && panel.0 == grid.selected;
        set_panel_selected(&t, selected, &mut border, &mut shadow);
        bg.0 = if slot.present {
            t.stage_panel_bg
        } else {
            t.stage_panel_bg.with_alpha(0.35)
        };
    }
    for (label, mut text, mut bg) in &mut labels {
        let slot = &grid.slots[label.0];
        *text = Text::new(slot.label.clone());
        let base = t.difficulty_color(label.0 as u8);
        bg.0 = if slot.present {
            base
        } else {
            base.with_alpha(0.3)
        };
    }
    for (level, mut text, mut color) in &mut levels {
        let slot = &grid.slots[level.0];
        *text = Text::new(level_text(slot.level));
        color.0 = if slot.present {
            t.text_primary
        } else {
            t.text_primary.with_alpha(0.3)
        };
    }
    for (score, mut text) in &mut scores {
        *text = Text::new(score_text(&grid.slots[score.0]));
    }
}

/// Write play-history rows into the panel's text entities. Top row
/// (best score) gets the selection yellow; the empty-state label
/// shows only when there are no rows.
fn render_play_history(
    data: Res<PlayHistoryData>,
    theme: Res<ThemeResource>,
    mut rows: Query<(&HistoryRowText, &mut Text, &mut TextColor)>,
    mut empty: Query<&mut Node, (With<HistoryEmptyText>, Without<HistoryRowText>)>,
) {
    if !data.is_changed() {
        return;
    }
    let t = theme.0;
    for (row, mut text, mut color) in &mut rows {
        match data.rows.get(row.0) {
            Some(r) => {
                *text = Text::new(history_row_line(r));
                color.0 = if row.0 == 0 {
                    t.select_yellow
                } else {
                    t.text_primary
                };
            }
            None => *text = Text::new(""),
        }
    }
    for mut node in &mut empty {
        node.display = if data.rows.is_empty() {
            Display::Flex
        } else {
            Display::None
        };
    }
}

/// When `SongSelectSelection.visible` changes (sort/search/rescan),
/// despawn the wheel content and respawn from the new list.
fn respawn_wheel_on_change(
    mut commands: Commands,
    selection_state: Res<SongSelectSelection>,
    selection: Res<Selection>,
    db: Res<SongDb>,
    assets: Res<AssetServer>,
    theme: Res<ThemeResource>,
    filters: Res<DiscoveryFilters>,
    wheel: Query<Entity, With<SongWheel>>,
    content: Query<Entity, With<SongWheelContent>>,
    rows: Query<&WheelRow>,
) {
    let desired = wheel_window(selection.folder, selection_state.visible.len());
    let (count, first, last) = rows.iter().map(|row| row.index).fold(
        (0, None, None),
        |(count, first, last), index| {
            (
                count + 1,
                Some(first.map_or(index, |value: usize| value.min(index))),
                Some(last.map_or(index, |value: usize| value.max(index))),
            )
        },
    );
    let rows_match = if desired.is_empty() {
        count == 0
    } else {
        first == Some(desired.start)
            && last == desired.end.checked_sub(1)
            && count == desired.len()
    };
    if !selection_state.is_changed() && (!selection.is_changed() || rows_match) {
        return;
    }
    let Ok(wheel_entity) = wheel.single() else {
        return;
    };
    for entity in &content {
        commands.entity(entity).despawn();
    }
    let t = theme.0;
    commands.entity(wheel_entity).with_children(|w| {
        spawn_wheel_rows(
            w,
            &selection_state,
            selection.folder,
            &db,
            &assets,
            &t,
            &filters,
        );
    });
}

#[cfg(test)]
fn format_song_detail(song: &dtx_library::SongInfo) -> String {
    let mut detail = format!(
        "Title:  {}\nArtist: {}\nBPM:    {}\nLevel:  {}\nNotes:  {}",
        song.title,
        song.artist,
        song.bpm
            .map(|v| format!("{v}"))
            .unwrap_or_else(|| "?".into()),
        song.dlevel
            .map(|v| v.to_string())
            .unwrap_or_else(|| "?".into()),
        song.notes_total(),
    );
    // BocuD-compatible best score, read from <chart>.score.ini if present.
    let ini_path = dtx_scoring::score_ini::score_ini_path(&song.path);
    if let Some(best) = dtx_scoring::score_ini::read_best(&ini_path) {
        detail.push_str(&format!(
            "\nBest:   {} ({})  x{}",
            best.score, best.rank, best.max_combo
        ));
    }
    detail
}

/// Explicit focus regions shared by keyboard, current pad actions, and mouse.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum SongSelectFocus {
    /// Song wheel/list.
    #[default]
    Songs,
    /// Difficulty ladder for the highlighted song.
    Difficulty,
}

impl SongSelectFocus {
    fn on_keyboard_verb(self, verb: game_shell::SystemVerb) -> Self {
        use game_shell::SystemVerb;
        match (self, verb) {
            // Router-delivered keyboard arrows arrive as NavigateLeft/Right
            // (song select is not an edit context); Decrease/Increase kept
            // for legacy writers.
            (Self::Songs, SystemVerb::Decrease | SystemVerb::NavigateLeft) => Self::Difficulty,
            (Self::Difficulty, SystemVerb::Increase | SystemVerb::NavigateRight) => Self::Songs,
            (Self::Difficulty, SystemVerb::Back) => Self::Songs,
            _ => self,
        }
    }

    fn on_pad_verb(self, verb: game_shell::SystemVerb) -> Self {
        use game_shell::SystemVerb;
        match (self, verb) {
            (Self::Songs, SystemVerb::Confirm) => Self::Difficulty,
            (Self::Difficulty, SystemVerb::Back) => Self::Songs,
            _ => self,
        }
    }
}

fn reset_song_select_focus(mut focus: ResMut<SongSelectFocus>) {
    *focus = SongSelectFocus::Songs;
}

fn song_select_prompt_spec(focus: SongSelectFocus) -> PromptSpec {
    let keyboard = PromptDevices::KEYBOARD;
    let midi = PromptDevices::MIDI_KIT;
    let mouse = PromptDevices::MOUSE;
    let mut actions = vec![
        PromptAction::new(
            "Select",
            [
                PromptTrigger::Verb(SystemVerb::NavigateLeft),
                PromptTrigger::Verb(SystemVerb::NavigateRight),
            ],
        )
        .with_devices(keyboard),
        PromptAction::new(
            "Change",
            [
                PromptTrigger::Verb(SystemVerb::NavigateUp),
                PromptTrigger::Verb(SystemVerb::NavigateDown),
            ],
        )
        .with_devices(keyboard),
        PromptAction::new("Ready", [PromptTrigger::Verb(SystemVerb::Confirm)])
            .with_devices(keyboard),
        PromptAction::new("Practice", [PromptTrigger::ShiftVerb(SystemVerb::Confirm)])
            .with_devices(keyboard),
        PromptAction::new("Sort", [PromptTrigger::Verb(SystemVerb::NextTab)])
            .with_devices(keyboard),
        PromptAction::new("Back", [PromptTrigger::Verb(SystemVerb::Back)]).with_devices(keyboard),
    ];
    actions.extend(match focus {
        SongSelectFocus::Songs => vec![
            PromptAction::new(
                "Move",
                [
                    PromptTrigger::Verb(SystemVerb::NavigateUp),
                    PromptTrigger::Verb(SystemVerb::NavigateDown),
                ],
            )
            .with_devices(midi),
            PromptAction::new("Difficulty", [PromptTrigger::Verb(SystemVerb::Confirm)])
                .with_devices(midi),
            PromptAction::new("Sort", [PromptTrigger::Verb(SystemVerb::NextTab)])
                .with_devices(midi),
            PromptAction::new("Title", [PromptTrigger::Verb(SystemVerb::Back)]).with_devices(midi),
        ],
        SongSelectFocus::Difficulty => vec![
            PromptAction::new(
                "Change",
                [
                    PromptTrigger::Verb(SystemVerb::NavigateUp),
                    PromptTrigger::Verb(SystemVerb::NavigateDown),
                ],
            )
            .with_devices(midi),
            PromptAction::new("Ready", [PromptTrigger::Verb(SystemVerb::Confirm)])
                .with_devices(midi),
            PromptAction::new("Sort", [PromptTrigger::Verb(SystemVerb::NextTab)])
                .with_devices(midi),
            PromptAction::new("Songs", [PromptTrigger::Verb(SystemVerb::Back)]).with_devices(midi),
        ],
    });
    actions.extend([
        PromptAction::new("Focus", [PromptTrigger::Mouse(MouseGesture::Click)]).with_devices(mouse),
        PromptAction::new("Change", [PromptTrigger::Mouse(MouseGesture::Wheel)])
            .with_devices(mouse),
        PromptAction::new("Sort", [PromptTrigger::Mouse(MouseGesture::Click)]).with_devices(mouse),
    ]);
    PromptSpec::new(actions)
}

#[derive(Component)]
struct SongSelectPromptBar;

fn sync_song_select_prompt(
    focus: Res<SongSelectFocus>,
    mut bars: Query<&mut PromptBar, With<SongSelectPromptBar>>,
) {
    if !focus.is_changed() {
        return;
    }
    let spec = song_select_prompt_spec(*focus);
    for mut bar in &mut bars {
        if bar.spec != spec {
            bar.spec = spec.clone();
        }
    }
}

fn install_song_select_pointer_targets(
    mut commands: Commands,
    rows: Query<Entity, Added<WheelRow>>,
    difficulties: Query<Entity, Added<DifficultySlotPanel>>,
) {
    for entity in &rows {
        commands
            .entity(entity)
            .queue_silenced(bevy::ecs::system::entity_command::insert(
                Button,
                bevy::ecs::bundle::InsertMode::Replace,
            ));
    }
    for entity in &difficulties {
        commands
            .entity(entity)
            .queue_silenced(bevy::ecs::system::entity_command::insert(
                Button,
                bevy::ecs::bundle::InsertMode::Replace,
            ));
    }
}

fn difficulty_ordinal_for_slot(
    selection: &Selection,
    selection_state: &SongSelectSelection,
    db: &SongDb,
    slot: usize,
) -> Option<u8> {
    let folder = selection_state.visible.get(selection.folder)?;
    let set_difficulties = read_set_def_difficulties(&folder.folder);
    folder
        .chart_indices
        .iter()
        .enumerate()
        .find_map(|(ordinal, chart_index)| {
            let song = db.songs.get(*chart_index)?;
            (resolve_difficulty_slot(&set_difficulties, &song.path, ordinal as u8) == slot)
                .then_some(ordinal as u8)
        })
}

fn open_song_ready(
    mode: crate::song_ready::ReadyMode,
    selection: &Selection,
    selection_state: &SongSelectSelection,
    db: &SongDb,
    ready: &mut crate::song_ready::SongReadyState,
    draft: &mut crate::song_ready::ReadyConfigDraft,
) -> bool {
    if selection
        .chart_index(selection_state)
        .and_then(|chart_index| db.songs.get(chart_index))
        .is_none()
    {
        return false;
    }
    draft.config = dtx_config::load(&dtx_config::default_path());
    ready.open(mode);
    true
}

#[allow(clippy::too_many_arguments)]
fn song_select_pointer_input(
    mut wheel_events: MessageReader<bevy::input::mouse::MouseWheel>,
    mut mouse_intents: MessageWriter<MouseIntent>,
    rows: Query<(&Interaction, &WheelRow), Changed<Interaction>>,
    row_hover: Query<&Interaction, With<WheelRow>>,
    difficulties: Query<(&Interaction, &DifficultySlotPanel), Changed<Interaction>>,
    difficulty_hover: Query<&Interaction, With<DifficultySlotPanel>>,
    sort_chips: Query<&Interaction, (With<SortChip>, Changed<Interaction>)>,
    mut focus: ResMut<SongSelectFocus>,
    mut selection: ResMut<Selection>,
    mut selection_state: ResMut<SongSelectSelection>,
    db: Res<SongDb>,
    mut ready: ResMut<crate::song_ready::SongReadyState>,
    mut draft: ResMut<crate::song_ready::ReadyConfigDraft>,
    capture: Res<crate::song_ready::ReadyActionCapture>,
) {
    if ready.layer != crate::song_ready::SongReadyLayer::Closed || capture.0 {
        wheel_events.clear();
        return;
    }
    let mut mouse_intent = false;
    // SORT chip click: same effect as the Tab / `NextTab` verb arm in
    // `song_select_nav_consumer`.
    for interaction in &sort_chips {
        if *interaction == Interaction::Pressed {
            mouse_intent = true;
            selection_state.sort_mode = selection_state.sort_mode.next();
            selection_state.dirty = true;
        }
    }
    for (interaction, row) in &rows {
        if *interaction == Interaction::Pressed {
            mouse_intent = true;
            if row.index == selection.folder {
                open_song_ready(
                    crate::song_ready::ReadyMode::Normal,
                    &selection,
                    &selection_state,
                    &db,
                    &mut ready,
                    &mut draft,
                );
            } else {
                selection.folder = row.index;
                selection.clamp_to_visible(&selection_state);
            }
            *focus = SongSelectFocus::Songs;
        } else if *interaction == Interaction::Hovered {
            *focus = SongSelectFocus::Songs;
        }
    }
    for (interaction, slot) in &difficulties {
        if *interaction == Interaction::Pressed {
            if let Some(ordinal) =
                difficulty_ordinal_for_slot(&selection, &selection_state, &db, slot.0)
            {
                mouse_intent = true;
                selection.difficulty = ordinal;
                *focus = SongSelectFocus::Difficulty;
            }
        } else if *interaction == Interaction::Hovered {
            *focus = SongSelectFocus::Difficulty;
        }
    }

    let wheel_hovered = row_hover
        .iter()
        .any(|interaction| *interaction == Interaction::Hovered);
    let difficulty_hovered = difficulty_hover
        .iter()
        .any(|interaction| *interaction == Interaction::Hovered);
    for event in wheel_events.read() {
        let delta = if event.y > 0.0 {
            -1
        } else if event.y < 0.0 {
            1
        } else {
            0
        };
        if delta == 0 {
            continue;
        }
        if difficulty_hovered {
            mouse_intent = true;
            if delta > 0 {
                selection.difficulty = selection.difficulty.saturating_sub(1);
            } else if let Some(folder) = selection_state.visible.get(selection.folder)
                && folder.difficulty_count() > 0
            {
                selection.difficulty =
                    (selection.difficulty + 1).min((folder.difficulty_count() - 1) as u8);
            }
            *focus = SongSelectFocus::Difficulty;
        } else if wheel_hovered {
            mouse_intent = true;
            if delta < 0 {
                selection.folder = selection.folder.saturating_sub(1);
            } else if !selection_state.visible.is_empty() {
                selection.folder = (selection.folder + 1).min(selection_state.visible.len() - 1);
            }
            selection.clamp_to_visible(&selection_state);
            *focus = SongSelectFocus::Songs;
        }
    }
    if mouse_intent {
        mouse_intents.write(MouseIntent);
    }
}

/// Hover/press feedback for the SORT chip, consistent with the other clickable
/// top-bar elements: the solid amber dims slightly while the pointer is over it.
fn sort_chip_hover_feedback(
    theme: Res<ThemeResource>,
    mut chips: Query<(&Interaction, &mut BackgroundColor), (With<SortChip>, Changed<Interaction>)>,
) {
    for (interaction, mut bg) in &mut chips {
        let want = match interaction {
            Interaction::None => theme.0.select_yellow,
            Interaction::Hovered | Interaction::Pressed => theme.0.select_yellow.with_alpha(0.8),
        };
        if bg.0 != want {
            bg.0 = want;
        }
    }
}

fn render_song_select_focus(
    focus: Res<SongSelectFocus>,
    ready: Res<crate::song_ready::SongReadyState>,
    theme: Res<ThemeResource>,
    mut labels: Query<&mut Text, With<SongSelectFocusText>>,
    mut wheel: Query<
        (&mut Node, &mut BorderColor),
        (With<SongWheel>, Without<DifficultyFocusRegion>),
    >,
    mut difficulty: Query<
        (&mut Node, &mut BorderColor, &mut UiTransform),
        (With<DifficultyFocusRegion>, Without<SongWheel>),
    >,
) {
    if !focus.is_changed() && !ready.is_changed() {
        return;
    }
    let t = theme.0;
    let active = ready.layer == crate::song_ready::SongReadyLayer::Closed;
    for mut label in &mut labels {
        label.0 = match *focus {
            SongSelectFocus::Songs => "▶ SONGS   ◁ DIFFICULTY".into(),
            SongSelectFocus::Difficulty => "SONGS ▷   ▶ DIFFICULTY".into(),
        };
    }
    for (mut node, mut border) in &mut wheel {
        let selected = active && *focus == SongSelectFocus::Songs;
        node.border = UiRect::all(Val::Px(if selected { 3.0 } else { 1.0 }));
        border.set_all(if selected {
            t.select_yellow
        } else {
            t.stage_panel_border
        });
    }
    for (mut node, mut border, mut transform) in &mut difficulty {
        let selected = active && *focus == SongSelectFocus::Difficulty;
        node.border = UiRect::all(Val::Px(if selected { 3.0 } else { 1.0 }));
        border.set_all(if selected {
            t.select_yellow
        } else {
            t.stage_panel_border
        });
        transform.scale = if selected {
            Vec2::splat(1.02)
        } else {
            Vec2::ONE
        };
    }
}

/// Raw keyboard affordances with no pad equivalent: filters.
fn song_select_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    ready: Res<crate::song_ready::SongReadyState>,
    db: Res<SongDb>,
    mut selection: ResMut<Selection>,
    mut selection_state: ResMut<SongSelectSelection>,
    mut filters: ResMut<DiscoveryFilters>,
    mut preferences: ResMut<LibraryPreferences>,
    mut random: ResMut<DiscoveryRandom>,
) {
    if ready.layer != crate::song_ready::SongReadyLayer::Closed {
        return;
    }
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    if ctrl && keys.just_pressed(KeyCode::Digit0) {
        filters.reset();
        selection_state.dirty = true;
        return;
    }
    if ctrl && keys.just_pressed(KeyCode::Digit1) {
        filters.favorites_only = !filters.favorites_only;
        selection_state.dirty = true;
        return;
    }
    if ctrl && keys.just_pressed(KeyCode::Digit2) {
        filters.unplayed_only = !filters.unplayed_only;
        selection_state.dirty = true;
        return;
    }
    if ctrl && keys.just_pressed(KeyCode::Digit3) {
        filters.recent_only = !filters.recent_only;
        selection_state.dirty = true;
        return;
    }
    if ctrl && keys.just_pressed(KeyCode::Digit4) {
        filters.near_level_only = !filters.near_level_only;
        selection_state.dirty = true;
        return;
    }
    if keys.just_pressed(KeyCode::F7)
        && let Some(chart_index) = selection.chart_index(&selection_state)
        && let Some(song) = db.songs.get(chart_index)
    {
        let favorite = preferences.toggle_favorite(&song.path);
        if let Err(error) = preferences.save() {
            warn!("SongSelect: could not save favorites: {error}");
        }
        info!(
            "SongSelect: {} {}",
            if favorite { "favorited" } else { "unfavorited" },
            song.path.display()
        );
        selection_state.dirty = true;
        return;
    }
    if ctrl && keys.just_pressed(KeyCode::KeyR) {
        let folders: Vec<usize> = (0..selection_state.visible.len()).collect();
        if let Some(folder) = random_candidate(&folders, &mut random.0) {
            // This chooses only among currently filtered, searched results.
            // Start on the easiest chart to make the random choice predictable.
            selection.folder = folder;
            selection.difficulty = 0;
        }
    }
}

/// Frame-scoped marker: Esc cleared the search this frame, so the NavAction
/// consumer must swallow exactly one keyboard `Back` (Esc clears a non-empty
/// search instead of backing out; pads unaffected).
#[derive(Resource, Debug, Default)]
pub(crate) struct SearchEscConsumed(pub bool);

/// Runs before the NavAction consumer: when Esc lands on a non-empty search
/// (and Song Ready is closed), clear the query and mark the router-delivered
/// `Back` as consumed for this frame.
pub(crate) fn search_esc_intercept(
    keys: Res<ButtonInput<KeyCode>>,
    mut selection_state: ResMut<SongSelectSelection>,
    ready: Res<crate::song_ready::SongReadyState>,
    mut consumed: ResMut<SearchEscConsumed>,
) {
    consumed.0 = false;
    if keys.just_pressed(KeyCode::Escape)
        && ready.layer == crate::song_ready::SongReadyLayer::Closed
        && esc_clears_search_first(&selection_state.search_query)
    {
        selection_state.search_query.clear();
        selection_state.dirty = true;
        consumed.0 = true;
    }
}

fn ready_mode_for_action(
    source: InputSource,
    focus: SongSelectFocus,
    verb: SystemVerb,
    coarse: bool,
) -> Option<crate::song_ready::ReadyMode> {
    match (source, focus, verb) {
        (InputSource::Keyboard, _, SystemVerb::Confirm) if coarse => {
            Some(crate::song_ready::ReadyMode::Practice)
        }
        (InputSource::Keyboard, _, SystemVerb::Confirm) => {
            Some(crate::song_ready::ReadyMode::Normal)
        }
        (InputSource::MidiKit, SongSelectFocus::Difficulty, SystemVerb::Confirm) => {
            Some(crate::song_ready::ReadyMode::Normal)
        }
        _ => None,
    }
}

pub(crate) fn song_select_nav_consumer(
    mut actions: MessageReader<NavAction>,
    mut focus: ResMut<SongSelectFocus>,
    db: Res<SongDb>,
    mut selection: ResMut<Selection>,
    mut selection_state: ResMut<SongSelectSelection>,
    mut requests: MessageWriter<TransitionRequest>,
    mut ready: ResMut<crate::song_ready::SongReadyState>,
    mut draft: ResMut<crate::song_ready::ReadyConfigDraft>,
    mut esc_consumed: ResMut<SearchEscConsumed>,
) {
    use game_shell::{InputSource, SystemVerb};
    if ready.layer != crate::song_ready::SongReadyLayer::Closed {
        actions.clear();
        return;
    }
    if selection_state.visible.is_empty() {
        actions.clear();
        return;
    }
    for action in actions.read() {
        if action.verb == SystemVerb::Back
            && action.source == InputSource::Keyboard
            && esc_consumed.0
        {
            // Esc already cleared the search this frame.
            esc_consumed.0 = false;
            continue;
        }
        if action.verb == SystemVerb::NextTab {
            selection_state.sort_mode = selection_state.sort_mode.next();
            selection_state.dirty = true;
            continue;
        }
        let (folder_step, diff_step) = match (*focus, action.verb) {
            (SongSelectFocus::Songs, SystemVerb::NavigateUp) => (-1, 0),
            (SongSelectFocus::Songs, SystemVerb::NavigateDown) => (1, 0),
            (SongSelectFocus::Difficulty, SystemVerb::NavigateUp) => (0, 1),
            (SongSelectFocus::Difficulty, SystemVerb::NavigateDown) => (0, -1),
            _ => (0, 0),
        };
        if folder_step > 0 {
            let max = selection_state.visible.len() - 1;
            selection.folder = (selection.folder + 1).min(max);
            selection.clamp_to_visible(&selection_state);
        } else if folder_step < 0 {
            selection.folder = selection.folder.saturating_sub(1);
            selection.clamp_to_visible(&selection_state);
        }
        if diff_step > 0 {
            if let Some(folder) = selection_state.visible.get(selection.folder) {
                let count = folder.difficulty_count();
                if count > 0 {
                    selection.difficulty = (selection.difficulty + 1).min((count - 1) as u8);
                }
            }
        } else if diff_step < 0 {
            selection.difficulty = selection.difficulty.saturating_sub(1);
        }

        let open_mode = ready_mode_for_action(action.source, *focus, action.verb, action.coarse);
        if let Some(mode) = open_mode
            && open_song_ready(
                mode,
                &selection,
                &selection_state,
                &db,
                &mut ready,
                &mut draft,
            )
        {
            info!(
                "SongSelect: opened Ready at difficulty {}{}",
                selection.difficulty,
                if mode == crate::song_ready::ReadyMode::Practice {
                    " [practice]"
                } else {
                    ""
                }
            );
        }

        let leaves = matches!(
            (action.source, *focus, action.verb),
            (
                InputSource::Keyboard,
                SongSelectFocus::Songs,
                SystemVerb::Back
            ) | (
                InputSource::MidiKit,
                SongSelectFocus::Songs,
                SystemVerb::Back
            )
        );
        if leaves {
            request_transition(&mut requests, AppState::Title);
        }

        *focus = match action.source {
            InputSource::Keyboard => focus.on_keyboard_verb(action.verb),
            InputSource::MidiKit => focus.on_pad_verb(action.verb),
            _ => *focus,
        };
    }
}

/// Live type-to-search: printable keys append, Backspace deletes,
/// filter recomputes immediately. Nav/hotkeys still work (arrows,
/// Enter, Tab, F-keys, Esc are not printable characters).
fn search_input(
    mut chars: MessageReader<bevy::input::keyboard::KeyboardInput>,
    mut selection_state: ResMut<SongSelectSelection>,
    ready: Res<crate::song_ready::SongReadyState>,
) {
    if ready.layer != crate::song_ready::SongReadyLayer::Closed {
        chars.clear();
        return;
    }
    use bevy::input::keyboard::Key;
    let mut changed = false;
    for ev in chars.read() {
        if !ev.state.is_pressed() {
            continue;
        }
        match &ev.logical_key {
            Key::Character(s) => {
                for c in s.chars() {
                    if c != '/' {
                        apply_search_char(&mut selection_state.search_query, c);
                        changed = true;
                    }
                }
            }
            Key::Space => {
                apply_search_char(&mut selection_state.search_query, ' ');
                changed = true;
            }
            Key::Backspace => {
                apply_search_backspace(&mut selection_state.search_query);
                changed = true;
            }
            _ => {}
        }
    }
    if changed {
        selection_state.dirty = true;
    }
}

/// Write the search field's visual state (text, caret, colors, border).
fn render_search(
    query: &str,
    theme: &Theme,
    text_q: &mut Query<(&mut Text, &mut TextColor), With<SearchText>>,
    box_q: &mut Query<(&mut BorderColor, &mut BackgroundColor), With<SearchBox>>,
) {
    let active = !query.is_empty();
    for (mut text, mut color) in text_q.iter_mut() {
        *text = Text::new(if active {
            format!("{query}█")
        } else {
            "TYPE TO SEARCH  /".to_string()
        });
        color.0 = if active {
            theme.text_primary
        } else {
            theme.text_secondary
        };
    }
    for (mut border, mut background) in box_q.iter_mut() {
        *border = BorderColor::all(if active {
            theme.accent
        } else {
            Color::NONE
        });
        background.0 = if active {
            theme.stage_panel_bg
        } else {
            Color::NONE
        };
    }
}

/// Single writer of the search field visuals: re-renders whenever the
/// query differs from what was last drawn, whatever mutated it (typing,
/// Esc-clear, screen-enter reset).
fn render_search_on_change(
    selection_state: Res<SongSelectSelection>,
    theme: Res<ThemeResource>,
    mut last: Local<Option<String>>,
    mut text_q: Query<(&mut Text, &mut TextColor), With<SearchText>>,
    mut box_q: Query<(&mut BorderColor, &mut BackgroundColor), With<SearchBox>>,
) {
    if last.as_deref() == Some(selection_state.search_query.as_str()) {
        return;
    }
    *last = Some(selection_state.search_query.clone());
    render_search(
        &selection_state.search_query,
        &theme.0,
        &mut text_q,
        &mut box_q,
    );
}

fn update_album_art_image(
    selection: Res<Selection>,
    selection_state: Res<SongSelectSelection>,
    db: Res<SongDb>,
    asset_server: Res<AssetServer>,
    mut query: Query<&mut AlbumArt, With<AlbumArtEntity>>,
) {
    if !selection.is_changed() {
        return;
    }
    let Some(chart_idx) = selection.chart_index(&selection_state) else {
        return;
    };
    let Some(song) = db.songs.get(chart_idx) else {
        return;
    };
    // Resolve the #PREIMAGE: jacket (None = fade to placeholder) and
    // hand it to the AlbumArt crossfade, which owns the entity's
    // ImageNode + BackgroundColor. No direct alpha writes here — a
    // second writer would race the 150/220ms tween.
    let image = song
        .preimage_path
        .as_ref()
        .map(|path| load_jacket(&asset_server, path));
    for mut art in &mut query {
        art.request_swap(image.clone());
    }
}

fn stop_preview_system(
    mut player: ResMut<PreviewPlayer>,
    mut instances: ResMut<Assets<AudioInstance>>,
) {
    // Align with the 300ms OutQuint screen fade (ADR-0014, dtx-ui).
    // By the time the new screen's fade-in completes, the preview is
    // silent and ready for the new BGM. (ADR-0015 Phase 4.)
    player.stop(&mut instances, 300);
    player.previous_index = None;
}

#[allow(clippy::too_many_arguments)]
fn bgm_preview_on_change(
    selection: Res<Selection>,
    selection_state: Res<SongSelectSelection>,
    db: Res<SongDb>,
    audio: Res<Audio>,
    asset_server: Res<AssetServer>,
    mut bgm: ResMut<BgmHandle>,
    mut cache: ResMut<dtx_audio::AudioHandleCache>,
    mut player: ResMut<PreviewPlayer>,
    mut instances: ResMut<Assets<AudioInstance>>,
    mut events: MessageWriter<PreviewSwapEvent>,
) {
    if !selection.is_changed() {
        return;
    }
    let Some(chart_idx) = selection.chart_index(&selection_state) else {
        info!(
            "SongSelect preview: no chart for folder={} difficulty={}",
            selection.folder, selection.difficulty
        );
        return;
    };
    let Some(song) = db.songs.get(chart_idx) else {
        info!(
            "SongSelect preview: chart_idx={} missing from SongDb",
            chart_idx
        );
        return;
    };
    info!(
        "SongSelect preview: selected folder={} difficulty={} chart_idx={} title={}",
        selection.folder, selection.difficulty, chart_idx, song.title
    );
    let cfg = dtx_config::load(&dtx_config::default_path());
    if !cfg.audio.bgm_enabled {
        player.stop(&mut instances, 0);
        return;
    }
    let Some(preview_path) = song.preview_path.clone() else {
        // No preview for this song: stop whatever's currently
        // playing so we don't leak a stale preview from a prior
        // selection. (`stop` releases the kira instance via
        // `stop_with_fade` — see PreviewPlayer docs.)
        info!("SongSelect preview: no preview path; stopping current preview");
        player.stop(&mut instances, 0);
        return;
    };

    // Clear gameplay BGM before starting preview; stale handles are no-ops.
    if bgm.instance.is_some() {
        info!("SongSelect preview: stopping stale BgmHandle before preview");
        dtx_audio::stop_bgm(&audio, &mut bgm, &mut instances);
    }
    info!(
        "SongSelect preview: request path={} loopable={}",
        preview_path.display(),
        song.preview_is_loopable
    );

    // Loop flag follows the source: #PREVIEW: file loops (short
    // clip), fallback to full BGM plays through. (ADR-0015 Q1.)
    player.set_looping(song.preview_is_loopable);
    player.set_volume(cfg.audio.master_volume * cfg.audio.bgm_volume);

    // Direction uses the folder index, not the absolute chart index.
    let direction = match player.previous_index {
        None => PreviewSwapDirection::None,
        Some(prev) if selection.folder > prev => PreviewSwapDirection::Next,
        Some(prev) if selection.folder < prev => PreviewSwapDirection::Prev,
        Some(_) => PreviewSwapDirection::None,
    };
    let source = get_or_load_audio_handle(&mut cache, &asset_server, &preview_path);
    let accepted = player.play(
        &audio,
        source,
        preview_path,
        &mut events,
        direction,
        &mut instances,
    );
    info!(
        "SongSelect preview: play accepted={} path={}",
        accepted,
        player
            .current_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "<none>".into())
    );
    if accepted {
        player.previous_index = Some(selection.folder);
    }
}

/// On SongSelect entry: dedupe the chart list into folders and clamp
/// the cursor to whatever's actually visible. Runs after
/// `ensure_song_db_loaded` (which may have just scanned the dir) and
/// before `spawn_song_select` reads `selection_state.visible`.
fn recompute_visible(
    mut sel: ResMut<SongSelectSelection>,
    db: Res<SongDb>,
    mut selection: ResMut<Selection>,
    preferences: Res<LibraryPreferences>,
    scores: Res<ScoreStoreResource>,
    filters: Res<DiscoveryFilters>,
) {
    recompute_with_discovery(
        &mut sel,
        &db,
        &mut selection,
        &preferences,
        &scores,
        &filters,
    );
}

/// On Update: re-run recompute when filters change or `db.songs` is mutated.
fn maybe_recompute_visible(
    mut sel: ResMut<SongSelectSelection>,
    db: Res<SongDb>,
    mut selection: ResMut<Selection>,
    preferences: Res<LibraryPreferences>,
    scores: Res<ScoreStoreResource>,
    filters: Res<DiscoveryFilters>,
    ready: Res<crate::song_ready::SongReadyState>,
) {
    if ready.layer != crate::song_ready::SongReadyLayer::Closed {
        return;
    }
    if sel.dirty || db.is_changed() || filters.is_changed() || preferences.is_changed() {
        recompute_with_discovery(
            &mut sel,
            &db,
            &mut selection,
            &preferences,
            &scores,
            &filters,
        );
        sel.dirty = false;
    }
}

fn recompute_with_discovery(
    sel: &mut SongSelectSelection,
    db: &SongDb,
    selection: &mut Selection,
    preferences: &LibraryPreferences,
    scores: &ScoreStoreResource,
    filters: &DiscoveryFilters,
) {
    let previous = selection
        .chart_index(sel)
        .and_then(|index| db.songs.get(index))
        .map(|song| song.path.clone());
    let allowed = filtered_indices(&db.songs, preferences, scores, filters);
    sel.recompute_filtered(&db.songs, Some(&allowed));
    if let Some(path) = previous
        && let Some((folder, difficulty)) =
            sel.visible.iter().enumerate().find_map(|(folder, view)| {
                view.chart_indices
                    .iter()
                    .position(|&index| db.songs[index].path == path)
                    .map(|difficulty| (folder, difficulty as u8))
            })
    {
        selection.folder = folder;
        selection.difficulty = difficulty;
    }
    selection.clamp_to_visible(sel);
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;
    use dtx_ui::widget::nav_legend::{PromptSpec, PromptTrigger};

    use super::*;

    #[test]
    fn wheel_window_stays_bounded_near_edges_and_in_large_libraries() {
        let capacity = VISIBLE_HALF as usize * 2 + 5;
        assert_eq!(wheel_window(0, 100), 0..capacity.min(100));
        assert_eq!(wheel_window(99, 100).end, 100);
        assert!(wheel_window(99, 100).len() <= capacity);
        assert!(wheel_window(5_000, 10_000).len() <= capacity);
        assert_eq!(wheel_window(0, 0), 0..0);
    }

    #[test]
    fn nav_context_focus_refines_owned_alternatives_and_preserves_modal() {
        let mut app = App::new();
        app.init_resource::<game_shell::NavContextStack>()
            .insert_resource(SongSelectFocus::Difficulty)
            .add_systems(Update, refine_song_select_context);
        app.world_mut()
            .resource_mut::<game_shell::NavContextStack>()
            .push(game_shell::NavContext::SongSelectSongs);
        app.update();
        assert_eq!(
            app.world().resource::<game_shell::NavContextStack>().top(),
            Some(game_shell::NavContext::SongSelectDifficulty)
        );
        app.world_mut()
            .resource_mut::<game_shell::NavContextStack>()
            .push(game_shell::NavContext::ModalDialog);
        *app.world_mut().resource_mut::<SongSelectFocus>() = SongSelectFocus::Songs;
        app.update();
        assert_eq!(
            app.world().resource::<game_shell::NavContextStack>().top(),
            Some(game_shell::NavContext::ModalDialog)
        );
    }

    fn has_trigger(spec: &PromptSpec, trigger: PromptTrigger, text: &str) -> bool {
        spec.actions
            .iter()
            .any(|action| action.text == text && action.triggers.contains(&trigger))
    }

    #[test]
    fn song_select_prompt_keeps_semantic_navigation_and_typed_accelerators() {
        let spec = song_select_prompt_spec(SongSelectFocus::Songs);
        assert!(has_trigger(
            &spec,
            PromptTrigger::Verb(SystemVerb::NavigateUp),
            "Change"
        ));
        assert!(has_trigger(
            &spec,
            PromptTrigger::Verb(SystemVerb::Confirm),
            "Ready"
        ));
        assert!(has_trigger(
            &spec,
            PromptTrigger::ShiftVerb(SystemVerb::Confirm),
            "Practice"
        ));
        assert!(has_trigger(
            &spec,
            PromptTrigger::Verb(SystemVerb::NextTab),
            "Sort"
        ));
        assert!(!has_trigger(
            &spec,
            PromptTrigger::Key(KeyCode::F5),
            "Rescan"
        ));
    }

    #[test]
    fn song_select_pointer_reports_press_and_nonzero_wheel_only() {
        let mut world = World::new();
        world.init_resource::<Messages<bevy::input::mouse::MouseWheel>>();
        world.init_resource::<Messages<game_shell::MouseIntent>>();
        world.init_resource::<SongSelectFocus>();
        world.init_resource::<Selection>();
        world.init_resource::<SongSelectSelection>();
        world.init_resource::<SongDb>();
        world.init_resource::<crate::song_ready::SongReadyState>();
        world.init_resource::<crate::song_ready::ReadyConfigDraft>();
        world.init_resource::<crate::song_ready::ReadyActionCapture>();
        let row = world
            .spawn((Interaction::Hovered, WheelRow { index: 0 }))
            .id();

        world
            .run_system_once(song_select_pointer_input)
            .expect("song select pointer system runs for hover");
        assert_eq!(
            world
                .resource_mut::<Messages<game_shell::MouseIntent>>()
                .drain()
                .count(),
            0,
        );

        world
            .resource_mut::<Messages<bevy::input::mouse::MouseWheel>>()
            .write(bevy::input::mouse::MouseWheel {
                unit: bevy::input::mouse::MouseScrollUnit::Line,
                x: 0.0,
                y: 0.0,
                window: Entity::PLACEHOLDER,
                phase: bevy::input::touch::TouchPhase::Moved,
            });
        world
            .run_system_once(song_select_pointer_input)
            .expect("song select pointer system runs for zero wheel");
        assert_eq!(
            world
                .resource_mut::<Messages<game_shell::MouseIntent>>()
                .drain()
                .count(),
            0,
        );

        world.entity_mut(row).insert(Interaction::Pressed);
        world
            .run_system_once(song_select_pointer_input)
            .expect("song select pointer system runs for press");
        assert_eq!(
            world
                .resource_mut::<Messages<game_shell::MouseIntent>>()
                .drain()
                .count(),
            1,
        );

        world.entity_mut(row).insert(Interaction::Hovered);
        world
            .resource_mut::<Messages<bevy::input::mouse::MouseWheel>>()
            .write(bevy::input::mouse::MouseWheel {
                unit: bevy::input::mouse::MouseScrollUnit::Line,
                x: 0.0,
                y: 1.0,
                window: Entity::PLACEHOLDER,
                phase: bevy::input::touch::TouchPhase::Moved,
            });
        world
            .run_system_once(song_select_pointer_input)
            .expect("song select pointer system runs for nonzero wheel");
        assert_eq!(
            world
                .resource_mut::<Messages<game_shell::MouseIntent>>()
                .drain()
                .count(),
            1,
        );
    }

    #[test]
    fn sort_chip_click_cycles_sort_like_tab() {
        let mut world = World::new();
        world.init_resource::<Messages<bevy::input::mouse::MouseWheel>>();
        world.init_resource::<Messages<game_shell::MouseIntent>>();
        world.init_resource::<SongSelectFocus>();
        world.init_resource::<Selection>();
        world.init_resource::<SongSelectSelection>();
        world.init_resource::<SongDb>();
        world.init_resource::<crate::song_ready::SongReadyState>();
        world.init_resource::<crate::song_ready::ReadyConfigDraft>();
        world.init_resource::<crate::song_ready::ReadyActionCapture>();
        let chip = world.spawn((Interaction::Hovered, SortChip)).id();

        // Hover alone must not sort or report intent.
        world
            .run_system_once(song_select_pointer_input)
            .expect("pointer system runs for chip hover");
        assert_eq!(
            world.resource::<SongSelectSelection>().sort_mode,
            SortMode::default(),
        );

        // Click cycles the sort mode exactly like the Tab / NextTab verb path
        // and reports mouse intent for the prompt-source switch.
        world.entity_mut(chip).insert(Interaction::Pressed);
        world
            .run_system_once(song_select_pointer_input)
            .expect("pointer system runs for chip press");
        let state = world.resource::<SongSelectSelection>();
        assert_eq!(state.sort_mode, SortMode::default().next());
        assert!(state.dirty, "sort change must trigger recompute");
        assert_eq!(
            world
                .resource_mut::<Messages<game_shell::MouseIntent>>()
                .drain()
                .count(),
            1,
        );
    }

    #[test]
    fn song_select_wheel_over_empty_space_does_not_report_mouse_intent() {
        let mut world = World::new();
        world.init_resource::<Messages<bevy::input::mouse::MouseWheel>>();
        world.init_resource::<Messages<game_shell::MouseIntent>>();
        world.init_resource::<SongSelectFocus>();
        world.init_resource::<Selection>();
        world.init_resource::<SongSelectSelection>();
        world.init_resource::<SongDb>();
        world.init_resource::<crate::song_ready::SongReadyState>();
        world.init_resource::<crate::song_ready::ReadyConfigDraft>();
        world.init_resource::<crate::song_ready::ReadyActionCapture>();
        world
            .resource_mut::<Messages<bevy::input::mouse::MouseWheel>>()
            .write(bevy::input::mouse::MouseWheel {
                unit: bevy::input::mouse::MouseScrollUnit::Line,
                x: 0.0,
                y: 1.0,
                window: Entity::PLACEHOLDER,
                phase: bevy::input::touch::TouchPhase::Moved,
            });

        world
            .run_system_once(song_select_pointer_input)
            .expect("song select pointer system runs for empty-space wheel");

        assert_eq!(
            world
                .resource_mut::<Messages<game_shell::MouseIntent>>()
                .drain()
                .count(),
            0,
        );
    }

    #[test]
    fn song_select_empty_difficulty_press_does_not_report_mouse_intent() {
        let mut world = World::new();
        world.init_resource::<Messages<bevy::input::mouse::MouseWheel>>();
        world.init_resource::<Messages<game_shell::MouseIntent>>();
        world.insert_resource(SongSelectFocus::Songs);
        world.insert_resource(Selection {
            folder: 0,
            difficulty: 3,
        });
        world.init_resource::<SongSelectSelection>();
        world.init_resource::<SongDb>();
        world.init_resource::<crate::song_ready::SongReadyState>();
        world.init_resource::<crate::song_ready::ReadyConfigDraft>();
        world.init_resource::<crate::song_ready::ReadyActionCapture>();
        world.spawn((Interaction::Pressed, DifficultySlotPanel(4)));

        world
            .run_system_once(song_select_pointer_input)
            .expect("song select pointer system runs for empty difficulty press");

        assert_eq!(
            world
                .resource_mut::<Messages<game_shell::MouseIntent>>()
                .drain()
                .count(),
            0,
        );
        assert_eq!(
            world.resource::<Selection>().difficulty,
            3,
            "an unmapped slot must not change difficulty",
        );
        assert_eq!(
            *world.resource::<SongSelectFocus>(),
            SongSelectFocus::Songs,
            "an unmapped slot must not claim difficulty focus",
        );
    }

    #[test]
    fn empty_results_name_filters_and_offer_reset() {
        let filters = DiscoveryFilters {
            favorites_only: true,
            ..default()
        };
        let text = empty_result_text(&filters, Path::new("/songs"));
        assert!(text.contains("Favorites"));
        assert!(text.contains("Ctrl+0"));
    }

    #[test]
    fn empty_library_offers_drag_drop_and_names_the_song_dir() {
        let text = empty_result_text(&DiscoveryFilters::default(), Path::new("/songs"));
        assert!(text.contains("Drop a .zip or .7z song archive anywhere in this window"));
        assert!(text.contains("/songs"));
        assert!(text.contains("Settings > Library"));
    }

    #[test]
    fn song_select_focus_regions_follow_keyboard_geometry() {
        use game_shell::SystemVerb;
        let mut focus = SongSelectFocus::Songs;
        focus = focus.on_keyboard_verb(SystemVerb::Decrease);
        assert_eq!(focus, SongSelectFocus::Difficulty);
        focus = focus.on_keyboard_verb(SystemVerb::Decrease);
        assert_eq!(focus, SongSelectFocus::Difficulty);
        focus = focus.on_keyboard_verb(SystemVerb::Increase);
        assert_eq!(focus, SongSelectFocus::Songs);
        focus = SongSelectFocus::Difficulty.on_keyboard_verb(SystemVerb::Back);
        assert_eq!(focus, SongSelectFocus::Songs);
        assert_eq!(
            SongSelectFocus::Songs.on_keyboard_verb(SystemVerb::Increase),
            SongSelectFocus::Songs
        );
    }

    #[test]
    fn song_select_focus_preserves_two_level_pad_model() {
        use game_shell::SystemVerb;
        let mut focus = SongSelectFocus::Songs;
        focus = focus.on_pad_verb(SystemVerb::Confirm);
        assert_eq!(focus, SongSelectFocus::Difficulty);
        focus = focus.on_pad_verb(SystemVerb::Back);
        assert_eq!(focus, SongSelectFocus::Songs);
        assert_eq!(
            SongSelectFocus::Songs.on_pad_verb(SystemVerb::Back),
            SongSelectFocus::Songs
        );
    }

    fn song(path: &str) -> SongInfo {
        SongInfo {
            path: std::path::PathBuf::from(path),
            title: path.into(),
            artist: "X".into(),
            bpm: Some(120.0),
            dlevel: Some(20),
            bgm_path: None,
            preview_path: None,
            preview_is_loopable: false,
            preimage_path: None,
        }
    }

    /// Full app wiring for the keyboard cutover regression tests: bevy's
    /// InputPlugin (so `just_pressed` clears each frame exactly like the real
    /// app), dtx-input `keyboard_system_verbs` in PreUpdate, the game-shell
    /// navigation plugin (router), and the song select NavAction consumer.
    fn router_e2e_app(songs: Vec<SongInfo>) -> App {
        let mut selection_state = SongSelectSelection::default();
        selection_state.recompute(&songs);
        let mut app = App::new();
        app.add_plugins(bevy::input::InputPlugin)
            .add_plugins(game_shell::navigation::plugin)
            .add_message::<dtx_input::SystemVerbHit>()
            .add_message::<TransitionRequest>()
            .init_resource::<dtx_input::BindResolver>()
            .init_resource::<dtx_input::RawInputOwned>()
            .insert_resource(SongDb {
                songs,
                ..Default::default()
            })
            .insert_resource(Selection::default())
            .insert_resource(selection_state)
            .insert_resource(SongSelectFocus::Songs)
            .insert_resource(crate::song_ready::SongReadyState::default())
            .insert_resource(crate::song_ready::ReadyConfigDraft::default())
            .init_resource::<SearchEscConsumed>()
            .add_systems(
                PreUpdate,
                dtx_input::keyboard::keyboard_system_verbs.after(bevy::input::InputSystems),
            )
            .add_systems(
                Update,
                song_select_nav_consumer.after(game_shell::NavRouterSet),
            );
        app.world_mut()
            .resource_mut::<game_shell::NavContextStack>()
            .push(game_shell::NavContext::SongSelectSongs);
        app
    }

    /// One physical press+release: a `KeyboardInput` Pressed event, one frame,
    /// then the Released event (the next `app.update()` processes it).
    fn press_key_event(app: &mut App, key: KeyCode) -> usize {
        let event = |state| bevy::input::keyboard::KeyboardInput {
            key_code: key,
            logical_key: bevy::input::keyboard::Key::Unidentified(
                bevy::input::keyboard::NativeKey::Unidentified,
            ),
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        };
        app.world_mut()
            .write_message(event(bevy::input::ButtonState::Pressed));
        app.update();
        let delivered = app
            .world()
            .resource::<Messages<NavAction>>()
            .iter_current_update_messages()
            .count();
        app.world_mut()
            .write_message(event(bevy::input::ButtonState::Released));
        app.update();
        app.update();
        delivered
    }

    /// End to end (the double-step regression): one physical ArrowDown press
    /// flows dtx-input `keyboard_system_verbs` → game-shell router →
    /// NavAction → the song select consumer, moving the wheel selection by
    /// EXACTLY one — and the router delivered exactly ONE NavAction for the
    /// press. A 3-song list so a double step cannot hide behind clamping.
    #[test]
    fn keyboard_down_arrow_moves_selection_exactly_one_through_the_router() {
        let songs = vec![
            song("/songs/A/a.dtx"),
            song("/songs/B/b.dtx"),
            song("/songs/C/c.dtx"),
        ];
        let mut app = router_e2e_app(songs);
        let delivered = press_key_event(&mut app, KeyCode::ArrowDown);
        assert_eq!(
            delivered, 1,
            "one ArrowDown press must produce exactly one NavAction"
        );
        assert_eq!(
            app.world().resource::<Selection>().folder,
            1,
            "one press moves the wheel by exactly one"
        );
    }

    /// Same end-to-end path with the Difficulty column focused: one ArrowUp
    /// press moves the difficulty focus by exactly one, via exactly one
    /// router-delivered NavAction.
    #[test]
    fn keyboard_up_arrow_moves_difficulty_exactly_one_through_the_router() {
        let songs = vec![
            song("/songs/A/bas.dtx"),
            song("/songs/A/adv.dtx"),
            song("/songs/A/ext.dtx"),
        ];
        let mut app = router_e2e_app(songs);
        app.insert_resource(SongSelectFocus::Difficulty);
        let delivered = press_key_event(&mut app, KeyCode::ArrowUp);
        assert_eq!(
            delivered, 1,
            "one ArrowUp press must produce exactly one NavAction"
        );
        assert_eq!(
            app.world().resource::<Selection>().difficulty,
            1,
            "one press moves the difficulty focus by exactly one"
        );
    }

    #[test]
    fn difficulty_navigation_follows_descending_visual_order() {
        let songs = vec![
            SongInfo {
                path: std::path::PathBuf::from("/songs/A/basic.dtx"),
                title: "A".into(),
                artist: "X".into(),
                bpm: Some(120.0),
                dlevel: Some(20),
                bgm_path: None,
                preview_path: None,
                preview_is_loopable: false,
                preimage_path: None,
            },
            SongInfo {
                path: std::path::PathBuf::from("/songs/A/advanced.dtx"),
                title: "A".into(),
                artist: "X".into(),
                bpm: Some(120.0),
                dlevel: Some(50),
                bgm_path: None,
                preview_path: None,
                preview_is_loopable: false,
                preimage_path: None,
            },
            SongInfo {
                path: std::path::PathBuf::from("/songs/A/master.dtx"),
                title: "A".into(),
                artist: "X".into(),
                bpm: Some(120.0),
                dlevel: Some(90),
                bgm_path: None,
                preview_path: None,
                preview_is_loopable: false,
                preimage_path: None,
            },
        ];
        let mut selection_state = SongSelectSelection::default();
        selection_state.recompute(&songs);
        let mut app = App::new();
        app.add_message::<NavAction>()
            .add_message::<TransitionRequest>()
            .insert_resource(SongDb {
                songs,
                ..Default::default()
            })
            .insert_resource(Selection {
                folder: 0,
                difficulty: 1,
            })
            .insert_resource(selection_state)
            .insert_resource(SongSelectFocus::Difficulty)
            .insert_resource(crate::song_ready::SongReadyState::default())
            .insert_resource(crate::song_ready::ReadyConfigDraft::default())
            .init_resource::<SearchEscConsumed>()
            .add_systems(Update, song_select_nav_consumer);

        for source in [
            game_shell::InputSource::Keyboard,
            game_shell::InputSource::MidiKit,
        ] {
            app.world_mut().write_message(NavAction {
                verb: game_shell::SystemVerb::NavigateUp,
                source,
                coarse: false,
                repeated: false,
            });
            app.update();
            assert_eq!(app.world().resource::<Selection>().difficulty, 2);

            app.world_mut().write_message(NavAction {
                verb: game_shell::SystemVerb::NavigateDown,
                source,
                coarse: false,
                repeated: false,
            });
            app.update();
            assert_eq!(app.world().resource::<Selection>().difficulty, 1);
        }
    }

    #[test]
    fn keyboard_ready_entry_is_available_from_both_focus_regions() {
        for focus in [SongSelectFocus::Songs, SongSelectFocus::Difficulty] {
            assert_eq!(
                ready_mode_for_action(
                    game_shell::InputSource::Keyboard,
                    focus,
                    game_shell::SystemVerb::Confirm,
                    false,
                ),
                Some(crate::song_ready::ReadyMode::Normal)
            );
            // Shift+Enter accelerator: coarse Confirm opens in Practice mode.
            assert_eq!(
                ready_mode_for_action(
                    game_shell::InputSource::Keyboard,
                    focus,
                    game_shell::SystemVerb::Confirm,
                    true,
                ),
                Some(crate::song_ready::ReadyMode::Practice)
            );
        }
    }

    #[test]
    fn pad_ready_entry_still_requires_difficulty_focus() {
        assert_eq!(
            ready_mode_for_action(
                game_shell::InputSource::MidiKit,
                SongSelectFocus::Songs,
                game_shell::SystemVerb::Confirm,
                false,
            ),
            None
        );
        assert_eq!(
            ready_mode_for_action(
                game_shell::InputSource::MidiKit,
                SongSelectFocus::Difficulty,
                game_shell::SystemVerb::Confirm,
                false,
            ),
            Some(crate::song_ready::ReadyMode::Normal)
        );
    }

    fn make_song(title: &str, artist: &str) -> SongInfo {
        SongInfo {
            // Per-title folder so each test song ends up in a distinct
            // group after `recompute`. Otherwise all `/X.dtx` paths
            // share parent `/` and dedupe to one row.
            path: std::path::PathBuf::from(format!("/{title}/{title}.dtx")),
            title: title.into(),
            artist: artist.into(),
            bpm: Some(120.0),
            dlevel: Some(50),
            bgm_path: None,
            preview_path: None,
            preview_is_loopable: false,
            preimage_path: None,
        }
    }

    #[test]
    fn stage_metrics_fills_window_without_bands() {
        // Exact 16:9: stage is the reference size.
        let (s, size) = stage_metrics(2560.0, 1440.0);
        assert_eq!(s, 2.0);
        assert_eq!(size, Vec2::new(REF_WIDTH, REF_HEIGHT));
        // 16:10: width-constrained, stage grows taller than 720.
        let (s, size) = stage_metrics(1280.0, 800.0);
        assert_eq!(s, 1.0);
        assert_eq!(size, Vec2::new(1280.0, 800.0));
        // Ultrawide: height-constrained, stage grows wider than 1280.
        let (s, size) = stage_metrics(3440.0, 1440.0);
        assert_eq!(s, 2.0);
        assert_eq!(size, Vec2::new(1720.0, 720.0));
    }

    #[test]
    fn folder_display_chart_picks_highest_dlevel() {
        let mut db = SongDb::default();
        let mut a = make_song("a", "");
        a.dlevel = Some(30);
        let mut b = make_song("b", "");
        b.dlevel = Some(90);
        let mut c = make_song("c", "");
        c.dlevel = Some(50);
        db.songs.push(a);
        db.songs.push(b);
        db.songs.push(c);
        let folder = SongFolderView {
            folder: std::path::PathBuf::from("/x"),
            title: "t".into(),
            artist: "x".into(),
            chart_indices: vec![0, 1, 2],
        };
        assert_eq!(folder_display_chart(&folder, &db), Some(1));
    }

    #[test]
    fn folder_display_chart_empty_is_none() {
        let db = SongDb::default();
        let folder = SongFolderView {
            folder: std::path::PathBuf::from("/x"),
            title: "t".into(),
            artist: "x".into(),
            chart_indices: vec![],
        };
        assert_eq!(folder_display_chart(&folder, &db), None);
    }

    #[test]
    fn command_history_buffer_size() {
        assert_eq!(COMMAND_HISTORY_BUF, 16);
    }

    #[test]
    fn command_history_add_overflows() {
        let mut h = CommandHistory::default();
        for i in 0..20 {
            h.add(0, 1, i * 10);
        }
        assert_eq!(h.entries.len(), COMMAND_HISTORY_BUF);
        assert_eq!(h.entries[0].time_ms, 40);
        assert_eq!(h.entries[COMMAND_HISTORY_BUF - 1].time_ms, 190);
    }

    #[test]
    fn command_history_check_command_basic() {
        let mut h = CommandHistory::default();
        h.add(0, 2, 100);
        h.add(0, 2, 150);
        assert!(h.check_command(0, &[2, 2], 200));
        assert!(!h.check_command(0, &[2, 4], 200));
    }

    #[test]
    fn command_history_check_too_old() {
        let mut h = CommandHistory::default();
        h.add(0, 2, 0);
        h.add(0, 2, 100);
        assert!(!h.check_command(0, &[2, 2], 700));
    }

    #[test]
    fn search_query_matches_substring() {
        let sel = SongSelectSelection {
            search_query: "abc".into(),
            ..Default::default()
        };
        assert!(sel.matches_search(&make_song("ABCDEF", "X")));
        assert!(sel.matches_search(&make_song("X", "ABcdef")));
        assert!(!sel.matches_search(&make_song("X", "Y")));
    }

    #[test]
    fn search_query_empty_matches_all() {
        let sel = SongSelectSelection::default();
        assert!(sel.matches_search(&make_song("A", "B")));
    }

    #[test]
    fn recompute_sorts_by_title() {
        let mut sel = SongSelectSelection {
            sort_mode: SortMode::ByTitle,
            ..Default::default()
        };
        let all = vec![
            make_song("Charlie", "X"),
            make_song("Alpha", "Y"),
            make_song("Bravo", "Z"),
        ];
        sel.recompute(&all);
        // Each test song has a per-title folder → 3 distinct rows.
        assert_eq!(sel.visible.len(), 3);
        assert_eq!(sel.visible[0].title, "Alpha");
        assert_eq!(sel.visible[1].title, "Bravo");
        assert_eq!(sel.visible[2].title, "Charlie");
    }

    #[test]
    fn recompute_dedupes_same_folder_into_one_row() {
        let mut sel = SongSelectSelection::default();
        let chart = |file: &str, level: u32| SongInfo {
            path: std::path::PathBuf::from(format!("/songs/Alpha/{file}")),
            title: "Alpha".into(),
            artist: "X".into(),
            bpm: Some(120.0),
            dlevel: Some(level),
            bgm_path: None,
            preview_path: None,
            preview_is_loopable: false,
            preimage_path: None,
        };
        let all = vec![
            chart("bsc.dtx", 50),
            chart("adv.dtx", 70),
            chart("mas.dtx", 95),
        ];
        sel.recompute(&all);
        assert_eq!(sel.visible.len(), 1);
        let folder = &sel.visible[0];
        assert_eq!(folder.title, "Alpha");
        assert_eq!(folder.difficulty_count(), 3);
        // Within folder: easiest (lowest displayed level) first.
        assert_eq!(all[folder.chart_indices[0]].dlevel, Some(50));
        assert_eq!(all[folder.chart_indices[2]].dlevel, Some(95));
    }

    #[test]
    fn recompute_uses_set_def_chart_order() {
        let root = std::env::temp_dir().join(format!(
            "dtxmaniars-setdef-{}-{}",
            std::process::id(),
            "song-select"
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut bytes = vec![0xff, 0xfe];
        for unit in "#L1FILE bas.dtx\r\n#L2FILE adv.dtx\r\n#L3FILE ext.dtx\r\n#L4FILE mas.dtx\r\n"
            .encode_utf16()
        {
            bytes.extend(unit.to_le_bytes());
        }
        std::fs::write(root.join("set.def"), bytes).unwrap();

        let chart = |file: &str, level: u32| SongInfo {
            path: root.join(file),
            title: "Alpha".into(),
            artist: "X".into(),
            bpm: Some(120.0),
            dlevel: Some(level),
            bgm_path: None,
            preview_path: None,
            preview_is_loopable: false,
            preimage_path: None,
        };
        let all = vec![
            chart("ext.dtx", 77),
            chart("mas.dtx", 94),
            chart("bas.dtx", 355),
            chart("adv.dtx", 615),
        ];
        let mut sel = SongSelectSelection::default();
        sel.recompute(&all);
        let names: Vec<_> = sel.visible[0]
            .chart_indices
            .iter()
            .map(|&i| {
                all[i]
                    .path
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        assert_eq!(names, ["bas.dtx", "adv.dtx", "ext.dtx", "mas.dtx"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn difficulty_label_helpers() {
        assert_eq!(SongFolderView::difficulty_label(0), "BASIC");
        assert_eq!(SongFolderView::difficulty_label(1), "ADV");
        assert_eq!(SongFolderView::difficulty_label(2), "EXT");
        assert_eq!(SongFolderView::difficulty_label(3), "MAS");
        assert_eq!(SongFolderView::difficulty_label(4), "EDIT");
    }

    #[test]
    fn difficulty_labels_use_chart_source() {
        for (file, label) in [
            ("bsc.dtx", "BASIC"),
            ("adv.dtx", "ADV"),
            ("ext.dtx", "EXT"),
            ("mstr.dtx", "MAS"),
            ("edit.dtx", "EDIT"),
        ] {
            assert_eq!(
                SongFolderView::difficulty_label_for(std::path::Path::new(file), 0),
                label
            );
        }
        assert_eq!(
            SongFolderView::difficulty_label_for(std::path::Path::new("chart.dtx"), 1),
            "ADV"
        );

        let root = std::env::temp_dir().join(format!(
            "dtxmaniars-setdef-label-{}-{}",
            std::process::id(),
            "song-select"
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("set.def"),
            "#L4FILE mstr.dtx\n#L4LABEL CHALLENGE\n",
        )
        .unwrap();
        assert_eq!(
            SongFolderView::difficulty_label_for(&root.join("mstr.dtx"), 0),
            "CHALLENGE"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn recompute_filters_via_search() {
        let mut sel = SongSelectSelection {
            search_query: "bra".into(),
            ..Default::default()
        };
        let all = vec![
            make_song("Charlie", "X"),
            make_song("Alpha", "Y"),
            make_song("Bravo", "Z"),
        ];
        sel.recompute(&all);
        assert_eq!(sel.visible.len(), 1);
        assert_eq!(sel.visible[0].title, "Bravo");
    }

    #[test]
    fn sort_menu_default_count() {
        let sorters = [SortMode::Default, SortMode::ByTitle, SortMode::ByArtist];
        assert_eq!(sorters.len(), 3);
    }

    // Tests from old song_select.rs (preserved in merge).

    #[test]
    fn restores_hovered_song_and_difficulty_from_config() {
        let mut other_song = make_song("B", "Y");
        other_song.path = std::path::PathBuf::from("/songs/B/B.dtx");
        let songs = vec![
            SongInfo {
                path: std::path::PathBuf::from("/songs/A/bsc.dtx"),
                title: "A".into(),
                artist: "X".into(),
                bpm: Some(120.0),
                dlevel: Some(50),
                bgm_path: None,
                preview_path: None,
                preview_is_loopable: false,
                preimage_path: None,
            },
            SongInfo {
                path: std::path::PathBuf::from("/songs/A/mas.dtx"),
                title: "A".into(),
                artist: "X".into(),
                bpm: Some(120.0),
                dlevel: Some(95),
                bgm_path: None,
                preview_path: None,
                preview_is_loopable: false,
                preimage_path: None,
            },
            other_song,
        ];
        let mut visible = SongSelectSelection::default();
        visible.recompute(&songs);
        let mut cfg = dtx_config::Config::default();
        cfg.gameplay.last_selected = Some(std::path::PathBuf::from("/songs/A/mas.dtx"));
        cfg.gameplay.last_selected_difficulty = 1;
        let mut cursor = Selection::default();

        restore_last_selection(&mut cursor, &visible, &cfg);

        assert_eq!(cursor.folder, 0);
        assert_eq!(cursor.difficulty, 1);
        assert_eq!(cursor.chart_index(&visible), Some(1));
    }

    #[test]
    fn hovered_selection_persistence_does_not_depend_on_play() {
        let mut cfg = dtx_config::Config::default();
        cfg.gameplay.last_played = Some(std::path::PathBuf::from("/songs/played.dtx"));

        update_hovered_selection(&mut cfg, Path::new("/songs/A/mas.dtx"), 1);

        assert_eq!(
            cfg.gameplay.last_selected,
            Some(std::path::PathBuf::from("/songs/A/mas.dtx"))
        );
        assert_eq!(cfg.gameplay.last_selected_difficulty, 1);
        assert_eq!(
            cfg.gameplay.last_played,
            Some(std::path::PathBuf::from("/songs/played.dtx"))
        );
    }

    #[test]
    fn selected_song_resource_starts_empty() {
        let s = game_shell::SelectedSong::default();
        assert!(s.0.is_none());
    }

    #[test]
    fn selection_default_is_zero() {
        let s = Selection::default();
        assert_eq!(s.folder, 0);
        assert_eq!(s.difficulty, 0);
    }

    #[test]
    fn selection_chart_index_resolves_folder_and_difficulty() {
        let songs = vec![
            SongInfo {
                path: std::path::PathBuf::from("/songs/A/bsc.dtx"),
                title: "A".into(),
                artist: "X".into(),
                bpm: Some(120.0),
                dlevel: Some(50),
                bgm_path: None,
                preview_path: None,
                preview_is_loopable: false,
                preimage_path: None,
            },
            SongInfo {
                path: std::path::PathBuf::from("/songs/A/mas.dtx"),
                title: "A".into(),
                artist: "X".into(),
                bpm: Some(120.0),
                dlevel: Some(95),
                bgm_path: None,
                preview_path: None,
                preview_is_loopable: false,
                preimage_path: None,
            },
        ];
        let mut sel_state = SongSelectSelection::default();
        sel_state.recompute(&songs);
        assert_eq!(
            Selection {
                folder: 0,
                difficulty: 0
            }
            .chart_index(&sel_state),
            Some(0)
        );
        assert_eq!(
            Selection {
                folder: 0,
                difficulty: 1
            }
            .chart_index(&sel_state),
            Some(1)
        );
        assert_eq!(
            Selection {
                folder: 1,
                difficulty: 0
            }
            .chart_index(&sel_state),
            None
        );
    }

    #[test]
    fn selection_clamp_to_visible_clamps_difficulty() {
        let mut sel_state = SongSelectSelection::default();
        sel_state.visible.push(SongFolderView {
            folder: std::path::PathBuf::from("/songs/A"),
            title: "A".into(),
            artist: "X".into(),
            chart_indices: vec![0, 1],
        });
        let mut cursor = Selection {
            folder: 0,
            difficulty: 5,
        };
        cursor.clamp_to_visible(&sel_state);
        assert_eq!(cursor.difficulty, 1);
    }

    #[test]
    fn selection_clamp_to_visible_clamps_folder() {
        let mut sel_state = SongSelectSelection::default();
        sel_state.visible.push(SongFolderView {
            folder: std::path::PathBuf::from("/songs/A"),
            title: "A".into(),
            artist: "X".into(),
            chart_indices: vec![0],
        });
        let mut cursor = Selection {
            folder: 5,
            difficulty: 0,
        };
        cursor.clamp_to_visible(&sel_state);
        assert_eq!(cursor.folder, 0);
    }

    #[test]
    fn selection_clamp_to_empty_resets_to_zero() {
        let sel_state = SongSelectSelection::default();
        let mut cursor = Selection {
            folder: 3,
            difficulty: 2,
        };
        cursor.clamp_to_visible(&sel_state);
        assert_eq!(cursor.folder, 0);
        assert_eq!(cursor.difficulty, 0);
    }

    #[test]
    fn format_song_detail_includes_bpm_and_level() {
        let song = make_song("X", "Y");
        let s = format_song_detail(&song);
        assert!(s.contains("X"));
        assert!(s.contains("Y"));
        assert!(s.contains("120"));
        assert!(s.contains("50"));
    }

    #[test]
    fn make_song_with_preimage() {
        let song = SongInfo {
            path: std::path::PathBuf::from("/x.dtx"),
            title: "X".into(),
            artist: "Y".into(),
            bpm: Some(120.0),
            dlevel: Some(50),
            bgm_path: None,
            preview_path: None,
            preview_is_loopable: false,
            preimage_path: Some(std::path::PathBuf::from("/x/cover.jpg")),
        };
        assert_eq!(
            song.preimage_path,
            Some(std::path::PathBuf::from("/x/cover.jpg"))
        );
    }

    #[test]
    fn sort_mode_cycles_through_three() {
        assert_eq!(SortMode::Default.next(), SortMode::ByTitle);
        assert_eq!(SortMode::ByTitle.next(), SortMode::ByArtist);
        assert_eq!(SortMode::ByArtist.next(), SortMode::Default);
    }

    #[test]
    fn apply_search_edit_appends_and_deletes() {
        let mut q = String::new();
        apply_search_char(&mut q, 'a');
        apply_search_char(&mut q, 'B');
        assert_eq!(q, "aB");
        apply_search_backspace(&mut q);
        assert_eq!(q, "a");
        apply_search_backspace(&mut q);
        apply_search_backspace(&mut q);
        assert_eq!(q, "");
    }

    #[test]
    fn apply_search_char_caps_length() {
        let mut q = "x".repeat(64);
        apply_search_char(&mut q, 'y');
        assert_eq!(q.len(), 64);
    }

    #[test]
    fn esc_clears_before_backing_out() {
        assert!(esc_clears_search_first("abc"));
        assert!(!esc_clears_search_first(""));
    }

    #[test]
    fn song_select_plugin_registers_without_query_conflicts() {
        let mut app = App::new();
        app.add_plugins((bevy::MinimalPlugins, bevy::state::app::StatesPlugin));
        app.init_state::<AppState>()
            .add_message::<NavAction>()
            .add_message::<TransitionRequest>()
            .add_message::<bevy::input::keyboard::KeyboardInput>()
            .add_message::<bevy::input::mouse::MouseWheel>()
            .init_resource::<crate::song_ready::SongReadyState>()
            .init_resource::<crate::song_ready::ReadyConfigDraft>();
        plugin(&mut app);

        app.update();
    }

    #[test]
    fn f1_does_not_request_the_layout_editor_from_song_select() {
        let songs = vec![song("/songs/chart.dtx")];
        let mut song_select = SongSelectSelection::default();
        song_select.recompute(&songs);
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(SongDb {
                songs,
                ..Default::default()
            })
            .init_resource::<Selection>()
            .insert_resource(song_select)
            .init_resource::<game_shell::SelectedSong>()
            .init_resource::<game_shell::PendingCustomizeTab>()
            .init_resource::<game_shell::EditorSession>()
            .init_resource::<DiscoveryFilters>()
            .init_resource::<LibraryPreferences>()
            .init_resource::<DiscoveryRandom>()
            .init_resource::<crate::song_ready::SongReadyState>()
            .add_message::<TransitionRequest>()
            .add_systems(Update, song_select_hotkeys);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F1);

        app.update();

        assert_eq!(
            app.world()
                .resource::<Messages<TransitionRequest>>()
                .iter_current_update_messages()
                .count(),
            0
        );
        assert!(!app.world().resource::<game_shell::EditorSession>().0);
        assert_eq!(
            app.world().resource::<game_shell::PendingCustomizeTab>().0,
            None
        );
    }

    #[test]
    fn accepted_song_select_click_updates_effect_and_prompt_source_in_one_update() {
        let song = song("/songs/A/chart.dtx");
        let mut app = App::new();
        app.add_plugins((
            bevy::MinimalPlugins,
            bevy::asset::AssetPlugin::default(),
            bevy::state::app::StatesPlugin,
        ))
        .add_plugins(dtx_audio::plugin)
        .add_plugins(dtx_ui::plugin)
        .add_plugins(game_shell::navigation::plugin)
        .init_state::<AppState>()
        .add_message::<dtx_input::SystemVerbHit>()
        .add_message::<TransitionRequest>()
        .add_message::<bevy::input::keyboard::KeyboardInput>()
        .add_message::<bevy::input::mouse::MouseWheel>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .insert_resource(SongDb {
            songs: vec![song],
            ..Default::default()
        })
        .init_resource::<LibraryPreferences>()
        .init_resource::<ScoreStoreResource>()
        .init_resource::<game_shell::ResultReturnState>()
        .init_resource::<game_shell::PendingCustomizeTab>()
        .init_resource::<game_shell::EditorSession>()
        .init_resource::<game_shell::SelectedSong>()
        .init_resource::<crate::chart_stats::ChartStatsMeasurement>()
        .init_resource::<crate::song_ready::SongReadyState>()
        .init_resource::<crate::song_ready::ReadyConfigDraft>()
        .init_resource::<crate::song_ready::ReadyActionCapture>();
        plugin(&mut app);
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::SongSelect);
        app.update();

        let row = app
            .world_mut()
            .query_filtered::<Entity, With<WheelRow>>()
            .iter(app.world())
            .next()
            .expect("Song Select wheel row");
        app.world_mut().entity_mut(row).insert(Interaction::Pressed);

        app.update();

        assert_eq!(
            app.world()
                .resource::<crate::song_ready::SongReadyState>()
                .layer,
            crate::song_ready::SongReadyLayer::Browse,
            "the accepted row click opens Song Ready in the same update",
        );
        let prompt = app
            .world_mut()
            .query_filtered::<&PromptBar, With<SongSelectPromptBar>>()
            .single(app.world())
            .expect("Song Select prompt bar");
        assert_eq!(
            prompt.device,
            dtx_ui::widget::nav_legend::PromptDevice::Mouse,
            "the accepted click reaches prompt-source sync in the same update",
        );
    }

    #[test]
    fn pointer_target_installation_tolerates_same_frame_row_rebuild() {
        fn despawn_rows(mut commands: Commands, rows: Query<Entity, With<WheelRow>>) {
            for entity in &rows {
                commands.entity(entity).despawn();
            }
        }

        let mut app = App::new();
        app.world_mut().spawn(WheelRow { index: 0 });
        app.add_systems(Update, (despawn_rows, install_song_select_pointer_targets));

        app.update();
    }
}
