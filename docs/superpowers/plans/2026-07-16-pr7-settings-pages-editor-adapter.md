# PR7 Settings Pages and Full Layout Editor Adapter Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Complete the Audio, Gameplay, Visuals, Library, and Accessibility Settings pages from existing persisted options, move library management out of Song Select, and round-trip safely through the existing chart-backed full layout editor.

**Architecture:** `game-settings` maps pure config descriptors to fixed pages and consumes PR6's typed preview/transaction messages. Library scan/import UI moves into a Settings-owned controller. Cross-screen chart and editor-return resources live in `game-shell`, so `game-settings` never depends on `game-menu` or `gameplay-drums`.

**Tech Stack:** Rust 1.95+, Rust 2021/2024 by crate, Bevy 0.19 ECS/UI/messages/states, `bevy_kira_audio` 0.26, `rfd` 0.17, `dtx-config`, `dtx-library`, `dtx-audio`, `dtx-bga`, `dtx-ui`, `game-shell`, `game-settings`, `game-menu`, `gameplay-drums`.

## Global Constraints

- Before editing, read the root and every touched crate's `AGENTS.md`, then read the reference files they require; cite ported mechanics as directed there.
- Fill only `AUDIO | GAMEPLAY | VISUALS | LIBRARY | ACCESSIBILITY`; Setup, Controls, and Kit stay PR6-owned.
- Use existing persisted `SettingId`s only. Add no watched-folder field, persistence domain, or invented setting.
- Read/write `SettingsDraft.config.draft`; `config.entry` remains the persisted snapshot.
- Preview only typed `PreviewEffect::{Accessibility, PromptSource, Volume, VisualOpacity, Presentation}`.
- Cancel, Discard, failed Config Apply, and Settings exit restore entry-state previews; successful Apply keeps persisted draft previews.
- Library root is `SongDb.scan_root` or `dtx_library::default_song_dir()`; failures remain in Settings and preserve the previous `SongDb`.
- Full layout launch uses PR6 `SettingsExitTarget::FullLayoutEditor`; dirty sessions must use Keep Editing/Discard/Apply.
- With no chart, disable the action with exactly `A chart is required for full-layout preview.`
- Launch sets `PendingCustomizeTab::Widgets`; editor close restores prior autoplay, consumes its return target, and returns to Settings.
- `EditorReturnTo` defaults to legacy Title behavior so Song Select F1 remains unchanged through PR7.
- Use `TransitionRequest`, never `NextState<AppState>`; no production `unwrap()`; never run bare write-mode `cargo fmt --all`.
- Keep references read-only; this PR changes UX/navigation, not gameplay mechanics.

---

### Task 1: Populate descriptor pages and complete typed preview application

**Files:**
- Create: `crates/game-settings/src/pages/audio.rs`
- Create: `crates/game-settings/src/pages/gameplay.rs`
- Create: `crates/game-settings/src/pages/visuals.rs`
- Create: `crates/game-settings/src/pages/accessibility.rs`
- Modify: `crates/game-settings/src/pages/mod.rs`
- Modify: `crates/game-settings/src/model.rs`
- Modify: `crates/game-settings/src/rows.rs`
- Create: `crates/game-settings/src/preview.rs`
- Modify: `crates/game-settings/src/lib.rs`
- Modify: `crates/game-settings/Cargo.toml`

**Interfaces:**
- Consumes: `SettingId`, `SettingKind`, `SETTING_DESCRIPTORS`, `SettingsDraft`, and PR6 `PreviewChanged { effect: PreviewEffect, config: Config }` plus `restore_entry_previews(&SettingsDraft) -> Vec<PreviewChanged>`.
- Produces: `config_row(SettingId, PreviewEffect) -> SettingsRow`, exact page ID arrays, `preview_effect(SettingId)`, and `apply_preview_messages`.
- Runtime owners: `AccessibilityPolicy`, `PromptSourcePreference`, `BgaSettings`, current `BgmHandle`, `Assets<AudioInstance>`, and primary `Window`.

- [ ] **Step 1: Write failing descriptor coverage and classification tests**

```rust
#[test]
fn application_pages_cover_every_descriptor_once() {
    let ids = AUDIO_SETTINGS.iter().chain(GAMEPLAY_SETTINGS)
        .chain(VISUAL_SETTINGS).chain(ACCESSIBILITY_SETTINGS)
        .copied().collect::<Vec<_>>();
    let unique = ids.iter().copied().collect::<BTreeSet<_>>();
    let described = SETTING_DESCRIPTORS.iter().map(|d| d.id).collect::<BTreeSet<_>>();
    assert_eq!(ids.len(), unique.len());
    assert_eq!(unique, described);
}

#[test]
fn preview_classification_is_closed_and_safe() {
    assert_eq!(preview_effect(SettingId::MasterVolume), PreviewEffect::Volume);
    assert_eq!(preview_effect(SettingId::BgaOpacity), PreviewEffect::VisualOpacity);
    assert_eq!(preview_effect(SettingId::Vsync), PreviewEffect::Presentation);
    assert_eq!(preview_effect(SettingId::ReduceMotion), PreviewEffect::Accessibility);
    assert_eq!(preview_effect(SettingId::PromptSource), PreviewEffect::PromptSource);
    assert_eq!(preview_effect(SettingId::ScrollSpeed), PreviewEffect::None);
}
```

- [ ] **Step 2: Run RED**

Run: `cargo test -p game-settings --lib pages::tests -- --nocapture`

Expected: compile failure because page arrays and `preview_effect` do not exist.

- [ ] **Step 3: Implement exact descriptor placement**

```rust
pub const AUDIO_SETTINGS: &[SettingId] = &[
    SettingId::BgmSound, SettingId::DrumHitSound, SettingId::MasterVolume,
    SettingId::BgmVolume, SettingId::DrumVolume,
];
pub const GAMEPLAY_SETTINGS: &[SettingId] = &[
    SettingId::ScrollSpeed, SettingId::InputOffset, SettingId::BgmOffset,
    SettingId::PlaySpeed, SettingId::FailMode, SettingId::DamageSeverity,
    SettingId::Metronome,
    SettingId::CyRdGroup, SettingId::HhGroup, SettingId::FtGroup,
    SettingId::BdGroup, SettingId::CymbalFree, SettingId::MutingLp,
    SettingId::HhPriority, SettingId::FtPriority, SettingId::CyPriority,
    SettingId::LpPriority, SettingId::PolyphonicSounds,
];
pub const VISUAL_SETTINGS: &[SettingId] = &[
    SettingId::Vsync, SettingId::PerfInfo,
    SettingId::BgaImages, SettingId::ChartMovie, SettingId::BgaOpacity,
    SettingId::MovieOpacity, SettingId::LaneDisplay,
];
pub const ACCESSIBILITY_SETTINGS: &[SettingId] = &[
    SettingId::TextScale, SettingId::ReduceMotion, SettingId::ReduceFlashes,
    SettingId::BackgroundMotion, SettingId::PromptSource,
];
```

`config_row` copies descriptor label/description/keywords, converts `SettingKind` to `SettingsRowKind`, uses `RowId(descriptor.id.key())`, and sets `SettingsRowSource::Config(id)`. Map Volume to three volume IDs, VisualOpacity to two opacity IDs, Presentation to Vsync, Accessibility to the four accessibility-policy IDs, PromptSource to PromptSource, and all others to None.

- [ ] **Step 4: Write failing preview lifecycle test**

Create a Bevy App with draft Master Volume `0.25`, entry `0.8`, plus policy/prompt/BGA/BGM/window resources. Send:

```rust
PreviewChanged { effect: PreviewEffect::Volume, config: draft.config.draft.clone() }
```

Assert current BGM gain uses `master_volume * bgm_volume`. Then send all messages from `restore_entry_previews(&draft)` and assert BGM gain, BGA opacity, VSync, policy, and prompt preference equal `draft.config.entry`.

- [ ] **Step 5: Implement exhaustive preview consumers**

Add `dtx-audio`, `dtx-bga`, and `bevy_kira_audio` dependencies. For each message, use its carried config—not the current draft—to preserve PR6 failed-Apply semantics:

```rust
match message.effect {
    PreviewEffect::None => {}
    PreviewEffect::Accessibility => {
        *policy = AccessibilityPolicy::from(&message.config.accessibility);
        bga.motion_enabled = message.config.accessibility.background_motion;
        bga.movie_enabled = message.config.system.movie_enabled
            && message.config.accessibility.background_motion;
    }
    PreviewEffect::PromptSource => {
        *prompt = PromptSourcePreference::from(message.config.accessibility.prompt_source);
    }
    PreviewEffect::Volume => dtx_audio::set_bgm_volume(
        &bgm, &mut instances,
        message.config.audio.master_volume * message.config.audio.bgm_volume,
    ),
    PreviewEffect::VisualOpacity => {
        bga.image_alpha = message.config.system.bg_alpha as f32 / 255.0;
        bga.movie_alpha = message.config.system.movie_alpha as f32 / 255.0;
    }
    PreviewEffect::Presentation => if let Ok(mut window) = windows.single_mut() {
        window.present_mode = if message.config.system.vsync {
            PresentMode::AutoVsync
        } else { PresentMode::AutoNoVsync };
    },
}
```

Normal Adjust/Cancel emits PR6 `PreviewChanged` with draft/snapshot config. Discard, failed Config Apply, and OnExit enqueue `restore_entry_previews`; successful Apply enqueues each effect with the newly persisted entry.

- [ ] **Step 6: Verify and commit**

```sh
rustfmt --edition 2021 crates/game-settings/src/model.rs crates/game-settings/src/rows.rs crates/game-settings/src/preview.rs crates/game-settings/src/lib.rs crates/game-settings/src/pages/mod.rs crates/game-settings/src/pages/audio.rs crates/game-settings/src/pages/gameplay.rs crates/game-settings/src/pages/visuals.rs crates/game-settings/src/pages/accessibility.rs
cargo test -p game-settings --lib pages::tests
cargo test -p game-settings --lib preview::tests
git add crates/game-settings
git commit -m "feat(settings): populate application pages and previews"
```

---

### Task 2: Add resolved Library status, diagnostics, and safe rescan

**Files:**
- Create: `crates/game-settings/src/pages/library.rs`
- Modify: `crates/game-settings/src/pages/mod.rs`
- Modify: `crates/game-settings/src/lib.rs`
- Modify: `crates/game-settings/src/rows.rs`
- Modify: `crates/game-settings/src/ui.rs`

**Interfaces:**
- Consumes: `SongDb`, `ScanReport`, `ScanProblem`, and `RowOutcome::Invoke("library.rescan")`.
- Produces: `LibraryPageState { last_error }`, `LibraryStatus`, `LibraryDiagnostic`, `resolved_library_root`, and preserve-on-failure rescan.

- [ ] **Step 1: Write failing model tests**

```rust
#[test]
fn resolved_root_prefers_song_db_root() {
    let mut db = SongDb::default();
    db.scan_root = Some(PathBuf::from("/music/dtx"));
    assert_eq!(resolved_library_root(&db), PathBuf::from("/music/dtx"));
}

#[test]
fn diagnostics_keep_path_line_kind_and_timing() {
    let report = ScanReport {
        elapsed: Duration::from_millis(125), directories: 4, discovered: 3, loaded: 2,
        problems: vec![ScanProblem { path: "/music/bad.dtx".into(), line: Some(17),
            kind: ScanProblemKind::Parse, detail: "invalid measure".into() }],
    };
    let status = LibraryStatus::from_report(PathBuf::from("/music"), &report);
    assert_eq!(status.summary, "2 parsed, 1 skipped, 4 directories in 125ms");
    assert_eq!(status.diagnostics[0].location, "/music/bad.dtx:17");
}
```

- [ ] **Step 2: Run RED**

Run: `cargo test -p game-settings --lib pages::library::tests -- --nocapture`

Expected: compile failure because Library models do not exist.

- [ ] **Step 3: Implement status rows and diagnostics**

```rust
pub fn resolved_library_root(db: &SongDb) -> PathBuf {
    db.scan_root.clone().unwrap_or_else(dtx_library::default_song_dir)
}
```

Render stable rows `library.directory`, `library.status`, `library.rescan`, and `library.import`. The Status detail renders elapsed time, directories, discovered/parsed/skipped counts, and every problem's path, optional line, kind, and detail. A default zero-duration report says `Not scanned in this session`.

- [ ] **Step 4: Implement preserve-on-failure rescan**

```rust
fn rescan_replacement(root: &Path) -> Result<SongDb, ScanError> {
    let mut replacement = SongDb::default();
    replacement.rescan(root)?;
    Ok(replacement)
}
```

Replace live `SongDb` only on success. On failure retain it, set `last_error` to `Rescan failed for <root>: <error>`, retain Library focus, and remain in Settings.

- [ ] **Step 5: Verify and commit**

```sh
rustfmt --edition 2021 crates/game-settings/src/pages/library.rs crates/game-settings/src/pages/mod.rs crates/game-settings/src/lib.rs crates/game-settings/src/rows.rs crates/game-settings/src/ui.rs
cargo test -p game-settings --lib pages::library::tests
cargo test -p dtx-library --lib
git add crates/game-settings
git commit -m "feat(settings): add library diagnostics and rescan"
```

---

### Task 3: Move archive import and scan presentation out of Song Select

**Files:**
- Create: `crates/game-settings/src/pages/library_import.rs`
- Modify: `crates/game-settings/src/pages/library.rs`
- Modify: `crates/game-settings/src/lib.rs`
- Modify: `crates/game-settings/Cargo.toml`
- Delete: `crates/game-menu/src/import_ui.rs`
- Modify: `crates/game-menu/src/lib.rs`
- Modify: `crates/game-menu/src/song_select.rs`
- Modify: `crates/game-menu/Cargo.toml`

**Interfaces:**
- Consumes: existing `import_archive`, `ImportError`, `ImportOutcome`, `FileDragAndDrop`, `NonSendMarker`, F6, and `rfd`.
- Produces: `ImportRequest { archive, root }`, worker channel, five `LibraryNotice`s, post-import rescan, and Library-only picker/drop ownership.

- [ ] **Step 1: Write failing controller tests**

```rust
#[test]
fn import_request_captures_resolved_root() {
    let request = ImportRequest { archive: "pack.zip".into(), root: "/songs".into() };
    assert_eq!(request.root, PathBuf::from("/songs"));
}

#[test]
fn input_is_library_only() {
    assert!(accepts_import_input(AppState::Settings, SettingsPage::Library));
    assert!(!accepts_import_input(AppState::Settings, SettingsPage::Audio));
    assert!(!accepts_import_input(AppState::SongSelect, SettingsPage::Library));
}
```

- [ ] **Step 2: Run RED**

Run: `cargo test -p game-settings --lib pages::library_import::tests -- --nocapture`

Expected: compile failure because the Settings import controller does not exist.

- [ ] **Step 3: Move the worker and input entry points**

Add `rfd = "0.17"` to `game-settings`. Preserve ZIP/7z/RAR filtering and one worker thread per archive:

```rust
fn start_import(tx: Sender<ImportResult>, request: ImportRequest) {
    std::thread::spawn(move || {
        let result = import_archive(&request.archive, &request.root)
            .map(|outcome| (request.root, outcome));
        let _ = tx.send(result);
    });
}
```

Import button, F6, and dropped files all capture `resolved_library_root`. Success rescans the same root; success plus rescan failure reports both facts. All errors stay on Library. Remove Song Select cursor-jump behavior.

- [ ] **Step 4: Remove old Song Select ownership atomically**

Delete `import_ui`, plugin registration, and `game-menu`'s `rfd`. Remove Song Select F5 branch, `ScanProblemSummary`, scan duration/count/problem UI, F5 footer hint, and related tests. Replace empty copy with `No songs found. Open Settings > Library to rescan or import an archive.` Keep startup/on-enter lazy scanning and Song Select F1.

- [ ] **Step 5: Verify and commit**

```sh
rustfmt --edition 2021 crates/game-settings/src/pages/library.rs crates/game-settings/src/pages/library_import.rs crates/game-settings/src/lib.rs
rustfmt --edition 2024 crates/game-menu/src/lib.rs crates/game-menu/src/song_select.rs
cargo test -p dtx-library --test import
cargo test -p game-settings --lib pages::library_import::tests
cargo test -p game-menu --lib song_select::tests
rg -n "F5 RESCAN|ScanProblemSummary|mod import_ui|import_ui::plugin" crates/game-menu
git add crates/game-settings crates/game-menu
git commit -m "feat(settings): move library import from song select"
```

Expected: tests pass; `rg` returns no matches (exit 1).

---

### Task 4: Move SelectedSong to game-shell and launch the editor through dirty exit

**Files:**
- Modify: `crates/game-shell/src/states.rs`
- Modify: `crates/game-shell/src/lib.rs`
- Modify: `crates/game-menu/src/lib.rs`
- Modify: `crates/game-menu/src/song_select.rs`
- Modify: `crates/game-menu/src/song_ready.rs`
- Modify: `crates/game-menu/src/song_loading.rs`
- Modify: `crates/game-menu/src/title.rs`
- Create: `crates/game-settings/src/editor.rs`
- Modify: `crates/game-settings/src/pages/visuals.rs`
- Modify: `crates/game-settings/src/rows.rs`
- Modify: `crates/game-settings/src/lib.rs`

**Interfaces:**
- Consumes: `SettingsExitRequest(SettingsExitTarget::FullLayoutEditor)`, `SettingsExitApproved`, `PendingSettingsExit`, `SettingsDraft`, `SongDb`, `EditorSession`, `PendingCustomizeTab`, and `TransitionRequest`.
- Produces: `game_shell::SelectedSong`, `EditorReturnTo::{Legacy, Settings}`, compatibility `game_menu::SelectedSong`, deterministic chart selection, and approved SongLoading launch.

- [ ] **Step 1: Write failing ownership/selection tests**

```rust
fn song(path: &str) -> SongInfo {
    SongInfo { path: path.into(), title: "Chart".into(), artist: String::new(),
        bpm: None, dlevel: None, bgm_path: None, preview_path: None,
        preview_is_loopable: false, preimage_path: None }
}

#[test]
fn selected_song_and_return_target_have_safe_defaults() {
    assert_eq!(SelectedSong::default().0, None);
    assert_eq!(EditorReturnTo::default(), EditorReturnTo::Legacy);
}

#[test]
fn last_valid_then_first_chart_then_none() {
    let songs = vec![song("/songs/first.dtx")];
    let last = PathBuf::from("/songs/last.dtx");
    assert_eq!(select_editor_chart(Some(&last), &songs, |p| p == last), Some(last));
    assert_eq!(select_editor_chart(Some(Path::new("/missing")), &songs, |_| false),
        Some("/songs/first.dtx".into()));
    assert_eq!(select_editor_chart(None, &[], |_| false), None);
}
```

- [ ] **Step 2: Run RED**

```sh
cargo test -p game-shell --lib states::tests -- --nocapture
cargo test -p game-settings --lib editor::tests -- --nocapture
```

Expected: compile failure because shell resources and adapter do not exist.

- [ ] **Step 3: Add shell-owned cross-screen resources**

```rust
#[derive(Resource, Default, Debug, Clone, PartialEq, Eq)]
pub struct SelectedSong(pub Option<PathBuf>);

#[derive(Resource, Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorReturnTo { #[default] Legacy, Settings }

impl EditorReturnTo {
    pub fn take_target(&mut self) -> AppState {
        match std::mem::take(self) { Self::Legacy => AppState::Title, Self::Settings => AppState::Settings }
    }
}
```

Export/init both in `GameShellPlugin`. Remove Song Select's definition/init; update consumers to `game_shell::SelectedSong`; re-export it from `game-menu`. This avoids a future `game-settings -> game-menu` cycle.

- [ ] **Step 4: Implement availability and dirty-aware launch**

```rust
pub const FULL_LAYOUT_REQUIRED_REASON: &str =
    "A chart is required for full-layout preview.";

pub fn select_editor_chart(last: Option<&Path>, songs: &[SongInfo], valid: impl Fn(&Path)->bool)
    -> Option<PathBuf> {
    last.filter(|p| valid(p)).map(Path::to_path_buf)
        .or_else(|| songs.first().map(|s| s.path.clone()))
}
```

Visuals adds `edit-full-layout`. If no chart, disable with the exact reason. Activation emits only `SettingsExitRequest(FullLayoutEditor)`. On `SettingsExitApproved(FullLayoutEditor)`, reselect from `draft.config.entry`, set Widgets/session/return Settings/SelectedSong, then request SongLoading. If the chart vanished, remain in Settings and report the reason. Do not set autoplay here.

- [ ] **Step 5: Verify and commit**

```sh
rustfmt --edition 2024 crates/game-shell/src/states.rs crates/game-shell/src/lib.rs crates/game-menu/src/lib.rs crates/game-menu/src/song_select.rs crates/game-menu/src/song_ready.rs crates/game-menu/src/song_loading.rs crates/game-menu/src/title.rs
rustfmt --edition 2021 crates/game-settings/src/editor.rs crates/game-settings/src/pages/visuals.rs crates/game-settings/src/rows.rs crates/game-settings/src/lib.rs
cargo test -p game-shell --lib states::tests
cargo test -p game-settings --lib editor::tests
cargo test -p game-menu --lib
git add crates/game-shell crates/game-menu crates/game-settings
git commit -m "feat(settings): add dirty-aware full layout launch"
```

---

### Task 5: Return editor sessions to Settings and restore autoplay

**Files:**
- Modify: `crates/gameplay-drums/src/editor/ui.rs`
- Modify: `crates/gameplay-drums/src/editor/mod.rs`
- Modify: `crates/gameplay-drums/src/editor/session.rs`
- Test: `crates/gameplay-drums/tests/editor_session.rs`

**Interfaces:**
- Consumes: `EditorReturnTo`, `EditorSession`, `PrevAutoplay`, `AutoplayEnabled`, clean close, dirty Save/Discard close, and forced Performance exit.
- Produces: `close_session_model`, plus one close finalizer that restores autoplay, clears session, consumes return target, and requests Settings or legacy Title.

- [ ] **Step 1: Write failing close-path tests**

```rust
#[test]
fn settings_close_restores_false_autoplay_and_consumes_target() {
    let result = close_session_model(false, EditorReturnTo::Settings);
    assert!(!result.autoplay);
    assert!(!result.session);
    assert_eq!(result.transition, Some(AppState::Settings));
    assert_eq!(result.return_to, EditorReturnTo::Legacy);
}

#[test]
fn legacy_close_restores_true_autoplay_and_returns_title() {
    let result = close_session_model(true, EditorReturnTo::Legacy);
    assert!(result.autoplay);
    assert_eq!(result.transition, Some(AppState::Title));
}
```

- [ ] **Step 2: Run RED**

Run: `cargo test -p gameplay-drums --test editor_session -- --nocapture`

Expected: compile failure because the shared close model/finalizer does not exist.

- [ ] **Step 3: Centralize finalization and forced-exit cleanup**

```rust
pub struct CloseResult {
    pub autoplay: bool,
    pub session: bool,
    pub transition: Option<AppState>,
    pub return_to: EditorReturnTo,
}

pub fn close_session_model(previous: bool, mut return_to: EditorReturnTo) -> CloseResult {
    let transition = Some(return_to.take_target());
    CloseResult { autoplay: previous, session: false, transition, return_to }
}

fn finish_editor_session(
    open: &mut EditorOpen, autoplay: &mut AutoplayEnabled, previous: PrevAutoplay,
    session: &mut EditorSession, return_to: &mut EditorReturnTo,
    requests: &mut MessageWriter<TransitionRequest>,
) {
    open.0 = false;
    autoplay.0 = previous.0;
    if session.0 {
        session.0 = false;
        request_transition(requests, return_to.take_target());
    }
}
```

Use it after clean close and dirty Save/Discard success. Keep Editing and failed save do not consume the target. `close_editor_on_exit` restores `PrevAutoplay`, clears session/open, and resets return target to Legacy without requesting a second transition.

- [ ] **Step 4: Verify and commit**

```sh
rustfmt --edition 2021 crates/gameplay-drums/src/editor/ui.rs crates/gameplay-drums/src/editor/mod.rs crates/gameplay-drums/src/editor/session.rs crates/gameplay-drums/tests/editor_session.rs
cargo test -p gameplay-drums --lib editor::tests
cargo test -p gameplay-drums --lib editor::ui::tests
cargo test -p gameplay-drums --test editor_session
git add crates/gameplay-drums
git commit -m "feat(editor): return full layout sessions to settings"
```

---

### Task 6: Run PR7 regression, manual, and review gates

**Files:**
- Modify only if a gate exposes a defect: files listed in Tasks 1–5.

**Interfaces:**
- Consumes: complete PR7 branch.
- Produces: verified page coverage, Settings-owned library management, editor round-trip safety, and preserved legacy F1 behavior.

- [ ] **Step 1: Run changed-package tests serially**

```sh
cargo test -p dtx-config --lib
cargo test -p dtx-library --lib
cargo test -p dtx-library --test import
cargo test -p dtx-library --test bgm_preview
cargo test -p game-shell --lib
cargo test -p game-shell --test all_stages_reachable
cargo test -p game-settings --lib
cargo test -p game-menu --lib
cargo test -p gameplay-drums --lib
cargo test -p gameplay-drums --test editor_session
cargo test -p gameplay-drums --test editor_panel
cargo check -p dtxmaniars-desktop
```

Expected: every command exits 0.

- [ ] **Step 2: Run repository gates and scope sweeps**

```sh
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
rg -n "F5 RESCAN|ScanProblemSummary|mod import_ui|import_ui::plugin" crates/game-menu
rg -n "watched.folder|watched_folder|watch folder" crates/game-settings crates/dtx-config crates/dtx-library
rg -n "NextState<AppState>|game-menu|gameplay-drums" crates/game-settings
rg -n "struct SelectedSong" crates
```

Expected: build gates exit 0; first three scope searches return no matches; `SelectedSong` is defined once in game-shell.

- [ ] **Step 3: Run desktop matrix**

Run: `DTXMANIARS_WINDOWED=1 cargo run -p dtxmaniars-desktop --features bevy/dynamic_linking`

Verify all five pages contain only Task 1 IDs; typed previews restore on Cancel/Discard/failed Config Apply; Library shows root/timing/counts/problem details; F6/button/drop work only in Library; errors preserve SongDb; missing-chart reason is exact; last-valid/first fallback works; dirty editor launch obeys modal; Widgets opens; all close paths restore autoplay/clear target/return Settings; Song Select F1 still returns Title.

- [ ] **Step 4: Review, fix, and hand off**

Use `superpowers:requesting-code-review` for specification then quality review against `main...HEAD`. Fix every Critical/Important finding and rerun its covering test plus Steps 1–2. Confirm `git status --short` is clean and `git log --oneline main..HEAD` contains one logical commit per task. Use `superpowers:finishing-a-development-branch` for local integration before PR8.
