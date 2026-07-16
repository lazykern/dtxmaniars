# PR3 Dynamic Prompt Bar Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace MIDI-gated, hard-coded navigation legends with a reusable prompt bar that follows the effective intentional input source and renders the active profile's real bindings on Home, Song Select, Song Ready, Pause, Practice, Results, and their player-facing dialogs.

**Architecture:** `dtx-input` first exposes effective keyboard/MIDI sources and makes keyboard menu fallback independent of MIDI. `dtx-ui::widget::nav_legend` becomes a semantic prompt model plus renderer. Screens provide actions through typed triggers (`SystemVerb`, modified semantic verbs, fixed screen-local `KeyCode` accelerators, and semantic mouse gestures), while `game-shell` converts `PromptSourcePreference × LastIntentionalInputSource` into the prompt device and updates every bar before rendering. The renderer reads `dtx_input::ActiveInputProfiles`, calls the same effective-source API as `BindResolver`, formats keyboard keys and MIDI lane/note labels, and never consults `MidiConnected`; screen pointer systems emit `MouseIntent` only for click, wheel, or drag.

**Tech Stack:** Rust 2021/2024 by crate, Bevy 0.19 ECS/UI, `dtx-input` profile bindings, `dtx-ui` semantic typography/accessibility, Cargo package tests.

## Global Constraints

- Before editing, read the root and every touched crate's `AGENTS.md`, then read the reference files they require; cite ported mechanics as directed there.
- This PR is UX/UI work under ADR-0010; it changes no judgment, scoring, lane order, chart parsing, scroll, or default-binding mechanics.
- `dtx-ui` is Game layer and may depend on Engine `dtx-input` and Pure `dtx-core`; it must not depend on `game-shell`, because `game-shell` already depends on `dtx-ui`.
- Screens declare semantics and typed triggers, never literal device-label strings such as `"HH"`, `"Enter"`, or `"Esc"`.
- Prompt rendering and runtime resolution call the same `dtx-input` effective-source helpers; neither reconstructs fallback independently.
- A MIDI binding never suppresses a missing keyboard menu fallback. Effective-source queries never mutate persisted profiles.
- Effective source is `PromptSourcePreference::Always(source)` when locked, otherwise `LastIntentionalInputSource`.
- Pointer motion and hover never change the source; only click, non-zero wheel, and an actual drag emit `MouseIntent`.
- Keyboard and mouse prompts render with `MidiConnected(false)` or with no `MidiConnected` resource.
- MIDI labels use a lane short name for a lane-owned note and `N<note>` for a spare note; duplicate labels are removed in stable order.
- An advertised action with no effective binding renders `Unbound`; missing resources and malformed/empty profiles never panic.
- Prompt text uses `SemanticText(TypographyRole::Hint)` so Standard/Large/XLarge accessibility scaling remains centralized.
- Preserve screen-local accelerators (Song Select Shift+Enter/F5, Results R/Tab/Space, Practice Space and mini-strip shortcuts); represent them as typed triggers rather than static strings.
- Do not remove mouse-operable buttons.
- The layout editor's local keyboard routing and static footer remain transitional until PR8. Keep a narrowly named legacy pair-rendering adapter only for its existing panel call sites.
- No `unwrap()` in non-test code under `crates/*`.
- Do not run bare `cargo fmt --all`; format only touched files with their crate edition, then verify with `cargo fmt --all -- --check`.
- Use the shared Cargo target directory. Serialize Cargo builds and never run `cargo test --workspace --all-targets`.
- One logical commit per task; no AI co-author trailers.

---

### Task 1: Make effective bindings a shared dtx-input contract

**Files:**
- Modify: `crates/dtx-input/src/resolver.rs`
- Modify: `crates/dtx-input/src/lib.rs`

**Interfaces:**
- Consumes: `KeyboardProfile`, `MidiProfile`, `InputBindings`, `SystemVerb`, and `default_menu_keyboard_sources`.
- Produces: `effective_keyboard_sources(&KeyboardProfile, SystemVerb) -> Vec<KeyCode>` and `effective_midi_sources(&MidiProfile, SystemVerb) -> Vec<u8>`; `BindResolver` applies the same per-device rule.

- [ ] **Step 1: Write failing effective-source tests**

Add these tests to `resolver.rs`:

```rust
#[test]
fn midi_binding_does_not_suppress_keyboard_menu_fallback() {
    let keyboard = KeyboardProfile { map: HashMap::new(), system: HashMap::new() };
    let mut midi = MidiProfile::default();
    midi.system.insert(SystemVerb::Confirm, vec![36]);

    assert_eq!(
        effective_keyboard_sources(&keyboard, SystemVerb::Confirm),
        vec![KeyCode::Enter],
    );
    assert_eq!(effective_midi_sources(&midi, SystemVerb::Confirm), vec![36]);
    let resolver = BindResolver::from_profiles(&keyboard, &midi);
    assert_eq!(
        resolver.system_for_key(KeyCode::Enter).collect::<Vec<_>>(),
        vec![SystemVerb::Confirm],
    );
}

#[test]
fn configured_keyboard_binding_replaces_fallback_and_live_verbs_stay_unbound() {
    let mut keyboard = KeyboardProfile { map: HashMap::new(), system: HashMap::new() };
    keyboard.system.insert(SystemVerb::Confirm, vec![KeyCode::KeyQ]);

    assert_eq!(
        effective_keyboard_sources(&keyboard, SystemVerb::Confirm),
        vec![KeyCode::KeyQ],
    );
    assert!(effective_keyboard_sources(&keyboard, SystemVerb::Pause).is_empty());
}

#[test]
fn effective_queries_do_not_mutate_profiles() {
    let keyboard = KeyboardProfile { map: HashMap::new(), system: HashMap::new() };
    let before = keyboard.clone();
    let _ = effective_keyboard_sources(&keyboard, SystemVerb::NavigateUp);
    assert_eq!(keyboard, before);
}
```

- [ ] **Step 2: Run the focused test and verify RED**

```sh
cargo test -p dtx-input --lib resolver::tests::midi_binding_does_not_suppress_keyboard_menu_fallback -- --nocapture
```

Expected: compile failure because the effective-source functions do not exist.

- [ ] **Step 3: Implement the public effective-source functions**

Add to `resolver.rs` and re-export from `lib.rs`:

```rust
pub fn effective_keyboard_sources(
    profile: &KeyboardProfile,
    verb: SystemVerb,
) -> Vec<KeyCode> {
    let configured = profile.system.get(&verb).cloned().unwrap_or_default();
    if !configured.is_empty() {
        return configured;
    }
    crate::bindings::default_menu_keyboard_sources(verb)
        .iter()
        .filter_map(|source| match source {
            BindSource::Key(key) => Some(*key),
            BindSource::Midi { .. } => None,
        })
        .collect()
}

pub fn effective_midi_sources(profile: &MidiProfile, verb: SystemVerb) -> Vec<u8> {
    profile.system.get(&verb).cloned().unwrap_or_default()
}
```

- [ ] **Step 4: Make resolver fallback per device**

In `BindResolver::from_bindings`, replace the combined `bound.is_empty()` branch with two ordered lists: configured keyboard sources, falling back to `default_menu_keyboard_sources(verb)` only when that keyboard list is empty; and configured MIDI sources with no injected fallback. Feed both lists through the existing lane-sharing/collision checks. Keep configured order and never inject live-system defaults.

Add a direct `InputBindings` regression where Confirm has only `BindSource::Midi { note: 36 }` and assert both Enter and note 36 resolve to Confirm.

- [ ] **Step 5: Verify and commit**

```sh
rustfmt --edition 2021 crates/dtx-input/src/resolver.rs crates/dtx-input/src/lib.rs
cargo test -p dtx-input --lib
cargo check -p dtx-input
cargo check -p dtx-input --features midi
git add crates/dtx-input/src/resolver.rs crates/dtx-input/src/lib.rs
git commit -m "fix(input): keep keyboard menu fallback device-local"
```

---

### Task 2: Build the binding-aware prompt model and renderer

**Files:**
- Modify: `crates/dtx-ui/Cargo.toml`
- Replace: `crates/dtx-ui/src/widget/nav_legend.rs`
- Modify: `crates/dtx-ui/src/lib.rs`

**Interfaces:**
- Consumes: `dtx_input::{ActiveInputProfiles, SystemVerb, KeyCode, effective_keyboard_sources, effective_midi_sources}` and `dtx_core::EChannel::short_name()` through the public profile maps.
- Produces: `PromptDevice`, `PromptDevices`, `MouseGesture`, `PromptTrigger`, `PromptAction`, `PromptSpec`, `PromptBar`, `PromptBarBundle`, `PromptBarUpdateSet`, and `render_prompt_items`.
- Transitional: preserves `NavLegend`, `LegendItem`, and `spawn_legacy_nav_legend` for layout-editor-only callers until PR8; a temporary `spawn_nav_legend` forwarding alias keeps downstream crates compiling while Tasks 3–7 migrate them.

- [ ] **Step 1: Add failing pure rendering tests**

In `nav_legend.rs`, replace the old tuple-shape test with tests that construct explicit profiles and assert:

```rust
#[test]
fn keyboard_prompt_uses_configured_binding_without_midi() {
    let mut profiles = ActiveInputProfiles::default();
    profiles.keyboard.system.insert(SystemVerb::Confirm, vec![KeyCode::KeyQ]);
    profiles.midi.system.clear();
    let spec = PromptSpec::new(vec![
        PromptAction::new("Confirm", [PromptTrigger::Verb(SystemVerb::Confirm)]),
    ]);

    assert_eq!(
        render_prompt_items(&spec, PromptDevice::Keyboard, &profiles),
        vec![RenderedPrompt::enabled("Q", "Confirm")],
    );
}

#[test]
fn midi_prompt_uses_lane_name_then_spare_note_number() {
    let mut profiles = ActiveInputProfiles::default();
    profiles.midi.system.insert(SystemVerb::NavigateUp, vec![42]);
    profiles.midi.system.insert(SystemVerb::OpenSystemMenu, vec![37]);
    let spec = PromptSpec::new(vec![
        PromptAction::new("Move", [PromptTrigger::Verb(SystemVerb::NavigateUp)]),
        PromptAction::new(
            "Pause",
            [PromptTrigger::Verb(SystemVerb::OpenSystemMenu)],
        ),
    ]);

    assert_eq!(
        render_prompt_items(&spec, PromptDevice::MidiKit, &profiles),
        vec![
            RenderedPrompt::enabled("HH", "Move"),
            RenderedPrompt::enabled("N37", "Pause"),
        ],
    );
}

#[test]
fn unbound_advertised_verb_is_safe() {
    let mut profiles = ActiveInputProfiles::default();
    profiles.keyboard.system.insert(SystemVerb::Pause, Vec::new());
    profiles.midi.system.insert(SystemVerb::Pause, Vec::new());
    let spec = PromptSpec::new(vec![
        PromptAction::new("Pause", [PromptTrigger::Verb(SystemVerb::Pause)]),
    ]);

    assert_eq!(
        render_prompt_items(&spec, PromptDevice::Keyboard, &profiles),
        vec![RenderedPrompt::enabled("Unbound", "Pause")],
    );
}

#[test]
fn source_specific_triggers_do_not_leak_to_other_devices() {
    let profiles = ActiveInputProfiles::default();
    let spec = PromptSpec::new(vec![
        PromptAction::new("Rescan", [PromptTrigger::Key(KeyCode::F5)]),
        PromptAction::new("Select", [PromptTrigger::Mouse(MouseGesture::Click)]),
    ]);

    assert_eq!(
        render_prompt_items(&spec, PromptDevice::Keyboard, &profiles),
        vec![RenderedPrompt::enabled("F5", "Rescan")],
    );
    assert_eq!(
        render_prompt_items(&spec, PromptDevice::Mouse, &profiles),
        vec![RenderedPrompt::enabled("Click", "Select")],
    );
}
```

- [ ] **Step 2: Run the focused tests and verify RED**

Run:

```sh
cargo test -p dtx-ui --lib widget::nav_legend::tests -- --nocapture
```

Expected: compile failure because the semantic prompt types and renderer do not exist.

- [ ] **Step 3: Add allowed lower-layer dependencies**

Add workspace dependencies to `crates/dtx-ui/Cargo.toml`:

```toml
dtx-core = { workspace = true }
dtx-input = { workspace = true }
```

Do not add `game-shell`.

- [ ] **Step 4: Implement the semantic prompt types**

Use these public shapes in `nav_legend.rs`:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PromptDevice { Keyboard, Mouse, MidiKit, Gamepad }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseGesture { Click, Wheel, Drag }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptTrigger {
    Verb(SystemVerb),
    ShiftVerb(SystemVerb),
    Key(KeyCode),
    ShiftKey(KeyCode),
    Mouse(MouseGesture),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PromptDevices(u8);

impl PromptDevices {
    pub const KEYBOARD: Self = Self(1);
    pub const MOUSE: Self = Self(2);
    pub const MIDI_KIT: Self = Self(4);
    pub const GAMEPAD: Self = Self(8);
    pub const ALL: Self = Self(15);
    pub const fn union(self, other: Self) -> Self { Self(self.0 | other.0) }
    pub const fn contains(self, device: PromptDevice) -> bool {
        let flag = match device {
            PromptDevice::Keyboard => Self::KEYBOARD.0,
            PromptDevice::Mouse => Self::MOUSE.0,
            PromptDevice::MidiKit => Self::MIDI_KIT.0,
            PromptDevice::Gamepad => Self::GAMEPAD.0,
        };
        self.0 & flag != 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptAction {
    pub triggers: Vec<PromptTrigger>,
    pub text: &'static str,
    pub enabled: bool,
    pub devices: PromptDevices,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PromptSpec { pub actions: Vec<PromptAction> }

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedPrompt {
    pub binding: String,
    pub text: &'static str,
    pub enabled: bool,
}

#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct PromptBar {
    pub spec: PromptSpec,
    pub device: PromptDevice,
}

#[derive(Bundle)]
pub struct PromptBarBundle {
    pub prompt: PromptBar,
    pub node: Node,
}
```

Implement `PromptAction::new`, `with_devices`, `disabled`, `PromptSpec::new`, `RenderedPrompt::enabled`, and `PromptBarBundle::new`. `PromptBarBundle::new` starts at `PromptDevice::Keyboard` and uses the existing full-width, centered, wrapping row geometry.

- [ ] **Step 5: Implement exact binding formatting**

Implement:

```rust
pub fn render_prompt_items(
    spec: &PromptSpec,
    device: PromptDevice,
    profiles: &ActiveInputProfiles,
) -> Vec<RenderedPrompt>;
```

For each enabled or disabled action applicable to `device`:

1. Filter triggers to the current device.
2. For a keyboard `Verb`, call `effective_keyboard_sources(&profiles.keyboard, verb)`; do not inspect the MIDI profile or reconstruct fallback.
3. Prefix `Shift+` for `ShiftVerb`/`ShiftKey` after resolving the real key.
4. For MIDI, call `effective_midi_sources(&profiles.midi, verb)`; turn a lane-owned note into `EChannel::short_name()` and a spare note into `N{note}`.
5. Format keys centrally: arrows as `↑/↓/←/→`, `Escape` as `Esc`, `Enter`, `Tab`, `PageUp`, `PageDown`, `Space`, `Backspace`, `KeyX` as `X`, `Digit1` as `1`, and fall back to `Debug` for named keys.
6. Deduplicate while preserving trigger/profile order. Collapse all four arrow labels to `Arrows`; otherwise join bindings with `/`.
7. If an applicable semantic verb has no binding, return `Unbound`. If no trigger applies to the device, omit the action.

Add tests for all-four-arrow collapse, duplicate MIDI lane labels, shifted configured Confirm, disabled styling state, and `Gamepad -> Unbound`.

- [ ] **Step 6: Implement Bevy rendering and accessibility behavior**

Add marker `PromptBarContent` and set `PromptBarUpdateSet`. Register `refresh_prompt_bars` in `dtx_ui::plugin` before `SemanticTypographyUpdate`. The system must:

- rebuild a bar when `PromptBar` or `ActiveInputProfiles` changes;
- use `ActiveInputProfiles::default()` when the resource is absent;
- despawn only the prior `PromptBarContent` child;
- hide the bar when no actions apply;
- render each item as a binding chip plus semantic text;
- attach `SemanticText(TypographyRole::Hint)` to both texts and use disabled colors without removing the binding/action wording.

Add an ECS test that inserts `AccessibilityPolicy::from(&dtx_config::AccessibilityConfig { text_scale: dtx_config::TextScale::XLarge, ..Default::default() })`, spawns a `PromptBarBundle`, runs the UI systems, and asserts prompt text carries `SemanticText(Hint)` and the XLarge Hint font size.

- [ ] **Step 7: Preserve a layout-editor-only legacy adapter**

Keep `NavLegend` as the marker used by the editor's rebuild queries. Rename the raw-pair renderer to:

```rust
pub type LegendItem<'a> = (&'a str, &'a str);
pub fn spawn_legacy_nav_legend(
    parent: &mut ChildSpawnerCommands,
    theme: &Theme,
    items: &[LegendItem<'_>],
);
```

Add a temporary `spawn_nav_legend` forwarding alias with the old signature so each intermediate commit still compiles against unmigrated downstream crates. Do not add new calls to that alias. Add a module comment that `spawn_legacy_nav_legend` exists solely for the PR8 layout-editor router/chrome migration; Task 9 renames the remaining editor calls and deletes the temporary alias.

- [ ] **Step 8: Verify and commit**

Run:

```sh
rustfmt --edition 2021 crates/dtx-ui/src/widget/nav_legend.rs crates/dtx-ui/src/lib.rs
cargo test -p dtx-ui --lib
```

Expected: all `dtx-ui` tests pass, including the new prompt cases.

Commit:

```sh
git add crates/dtx-ui/Cargo.toml crates/dtx-ui/src/widget/nav_legend.rs crates/dtx-ui/src/lib.rs Cargo.lock
git commit -m "feat(ui): add binding-aware dynamic prompt bar"
```

---

### Task 3: Persist and synchronize prompt source policy

**Files:**
- Modify: `crates/game-shell/src/navigation/source.rs`
- Modify: `crates/game-shell/src/navigation/mod.rs`
- Modify: `crates/game-shell/Cargo.toml`
- Modify: `crates/dtx-config/src/lib.rs`
- Modify: `app/dtxmaniars-desktop/src/main.rs`

**Interfaces:**
- Consumes: `LastIntentionalInputSource`, `PromptSourcePreference`, `dtx_ui::widget::nav_legend::{PromptBar, PromptBarUpdateSet, PromptDevice}`.
- Produces: version-tolerant `dtx_config::PromptSourceMode`, `PromptSourcePreference::effective(last) -> InputSource`, config-to-runtime conversion, and `sync_prompt_sources` ordered before prompt rendering.

- [ ] **Step 1: Write failing policy tests**

Add:

```rust
#[test]
fn automatic_prompt_source_follows_last_intentional_source() {
    assert_eq!(
        PromptSourcePreference::Automatic.effective(InputSource::Mouse),
        InputSource::Mouse,
    );
}

#[test]
fn locked_prompt_source_wins_over_last_intentional_source() {
    assert_eq!(
        PromptSourcePreference::Always(InputSource::MidiKit)
            .effective(InputSource::Keyboard),
        InputSource::MidiKit,
    );
}
```

Add an App test that spawns a Keyboard `PromptBar`, inserts last source Mouse, updates, and sees `PromptDevice::Mouse`; then locks to MidiKit and sees `PromptDevice::MidiKit`. Add a `dtx-config` TOML test that an old `[accessibility]` table defaults to Automatic and every explicit mode round-trips.

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p game-shell --lib navigation::source::tests -- --nocapture
```

Expected: failure because `PromptSourceMode`, conversion, `effective`, and synchronization do not exist.

- [ ] **Step 3: Implement source conversion and synchronization**

Add exhaustive mappings:

```rust
impl PromptSourcePreference {
    pub fn effective(self, last: InputSource) -> InputSource {
        match self { Self::Automatic => last, Self::Always(source) => source }
    }
}

impl From<InputSource> for dtx_ui::widget::nav_legend::PromptDevice {
    fn from(source: InputSource) -> Self {
        match source {
            InputSource::Keyboard => Self::Keyboard,
            InputSource::Mouse => Self::Mouse,
            InputSource::MidiKit => Self::MidiKit,
            InputSource::Gamepad => Self::Gamepad,
        }
    }
}
```

Add `dtx-config = { workspace = true }` to `game-shell/Cargo.toml`. Add `PromptSourceMode { Automatic, Keyboard, Mouse, MidiKit, Gamepad }` to `dtx-config`, add `#[serde(default)] pub prompt_source: PromptSourceMode` to `AccessibilityConfig`, and initialize it to Automatic. Implement `From<dtx_config::PromptSourceMode> for PromptSourcePreference` exhaustively.

Implement `sync_prompt_sources` with `Res<LastIntentionalInputSource>`, `Res<PromptSourcePreference>`, and `Query<&mut PromptBar>`. Mutate a bar only when the device differs. Register it in `Update` after `NavRouterSet` and before `PromptBarUpdateSet`. In desktop startup, insert `PromptSourcePreference::from(config_report.config.accessibility.prompt_source)` before adding `GameShellPlugin`; `init_resource` must preserve that inserted value.

- [ ] **Step 4: Verify and commit**

```sh
rustfmt --edition 2021 crates/dtx-config/src/lib.rs app/dtxmaniars-desktop/src/main.rs
rustfmt --edition 2024 crates/game-shell/src/navigation/source.rs crates/game-shell/src/navigation/mod.rs
cargo test -p dtx-config --lib
cargo test -p game-shell --lib
cargo test -p game-shell --test all_stages_reachable
git add crates/dtx-config/src/lib.rs crates/game-shell/Cargo.toml crates/game-shell/src/navigation/source.rs crates/game-shell/src/navigation/mod.rs app/dtxmaniars-desktop/src/main.rs
git commit -m "feat(shell): persist prompt source preference"
```

---

### Task 4: Add Home and exit-dialog prompts; repair click source tracking

**Files:**
- Modify: `crates/game-menu/src/home.rs`

**Interfaces:**
- Consumes: `PromptBarBundle`, typed prompt triggers, `MouseIntent`.
- Produces: Home prompt spec and modal exit prompt spec; Home clicks switch the automatic source to Mouse.

- [ ] **Step 1: Add failing tests**

Add pure assertions for these specs:

```rust
fn advertises(spec: &PromptSpec, verb: SystemVerb, text: &str) -> bool {
    spec.actions.iter().any(|action| {
        action.text == text && action.triggers.contains(&PromptTrigger::Verb(verb))
    })
}

#[test]
fn home_prompt_declares_move_select_and_exit_semantics() {
    let spec = home_prompt_spec();
    assert!(advertises(&spec, SystemVerb::NavigateUp, "Move"));
    assert!(advertises(&spec, SystemVerb::Confirm, "Select"));
    assert!(advertises(&spec, SystemVerb::Back, "Exit"));
}

#[test]
fn exit_dialog_prompt_declares_horizontal_confirm_and_cancel() {
    let spec = exit_dialog_prompt_spec();
    assert!(advertises(&spec, SystemVerb::NavigateLeft, "Move"));
    assert!(advertises(&spec, SystemVerb::Confirm, "Select"));
    assert!(advertises(&spec, SystemVerb::Back, "Cancel"));
}
```

Add a `run_system_once(home_pointer_input)` test: `Interaction::Hovered` emits no `MouseIntent`; changing to `Pressed` emits exactly one and still produces the same Home command.

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p game-menu --lib home::tests -- --nocapture
```

- [ ] **Step 3: Spawn semantic prompt bars**

Add `home_prompt_spec()` with grouped `NavigateUp/NavigateDown -> Move`, `Confirm -> Select`, and `Back -> Exit`; include `Mouse(Click) -> Select`. Spawn its `PromptBarBundle` at the screen bottom.

Add `exit_dialog_prompt_spec()` with `NavigateLeft/NavigateRight -> Move`, `Confirm -> Select`, `Back -> Cancel`, plus `Mouse(Click) -> Select`; spawn it inside the dialog card so the parent's `Display::None` controls visibility.

- [ ] **Step 4: Emit intentional mouse input**

Add `MessageWriter<MouseIntent>` to `home_pointer_input`. Write once per frame only if at least one menu/dialog interaction is `Pressed`. Hover may still update focus styling but must not write `MouseIntent`.

- [ ] **Step 5: Verify and commit**

```sh
rustfmt --edition 2024 crates/game-menu/src/home.rs
cargo test -p game-menu --lib home::tests
cargo test -p game-menu --lib
git add crates/game-menu/src/home.rs
git commit -m "feat(menu): add source-aware Home prompts"
```

---

### Task 5: Migrate Song Select and Song Ready prompts

**Files:**
- Modify: `crates/game-menu/src/song_select.rs`
- Modify: `crates/game-menu/src/song_ready.rs`

**Interfaces:**
- Consumes: prompt model, `ActiveInputProfiles` through renderer, `MouseIntent`.
- Produces: focus/layer-dependent prompt specs with truthful semantic and accelerator triggers.

- [ ] **Step 1: Add failing prompt-spec tests**

For Song Select assert:

```rust
fn has_trigger(spec: &PromptSpec, trigger: PromptTrigger, text: &str) -> bool {
    spec.actions
        .iter()
        .any(|action| action.text == text && action.triggers.contains(&trigger))
}

#[test]
fn song_select_prompt_keeps_semantic_navigation_and_typed_accelerators() {
    let spec = song_select_prompt_spec(SongSelectFocus::Songs);
    assert!(has_trigger(&spec, PromptTrigger::Verb(SystemVerb::NavigateUp), "Change"));
    assert!(has_trigger(&spec, PromptTrigger::Verb(SystemVerb::Confirm), "Ready"));
    assert!(has_trigger(&spec, PromptTrigger::ShiftVerb(SystemVerb::Confirm), "Practice"));
    assert!(has_trigger(&spec, PromptTrigger::Key(KeyCode::F5), "Rescan"));
    assert!(has_trigger(&spec, PromptTrigger::Verb(SystemVerb::NextTab), "Sort"));
}
```

For Song Ready assert keyboard Browse advertises horizontal Select and vertical Change, MIDI Browse advertises pad-card movement/apply semantics, Edit advertises Adjust/Apply/Back, and Mouse advertises Click/Wheel only where the current pointer systems implement them.

Add pointer tests proving Pressed and non-zero `MouseWheel` emit `MouseIntent`, while Hovered and zero wheel do not.

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p game-menu --lib song_select::tests -- --nocapture
cargo test -p game-menu --lib song_ready::tests -- --nocapture
```

- [ ] **Step 3: Replace Song Select's two hard-coded bars**

Delete the static bottom-hint loop and `SongSelectLegendBar`/`update_song_select_legend`. Spawn one tagged `PromptBarBundle` at `bottom: 0`.

Implement `song_select_prompt_spec(focus)` with source-restricted actions:

- Keyboard: Left/Right Select, Up/Down Change, configured Confirm Ready, Shift+configured Confirm Practice, configured NextTab Sort, F5 Rescan, configured Back Back.
- MIDI kit: configured Up/Down Move or Change based on focus, Confirm Difficulty/Ready based on focus, NextTab Sort, Back Title/Songs.
- Mouse: Click Focus and Wheel Change; do not advertise a click-to-launch action that the screen does not implement.

Add `sync_song_select_prompt` that changes only the tagged bar's `spec` when `SongSelectFocus` changes.

- [ ] **Step 4: Replace Song Ready's source-switched literal text**

Delete the `MidiConnected` argument and the `if midi { "HH/CY..." } else { "←→..." }` text node. Spawn one tagged `PromptBarBundle` and add `sync_song_ready_prompt` keyed by `SongReadyState.layer` and focused card.

Use `PromptDevices` so keyboard Browse, MIDI Browse/Edit/PrimaryDetail, and Mouse actions can carry different semantic text without embedding their binding labels. Preserve the visible `← BACK` mouse button.

- [ ] **Step 5: Repair pointer source reporting**

Add `MessageWriter<MouseIntent>` to the existing Song Select click and wheel systems and Song Ready card/value/back/wheel systems. Coalesce multiple interactions in one system invocation into one message. Do not change their navigation effects.

- [ ] **Step 6: Verify no MIDI gating remains and commit**

Run:

```sh
rg -n "SongSelectLegendBar|HH/CY CARD|←→ SELECT|midi_connected" crates/game-menu/src/song_select.rs crates/game-menu/src/song_ready.rs
cargo test -p game-menu --lib
cargo test -p game-shell --test all_stages_reachable
```

Expected: the hard-coded legend identifiers/strings are absent; tests pass.

Commit:

```sh
git add crates/game-menu/src/song_select.rs crates/game-menu/src/song_ready.rs
git commit -m "feat(menu): render Song Select and Ready prompts from bindings"
```

---

### Task 6: Migrate normal/practice Pause prompts

**Files:**
- Modify: `crates/gameplay-drums/src/pause.rs`

**Interfaces:**
- Consumes: `PromptBar`, `PromptSpec`, actual bindings via dtx-ui, `MouseIntent`.
- Produces: `pause_prompt_spec(PauseView)` shared by normal and Practice pause overlays.

- [ ] **Step 1: Replace tuple tests with failing semantic tests**

Replace `pause_legend_is_generated_from_the_active_view` with:

```rust
fn advertises(spec: &PromptSpec, verb: SystemVerb, text: &str) -> bool {
    spec.actions.iter().any(|action| {
        action.text == text && action.triggers.contains(&PromptTrigger::Verb(verb))
    })
}

#[test]
fn pause_menu_prompt_is_semantic_and_device_neutral() {
    let spec = pause_prompt_spec(PauseView::Menu);
    assert!(advertises(&spec, SystemVerb::NavigateUp, "Move"));
    assert!(advertises(&spec, SystemVerb::Confirm, "Select"));
    assert!(advertises(&spec, SystemVerb::Back, "Resume"));
}

#[test]
fn quick_settings_prompt_advertises_adjustment() {
    let spec = pause_prompt_spec(PauseView::QuickSettings);
    assert!(advertises(&spec, SystemVerb::NavigateLeft, "Adjust"));
    assert!(advertises(&spec, SystemVerb::Confirm, "Confirm"));
    assert!(advertises(&spec, SystemVerb::Back, "Back"));
}
```

Update the refresh-preservation test to count `PromptBar`, and add a pointer test that Pressed emits `MouseIntent` while Hovered does not.

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p gameplay-drums --lib pause::tests -- --nocapture
```

- [ ] **Step 3: Replace MIDI-gated legend generation**

Remove `MidiConnected` from `spawn_overlay`, delete `pause_legend`, and replace `refresh_pause_legend` with `sync_pause_prompt`. Spawn exactly one tagged `PromptBarBundle` under the overlay. `sync_pause_prompt` updates its spec on `PauseView` change; source/profile changes are handled centrally.

Menu spec: Up/Down Move, Confirm Select, Back Resume, Mouse Click Select. Quick Settings spec: Up/Down Move, Left/Right Adjust, Confirm Confirm, Back Back, Mouse Click Select/Drag Adjust only where the existing controls implement those gestures.

- [ ] **Step 4: Correct pointer envelope source and report MouseIntent**

In `pause_pointer_emit`, set synthetic `NavAction.source` to `InputSource::Mouse`, add `MessageWriter<MouseIntent>`, and write one intent whenever a Pressed row/adjust button is consumed. Do not write on hover.

- [ ] **Step 5: Verify and commit**

```sh
rustfmt --edition 2021 crates/gameplay-drums/src/pause.rs
cargo test -p gameplay-drums --lib pause::tests
cargo test -p gameplay-drums --lib
git add crates/gameplay-drums/src/pause.rs
git commit -m "feat(drums): add binding-aware pause prompts"
```

---

### Task 7: Migrate Practice Setup and running mini-strip prompts

**Files:**
- Modify: `crates/gameplay-drums/src/practice/hud/setup.rs`
- Modify: `crates/gameplay-drums/src/practice/hud/setup_controls.rs`
- Modify: `crates/gameplay-drums/src/practice/hud/timeline_ui.rs`
- Modify: `crates/gameplay-drums/src/practice/hud/mini_strip.rs`

**Interfaces:**
- Consumes: prompt model, Practice layout/tab/focus state, `MouseIntent`.
- Produces: `practice_prompt_spec(mode, tab, focus)` and a typed accelerator spec for the running strip.

- [ ] **Step 1: Add failing Practice prompt tests**

Replace string-equality coverage around `practice_legend` with semantic assertions for:

- split Settings focus: NextTab Toggle Preview, Up/Down Move, Left/Right Adjust, Confirm Select, Back Back;
- split Preview focus: NextTab Toggle Settings, Left/Right Choose Control, Confirm Activate, Back Back;
- compact Setup/Progress/Preview tabs: the exact verbs consumed by `nav_actions` in `setup_controls.rs`;
- running strip: fixed typed keys Space, Backspace, Minus/Equal, R, T, Escape, Tab plus `OpenSystemMenu -> Pause` for MIDI.

Add App tests that a pressed Practice button, non-zero wheel, and completed timeline drag emit `MouseIntent`; hover, zero wheel, and press-without-drag do not claim drag intent (the click may still claim Click).

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p gameplay-drums --test practice_hud setup_progress_preview_and_running_show_context_legends -- --nocapture
cargo test -p gameplay-drums --lib practice::hud -- --nocapture
```

- [ ] **Step 3: Replace `practice_legend` text with a prompt bar**

Tag the Practice chrome prompt bar and implement `practice_prompt_spec` from the same `PracticeLayoutMode`, `PracticeTab`, and `PracticeSurfaceFocus` inputs as the old function. Add `sync_practice_prompt` so changes update `PromptBar.spec` without rebuilding unrelated UI.

Each action must name the verb the reducer actually consumes. Represent Space transport as `PromptTrigger::Key(KeyCode::Space)`, not as Confirm, because it remains a screen-local accelerator.

- [ ] **Step 4: Convert mini-strip static pairs to typed triggers**

Replace its legacy legend call with `PromptBarBundle::new(running_practice_prompt_spec())`. Encode loop/clear/tempo/restart/ramp/settings shortcuts with `Key` triggers; encode pause as both `Key(Escape)` for keyboard and `Verb(OpenSystemMenu)` for MIDI. Do not advertise MIDI actions that have no binding—the renderer will show `Unbound Pause` safely.

- [ ] **Step 5: Wire pointer intent at the effect sites**

Add coalesced `MouseIntent` writes to the existing Practice click/wheel systems in `setup_controls.rs` and `timeline_ui.rs`. Emit Drag only after the reducer crosses its existing drag slop and produces a loop-region effect. Do not add a global hover observer.

- [ ] **Step 6: Verify and commit**

```sh
rustfmt --edition 2021 crates/gameplay-drums/src/practice/hud/setup.rs crates/gameplay-drums/src/practice/hud/setup_controls.rs crates/gameplay-drums/src/practice/hud/timeline_ui.rs crates/gameplay-drums/src/practice/hud/mini_strip.rs
cargo test -p gameplay-drums --lib
cargo test -p gameplay-drums --test practice_hud
cargo test -p gameplay-drums --test practice_mode
git add crates/gameplay-drums/src/practice/hud/setup.rs crates/gameplay-drums/src/practice/hud/setup_controls.rs crates/gameplay-drums/src/practice/hud/timeline_ui.rs crates/gameplay-drums/src/practice/hud/mini_strip.rs
git commit -m "feat(practice): render contextual dynamic prompts"
```

---

### Task 8: Migrate Results prompts and pointer source tracking

**Files:**
- Modify: `crates/game-results/src/ui.rs`
- Modify: `crates/game-results/src/lib.rs`

**Interfaces:**
- Consumes: prompt model, Results cursor/detail accelerators, `MouseIntent`.
- Produces: one Results prompt bar independent of MIDI connection state.

- [ ] **Step 1: Add failing Results prompt tests**

Add:

```rust
fn has_trigger(spec: &PromptSpec, trigger: PromptTrigger, text: &str) -> bool {
    spec.actions
        .iter()
        .any(|action| action.text == text && action.triggers.contains(&trigger))
}

#[test]
fn results_prompt_declares_navigation_and_screen_accelerators() {
    let spec = result_prompt_spec();
    assert!(has_trigger(&spec, PromptTrigger::Verb(SystemVerb::NavigateLeft), "Move"));
    assert!(has_trigger(&spec, PromptTrigger::Verb(SystemVerb::Confirm), "Select"));
    assert!(has_trigger(&spec, PromptTrigger::Verb(SystemVerb::Back), "Continue"));
    assert!(has_trigger(&spec, PromptTrigger::Key(KeyCode::Tab), "Details"));
    assert!(has_trigger(&spec, PromptTrigger::Key(KeyCode::KeyR), "Retry"));
}
```

Add a spawn test with no `MidiConnected` resource that runs prompt refresh and asserts a keyboard binding chip exists. Add pointer/wheel tests for `MouseIntent` with the same Pressed/non-zero rule.

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p game-results --lib ui::tests -- --nocapture
```

- [ ] **Step 3: Replace dual Results legends**

Remove `MidiConnected` from `spawn_result` and `spawn_legends`. Replace the conditional pad legend plus literal keyboard sentence with one `PromptBarBundle` containing:

- semantic Navigate Left/Right and Up/Down -> Move;
- semantic Confirm -> Select;
- semantic Back -> Continue;
- fixed Tab -> Details, R -> Retry, Space -> Select;
- Mouse Click -> Select and Wheel -> Scroll.

The renderer chooses only triggers applicable to the effective source.

- [ ] **Step 4: Emit `MouseIntent` from Results pointer systems**

At the existing action-row click and scroll-wheel effect sites, write one `MouseIntent` for Pressed/non-zero wheel. Keep hover styling source-neutral.

- [ ] **Step 5: Verify and commit**

```sh
rustfmt --edition 2021 crates/game-results/src/ui.rs crates/game-results/src/lib.rs
cargo test -p game-results --lib
git add crates/game-results/src/ui.rs crates/game-results/src/lib.rs
git commit -m "feat(results): use binding-aware dynamic prompts"
```

---

### Task 9: Sweep legacy player legends and run PR3 gates

**Files:**
- Modify: `crates/dtx-ui/src/widget/nav_legend.rs` (delete the temporary forwarding alias)
- Modify: `crates/gameplay-drums/src/editor/panel.rs` (rename the deferred editor calls to `spawn_legacy_nav_legend`)
- Modify only if the sweep finds a PR3 target omission: other files already listed in Tasks 1–8.
- Record manual results in the PR description/session handoff; do not add an unrelated notes file.

**Interfaces:**
- Consumes: all prior task commits.
- Produces: verified PR3 branch ready for whole-branch review.

- [ ] **Step 1: Static sweep**

Run:

```sh
rg -n "spawn_nav_legend|spawn_legacy_nav_legend|LegendItem|HH/CY|BD ENTER|SD BACK|←→ SELECT|Keyboard arrows / Enter / Esc" crates --glob '*.rs'
rg -n "MessageWriter<.*MouseIntent|MessageWriter<MouseIntent>" crates --glob '*.rs'
rg -n "MidiConnected" crates/game-menu/src/home.rs crates/game-menu/src/song_select.rs crates/game-menu/src/song_ready.rs crates/gameplay-drums/src/pause.rs crates/gameplay-drums/src/practice/hud crates/game-results/src/ui.rs
```

Expected:

- no old legend calls/strings in Home, Song Select, Song Ready, Pause, Practice, or Results;
- `spawn_legacy_nav_legend` appears only in layout-editor code explicitly deferred to PR8;
- each migrated screen has mouse-intent writers at its intentional pointer effect sites;
- none of the migrated prompt paths read `MidiConnected`.

- [ ] **Step 2: Retire the temporary compatibility entry point**

Change the remaining layout-editor calls in `editor/panel.rs` from `spawn_nav_legend` to `spawn_legacy_nav_legend`, then delete the temporary `spawn_nav_legend` forwarding alias from `nav_legend.rs`. Rerun the first `rg` command and require that `spawn_nav_legend` has zero matches while `spawn_legacy_nav_legend` appears only in `editor/panel.rs` and its definition.

- [ ] **Step 3: Format verification**

```sh
cargo fmt --all -- --check
```

Expected: PASS. If it fails, run `rustfmt --edition 2021` or `--edition 2024` only on touched files according to their crate manifest, then rerun the check.

- [ ] **Step 4: Changed-package gates**

Run serially:

```sh
cargo test -p dtx-ui --lib
cargo test -p game-shell --lib
cargo test -p game-shell --test all_stages_reachable
cargo test -p game-menu --lib
cargo test -p game-results --lib
cargo test -p gameplay-drums --lib
cargo test -p gameplay-drums --test practice_mode
cargo test -p gameplay-drums --test practice_hud
cargo test -p gameplay-drums --test bindings_lane_pipeline
cargo check -p dtxmaniars-desktop
```

Expected: every command exits 0.

- [ ] **Step 5: Workspace gates**

```sh
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Expected: both commands exit 0.

- [ ] **Step 6: Manual QA at both reference sizes**

At 1280×720 and 1920×1080 record:

1. With no MIDI, launch Home and traverse Home -> Song Select -> Song Ready -> normal play -> pause -> Results; keyboard prompts remain visible and use the configured keys.
2. Press a configured MIDI menu binding outside live play; prompts switch to MIDI and show actual lane/note labels. A spare note displays `N<note>`.
3. Click a real button, use a non-zero wheel, and drag the Practice timeline; prompts switch to Mouse. Move the pointer without acting; prompts do not switch.
4. Set `PromptSourcePreference::Always(Keyboard)` in a debug/test harness; MIDI and mouse actions no longer change the displayed source.
5. Remove a live-system binding; the relevant advertised prompt shows `Unbound` and the app does not panic.
6. Exercise Standard, Large, and XLarge text; prompt bars wrap/compact without hiding the only available action.
7. Confirm the Home exit dialog and pause dialog show their own prompt semantics and preserve mouse-clickable buttons.

- [ ] **Step 7: Commit compatibility cleanup and any gate-only correction**

Commit the compatibility cleanup after its narrow tests:

```sh
git add crates/dtx-ui/src/widget/nav_legend.rs crates/gameplay-drums/src/editor/panel.rs
git commit -m "refactor(ui): isolate legacy editor legend adapter"
```

If verification required another code correction, rerun its narrow tests and commit only that correction with a descriptive `fix(...)` message.

- [ ] **Step 8: Whole-branch review and handoff**

Run the `superpowers:requesting-code-review` whole-branch review against `main...HEAD`. Resolve every Critical/Important finding and rerun the covering tests. Then use `superpowers:finishing-a-development-branch` and report:

- files changed by crate;
- exact automated commands/results;
- manual checks completed or explicitly still open;
- compatibility: old profile/config files still load, keyboard/mouse need no MIDI, prompt preference persists inside `AccessibilityConfig`;
- deviations: `MouseIntent` writers were missing from the PR2 landed state and were repaired here; layout-editor legacy chrome remains until PR8.
