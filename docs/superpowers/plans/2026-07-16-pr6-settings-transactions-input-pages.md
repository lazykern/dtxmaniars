# PR6 Settings Transactions and Input Pages Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make Settings a truthful three-domain transaction surface with search, draft-local bindings, exclusive capture, and complete Setup, Controls, and Kit pages.

**Architecture:** `game-settings` owns entry/draft snapshots for Config, keyboard registry, and MIDI registry. Apply validates the complete draft, atomically writes each dirty domain, folds successes independently, and rebuilds global input only from persisted entries. Search uses raw keyboard input under nonexclusive `ModalDialog`; binding capture uses exclusive `BindingCapture`; page builders consume draft/readiness/runtime facts without requiring a chart or MIDI device.

**Tech Stack:** Rust 2021, Bevy 0.19 ECS/UI/input, `dtx-config`, `dtx-persistence`, `dtx-input`, `dtx-library`, `dtx-ui`, Cargo package and Bevy App tests.

## Global Constraints

- Before editing, read the root and every touched crate's `AGENTS.md`, then read the reference files they require; cite ported mechanics as directed there.
- Exactly three persistence domains: Config, KeyboardRegistry, MidiRegistry. Prompt preference remains in `Config.accessibility`.
- Dirty count is unequal-domain count, zero through three, never edited-row count.
- Validate all domains and cross-binding rules before the first write; invalid drafts write nothing.
- Writes are atomic per established path. Successful domains become clean; failed domains remain dirty and report domain, path, and error. Retry writes only remaining dirty domains.
- Runtime resources are rebuilt from persisted `entry` snapshots, never failed drafts.
- Discard restores all drafts and entry-state previews.
- Draft bindings use a local `BindResolver`; no unsaved edit changes global routing, selected device, or active profiles.
- Search sets `RawInputOwned(true)` and pushes `ModalDialog`; raw keyboard is local, but MIDI `NavAction` remains usable.
- Capture sets `RawInputOwned(true)` and pushes exclusive `BindingCapture`; `LastMidiHit` continues updating.
- Registry load failure shows a persistent read-only path/reason and disables that registry's mutation rows. No MIDI is normal status.
- Controls owns keyboard lanes and all `SYSTEM_VERBS`; Kit owns MIDI ports/profiles/threshold/lanes/system verbs/live diagnostics/guided throne.
- Setup reports readiness and recovery links only; it never gates Play.
- Use `TransitionRequest`, not `NextState<AppState>`. Do not invent watched folders or change gameplay mechanics.
- No production `unwrap()` under `crates/*`; no bare write-mode `cargo fmt --all`; serialize Cargo-heavy commands.
- One logical commit per task; no AI co-author trailers.

---

### Task 1: Load and validate the exact three-domain draft

**Files:**
- Modify: `crates/dtx-config/src/lib.rs`
- Modify: `crates/dtx-config/src/settings.rs`
- Modify: `crates/dtx-input/src/profiles.rs`
- Modify: `crates/dtx-input/src/lib.rs`
- Create: `crates/game-settings/src/draft.rs`
- Create: `crates/game-settings/src/session.rs`
- Modify: `crates/game-settings/src/state.rs`
- Modify: `crates/game-settings/src/lib.rs`

**Interfaces:**
- Consumes: PR5 row IDs/descriptors; profile registries, built-ins, load helpers, and established paths.
- Produces: `Domain<T>`, `SettingsDomain`, `SettingsDraft`, validation APIs, `SettingsStorage`, `SettingsAccess`, and truthful session load.

- [ ] **Step 1: Write failing draft and read-only startup tests**

```rust
#[test]
fn dirty_count_counts_domains_not_rows() {
    let mut draft = SettingsDraft::from_entries(
        Config::default(), keyboard_registry(), midi_registry(),
    );
    draft.config.draft.audio.master_volume = 0.1;
    draft.config.draft.audio.bgm_volume = 0.2;
    draft.keyboard_registry.draft.active = "missing".into();
    assert_eq!(draft.dirty_count(), 2);
    assert_eq!(draft.dirty_domains(), vec![
        SettingsDomain::Config, SettingsDomain::KeyboardRegistry,
    ]);
}

#[test]
fn malformed_keyboard_registry_uses_builtins_read_only() {
    let paths = fixture_paths();
    fs::write(&paths.keyboard_registry, "version = ???").expect("fixture write");
    let loaded = load_settings_session(&paths);
    assert_eq!(loaded.draft.keyboard_registry.entry, keyboard_registry());
    assert!(matches!(loaded.access.keyboard, RegistryAccess::ReadOnly { .. }));
    assert!(loaded.banners.iter().any(|banner| {
        banner.path == paths.keyboard_registry && banner.message.contains("parse")
    }));
}
```

Add tests that `discard_all` restores all domains, `draft_resolver` sees a draft Confirm=Q binding, a malformed MIDI registry disables only MIDI mutation, `LegacySession` write failure is read-only, live-system lane collisions fail before writes, menu sharing validates, and config save atomically replaces an existing file.

- [ ] **Step 2: Run RED**

```sh
cargo test -p game-settings --lib draft::tests -- --nocapture
cargo test -p game-settings --lib session::tests -- --nocapture
```

Expected: compile failure because draft/session types do not exist.

- [ ] **Step 3: Implement the draft contract**

```rust
#[derive(Debug, Clone, PartialEq)]
pub struct Domain<T> { pub entry: T, pub draft: T }

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsDomain { Config, KeyboardRegistry, MidiRegistry }

#[derive(Resource, Debug, Clone, PartialEq)]
pub struct SettingsDraft {
    pub config: Domain<Config>,
    pub keyboard_registry: Domain<ProfileRegistry<KeyboardProfile>>,
    pub midi_registry: Domain<ProfileRegistry<MidiProfile>>,
}
```

Implement `from_entries`, `dirty_count`, `dirty_domains` in enum order, `discard_all`, `active_keyboard_draft`, `active_midi_draft`, and:

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainValidationError {
    pub domain: SettingsDomain,
    pub row: Option<RowId>,
    pub message: String,
}

pub fn validate_settings_draft(value: &SettingsDraft)
    -> Result<(), Vec<DomainValidationError>>;

pub fn draft_resolver(&self) -> BindResolver {
    BindResolver::from_profiles(
        &active_keyboard_profile(&self.keyboard_registry.draft),
        &active_midi_profile(&self.midi_registry.draft),
    )
}
```

Never insert this resolver into the Bevy world.

- [ ] **Step 4: Expose non-writing validation**

Add `validate_config(&Config) -> Result<(), Vec<ConfigValidationError>>` in `dtx_config::settings`; descriptor numeric values must be finite and within descriptor limits. Add:

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigValidationError { pub id: SettingId, pub message: String }

pub fn validate_keyboard_registry(path: &Path, value: &ProfileRegistry<KeyboardProfile>)
    -> Result<(), RegistryIoError>;
pub fn validate_midi_registry(path: &Path, value: &ProfileRegistry<MidiProfile>)
    -> Result<(), RegistryIoError>;
pub fn validate_keyboard_bindings(value: &ProfileRegistry<KeyboardProfile>)
    -> Result<(), BindingProfileError>;
pub fn validate_midi_bindings(value: &ProfileRegistry<MidiProfile>)
    -> Result<(), BindingProfileError>;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("profile {profile:?}: {source:?} also owns lane {lane:?}")]
pub struct BindingProfileError {
    pub profile: String,
    pub source: BindSource,
    pub lane: EChannel,
}
```

Registry validation reuses the existing private validator without writing. Binding validation checks every user profile and the selected built-in: live-system lane collisions fail with profile/source/lane; menu lane sharing succeeds. Existing save helpers call these same validators.

- [ ] **Step 5: Make config save atomic and implement session load**

Keep `dtx_config::save` stable, but replace direct `std::fs::write` with `dtx_persistence::replace_bytes`; map failure to `ConfigError::Atomic(String)`.

```rust
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct SettingsStorage {
    pub config: PathBuf,
    pub keyboard_registry: PathBuf,
    pub midi_registry: PathBuf,
    pub legacy_bindings: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryAccess { Writable, ReadOnly { path: PathBuf, reason: String } }

#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct SettingsAccess { pub keyboard: RegistryAccess, pub midi: RegistryAccess }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsBanner { pub path: PathBuf, pub message: String }

pub struct LoadedSettingsSession {
    pub draft: SettingsDraft,
    pub access: SettingsAccess,
    pub banners: Vec<SettingsBanner>,
}
```

`load_settings_session` maps Ready→Writable and LegacySession/ReadOnlyBuiltins→read-only fallback plus `SettingsBanner { path, message }`. Config recovery warning is a banner but retains existing savable-default policy. On Settings enter, install fresh draft/access/banners and reset overlays; no SongDb/MIDI resource is required.

- [ ] **Step 6: Verify and commit**

```sh
rustfmt --edition 2021 crates/dtx-config/src/lib.rs crates/dtx-config/src/settings.rs crates/dtx-input/src/profiles.rs crates/dtx-input/src/lib.rs crates/game-settings/src/{draft,session,state,lib}.rs
cargo test -p dtx-config --lib
cargo test -p dtx-input --lib profiles::tests
cargo test -p game-settings --lib
git add crates/dtx-config crates/dtx-input/src crates/game-settings/src
git commit -m "feat(settings): load validated three-domain drafts"
```

---

### Task 2: Apply atomically with partial-success and runtime truthfulness

**Files:**
- Create: `crates/game-settings/src/persistence.rs`
- Modify: `crates/game-settings/src/draft.rs`
- Modify: `crates/game-settings/src/lib.rs`

**Interfaces:**
- Consumes: Task 1 draft/validation/storage/access and established atomic save helpers.
- Produces: `SettingsPersistence`, `ApplyReport`, `apply_settings`, and `sync_committed_runtime`.

- [ ] **Step 1: Write failing validation, partial-write, and retry tests**

```rust
#[test]
fn validation_failure_calls_no_writer() {
    let mut draft = fixture_draft();
    draft.keyboard_registry.draft.active = "missing".into();
    let mut io = RecordingPersistence::default();
    assert!(matches!(
        apply_settings(&mut draft, &writable_access(), &paths(), &mut io),
        ApplyReport::ValidationFailed(_)
    ));
    assert!(io.calls.is_empty());
}

#[test]
fn partial_success_cleans_only_successes_and_retry_is_narrow() {
    let mut draft = three_dirty_domains();
    let mut io = RecordingPersistence::failing(SettingsDomain::KeyboardRegistry);
    let first = apply_settings(&mut draft, &writable_access(), &paths(), &mut io);
    assert_eq!(first.saved(), &[SettingsDomain::Config, SettingsDomain::MidiRegistry]);
    assert_eq!(draft.dirty_domains(), vec![SettingsDomain::KeyboardRegistry]);
    io.clear_failures_and_calls();
    assert!(apply_settings(&mut draft, &writable_access(), &paths(), &mut io).is_complete());
    assert_eq!(io.calls, vec![SettingsDomain::KeyboardRegistry]);
}
```

Add a temp-path integration failure proving successful files contain drafts, the failed path remains dirty/reported, and no whole-session success is shown.

- [ ] **Step 2: Run RED**

```sh
cargo test -p game-settings --lib persistence::tests -- --nocapture
```

Expected: compile failure because persistence APIs do not exist.

- [ ] **Step 3: Implement validation-first per-domain writes**

```rust
pub trait SettingsPersistence {
    fn save_config(&mut self, path: &Path, value: &Config) -> Result<(), String>;
    fn save_keyboard(&mut self, path: &Path, value: &ProfileRegistry<KeyboardProfile>) -> Result<(), String>;
    fn save_midi(&mut self, path: &Path, value: &ProfileRegistry<MidiProfile>) -> Result<(), String>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainWriteFailure { pub domain: SettingsDomain, pub path: PathBuf, pub message: String }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyReport {
    ValidationFailed(Vec<DomainValidationError>),
    Written { saved: Vec<SettingsDomain>, failed: Vec<DomainWriteFailure> },
}
```

`DiskSettingsPersistence` delegates to config/keyboard/MIDI save helpers. `apply_settings` validates all first, attempts only dirty domains in Config→Keyboard→MIDI order, treats dirty read-only registries as failures without I/O, and immediately copies each successful draft to its entry.

- [ ] **Step 4: Rebuild runtime from entry snapshots only**

```rust
#[allow(clippy::too_many_arguments)]
pub fn sync_committed_runtime(
    draft: &SettingsDraft,
    policy: &mut AccessibilityPolicy,
    prompt: &mut PromptSourcePreference,
    profiles: &mut ActiveInputProfiles,
    identity: &mut ActiveInputIdentity,
    resolver: &mut BindResolver,
    live: &mut LiveBindings,
);
```

Call this after every Apply result. Derive accessibility/prompt from `config.entry`; derive both active profiles from both registry entries, compose LiveBindings, rebuild resolver, update selected names/configured port, and keep connected port only if still matching. Successful entries contain the new values and failed entries retain the old persisted values, so this also removes any failed Config preview. Never read `.draft` here; PR4 readiness refresh observes resource changes.

- [ ] **Step 5: Wire Apply status and verify**

Add:

```rust
#[derive(Message, Debug, Clone, Copy)]
pub struct ApplySettings;

#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub struct SettingsSaveStatus {
    pub validation: Vec<DomainValidationError>,
    pub failures: Vec<DomainWriteFailure>,
    pub last_apply_complete: bool,
}
```

UI copy is `"{n} unsaved domains"`; errors include domain and path.

```sh
rustfmt --edition 2021 crates/game-settings/src/{persistence,draft,lib}.rs
cargo test -p game-settings --lib persistence::tests
git add crates/game-settings/src
git commit -m "feat(settings): apply domains with truthful partial failure"
```

---

### Task 3: Dispatch rows, restore previews, and guard typed exits

**Files:**
- Create: `crates/game-settings/src/rows.rs`
- Create: `crates/game-settings/src/exit.rs`
- Modify: `crates/game-settings/src/model.rs`
- Modify: `crates/game-settings/src/navigation.rs`
- Modify: `crates/game-settings/src/ui.rs`
- Modify: `crates/game-settings/src/lib.rs`

**Interfaces:**
- Consumes: PR5 row/source/preview/target types and Task 2 apply.
- Produces: stable row dispatch, preview messages, `SettingsExitRequest`/`Approved`, and dirty modal.

- [ ] **Step 1: Write failing dispatch and exit tests**

```rust
#[test]
fn config_adjust_requests_typed_preview() {
    let row = config_row(SettingId::MasterVolume, PreviewEffect::Volume);
    let mut draft = fixture_draft();
    assert_eq!(dispatch_row_command(&row, RowCommand::Adjust { delta: -1, coarse: false }, &mut draft),
        Ok(RowOutcome::Preview(PreviewEffect::Volume)));
}

#[test]
fn partial_apply_never_approves_pending_exit() {
    let mut pending = PendingSettingsExit(Some(SettingsExitTarget::Home));
    let mut modal = DirtyExitModal { open: true, ..Default::default() };
    assert_eq!(finish_apply_exit(false, &mut pending, &mut modal), None);
    assert_eq!(pending.0, Some(SettingsExitTarget::Home));
    assert!(modal.open);
}
```

Test clean approval, Keep Editing, Discard approval/restoration, Apply success, and preserved FullLayoutEditor target.

- [ ] **Step 2: Run RED**

```sh
cargo test -p game-settings --lib rows::tests -- --nocapture
cargo test -p game-settings --lib exit::tests -- --nocapture
```

- [ ] **Step 3: Implement row and preview contracts**

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingTarget { KeyboardLane(EChannel), KeyboardSystem(SystemVerb), MidiLane(EChannel), MidiSystem(SystemVerb) }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowCommand { Activate, Adjust { delta: i32, coarse: bool }, AcceptEdit, CancelEdit }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowOutcome { None, Preview(PreviewEffect), Navigate(SettingsTarget), Invoke(&'static str), BeginCapture(BindingTarget) }

#[derive(Message, Debug, Clone, PartialEq)]
pub struct PreviewChanged { pub effect: PreviewEffect, pub config: Config }

pub fn restore_entry_previews(draft: &SettingsDraft) -> Vec<PreviewChanged> {
    [PreviewEffect::Accessibility, PreviewEffect::PromptSource, PreviewEffect::Volume,
     PreviewEffect::VisualOpacity, PreviewEffect::Presentation]
        .into_iter().map(|effect| PreviewChanged { effect, config: draft.config.entry.clone() }).collect()
}
```

`dispatch_row_command` rejects disabled rows with their reason, uses descriptors for Config adjustment/coarse steps, returns Navigation/Action/typed capture, and restores `SettingsEditSnapshot` on cancel. Normal preview carries `config.draft`; discard carries `config.entry`. Extend `SettingsRow` with `value: String`; PR5 constructors use empty value.

Add `apply_pr6_preview`: Accessibility derives `AccessibilityPolicy`, PromptSource derives `PromptSourcePreference`; other effects are ignored until PR7. Edit/cancel/discard/apply-failure tests assert these resources always match the message's Config.

- [ ] **Step 4: Implement typed dirty exit**

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsExitTarget { Home, FullLayoutEditor }
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsExitRequest(pub SettingsExitTarget);
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsExitApproved(pub SettingsExitTarget);
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PendingSettingsExit(pub Option<SettingsExitTarget>);
pub enum DirtyExitChoice { KeepEditing, DiscardChanges, ApplyChanges }
```

Clean emits Approved. Dirty stores target and pushes ModalDialog. Keep clears target; Discard calls `discard_all`, sends `restore_entry_previews`, then approves; Apply approves only on complete success. Partial failure keeps modal/target. Replace PR5 direct Back with Request(Home); Approved(Home) emits `TransitionRequest(AppState::Title)`. PR7 independently reads Approved(FullLayoutEditor).

- [ ] **Step 5: Verify and commit**

```sh
rustfmt --edition 2021 crates/game-settings/src/{rows,exit,model,navigation,ui,lib}.rs
cargo test -p game-settings --lib
git add crates/game-settings/src
git commit -m "feat(settings): add previews and dirty exit flow"
```

---

### Task 4: Add deterministic search without freezing MIDI navigation

**Files:**
- Create: `crates/game-settings/src/search.rs`
- Modify: `crates/game-settings/src/ui.rs`
- Modify: `crates/game-settings/src/lib.rs`

**Interfaces:**
- Consumes: page rows, raw `KeyboardInput`, routed `NavAction`, contexts, deep links.
- Produces: `SearchEntry`, `SearchState`, deterministic ranking, raw ownership, deep-link activation.

- [ ] **Step 1: Write failing ranking and ownership tests**

```rust
#[test]
fn search_uses_semantic_fields_and_stable_ties() {
    let entries = fixture_catalog();
    assert_eq!(ids(rank_search("throne", &entries)), vec![RowId("kit.guided-throne")]);
    assert_eq!(ids(rank_search("pause", &entries)), vec![RowId("controls.system.pause")]);
    assert_eq!(ids(rank_search("kit port", &entries))[0], RowId("kit.port"));
}
```

Add App tests: printable key opens ModalDialog + RawInputOwned; raw arrows/Enter/Escape work; MIDI Down/Confirm activates; click emits MouseIntent; hover does not.

- [ ] **Step 2: Run RED**

```sh
cargo test -p game-settings --lib search::tests -- --nocapture
```

- [ ] **Step 3: Implement ranking and ownership**

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchEntry {
    pub target: SettingsTarget,
    pub stable_id: &'static str,
    pub label: String,
    pub description: String,
    pub keywords: Vec<&'static str>,
    pub category_path: String,
    pub current_value: String,
    pub ordinal: usize,
}
#[derive(Resource, Debug, Default, Clone, PartialEq, Eq)]
pub struct SearchState { pub open: bool, pub query: String, pub selected: usize }
```

Lowercase deterministically. Score exact ID/label 100, label prefix 80, label substring 60, keyword 50, category 40, description 20; sort descending score then ordinal. Empty query keeps catalog order. Never index debug/banner/disabled-reason text.

Printable keyboard in normal Tabs/Rows opens search, pushes ModalDialog, sets RawInputOwned. While open, keyboard is handled only as raw text/backspace/arrows/Enter/Escape. Read `NavAction` only when source is MIDI Kit; ModalDialog remains nonexclusive. Activation closes ownership, writes `SettingsDeepLink`, selects page, and resolves the real row with stale-target fallback.

- [ ] **Step 4: Verify and commit**

```sh
rustfmt --edition 2021 crates/game-settings/src/{search,ui,lib}.rs
cargo test -p game-settings --lib search::tests
cargo test -p game-shell --lib navigation::router::tests
git add crates/game-settings/src
git commit -m "feat(settings): add searchable deep links"
```

---

### Task 5: Complete Controls and exclusive binding capture

**Files:**
- Create: `crates/game-settings/src/pages/controls.rs`
- Create: `crates/game-settings/src/capture.rs`
- Modify: `crates/game-settings/src/pages/mod.rs`
- Modify: `crates/game-settings/src/model.rs`
- Modify: `crates/game-settings/src/rows.rs`
- Modify: `crates/game-settings/src/ui.rs`
- Modify: `crates/game-settings/src/lib.rs`

**Interfaces:**
- Consumes: registries/access, `reduce_registry`, all lanes/verbs, raw keyboard, LastMidiHit, binding policy.
- Produces: `PageContext`, complete Controls rows/workflows, `BindingCaptureState`, clear/rebind/cancel.

- [ ] **Step 1: Write failing Controls and capture tests**

```rust
#[test]
fn controls_contains_every_lane_and_system_verb() {
    let rows = controls::rows(&writable_context());
    for lane in BINDABLE_CHANNELS { assert!(has_keyboard_lane(&rows, lane)); }
    for verb in SYSTEM_VERBS { assert!(has_keyboard_system(&rows, verb)); }
}

#[test]
fn read_only_keyboard_disables_mutations_with_reason() {
    let rows = controls::rows(&read_only_keyboard_context("/readonly/keyboard-profiles.toml", "parse failed"));
    assert!(rows.iter().filter(|row| row.is_keyboard_mutation()).all(|row| matches!(
        &row.availability, RowAvailability::Disabled { reason }
        if reason.contains("/readonly/keyboard-profiles.toml") && reason.contains("parse failed")
    )));
}

#[test]
fn open_system_menu_capture_refuses_snare_note() {
    let mut draft = fixture_draft();
    assert_eq!(accept_candidate(BindingTarget::MidiSystem(SystemVerb::OpenSystemMenu),
        CaptureCandidate::MidiNote(38), &mut draft), Err(CaptureError::LaneOwned(EChannel::Snare)));
}
```

Test create/select/rename/duplicate/delete/built-in refusal; cancel exact restoration; capture context freezes router while LastMidiHit changes.

- [ ] **Step 2: Run RED**

```sh
cargo test -p game-settings --lib pages::controls::tests -- --nocapture
cargo test -p game-settings --lib capture::tests -- --nocapture
```

- [ ] **Step 3: Build page context and Controls**

```rust
pub struct PageContext<'a> {
    pub draft: &'a SettingsDraft,
    pub access: &'a SettingsAccess,
    pub readiness: &'a InputReadiness,
    pub identity: &'a ActiveInputIdentity,
    pub midi_connected: bool,
    pub last_midi_hit: &'a LastMidiHit,
    pub song_db: Option<&'a SongDb>,
    pub ports: &'a [String],
}
```

Order banner/profile/actions, gameplay lanes, every system verb including Pause/Restart, conflict/recovery, mouse policy status. Keep `RowId(pub &'static str)`; exhaustive lane/verb-to-literal functions return `controls.lane.SD`, `controls.system.pause`, etc. Display effective fallback as `Default recovery`; name live-system lane conflicts; label allowed menu sharing.

Maintain:

```rust
#[derive(Resource, Debug, Clone)]
pub struct SettingsDraftProfiles {
    pub keyboard: KeyboardProfile,
    pub midi: MidiProfile,
}
```

Refresh it from active registry drafts and use it for Settings prompt rendering and binding labels. This is a Settings-local render input only; do not replace global `ActiveInputProfiles` before Apply.

Profile operations use `reduce_registry`, validated names, suggested copy names, confirmation on delete, and modify only keyboard draft. Built-ins require Duplicate before editing. Clear changes only requested lane/verb.

- [ ] **Step 4: Implement exclusive capture**

```rust
pub enum CaptureCandidate { Key(KeyCode), MidiNote(u8) }
#[derive(Resource, Debug, Default, Clone)]
pub struct BindingCaptureState {
    pub target: Option<BindingTarget>,
    pub candidate: Option<CaptureCandidate>,
    pub error: Option<String>,
    before_keyboard: Option<ProfileRegistry<KeyboardProfile>>,
    before_midi: Option<ProfileRegistry<MidiProfile>>,
    last_seen_midi_at: Option<Instant>,
}
```

Begin snapshots relevant registry, pushes BindingCapture, sets RawInputOwned. Escape cancels, not binds. MIDI accepts only newer `LastMidiHit.at` and never resets it. Lane replacement requires confirmation when another lane owns source; menu systems may share; live systems refuse lane-owned sources with owner name. Accept/clear/cancel remain draft-only, pop context, clear ownership, and restore originating row. OnExit force-cancels.

- [ ] **Step 5: Verify and commit**

```sh
rustfmt --edition 2021 crates/game-settings/src/pages/{controls,mod}.rs crates/game-settings/src/{capture,model,rows,ui,lib}.rs
cargo test -p game-settings --lib
cargo test -p dtx-input --lib
git add crates/game-settings/src
git commit -m "feat(settings): complete controls and binding capture"
```

---

### Task 6: Complete Kit diagnostics/guided throne and Setup recovery

**Files:**
- Create: `crates/game-settings/src/pages/kit.rs`
- Create: `crates/game-settings/src/pages/setup.rs`
- Create: `crates/game-settings/src/kit.rs`
- Modify: `crates/game-settings/src/pages/mod.rs`
- Modify: `crates/game-settings/src/ui.rs`
- Modify: `crates/game-settings/src/lib.rs`

**Interfaces:**
- Consumes: MIDI ports/profile APIs, LastMidiHit, PR4 readiness/guided API, SongDb.
- Produces: complete Kit and Setup rows, `AvailableMidiPorts`, hit ownership, guided state, stable recovery links.

- [ ] **Step 1: Write failing Kit/Setup matrix tests**

```rust
#[test]
fn kit_contains_full_configuration_and_no_device_status() {
    let rows = kit::rows(&no_device_context());
    assert!(has_id(&rows, "kit.status.no-device"));
    assert!(has_id(&rows, "kit.port") && has_id(&rows, "kit.threshold"));
    for lane in BINDABLE_CHANNELS { assert!(has_midi_lane(&rows, lane)); }
    for verb in SYSTEM_VERBS { assert!(has_midi_system(&rows, verb)); }
    assert_eq!(throne_row_verbs(&rows), THRONE_VERBS);
}

#[test]
fn setup_is_capability_only_and_links_to_owners() {
    let rows = setup::rows(&keyboard_only_context());
    assert_eq!(value(&rows, "setup.keyboard"), "Ready");
    assert_eq!(target(&rows, "setup.complete-throne"), SettingsTarget::row(SettingsPage::Kit, "kit.throne.navigate-up"));
    assert_eq!(target(&rows, "setup.calibrate-latency"), SettingsTarget::row(SettingsPage::Audio, "audio.input-offset"));
    assert_eq!(target(&rows, "setup.manage-library"), SettingsTarget::row(SettingsPage::Library, "library.directory"));
    assert!(!has_id(&rows, "setup.play-gate"));
}
```

Test hit ownership reporting lane + all system owners, threshold below-status, empty SongDb, read-only MIDI, and seven guided outcomes.

- [ ] **Step 2: Run RED**

```sh
cargo test -p game-settings --lib pages::kit::tests -- --nocapture
cargo test -p game-settings --lib pages::setup::tests -- --nocapture
```

- [ ] **Step 3: Build complete Kit**

`AvailableMidiPorts(Vec<String>)` refreshes on enter and every second with `available_ports`, sorted/deduped. Port choices include None, discovered names, and configured unavailable name. Port/profile/threshold/binds edit only MIDI draft until Apply. MIDI profile create/select/rename/duplicate/delete mirrors Controls; duplicate retains port/threshold/binds.

Row order: readiness, port, profile/actions, threshold 0..127, live hit, every lane, every system verb, guided throne. Stable IDs are `kit.port`, `kit.profile.*`, `kit.threshold`, `kit.live-hit`, `kit.lane.<channel>`, `kit.system.<verb>`, `kit.throne.<verb>`. Live copy shows note, velocity, below-threshold, lane owner, and all menu owners. No device is status and does not disable draft editing unless registry is read-only.

```rust
#[derive(Resource, Debug, Default, Clone)]
pub struct GuidedThroneState {
    pub expected: Option<SystemVerb>,
    pub last_outcome: Option<GuidedHitOutcome>,
    pub last_seen_at: Option<Instant>,
}
```

Advance in `THRONE_VERBS` order using new LastMidiHit plus `test_throne_note`; render requirement sources/Missing/named Conflict. Clear/rebind uses Task 5 capture. OpenSystemMenu guidance explicitly asks for a spare lane-free note.

- [ ] **Step 4: Build complete Setup and stable links**

Render keyboard, MIDI gameplay, throne, selected profiles, configured/connected port, input-offset status, resolved library root/count/latest report, and registry warnings. Use PR4 enum precedence exactly; NoDevice is informational.

Add `SettingsTarget::row(page, &'static str)`. Recovery targets are Controls `controls.profile`, Kit `kit.throne.navigate-up`, Audio `audio.input-offset`, and Library `library.directory`. Audio/Library rows land in PR7; until then stale-link policy retains the requested page and safely selects its first enabled row/empty state. Do not duplicate calibration or scanning in Setup.

- [ ] **Step 5: Verify and commit**

```sh
rustfmt --edition 2021 crates/game-settings/src/pages/{kit,setup,mod}.rs crates/game-settings/src/{kit,ui,lib}.rs
cargo test -p game-settings --lib
cargo test -p dtx-input --lib readiness::tests
cargo check -p dtx-input --features midi
git add crates/game-settings/src
git commit -m "feat(settings): complete setup and kit pages"
```

---

### Task 7: Integrate scheduling, verify PR6, and hand off

**Files:**
- Modify: `crates/game-settings/src/lib.rs`
- Modify: `crates/game-settings/src/state.rs`
- Modify: `crates/game-settings/src/navigation.rs`
- Modify: `crates/game-settings/src/ui.rs`
- Modify only for discovered PR6 defects: files from Tasks 1–6.

**Interfaces:**
- Consumes: all PR6 modules.
- Produces: ordered runtime, integration evidence, reviewed branch ready for local merge.

- [ ] **Step 1: Write one end-to-end Bevy App test**

Create `integration_tests` with temp storage, empty SongDb, no MIDI, and required router resources. Assert: enter yields three clean domains and keyboard Ready; capture Confirm=Q dirties keyboard while global resolver lacks Q; search `threshold` owns raw keyboard and MIDI activates Kit row; config+MIDI edits make three dirty domains; injected keyboard write failure commits Config/MIDI only; retry commits keyboard and global resolver then sees Q; dirty Back offers Keep/Discard/Apply; partial Apply does not leave; Discard restores and emits Approved(Home); no SongLoading/Performance/editor/autoplay mutation occurs.

- [ ] **Step 2: Run integration RED, wire ordering, rerun GREEN**

```sh
cargo test -p game-settings --lib integration_tests -- --nocapture
```

Publish Settings context in `NavStackRefineSet`; route after publication; consume NavAction after `NavRouterSet`; raw search/capture runs before ordinary row navigation; persistence runs before runtime/page/UI refresh. OnExit pops SettingsTabs/Rows/Edit/ModalDialog/BindingCapture and clears RawInputOwned.

- [ ] **Step 3: Run static sweeps**

```sh
rg -n "SettingsDraft|SettingsExitRequest|SettingsExitApproved|BindingCaptureState|SearchState" crates/game-settings/src
rg -n "NextState<AppState>|std::fs::write|watch_folder|watched.folder" crates/game-settings crates/dtx-config/src/lib.rs
rg -n "InputReadiness" crates/game-settings/src crates/game-menu/src/home.rs
```

Expected: three domains only; no direct transition, non-atomic config write, watched-folder field, or Play gate.

- [ ] **Step 4: Run changed-package and workspace gates**

```sh
rustfmt --edition 2021 crates/dtx-config/src/{lib,settings}.rs crates/dtx-input/src/{profiles,lib}.rs crates/game-settings/src/*.rs crates/game-settings/src/pages/*.rs
cargo test -p dtx-config --lib
cargo test -p dtx-input --lib
cargo check -p dtx-input --features midi
cargo test -p game-shell --lib
cargo test -p game-settings --lib
cargo check -p dtxmaniars-desktop
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Expected: every command exits 0. Do not run workspace all-targets tests; if explicitly required, use `CARGO_BUILD_JOBS=1`.

- [ ] **Step 5: Record manual/virtual matrix**

At 1280×720, 1920×1080, and narrow width: keyboard-only Setup/Controls/search/apply/discard; mouse click/slider with hover not changing source; virtual MIDI search, Kit diagnostics/threshold/guided throne/conflict refusal; no-device/read-only banners; partial write retry; capture exclusivity; dirty Home exit. Mark real ports/hot-plug/physical velocity Pending when hardware is unavailable.

- [ ] **Step 6: Review and integrate**

Run `superpowers:requesting-code-review` against `main...HEAD`; fix every Critical/Important issue and rerun covering gates. Report exact automated/manual evidence and hardware boundary. Use `superpowers:finishing-a-development-branch` for local integration before PR7 starts from updated main.
