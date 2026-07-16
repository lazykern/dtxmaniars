# PR5 Dedicated Settings Shell Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a chart-independent `AppState::Settings`, a responsive `game-settings` shell, stable row/navigation contracts, and one pure source of application-setting metadata shared with the legacy editor.

**Architecture:** `dtx-config::settings` owns Bevy-free descriptors and value rules. The new Game-layer `game-settings` crate owns page/focus/navigation/entity presentation and maps descriptors or runtime facts into stable `SettingsRow`s. Home transitions directly to Settings; the chart-backed editor remains temporarily reachable only from Song Select until PR8.

**Tech Stack:** Rust 2021/2024 by crate, Bevy 0.19 state/ECS/UI/picking, `dtx-config`, `dtx-input`, `dtx-ui`, `game-shell`, Cargo package and App tests.

## Global Constraints

- Before editing, read the root and every touched crate's `AGENTS.md`, then read the reference files they require; cite ported mechanics as directed there.
- Settings must open with an empty `SongDb`, no selected chart, and no MIDI device.
- Home entry must not create `EditorSession`, alter autoplay, or enter SongLoading/Performance.
- Categories are `SETUP | CONTROLS | KIT | AUDIO | GAMEPLAY | VISUALS | LIBRARY | ACCESSIBILITY` in that order.
- Tabs, Rows, and Edit are the only primary focus levels.
- Row IDs are stable identifiers; labels are never used as identity.
- Focus is never communicated by color alone.
- `dtx-config` stays Pure and Bevy-free; it must not depend on Game or Engine crates.
- Config descriptors own metadata/clamps/defaults, not page placement, Bevy entities, profile types, or preview systems.
- Settings transitions use `TransitionRequest`; feature crates do not write `NextState<AppState>`.
- PR5 renders honest empty/status states but does not implement PR6 transactions or PR7 page content early.
- Song Select F1 remains temporarily operational through PR7.
- No `unwrap()` in production `crates/*`; no bare write-mode `cargo fmt --all`.
- Serialize Bevy-heavy tests; one logical commit per task; no AI co-author trailers.

---

### Task 1: Extract stable pure setting descriptors

**Files:**
- Create: `crates/dtx-config/src/settings.rs`
- Modify: `crates/dtx-config/src/lib.rs`
- Replace: `crates/gameplay-drums/src/editor/settings_data.rs`

**Interfaces:**
- Consumes: `dtx_config::Config` and every value/clamp/default rule currently in `gameplay-drums::editor::settings_data`.
- Produces: `SettingId`, `SettingGroup`, `SettingKind`, `SettingDescriptor`, `SETTING_DESCRIPTORS`, and `descriptor(SettingId)`.
- Adapter: legacy `settings_items(CustomizeTab)` returns descriptors without owning duplicate rules.

- [ ] **Step 1: Write failing descriptor identity and clamp tests**

Create tests in `dtx-config/src/settings.rs`:

```rust
#[test]
fn ids_and_keys_are_unique_and_stable() {
    let ids = SETTING_DESCRIPTORS.iter().map(|item| item.id).collect::<BTreeSet<_>>();
    let keys = SETTING_DESCRIPTORS.iter().map(|item| item.id.key()).collect::<BTreeSet<_>>();
    assert_eq!(ids.len(), SETTING_DESCRIPTORS.len());
    assert_eq!(keys.len(), SETTING_DESCRIPTORS.len());
    assert_eq!(SettingId::ScrollSpeed.key(), "gameplay.scroll-speed");
    assert_eq!(SettingId::PromptSource.key(), "accessibility.prompt-source");
}

#[test]
fn raw_set_and_adjust_share_the_same_clamp() {
    let item = descriptor(SettingId::InputOffset);
    let mut config = Config::default();
    (item.set_raw)(&mut config, 999.0);
    assert_eq!(config.gameplay.input_offset_ms, INPUT_OFFSET_CLAMP_MS);
    for _ in 0..1_000 { (item.adjust)(&mut config, -1); }
    assert_eq!(config.gameplay.input_offset_ms, -INPUT_OFFSET_CLAMP_MS);
}

#[test]
fn reset_restores_only_the_described_value() {
    let item = descriptor(SettingId::MasterVolume);
    let defaults = Config::default();
    let mut config = defaults.clone();
    config.audio.master_volume = 0.1;
    config.audio.bgm_volume = 0.2;
    (item.reset)(&mut config, &defaults);
    assert_eq!(config.audio.master_volume, defaults.audio.master_volume);
    assert_eq!(config.audio.bgm_volume, 0.2);
}
```

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p dtx-config --lib settings::tests -- --nocapture
```

Expected: compile failure because the settings module does not exist.

- [ ] **Step 3: Define exact descriptor types and IDs**

Use these shapes:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SettingId {
    Vsync, PerfInfo, Metronome, BgaImages, ChartMovie, BgaOpacity, MovieOpacity,
    TextScale, ReduceMotion, ReduceFlashes, BackgroundMotion, PromptSource,
    ScrollSpeed, InputOffset, BgmOffset, PlaySpeed, FailMode, DamageSeverity,
    LaneDisplay, BgmSound, DrumHitSound, MasterVolume, BgmVolume, DrumVolume,
    CyRdGroup, HhGroup, FtGroup, BdGroup, CymbalFree, MutingLp, HhPriority,
    FtPriority, CyPriority, LpPriority, PolyphonicSounds,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingGroup { System, Accessibility, Gameplay, Audio, Drums }

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SettingKind {
    Toggle,
    Choice { values: &'static [&'static str] },
    Stepper { min: f32, max: f32, step: f32, coarse_step: f32 },
    Slider { min: f32, max: f32, step: f32, coarse_step: f32 },
}

#[derive(Clone, Copy)]
pub struct SettingDescriptor {
    pub id: SettingId,
    pub label: &'static str,
    pub description: &'static str,
    pub keywords: &'static [&'static str],
    pub group: SettingGroup,
    pub kind: SettingKind,
    pub value: fn(&Config) -> String,
    pub adjust: fn(&mut Config, i32),
    pub raw: fn(&Config) -> f32,
    pub set_raw: fn(&mut Config, f32),
    pub reset: fn(&mut Config, &Config),
}
```

Implement `SettingId::key()` exhaustively with section-qualified kebab-case keys. Move all 34 existing editor rows plus Prompt Source into `SETTING_DESCRIPTORS`; copy current labels, descriptions, clamps, enum orders, and defaults exactly. Stepper-only descriptors use harmless raw/set functions that preserve the config.

- [ ] **Step 4: Replace the editor table with a narrow adapter**

Keep `gameplay-drums::editor::settings_data::settings_items` so PR5 remains buildable, but return filtered references to `SETTING_DESCRIPTORS` by mapping `SettingGroup` to existing `CustomizeTab`. Remove all duplicated closures and old `SettingItem`/`SettingControl` definitions. Update panel call sites to use `SettingDescriptor` field names and `SettingKind`.

Add an adapter test that every old Settings tab has the same labels and order as before extraction.

- [ ] **Step 5: Verify and commit**

```sh
rustfmt --edition 2021 crates/dtx-config/src/settings.rs crates/dtx-config/src/lib.rs crates/gameplay-drums/src/editor/settings_data.rs
cargo test -p dtx-config --lib
cargo test -p gameplay-drums --lib editor::settings_data::tests
cargo test -p gameplay-drums --test editor_panel
git add crates/dtx-config/src/settings.rs crates/dtx-config/src/lib.rs crates/gameplay-drums/src/editor/settings_data.rs crates/gameplay-drums/src/editor/panel.rs
git commit -m "refactor(config): centralize setting descriptors"
```

---

### Task 2: Add Settings state and crate composition

**Files:**
- Modify: `Cargo.toml`
- Modify: `crates/game-shell/src/states.rs`
- Modify: `crates/game-shell/tests/all_stages_reachable.rs`
- Create: `crates/game-settings/Cargo.toml`
- Create: `crates/game-settings/AGENTS.md`
- Create: `crates/game-settings/src/lib.rs`
- Create: `crates/game-settings/src/state.rs`
- Modify: `app/dtxmaniars-desktop/Cargo.toml`
- Modify: `app/dtxmaniars-desktop/src/main.rs`

**Interfaces:**
- Consumes: `AppState`, `TransitionRequest`, `StageEntity`, and `dtx-ui` plugin resources.
- Produces: `AppState::Settings`, `GameSettingsPlugin`, `SettingsEntity`, and Settings enter/exit lifecycle.

- [ ] **Step 1: Write failing state and plugin tests**

Add `AppState::Settings` to the expected set in `all_stages_reachable.rs` before implementation. In `game-settings/src/lib.rs`, start with:

```rust
#[test]
fn plugin_builds_without_songdb_or_midi() {
    let mut app = App::new();
    app.add_plugins(bevy::state::app::StatesPlugin)
        .insert_state(game_shell::AppState::Settings)
        .add_plugins(GameSettingsPlugin);
    app.update();
    assert!(app.world().get_resource::<state::SettingsState>().is_some());
}
```

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p game-shell --test all_stages_reachable -- --nocapture
```

Expected: compile failure because `AppState::Settings` does not exist.

- [ ] **Step 3: Add the state and new crate manifest**

Add `Settings` between Title and SongSelect in `AppState`. Add to workspace dependencies:

```toml
game-settings = { path = "crates/game-settings" }
```

Create `game-settings/Cargo.toml` with package metadata from workspace and dependencies on Bevy (`bevy_state`, `ui_api`, `bevy_picking`, `ui_picking`), `dtx-core`, `dtx-config`, `dtx-input`, `dtx-library`, `dtx-ui`, and `game-shell`. Do not depend on `game-menu` or `gameplay-drums` in PR5.

The new `AGENTS.md` states that this Game crate owns application Settings presentation/transactions, may consume Pure+Engine APIs, and must not own gameplay mechanics or write `NextState<AppState>`.

- [ ] **Step 4: Implement plugin lifecycle and desktop composition**

Use:

```rust
pub struct GameSettingsPlugin;

impl Plugin for GameSettingsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<state::SettingsState>()
            .add_systems(OnEnter(AppState::Settings), state::enter_settings)
            .add_systems(OnExit(AppState::Settings), despawn_stage::<SettingsEntity>);
    }
}

#[derive(Component)]
pub struct SettingsEntity;
```

`enter_settings` resets focus/session presentation only; it must not access chart, autoplay, or editor resources. Add `game-settings` to the desktop manifest and register `GameSettingsPlugin` after `GameShellPlugin` and before `GameMenuPlugin`.

- [ ] **Step 5: Verify and commit**

```sh
rustfmt --edition 2021 crates/game-settings/src/lib.rs crates/game-settings/src/state.rs app/dtxmaniars-desktop/src/main.rs
rustfmt --edition 2024 crates/game-shell/src/states.rs crates/game-shell/tests/all_stages_reachable.rs
cargo test -p game-shell --lib
cargo test -p game-shell --test all_stages_reachable
cargo test -p game-settings --lib
cargo check -p dtxmaniars-desktop
git add Cargo.toml Cargo.lock crates/game-shell crates/game-settings app/dtxmaniars-desktop
git commit -m "feat(settings): add chart-independent settings state"
```

---

### Task 3: Define stable pages, rows, availability, and deep links

**Files:**
- Create: `crates/game-settings/src/model.rs`
- Create: `crates/game-settings/src/pages/mod.rs`
- Modify: `crates/game-settings/src/lib.rs`
- Modify: `crates/game-settings/src/state.rs`

**Interfaces:**
- Consumes: `SettingId`, `SystemVerb`, `EChannel`, and PR4 `InputReadiness`.
- Produces: `SettingsPage`, `RowId`, `SettingsRow`, `SettingsRowKind`, `RowAvailability`, `SettingsRowSource`, `PreviewEffect`, `SettingsTarget`, and `SettingsDeepLink`.

- [ ] **Step 1: Write failing stable-identity tests**

```rust
#[test]
fn pages_have_fixed_order_and_unique_keys() {
    assert_eq!(SettingsPage::ALL, [
        SettingsPage::Setup, SettingsPage::Controls, SettingsPage::Kit,
        SettingsPage::Audio, SettingsPage::Gameplay, SettingsPage::Visuals,
        SettingsPage::Library, SettingsPage::Accessibility,
    ]);
    let keys = SettingsPage::ALL.map(SettingsPage::key);
    assert_eq!(keys.into_iter().collect::<BTreeSet<_>>().len(), 8);
}

#[test]
fn stale_deep_link_keeps_page_and_chooses_first_enabled_row() {
    let rows = vec![
        SettingsRow::status(RowId("offline"), "Offline"),
        SettingsRow::action(RowId("rescan"), "Rescan"),
    ];
    assert_eq!(resolve_target(SettingsTarget {
        page: SettingsPage::Library,
        row: Some(RowId("missing")),
    }, &rows), Some(RowId("rescan")));
}
```

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p game-settings --lib model::tests -- --nocapture
```

Expected: compile failure because model types do not exist.

- [ ] **Step 3: Implement the row contract**

Use:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsPage { Setup, Controls, Kit, Audio, Gameplay, Visuals, Library, Accessibility }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RowId(pub &'static str);

#[derive(Debug, Clone, PartialEq)]
pub struct SettingsRow {
    pub id: RowId,
    pub label: String,
    pub description: String,
    pub keywords: Vec<&'static str>,
    pub kind: SettingsRowKind,
    pub availability: RowAvailability,
    pub source: SettingsRowSource,
    pub preview_effect: PreviewEffect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowAvailability { Enabled, Disabled { reason: String } }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsRowSource {
    Config(SettingId),
    KeyboardBinding { lane: Option<EChannel>, verb: Option<SystemVerb> },
    MidiBinding { lane: Option<EChannel>, verb: Option<SystemVerb> },
    RuntimeStatus(&'static str),
    Action(&'static str),
    Navigation(SettingsTarget),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PreviewEffect { #[default] None, Accessibility, PromptSource, Volume, VisualOpacity, Presentation }
```

Define `SettingsRowKind` as Toggle, Choice, Stepper, Slider, Action, Link, BindingCapture, ReadOnlyStatus. Define `SettingsTarget` and `SettingsDeepLink(Resource, Default)` with an optional target.

Implement the test constructors and resolver explicitly:

```rust
impl SettingsRow {
    pub fn status(id: RowId, label: impl Into<String>) -> Self {
        Self {
            id, label: label.into(), description: String::new(), keywords: vec![],
            kind: SettingsRowKind::ReadOnlyStatus,
            availability: RowAvailability::Disabled { reason: "Status only".into() },
            source: SettingsRowSource::RuntimeStatus(id.0),
            preview_effect: PreviewEffect::None,
        }
    }
    pub fn action(id: RowId, label: impl Into<String>) -> Self {
        Self {
            id, label: label.into(), description: String::new(), keywords: vec![],
            kind: SettingsRowKind::Action,
            availability: RowAvailability::Enabled,
            source: SettingsRowSource::Action(id.0),
            preview_effect: PreviewEffect::None,
        }
    }
}

pub fn resolve_target(target: SettingsTarget, rows: &[SettingsRow]) -> Option<RowId> {
    target.row
        .filter(|wanted| rows.iter().any(|row| row.id == *wanted && row.availability == RowAvailability::Enabled))
        .or_else(|| rows.iter().find(|row| row.availability == RowAvailability::Enabled).map(|row| row.id))
}
```

Define `SettingsState { pub page: SettingsPage, pub focus: SettingsFocus }`, defaulting to Setup/Tabs.

- [ ] **Step 4: Implement PR5 page skeleton data**

`pages::rows(page, readiness)` returns only data-backed Setup statuses in PR5: keyboard ready, MIDI gameplay status, and throne status. Other pages return an empty vector. `SettingsPage::empty_message()` provides truthful copy such as `"No controls are available."`; do not insert fake setting rows or future-feature promises.

- [ ] **Step 5: Verify and commit**

```sh
rustfmt --edition 2021 crates/game-settings/src/model.rs crates/game-settings/src/pages/mod.rs crates/game-settings/src/lib.rs crates/game-settings/src/state.rs
cargo test -p game-settings --lib model::tests
git add crates/game-settings/src
git commit -m "feat(settings): define stable page and row model"
```

---

### Task 4: Implement Tabs, Rows, and Edit navigation contexts

**Files:**
- Create: `crates/game-settings/src/navigation.rs`
- Modify: `crates/game-settings/src/state.rs`
- Modify: `crates/game-settings/src/lib.rs`

**Interfaces:**
- Consumes: `NavAction`, `NavContextStack`, `NavStackRefineSet`, Settings pages/rows, and `TransitionRequest`.
- Produces: `SettingsFocus`, `SettingsNavEffect`, `reduce_navigation`, `publish_settings_context`, and Back-to-Home request.

- [ ] **Step 1: Write failing reducer table tests**

Cover exact transitions:

```rust
// Tabs + Right => next page.
// Tabs + Down/Confirm => Rows when rows exist.
// Tabs + Back => ExitHome.
// Rows + Up at index 0 => Tabs.
// Rows + Confirm on adjustable row => Edit.
// Rows + Back => Tabs.
// Edit + Left/Decrease => Adjust(-1, coarse).
// Edit + Confirm => Rows/Accept.
// Edit + Back => Rows/Cancel.
```

Assert empty pages keep focus on Tabs and stale row indices clamp.

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p game-settings --lib navigation::tests -- --nocapture
```

Expected: compile failure because reducer types do not exist.

- [ ] **Step 3: Implement the pure reducer**

Use:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsFocus { #[default] Tabs, Rows { index: usize }, Edit { index: usize } }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsNavEffect {
    None,
    ExitHome,
    Invoke(RowId),
    Adjust { row: RowId, delta: i32, coarse: bool },
    AcceptEdit(RowId),
    CancelEdit(RowId),
}
```

`reduce_navigation` mutates `SettingsState { page, focus }` and returns one effect. Left/Right at Tabs changes page with wrap. In Edit accept both NavigateLeft/Right and Decrease/Increase so direct tests and future router changes remain explicit.

- [ ] **Step 4: Publish contexts and consume actions**

`publish_settings_context` pops all three Settings contexts, then pushes exactly one matching the focus. Schedule it in `NavStackRefineSet` only in `AppState::Settings`. The consumer runs after `NavRouterSet`, requests Home through `TransitionRequest`, and leaves Invoke/Adjust effects as no-ops until owning rows arrive in PR6/PR7.

OnExit Settings pops SettingsTabs/Rows/Edit so no stale ownership remains.

- [ ] **Step 5: Verify and commit**

```sh
rustfmt --edition 2021 crates/game-settings/src/navigation.rs crates/game-settings/src/state.rs crates/game-settings/src/lib.rs
cargo test -p game-settings --lib navigation::tests
cargo test -p game-shell --lib navigation
git add crates/game-settings/src
git commit -m "feat(settings): add semantic focus navigation"
```

---

### Task 5: Render responsive Settings chrome with prompt and pointer parity

**Files:**
- Create: `crates/game-settings/src/ui.rs`
- Modify: `crates/game-settings/src/lib.rs`

**Interfaces:**
- Consumes: `ThemeResource`, semantic typography, PR3 `PromptBarBundle`, `SettingsState`, row data, `MouseIntent`, and primary-window width.
- Produces: category bar, selected-page rows/empty state, visible focus markers, responsive category scrolling, and pointer commands.

- [ ] **Step 1: Write failing layout and pointer tests**

Add pure layout tests:

```rust
#[test]
fn category_bar_fits_reference_widths_and_scrolls_narrow_widths() {
    assert_eq!(category_layout(1280.0), CategoryLayout::SingleLine);
    assert_eq!(category_layout(1920.0), CategoryLayout::SingleLine);
    assert_eq!(category_layout(900.0), CategoryLayout::HorizontalScroll);
}
```

Add an App test that a hovered tab emits no `MouseIntent`, while a pressed tab changes page, focuses Tabs, and emits exactly one MouseIntent. Assert selected/focused labels include `StateMarker::Focus`, not color alone.

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p game-settings --lib ui::tests -- --nocapture
```

Expected: compile failure because UI types/systems do not exist.

- [ ] **Step 3: Implement chrome and responsive geometry**

Spawn one `SettingsEntity` full-screen root with title, horizontally arranged category buttons, content panel, description area, dirty-bar slot, and semantic PromptBar. Use `Overflow::scroll_x()` below 1280 logical pixels and `FlexWrap::NoWrap`; keep the selected tab visible by updating `ScrollPosition.x` from its computed node bounds.

Render rows with stable `RowId` components and `StateMarker::Focus` text/outline. When the page has no rows, render `SettingsPage::empty_message()` as `TypographyRole::Body`. Disabled rows render their exact reason.

- [ ] **Step 4: Implement context-sensitive prompt specs and pointer commands**

Use semantic specs:

```rust
// Tabs: Left/Right "Category", Confirm "Open", Back "Home".
// Rows: Up/Down "Move", Confirm "Open", Back "Categories".
// Edit: Decrease/Increase "Adjust", Confirm "Keep", Back "Cancel".
```

Tab/row clicks feed the same state/effect reducer as NavAction and write one `MouseIntent` only on Pressed. Hover styles may update but never write intent.

- [ ] **Step 5: Verify and commit**

```sh
rustfmt --edition 2021 crates/game-settings/src/ui.rs crates/game-settings/src/lib.rs
cargo test -p game-settings --lib
git add crates/game-settings/src
git commit -m "feat(settings): render responsive settings shell"
```

---

### Task 6: Route Home to Settings and run PR5 gates

**Files:**
- Modify: `crates/game-menu/src/home.rs`
- Modify: `crates/game-menu/src/title.rs` only to make the temporary Song Select editor helper's ownership comment accurate.
- Modify only if a gate finds a defect: PR5 files listed above.

**Interfaces:**
- Consumes: `HomeCommand::Settings`, `TransitionRequest(AppState::Settings)`.
- Produces: direct Home entry; Song Select F1 remains the only ordinary legacy-editor entry.

- [ ] **Step 1: Replace the Home editor-route test with a transition test**

Add a Home App test that seeds `EditorSession(false)`, `PendingCustomizeTab(None)`, empty SongDb, and Settings command. After execution assert:

```rust
assert_eq!(requests.into_iter().map(|request| request.0).collect::<Vec<_>>(), vec![AppState::Settings]);
assert_eq!(world.resource::<EditorSession>().0, false);
assert_eq!(world.resource::<PendingCustomizeTab>().0, None);
assert_eq!(world.resource::<SelectedSong>().0, None);
```

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p game-menu --lib home::tests::settings -- --nocapture
```

Expected: failure because Home still calls `request_gameplay_settings` and targets SongLoading.

- [ ] **Step 3: Implement direct transition**

In `execute_home_commands`, handle Settings with:

```rust
HomeCommand::Settings => request_transition(&mut requests, AppState::Settings),
```

Remove unused SongDb/editor/pending/selection parameters from the Home system. Do not alter `game-menu::title::request_gameplay_settings` or the Song Select F1 call.

- [ ] **Step 4: Changed-package and workspace verification**

```sh
rustfmt --edition 2024 crates/game-menu/src/home.rs crates/game-menu/src/title.rs crates/game-shell/src/states.rs crates/game-shell/tests/all_stages_reachable.rs
cargo test -p dtx-config --lib
cargo test -p game-shell --lib
cargo test -p game-shell --test all_stages_reachable
cargo test -p game-settings --lib
cargo test -p game-menu --lib
cargo test -p gameplay-drums --lib
cargo test -p gameplay-drums --test editor_panel
cargo check -p dtxmaniars-desktop
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Expected: every command exits 0.

- [ ] **Step 5: Manual shell matrix**

At 1280×720, 1920×1080, and one narrower window verify Home -> Settings -> Home, all eight tabs, keyboard/MIDI/mouse focus parity, horizontal scroll only when narrow, empty SongDb, no MIDI, Standard/Large/XLarge text, and no editor/autoplay transition. Confirm Song Select F1 still opens the legacy editor.

- [ ] **Step 6: Whole-branch review and handoff**

Run `superpowers:requesting-code-review` against `main...HEAD`; fix Critical/Important findings and rerun covering tests. Report changed files, exact results, manual/open checks, and the intentional PR5 empty page states. Use `superpowers:finishing-a-development-branch` for local integration.
