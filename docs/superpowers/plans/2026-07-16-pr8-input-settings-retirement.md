# PR8 Input and Settings Retirement Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Finish the program by adding Home readiness links, making Settings the only general settings surface, migrating the full layout editor to canonical `NavAction`, retiring transitional context/router code, and documenting the final architecture.

**Architecture:** Home renders `InputReadiness` as non-blocking deep links into Settings. The chart-backed editor is reduced to Lanes/Widgets and receives all ordinary keyboard/MIDI navigation through the shell router. Screens own their navigation contexts; gameplay publishes only Performance-specific live/pause/editor/practice/capture facts without clearing other owners' stack entries.

**Tech Stack:** Rust 2021/2024 by crate, Bevy 0.19 states/ECS/UI, `dtx-input` readiness, `game-settings` deep links, `game-shell` router/contexts, gameplay editor reducers, Markdown/ADR docs, Cargo workspace gates.

## Global Constraints

- Before editing, read the root and every touched crate's `AGENTS.md`, then read the reference files they require; cite ported mechanics as directed there.
- Play remains visible and unconditional regardless of readiness.
- Settings is the only general application/input settings surface.
- Full Layout Editor remains chart-backed and exposes only Lanes and Widgets.
- Song Select F1 is removed; Visuals -> Edit Full Layout is the only editor launcher.
- Ordinary editor navigation uses configured `SystemVerbHit -> NavAction`; no local keyboard-to-NavAction producer survives.
- `NavContext::LayoutEditor` is not an edit context. Editor reducers explicitly accept Navigate Left/Right and Decrease/Increase.
- Remove the router's LayoutEditor keyboard skip in the same commit that removes the local emitter.
- Screens/overlays push and pop only contexts they own; no per-frame `NavContextStack::clear()` replacement remains.
- Gameplay context publication retains live, pause, binding capture, editor, and practice facts only.
- Feature crates transition through `TransitionRequest`, never direct `NextState<AppState>`.
- `references/` remains read-only; this UX cleanup changes no gameplay mechanics.
- No `unwrap()` in production `crates/*`; no bare write-mode `cargo fmt --all`.
- Full workspace all-targets tests run only if explicitly required and then with `CARGO_BUILD_JOBS=1`.
- One logical commit per task; no AI co-author trailers; no remote push unless separately requested.

---

### Task 1: Add the non-blocking Home readiness panel and deep links

**Files:**
- Modify: `crates/game-menu/Cargo.toml`
- Modify: `crates/game-menu/src/home.rs`
- Modify: `crates/game-settings/src/model.rs`
- Modify: `crates/game-settings/src/state.rs`

**Interfaces:**
- Consumes: PR4 `InputReadiness`, PR5/PR6 `SettingsDeepLink`, Setup/Controls/Kit stable row IDs, library status, and latency config.
- Produces: `HomeReadinessRow`, `home_readiness_rows`, compact status panel, and pointer/semantic deep-link activation.

- [ ] **Step 1: Write failing pure panel tests**

Add tests in `home.rs`:

```rust
#[test]
fn readiness_rows_never_remove_or_disable_play() {
    let state = HomeState::default();
    let readiness = InputReadiness {
        keyboard_ready: true,
        midi_gameplay: MidiGameplay::NoDevice,
        throne: ThroneStatus::NoMidi,
    };
    let rows = home_readiness_rows(&readiness, false, false);
    assert_eq!(HomeItem::ALL[0], HomeItem::Play);
    assert_eq!(state.focused, HomeItem::Play);
    assert!(rows.iter().any(|row| row.target == SettingsTarget {
        page: SettingsPage::Kit,
        row: Some(RowId("midi-device")),
    }));
}

#[test]
fn complete_statuses_still_offer_manage_links() {
    let readiness = InputReadiness {
        keyboard_ready: true,
        midi_gameplay: MidiGameplay::Ready,
        throne: ThroneStatus::Ready,
    };
    let rows = home_readiness_rows(&readiness, true, true);
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|row| !row.label.is_empty()));
}
```

The four compact rows are Controls, Kit, Latency, and Library. Each target must name a real stable row created by PR6/PR7.

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p game-menu --lib home::tests::readiness -- --nocapture
```

Expected: compile failure because Home readiness rows and the game-settings dependency do not exist.

- [ ] **Step 3: Expose one deep-link consume helper**

In `game-settings`, add:

```rust
impl SettingsDeepLink {
    pub fn request(&mut self, target: SettingsTarget) { self.0 = Some(target); }
    pub fn take(&mut self) -> Option<SettingsTarget> { self.0.take() }
}
```

`enter_settings` consumes the target, switches page, resolves the row against current page data, and chooses Tabs when the page is empty or Rows at the resolved row otherwise. A stale row keeps the requested page and chooses the first enabled row.

- [ ] **Step 4: Render and activate readiness rows**

Add `game-settings` to `game-menu` dependencies. Render the status panel below Play/Settings/Exit, secondary in visual hierarchy. Each row includes a shape/text status marker plus a Link-style button.

On click or semantic activation:

```rust
deep_link.request(row.target);
request_transition(&mut transitions, AppState::Settings);
mouse_intent.write(MouseIntent); // pointer path only
```

Do not add readiness conditions to HomeItem::Play, Home command reduction, or Song Select transition.

- [ ] **Step 5: Verify and commit**

```sh
rustfmt --edition 2024 crates/game-menu/src/home.rs
rustfmt --edition 2021 crates/game-settings/src/model.rs crates/game-settings/src/state.rs
cargo test -p game-settings --lib
cargo test -p game-menu --lib home::tests
git add crates/game-menu/Cargo.toml crates/game-menu/src/home.rs crates/game-settings/src/model.rs crates/game-settings/src/state.rs Cargo.lock
git commit -m "feat(home): add readiness deep links"
```

---

### Task 2: Make Visuals the sole Lanes/Widgets editor entry

**Files:**
- Modify: `crates/game-menu/src/song_select.rs`
- Modify: `crates/game-menu/src/title.rs`
- Modify: `crates/game-settings/src/editor.rs`
- Modify: `crates/game-shell/src/states.rs`
- Modify: `crates/gameplay-drums/src/editor/mod.rs`
- Modify: `crates/gameplay-drums/src/editor/tabs.rs`
- Modify: `crates/gameplay-drums/src/editor/ui.rs`
- Modify: `crates/gameplay-drums/src/editor/panel.rs`
- Modify: `crates/gameplay-drums/src/editor/footer.rs`

**Interfaces:**
- Consumes: PR7 return-aware editor adapter and Visuals page action.
- Produces: `request_full_layout_editor`, `CustomizeTab::VISIBLE == [Lanes, Widgets]`, and one visible editor route.

- [ ] **Step 1: Write failing route and tab tests**

Replace old tab tests with:

```rust
#[test]
fn full_layout_editor_has_only_lanes_and_widgets() {
    assert_eq!(CustomizeTab::VISIBLE, [CustomizeTab::Lanes, CustomizeTab::Widgets]);
    assert_eq!(CustomizeTab::Lanes.next(), CustomizeTab::Widgets);
    assert_eq!(CustomizeTab::Widgets.next(), CustomizeTab::Lanes);
}
```

Add a Song Select test that F1 produces no editor transition and a Visuals adapter test that still sets `PendingCustomizeTab(Some(Widgets))` and return target Settings.

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p game-shell --lib states::tests::full_layout_editor_has_only_lanes_and_widgets -- --nocapture
cargo test -p game-menu --lib song_select::tests -- --nocapture
```

Expected: failures because eight Customize tabs and the F1 path still exist.

- [ ] **Step 3: Rename the launcher and remove Song Select F1**

Rename `request_gameplay_settings` and every remaining call/test to `request_full_layout_editor`. Its final signature accepts the cross-screen selected-song resource, pending tab, editor session, return target, and transition writer; it always sets Widgets. Remove the Song Select F1 raw shortcut, legend trigger, and imports. Keep no compatibility alias.

- [ ] **Step 4: Restrict the editor rail and remove general-setting presentation**

Keep the internal enum variants temporarily so unrelated runtime/config code does not need a destructive rewrite, but make the only reachable rail sequence:

```rust
impl CustomizeTab {
    pub const VISIBLE: [Self; 2] = [Self::Lanes, Self::Widgets];
}
```

Change `next`, `prev`, rail spawning, pointer tab activation, and Page/Tab navigation to use `VISIBLE` only. Reject any pending non-visible tab by normalizing it to Widgets in `sync_active_tab_on_open`. Remove general-settings Save/Discard buttons and binding/calibration launch controls from the visible footer/chrome. Internal descriptor/config/profile modules may remain compiled for runtime compatibility, but no route, rail button, deep link, or keyboard cycle can activate them. Do not remove lane-profile or widget-layout persistence.

- [ ] **Step 5: Verify and commit**

```sh
rg -n "request_gameplay_settings" crates --glob '*.rs'
rg -n "CustomizeTab::VISIBLE|for .*CustomizeTab::ALL|CustomizeTab::SETTINGS" crates/gameplay-drums/src/editor --glob '*.rs'
rustfmt --edition 2024 crates/game-menu/src/song_select.rs crates/game-menu/src/title.rs crates/game-shell/src/states.rs
rustfmt --edition 2021 crates/game-settings/src/editor.rs crates/gameplay-drums/src/editor/mod.rs crates/gameplay-drums/src/editor/tabs.rs crates/gameplay-drums/src/editor/ui.rs crates/gameplay-drums/src/editor/panel.rs crates/gameplay-drums/src/editor/footer.rs
cargo test -p game-shell --lib states::tests
cargo test -p game-menu --lib
cargo test -p game-settings --lib
cargo test -p gameplay-drums --lib editor
cargo test -p gameplay-drums --test editor
cargo test -p gameplay-drums --test editor_panel
git add -A crates/game-menu crates/game-settings crates/game-shell crates/gameplay-drums/src/editor
git commit -m "refactor(editor): restrict full layout editor surface"
```

Expected: zero obsolete launcher matches; every rail-spawn/cycle site uses `VISIBLE`, and no visible footer/chrome path iterates SETTINGS.

---

### Task 3: Migrate layout-editor navigation to the shell router atomically

**Files:**
- Modify: `crates/game-shell/src/navigation/context.rs`
- Modify: `crates/game-shell/src/navigation/router.rs`
- Modify: `crates/gameplay-drums/src/editor/keyboard_nav.rs`
- Modify: `crates/gameplay-drums/src/editor/lanes_panel.rs`
- Modify: `crates/gameplay-drums/src/editor/drag.rs`
- Modify: `crates/gameplay-drums/src/editor/close_dialog.rs`
- Modify: `crates/gameplay-drums/src/editor/ui.rs`
- Modify: `crates/gameplay-drums/src/editor/selection_box.rs`

**Interfaces:**
- Consumes: router-delivered `NavAction` for keyboard and MIDI.
- Produces: no local `keyboard_emit_nav`, no LayoutEditor router skip, and explicit editor reducer verb handling.

- [ ] **Step 1: Write failing router/editor parity tests**

In router tests, change the LayoutEditor expectation to:

```rust
assert_eq!(
    route(Some(NavContext::LayoutEditor), SystemVerb::NavigateLeft,
        VerbSource::Keyboard, false, &mut guard, now),
    Routed::Menu(NavAction {
        verb: SystemVerb::NavigateLeft,
        source: InputSource::Keyboard,
        coarse: false,
        repeated: false,
    }),
);
```

Add reducer tests in lanes/keyboard navigation showing NavigateLeft and Decrease produce the same negative adjustment, NavigateRight and Increase the same positive adjustment, for both keyboard and MIDI envelopes. Add an App test that one keyboard arrow produces exactly one state change.

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p game-shell --lib navigation::router::tests -- --nocapture
cargo test -p gameplay-drums --lib editor::keyboard_nav::tests -- --nocapture
```

Expected: old router translates LayoutEditor arrows and route_verbs suppresses keyboard delivery; editor still has a local producer.

- [ ] **Step 3: Remove special routing and local production in one change**

Remove `NavContext::LayoutEditor` from `is_edit`. Delete the `route_verbs` conditional that skips keyboard menu delivery when LayoutEditor owns the stack. Delete `keyboard_emit_nav` and its plugin registration. Ordinary arrows/Enter/Tab now arrive only through configured bindings and router delivery.

Keep truly raw editor shortcuts such as Ctrl+S and undo/redo separate; they are accelerators, not a second ordinary navigation producer.

- [ ] **Step 4: Normalize reducer acceptance**

Use one helper in editor navigation code:

```rust
fn horizontal_delta(verb: SystemVerb) -> Option<i32> {
    match verb {
        SystemVerb::NavigateLeft | SystemVerb::Decrease => Some(-1),
        SystemVerb::NavigateRight | SystemVerb::Increase => Some(1),
        _ => None,
    }
}
```

Apply it to rail tab changes, lane detail width/position, and widget keyboard nudge. Preserve `NavAction::coarse`. Modal/capture code may keep raw text/capture keys only while its owning context suppresses ordinary routing.

- [ ] **Step 5: Verify duplicate-free delivery and commit**

```sh
rg -n "keyboard_emit_nav|LayoutEditor.*skip|skip.*LayoutEditor|MessageWriter<NavAction>" crates/game-shell/src/navigation crates/gameplay-drums/src/editor
rustfmt --edition 2024 crates/game-shell/src/navigation/context.rs crates/game-shell/src/navigation/router.rs
rustfmt --edition 2021 crates/gameplay-drums/src/editor/keyboard_nav.rs crates/gameplay-drums/src/editor/lanes_panel.rs crates/gameplay-drums/src/editor/drag.rs crates/gameplay-drums/src/editor/close_dialog.rs crates/gameplay-drums/src/editor/ui.rs crates/gameplay-drums/src/editor/selection_box.rs
cargo test -p game-shell --lib navigation
cargo test -p gameplay-drums --lib editor
cargo test -p gameplay-drums --test editor_lanes
cargo test -p gameplay-drums --test editor_canvas
git add crates/game-shell/src/navigation crates/gameplay-drums/src/editor
git commit -m "refactor(editor): route semantic navigation through shell"
```

Expected: no local NavAction producer in editor and no LayoutEditor router exception.

---

### Task 4: Replace global stack reconciliation with owner-scoped contexts

**Files:**
- Modify: `crates/game-menu/src/home.rs`
- Modify: `crates/game-menu/src/song_select.rs`
- Modify: `crates/game-menu/src/song_ready.rs`
- Modify: `crates/game-menu/src/song_loading.rs`
- Modify: `crates/game-results/src/lib.rs`
- Modify: `crates/game-settings/src/navigation.rs`
- Modify: `crates/gameplay-drums/src/menu_nav.rs`
- Modify: `crates/gameplay-drums/src/pause.rs`
- Modify: `crates/gameplay-drums/src/editor/mod.rs`
- Modify: `crates/gameplay-drums/src/practice/hud/setup.rs`

**Interfaces:**
- Consumes: `NavContextStack::{push,pop}` and `NavStackWriteSet/NavStackRefineSet`.
- Produces: screen/overlay-owned lifecycle and Performance-only fact publication.

- [ ] **Step 1: Write failing ownership tests**

Add App tests for each state lifecycle:

```rust
// OnEnter Title pushes Home; OnExit pops only Home.
// Song Select pushes Songs, focus refinement swaps Songs/Difficulty.
// Song Ready swaps only Song Select/Ready contexts and restores Songs on close.
// SongLoading and Results push/pop their own context.
// Settings owns Tabs/Rows/Edit.
// Opening Pause pushes PauseMenu over LiveGameplay; closing pops PauseMenu.
// Opening editor/practice/capture changes only Performance-owned contexts.
```

Add a sentinel context test: push `ModalDialog`, run a non-owning screen update, and assert it is not cleared.

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p gameplay-drums --lib menu_nav::tests -- --nocapture
cargo test -p game-menu --lib nav_context -- --nocapture
```

Expected: the transitional publisher calls `stack.clear()` and replaces the whole stack per frame.

- [ ] **Step 3: Give non-Performance screens explicit lifecycle ownership**

Add small OnEnter/OnExit helpers per screen:

```rust
fn push_home(mut stack: ResMut<NavContextStack>) { stack.push(NavContext::Home); }
fn pop_home(mut stack: ResMut<NavContextStack>) { stack.pop(NavContext::Home); }
```

Use the corresponding named contexts for Song Select, SongLoading, Results, and Settings. Song Ready/focus refiners pop only their own alternative contexts before pushing the desired one. Never call `clear()` outside explicit hard reset tests.

- [ ] **Step 4: Narrow gameplay publication to Performance facts**

Replace `owning_context(AppState, ...)` with:

```rust
fn performance_context(
    pause: PauseState,
    editor_open: bool,
    capture_armed: bool,
    practice_phase: Option<PracticePhase>,
) -> NavContext;
```

It returns BindingCapture, LayoutEditor, PauseMenu, PracticeSetupSettings, or LiveGameplay by precedence. The publisher runs only in Performance, pops only those five Performance-owned contexts, then pushes the desired one. OnExit Performance pops those five. Remove Title/SongSelect/Result/SongLoading branches and delete `set_stack`/all `stack.clear()` calls.

- [ ] **Step 5: Verify and commit**

```sh
rg -n "stack\.clear\(|set_stack\(|owning_context\(" crates --glob '*.rs'
rustfmt --edition 2024 crates/game-menu/src/home.rs crates/game-menu/src/song_select.rs crates/game-menu/src/song_ready.rs crates/game-menu/src/song_loading.rs crates/game-results/src/lib.rs
rustfmt --edition 2021 crates/game-settings/src/navigation.rs crates/gameplay-drums/src/menu_nav.rs crates/gameplay-drums/src/pause.rs crates/gameplay-drums/src/editor/mod.rs crates/gameplay-drums/src/practice/hud/setup.rs
cargo test -p game-shell --lib navigation
cargo test -p game-menu --lib
cargo test -p game-results --lib
cargo test -p game-settings --lib
cargo test -p gameplay-drums --lib menu_nav::tests
git add crates/game-menu crates/game-results crates/game-settings/src/navigation.rs crates/gameplay-drums/src/menu_nav.rs crates/gameplay-drums/src/pause.rs crates/gameplay-drums/src/editor/mod.rs crates/gameplay-drums/src/practice/hud/setup.rs
git commit -m "refactor(nav): make screens own context lifecycles"
```

Expected static sweep: no production `stack.clear`, `set_stack`, or global `owning_context` remains.

---

### Task 5: Sweep transitional symbols and document the final boundary

**Files:**
- Create: `docs/decisions/0017-unified-input-and-settings-boundary.md`
- Modify: `docs/decisions/README.md`
- Modify: `docs/roadmap.md`
- Modify: `docs/contributing.md`
- Modify: `docs/data-and-persistence.md`
- Modify: `AGENTS.md`
- Modify: affected crate `AGENTS.md` files whose contracts changed.

**Interfaces:**
- Consumes: final code and approved program design.
- Produces: maintained architecture/persistence truth and zero stale transitional claims.

- [ ] **Step 1: Run the stale-symbol inventory**

```sh
rg -n "request_gameplay_settings|spawn_nav_legend|PadNavHit|NavSource|verb_for_lane|keyboard_emit_nav|stack\.clear\(|LayoutEditor.*is_edit|MidiConnected.*legend" crates app docs AGENTS.md --glob '*.{rs,md}'
```

Classify every match as code to delete, historical documentation that needs a dated correction, or a test asserting absence. Do not leave maintained docs describing retired behavior.

- [ ] **Step 2: Write ADR-0017 with the complete schema**

Use headings `Context`, `Decision`, `Evidence`, `Consequences`, and `Supersedes`. Record:

```text
- SystemVerb is the persisted non-lane vocabulary.
- dtx-input owns effective binding/readiness; game-shell owns context routing.
- screens own contexts and consume NavAction.
- game-settings is the only general Settings surface and owns three-domain drafts.
- full layout editor is Lanes/Widgets only.
- readiness informs but never gates Play.
```

Link the approved spec and executable tests; do not invent reference-mechanics evidence for UX decisions.

- [ ] **Step 3: Update maintained documentation**

Add the PR1–PR8 program to roadmap status with automated/manual status. Document the three persistence paths (config, keyboard registry, MIDI registry), prompt preference inside AccessibilityConfig, and partial-apply semantics in `data-and-persistence.md`. Add `game-settings` to crate-layer tables and update crate handbooks for current ownership/tests.

- [ ] **Step 4: Verify docs and commit**

```sh
cargo test -p docs-check
cargo run -p docs-check
git diff --check
git add docs AGENTS.md crates/*/AGENTS.md
git commit -m "docs: record unified input and settings boundary"
```

Expected: docs checker and diff check pass; stale-symbol inventory has no maintained-code matches.

---

### Task 6: Execute the final cumulative QA matrix and integrate

**Files:**
- Modify only for defects found by the matrix; commit each correction separately.
- Record manual/open evidence in the final handoff.

**Interfaces:**
- Consumes: cumulative PR3–PR8 program.
- Produces: fully reviewed branch eligible for local merge to `main`.

- [ ] **Step 1: Run all cumulative changed-package tests serially**

```sh
cargo test -p dtx-config --lib
cargo test -p dtx-input --lib
cargo test -p dtx-ui --lib
cargo test -p game-shell --lib
cargo test -p game-shell --test all_stages_reachable
cargo test -p game-settings --lib
cargo test -p game-menu --lib
cargo test -p game-results --lib
cargo test -p dtx-library --lib
cargo test -p dtx-library --test import
cargo test -p gameplay-drums --lib
cargo test -p gameplay-drums --test bindings_lane_pipeline
cargo test -p gameplay-drums --test editor
cargo test -p gameplay-drums --test editor_canvas
cargo test -p gameplay-drums --test editor_lanes
cargo test -p gameplay-drums --test editor_panel
cargo test -p gameplay-drums --test editor_session
cargo test -p gameplay-drums --test practice_hud
cargo test -p gameplay-drums --test practice_mode
```

Expected: every command exits 0.

- [ ] **Step 2: Run repository-wide gates**

```sh
cargo fmt --all -- --check
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p docs-check
cargo run -p docs-check
git diff --check
```

Expected: every command exits 0. Do not substitute an unconstrained workspace all-targets test.

- [ ] **Step 3: Run final stale sweeps**

```sh
rg -n "request_gameplay_settings|PadNavHit|NavSource|verb_for_lane|keyboard_emit_nav|spawn_nav_legend|stack\.clear\(" crates app --glob '*.rs'
rg -n "NextState<AppState>" crates/game-settings crates/game-menu crates/game-results
rg -n "for .*CustomizeTab::ALL|for .*CustomizeTab::SETTINGS" crates/gameplay-drums/src/editor --glob '*.rs'
```

Expected: zero matches except an explicit test string that asserts absence; no editor rail site iterates legacy groups; Settings/game-menu/results have no direct AppState writer.

- [ ] **Step 4: Manual runtime matrix**

At 1280×720, 1920×1080, and a narrow window record:

1. keyboard-only Home -> Settings -> every page -> Play -> Pause -> Results;
2. mouse click/wheel/drag source switching without hover theft;
3. virtual MIDI navigation, search, capture, throne guidance, and editor navigation;
4. empty library/no MIDI/read-only paths and partial-save failure presentation;
5. editor launch disabled with no chart, then Settings -> editor -> Settings round trip with chart and autoplay restoration;
6. Home readiness deep links while Play remains unconditional;
7. Standard/Large/XLarge text and Reduced Motion/Flashes;
8. BRP inspection when available;
9. physical MIDI and audible checks marked Pending when unavailable.

- [ ] **Step 5: Whole-branch review, correction loop, and local merge**

Run `superpowers:requesting-code-review` against `main...HEAD`. Fix every Critical/Important finding, rerun the smallest covering test plus affected package gates, and repeat review until clean. Invoke `superpowers:verification-before-completion` with fresh final evidence, then `superpowers:finishing-a-development-branch`.

Because the user authorized local integration, update the main worktree, merge the verified PR8 branch non-interactively, rerun the smallest post-merge smoke (`cargo check -p dtxmaniars-desktop` plus `git status --short --branch`), and report all six integrated PR commits, exact gates, manual/open evidence, and that no remote push occurred.
