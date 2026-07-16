# PR4 Input Readiness and Guided Throne Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add truthful keyboard, MIDI-gameplay, and throne-navigation capability reporting plus a UI-agnostic guided throne API, without gating Play or weakening keyboard Escape.

**Architecture:** `dtx-input::readiness` owns pure assessment and guided-binding reducers over profiles. `ActiveInputIdentity` is the runtime bridge between selected profile names, configured port, and the real connected port; `InputReadiness` is refreshed from committed profiles and identity. Existing pause consumers retain ownership of live behavior and gain regression coverage for lane-free Open System Menu.

**Tech Stack:** Rust 2021/2024 by crate, Bevy 0.19 resources/systems, `dtx-input` profile registries/resolver, Cargo package tests, virtual MIDI for hardware-free tests.

## Global Constraints

- Before editing, read the root and every touched crate's `AGENTS.md`, then read the reference files they require; cite ported mechanics as directed there.
- Readiness is capability reporting only. It must not disable, hide, or gate Play.
- `keyboard_ready` is always true because PR3 guarantees per-keyboard-profile menu recovery.
- MIDI gameplay classification order is `NoDevice`, `DeviceUnavailable`, `NoProfileLanes`, `Ready`.
- Throne requires Navigate Up/Down/Left/Right, Confirm, Back, and Open System Menu.
- Menu verbs may share lane notes; Open System Menu is live-system and remains lane-free.
- Keyboard Escape continues to toggle pause regardless of MIDI readiness.
- No physical MIDI result may be claimed from compile or virtual-source evidence.
- No `unwrap()` in production code under `crates/*`.
- Do not run bare `cargo fmt --all`; format touched files with their crate edition, then use `cargo fmt --all -- --check`.
- Serialize Cargo-heavy commands and never run an unconstrained workspace all-targets test.
- One logical commit per task; no AI co-author trailers.

---

### Task 1: Add the pure readiness model and exact assessment order

**Files:**
- Create: `crates/dtx-input/src/readiness.rs`
- Modify: `crates/dtx-input/src/lib.rs`

**Interfaces:**
- Consumes: `KeyboardProfile`, `MidiProfile`, `SystemVerb`, `BINDABLE_CHANNELS`, and PR3 effective-source helpers.
- Produces: `InputReadiness`, `MidiGameplay`, `ThroneStatus`, `THRONE_VERBS`, and `assess_input_readiness`.

- [ ] **Step 1: Write failing table-driven assessment tests**

Create `readiness.rs` with the test module first:

```rust
#[test]
fn midi_gameplay_classification_has_the_required_precedence() {
    let keyboard = KeyboardProfile::default();
    let mut midi = MidiProfile::default();
    midi.port = None;
    assert_eq!(
        assess_input_readiness(&keyboard, &midi, Some("TD-17")).midi_gameplay,
        MidiGameplay::NoDevice,
    );

    midi.port = Some("TD-17".into());
    assert_eq!(
        assess_input_readiness(&keyboard, &midi, None).midi_gameplay,
        MidiGameplay::DeviceUnavailable,
    );

    midi.map.clear();
    assert_eq!(
        assess_input_readiness(&keyboard, &midi, Some("TD-17")).midi_gameplay,
        MidiGameplay::NoProfileLanes,
    );

    midi.map.insert(dtx_core::EChannel::Snare, vec![38]);
    assert_eq!(
        assess_input_readiness(&keyboard, &midi, Some("TD-17")).midi_gameplay,
        MidiGameplay::Ready,
    );
}

#[test]
fn throne_reports_all_seven_missing_verbs_in_stable_order() {
    let keyboard = KeyboardProfile::default();
    let mut midi = MidiProfile::default();
    midi.port = Some("TD-17".into());
    midi.system.clear();
    let readiness = assess_input_readiness(&keyboard, &midi, Some("TD-17"));
    assert_eq!(
        readiness.throne,
        ThroneStatus::Incomplete { missing: THRONE_VERBS.to_vec() },
    );
}
```

Add cases for a mismatched connected port, a connected complete throne, menu lane-sharing counting as assigned, and Open System Menu on a lane note remaining missing.

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p dtx-input --lib readiness::tests -- --nocapture
```

Expected: compile failure because the module and types do not exist.

- [ ] **Step 3: Implement readiness types and assessment**

Use these public shapes:

```rust
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct InputReadiness {
    pub keyboard_ready: bool,
    pub midi_gameplay: MidiGameplay,
    pub throne: ThroneStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiGameplay { Ready, NoProfileLanes, DeviceUnavailable, NoDevice }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThroneStatus {
    Ready,
    Incomplete { missing: Vec<SystemVerb> },
    NoMidi,
}

pub const THRONE_VERBS: [SystemVerb; 7] = [
    SystemVerb::NavigateUp,
    SystemVerb::NavigateDown,
    SystemVerb::NavigateLeft,
    SystemVerb::NavigateRight,
    SystemVerb::Confirm,
    SystemVerb::Back,
    SystemVerb::OpenSystemMenu,
];

pub fn assess_input_readiness(
    _keyboard: &KeyboardProfile,
    midi: &MidiProfile,
    connected_port: Option<&str>,
) -> InputReadiness;
```

Treat an empty/absent configured port as `NoDevice`. Require the connected port to equal the configured port. A profile has gameplay lanes when any `BINDABLE_CHANNELS` entry contains a note. For throne assignment, use effective MIDI sources, but filter Open System Menu notes through `MidiProfile::note_owner` so lane-owned notes do not count.

- [ ] **Step 4: Verify and commit**

```sh
rustfmt --edition 2021 crates/dtx-input/src/readiness.rs crates/dtx-input/src/lib.rs
cargo test -p dtx-input --lib readiness::tests
git add crates/dtx-input/src/readiness.rs crates/dtx-input/src/lib.rs
git commit -m "feat(input): assess independent input readiness"
```

---

### Task 2: Add per-verb guided throne reports and reducers

**Files:**
- Modify: `crates/dtx-input/src/readiness.rs`

**Interfaces:**
- Consumes: `THRONE_VERBS`, `MidiProfile::{note_owner, bind_system_note}`, and `SystemVerb::allows_lane_sharing`.
- Produces: `ThroneRequirement`, `RequirementStatus`, `BindingOwner`, `GuidedHitOutcome`, `ThroneBindError`, `throne_requirements`, `test_throne_note`, `clear_throne_binding`, and `rebind_throne_note`.

- [ ] **Step 1: Write failing guided-flow tests**

Add tests that assert this behavior:

```rust
#[test]
fn guided_report_names_lane_conflict_for_open_system_menu() {
    let mut midi = MidiProfile::default();
    midi.system.insert(SystemVerb::OpenSystemMenu, vec![38]);
    let row = throne_requirements(&midi)
        .into_iter()
        .find(|row| row.verb == SystemVerb::OpenSystemMenu)
        .expect("required row");
    assert_eq!(
        row.status,
        RequirementStatus::Conflict {
            owners: vec![BindingOwner::Lane(dtx_core::EChannel::Snare)],
        },
    );
}

#[test]
fn clear_then_rebind_changes_only_the_requested_verb() {
    let mut midi = MidiProfile::default();
    let back_before = midi.system.get(&SystemVerb::Back).cloned();
    clear_throne_binding(&mut midi, SystemVerb::Confirm);
    rebind_throne_note(&mut midi, SystemVerb::Confirm, 44).expect("menu note may bind");
    assert_eq!(midi.system[&SystemVerb::Confirm], vec![44]);
    assert_eq!(midi.system.get(&SystemVerb::Back).cloned(), back_before);
}

#[test]
fn live_system_rebind_refuses_lane_owned_note() {
    let mut midi = MidiProfile::default();
    assert_eq!(
        rebind_throne_note(&mut midi, SystemVerb::OpenSystemMenu, 38),
        Err(ThroneBindError::LaneOwned(dtx_core::EChannel::Snare)),
    );
}
```

Also test `test_throne_note` for Expected, OtherOwners, and Unbound outcomes.

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p dtx-input --lib readiness::tests::guided_report_names_lane_conflict_for_open_system_menu -- --nocapture
```

Expected: compile failure because guided types and reducers do not exist.

- [ ] **Step 3: Implement the guided API**

Use these stable shapes:

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThroneRequirement {
    pub verb: SystemVerb,
    pub sources: Vec<u8>,
    pub status: RequirementStatus,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequirementStatus {
    Ready,
    Missing,
    Conflict { owners: Vec<BindingOwner> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingOwner { Lane(EChannel), System(SystemVerb) }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuidedHitOutcome {
    Expected { verb: SystemVerb },
    OtherOwners { owners: Vec<BindingOwner> },
    Unbound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ThroneBindError {
    #[error("{0:?} owns this note")]
    LaneOwned(EChannel),
    #[error("{0:?} is not a throne requirement")]
    NotRequired(SystemVerb),
}
```

Expose these exact functions:

```rust
pub fn throne_requirements(profile: &MidiProfile) -> Vec<ThroneRequirement>;
pub fn test_throne_note(
    profile: &MidiProfile,
    expected: SystemVerb,
    note: u8,
) -> GuidedHitOutcome;
pub fn clear_throne_binding(profile: &mut MidiProfile, verb: SystemVerb);
pub fn rebind_throne_note(
    profile: &mut MidiProfile,
    verb: SystemVerb,
    note: u8,
) -> Result<(), ThroneBindError>;
```

Keep `THRONE_VERBS` order in reports. Deduplicate owners. `test_throne_note` returns Expected only when the struck note resolves to the selected expected verb; otherwise it returns all lane/system owners or Unbound. `clear_throne_binding` removes the verb entry. `rebind_throne_note` first validates the verb and lane-sharing rule, then replaces only that verb's source list with the one note. Menu verbs may share notes; report other system owners rather than silently removing them.

- [ ] **Step 4: Verify and commit**

```sh
rustfmt --edition 2021 crates/dtx-input/src/readiness.rs
cargo test -p dtx-input --lib readiness::tests
git add crates/dtx-input/src/readiness.rs
git commit -m "feat(input): add guided throne binding API"
```

---

### Task 3: Publish active input identity and connected port

**Files:**
- Modify: `crates/dtx-input/src/resolver.rs`
- Modify: `crates/dtx-input/src/pump.rs`
- Modify: `crates/dtx-input/src/lib.rs`
- Modify: `crates/gameplay-drums/src/bindings.rs`

**Interfaces:**
- Consumes: loaded keyboard/MIDI registry active names and real MIDI connection results.
- Produces: `ActiveInputIdentity { keyboard_profile, midi_profile, configured_midi_port, connected_midi_port }`.

- [ ] **Step 1: Write failing identity tests**

In `resolver.rs`, add a path-parameterized reload helper test with registries whose active names are `Desk` and `Kit`; assert the returned identity preserves both names and configured port. In `pump.rs`, add a pure helper test:

```rust
#[test]
fn connected_port_update_is_cleared_on_failure() {
    let mut identity = ActiveInputIdentity {
        connected_midi_port: Some("old".into()),
        ..Default::default()
    };
    set_connected_port(&mut identity, None);
    assert_eq!(identity.connected_midi_port, None);
}
```

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p dtx-input --lib resolver::tests::active_identity -- --nocapture
```

Expected: compile failure because `ActiveInputIdentity` and helper do not exist.

- [ ] **Step 3: Implement identity lifecycle**

Define in `resolver.rs`:

```rust
#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub struct ActiveInputIdentity {
    pub keyboard_profile: String,
    pub midi_profile: String,
    pub configured_midi_port: Option<String>,
    pub connected_midi_port: Option<String>,
}
```

Extend `reload_profiles` to set selected names and configured port while preserving the current connected port only when it still matches the configured port. In feature-gated `connect_midi`, write the actual connected name on success and clear it on disconnect/failure. Keep `MidiConnected(identity.connected_midi_port.is_some())` synchronized.

Initialize `ActiveInputIdentity` in `gameplay-drums::bindings::plugin` before Startup reload. Re-export it from `dtx-input`.

- [ ] **Step 4: Verify and commit**

```sh
rustfmt --edition 2021 crates/dtx-input/src/resolver.rs crates/dtx-input/src/pump.rs crates/dtx-input/src/lib.rs crates/gameplay-drums/src/bindings.rs
cargo test -p dtx-input --lib
cargo test -p gameplay-drums --lib bindings
git add crates/dtx-input/src/resolver.rs crates/dtx-input/src/pump.rs crates/dtx-input/src/lib.rs crates/gameplay-drums/src/bindings.rs
git commit -m "feat(input): publish active device and profile identity"
```

---

### Task 4: Refresh readiness from committed runtime state

**Files:**
- Modify: `crates/dtx-input/src/readiness.rs`
- Modify: `crates/gameplay-drums/src/bindings.rs`

**Interfaces:**
- Consumes: `ActiveInputProfiles`, `ActiveInputIdentity`, and `assess_input_readiness`.
- Produces: `refresh_input_readiness` and application-wide `Res<InputReadiness>`.

- [ ] **Step 1: Add failing Bevy resource tests**

Build a minimal App with committed profiles, identity, and `InputReadiness::default()`. Change identity from disconnected to connected, update, and assert `DeviceUnavailable` becomes `Ready`. Change only a draft/local profile value not installed as `ActiveInputProfiles` and assert readiness does not change.

- [ ] **Step 2: Run and verify RED**

```sh
cargo test -p gameplay-drums --lib bindings::tests::readiness -- --nocapture
```

Expected: failure because no refresh system is registered.

- [ ] **Step 3: Implement and schedule refresh**

In `readiness.rs`:

```rust
pub fn refresh_input_readiness(
    profiles: Res<ActiveInputProfiles>,
    identity: Res<ActiveInputIdentity>,
    mut readiness: ResMut<InputReadiness>,
) {
    if !profiles.is_changed() && !identity.is_changed() { return; }
    let next = assess_input_readiness(
        &profiles.keyboard,
        &profiles.midi,
        identity.connected_midi_port.as_deref(),
    );
    if *readiness != next { *readiness = next; }
}
```

Implement `Default` through assessment of default profiles with no connected port. In `gameplay-drums::bindings::plugin`, initialize readiness, chain it after Startup/Performance reload, and add the changed-resource Update refresh outside Performance so menus observe reconnection.

- [ ] **Step 4: Verify and commit**

```sh
rustfmt --edition 2021 crates/dtx-input/src/readiness.rs crates/gameplay-drums/src/bindings.rs
cargo test -p dtx-input --lib
cargo test -p gameplay-drums --lib bindings
git add crates/dtx-input/src/readiness.rs crates/gameplay-drums/src/bindings.rs
git commit -m "feat(input): publish live readiness resource"
```

---

### Task 5: Lock Open System Menu and keyboard Escape regressions

**Files:**
- Modify: `crates/gameplay-drums/src/pause.rs`
- Modify: `crates/game-shell/src/navigation/router.rs`
- Test: `crates/gameplay-drums/tests/bindings_lane_pipeline.rs`

**Interfaces:**
- Consumes: existing `LiveVerb`, `SystemVerb::OpenSystemMenu`, pause state, and resolver collision policy.
- Produces: explicit open-only behavior and lane-free regression evidence.

- [ ] **Step 1: Add failing/locking regression tests**

Add tests proving:

```rust
// Running + OpenSystemMenu -> Paused.
// Paused + OpenSystemMenu -> remains Paused (open-only).
// Running + Escape -> Paused even when InputReadiness says NoDevice.
// A lane-owned OpenSystemMenu note emits the lane hit but no LiveVerb.
```

Use `VirtualSource` for the collision integration case and retain the existing pause reducer tests.

- [ ] **Step 2: Run the focused tests**

```sh
cargo test -p gameplay-drums --lib pause::tests -- --nocapture
cargo test -p gameplay-drums --test bindings_lane_pipeline -- --nocapture
```

Expected before code change: existing behavior may already pass; if all assertions pass, treat this task as regression-locking and do not rewrite working pause logic.

- [ ] **Step 3: Make only the minimal correction if a test failed**

The accepted reducer remains:

```rust
if pause_hit { toggle(state.get(), &mut next); }
if open_hit && *state.get() == PauseState::Running {
    next.set(PauseState::Paused);
}
```

Do not consult `InputReadiness` in `toggle_pause`, `system_verb_pause`, or the router. Keep lane-wins enforcement in `BindResolver`.

- [ ] **Step 4: Verify and commit**

```sh
rustfmt --edition 2021 crates/gameplay-drums/src/pause.rs crates/game-shell/src/navigation/router.rs crates/gameplay-drums/tests/bindings_lane_pipeline.rs
cargo test -p game-shell --lib navigation::router::tests
cargo test -p gameplay-drums --lib pause::tests
cargo test -p gameplay-drums --test bindings_lane_pipeline
git add crates/gameplay-drums/src/pause.rs crates/game-shell/src/navigation/router.rs crates/gameplay-drums/tests/bindings_lane_pipeline.rs
git commit -m "test(input): lock throne pause and collision behavior"
```

---

### Task 6: Run PR4 gates and record hardware boundary

**Files:**
- Modify only if verification finds a PR4 defect: files listed in Tasks 1–5.
- Record manual results in the PR/session handoff.

**Interfaces:**
- Consumes: all PR4 task commits.
- Produces: reviewed PR4 branch ready for integration.

- [ ] **Step 1: Static contract sweep**

```sh
rg -n "InputReadiness|MidiGameplay|ThroneStatus|ActiveInputIdentity|THRONE_VERBS" crates --glob '*.rs'
rg -n "InputReadiness" crates/game-menu crates/gameplay-drums/src/pause.rs
```

Expected: readiness types live in `dtx-input`; pause and Play paths do not gate on readiness; only presentation/tests may read it.

- [ ] **Step 2: Changed-package gates**

```sh
cargo test -p dtx-input --lib
cargo check -p dtx-input
cargo check -p dtx-input --features midi
cargo test -p game-shell --lib
cargo test -p gameplay-drums --lib
cargo test -p gameplay-drums --test bindings_lane_pipeline
cargo check -p dtxmaniars-desktop
cargo fmt --all -- --check
```

Expected: every command exits 0.

- [ ] **Step 3: Workspace gates**

```sh
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Expected: both commands exit 0.

- [ ] **Step 4: Virtual/manual matrix**

Record:

1. keyboard-only navigation and Escape pause with no MIDI;
2. virtual MIDI transitions through unavailable, lane-empty, and ready profiles;
3. seven guided rows in stable order, including named Snare conflict;
4. Open System Menu opens but does not close Pause;
5. physical port enumeration, strike velocity, and real reconnection as Pending when hardware is unavailable.

- [ ] **Step 5: Whole-branch review and handoff**

Run `superpowers:requesting-code-review` against `main...HEAD`, fix every Critical/Important finding, rerun covering tests, and report exact command results plus the physical-hardware boundary. Then use `superpowers:finishing-a-development-branch` for local integration.
