# Unified input and Settings program — PR3 through PR8

Date: 2026-07-16
Status: Design discussion approved; written-spec review pending
Scope: Serialized completion of the input, prompt, readiness, Settings, and
legacy-navigation program after PR1 and PR2 landed.

## Purpose

Finish the application-wide input and Settings redesign as six reviewable pull
requests without leaving incompatible intermediate APIs or two competing
Settings systems.

The end state must satisfy these outcomes:

1. Keyboard and mouse remain sufficient to operate the entire application when
   no MIDI device exists.
2. Keyboard and MIDI menu behavior comes from the same persisted
   `dtx_input::SystemVerb` vocabulary used by prompts.
3. Prompts describe the effective bindings for the user's intended input
   source instead of hard-coded keys or drum lanes.
4. Readiness reports independent keyboard, MIDI-gameplay, and throne-navigation
   capabilities. It never blocks Play.
5. A dedicated, chart-independent `AppState::Settings` owns application
   settings, input profiles, search, draft transactions, and diagnostics.
6. The full layout editor remains available as a specialized Lanes/Widgets
   tool launched from Settings, not as a second general Settings surface.
7. Transitional input producers, router exceptions, and per-frame context
   replacement are removed only after all consumers use the final contracts.

This document defines the shared contracts and the exact responsibility of
PR3–PR8. Each PR will also receive its own zero-context implementation plan.

## Non-goals

- No changes to timing, scoring, chart parsing, lane order, judgment, or other
  gameplay mechanics.
- No redesign of already accepted Home, Song Select, Song Ready, Practice
  Setup, Pause, or Results information architecture beyond prompt migration and
  the explicitly listed Settings entry points.
- No second lane renderer or replacement for the existing full layout editor.
- No requirement for a physical MIDI kit outside MIDI-specific input features.
- No new persisted library concept such as watched folders. The current
  resolved library directory remains the source of truth.
- No remote push or hosted pull-request creation unless the user later asks.

## Program execution policy

The six PRs are a dependency chain, not parallel feature branches:

```text
PR3 prompts
  -> PR4 readiness
    -> PR5 Settings shell
      -> PR6 transactions + Setup/Controls/Kit
        -> PR7 remaining pages + editor adapter
          -> PR8 retirement + documentation
```

Each PR starts from the updated local `main` after the preceding PR is
integrated. Implementation uses a fresh worktree and branch. Tasks within a PR
use test-driven development, task-level specification review, task-level
quality review, then a whole-branch review and verification pass. Cargo-heavy
builds are serialized because all worktrees share the target directory.

Work continues automatically from one locally integrated PR to the next. It
stops only for a genuine design contradiction, a repeatedly unresolved
failure, missing external authority, or hardware evidence that cannot be
produced in the available environment. Virtual MIDI and desktop checks are in
scope; unavailable physical-kit verification is reported honestly rather than
fabricated.

## Existing foundation

PR1 and PR2 already established the canonical `SystemVerb` vocabulary,
`SystemVerbHit`, the application-owned navigation router, `NavAction`,
navigation contexts, raw-input ownership, and intentional input-source
tracking. PR3–PR8 extend those contracts; they do not introduce another input
pipeline.

The final high-level flow is:

```text
persisted keyboard/MIDI profiles
             |
             v
   dtx-input binding resolver -----> effective-binding introspection
             |                                  |
             v                                  v
       SystemVerbHit                    dtx-ui prompt renderer
             |
             v
  game-shell context router <----- screen-owned navigation contexts
             |
             v
         NavAction -----------------> active screen/overlay
```

Pointer actions activate the same screen commands as semantic navigation and
publish `MouseIntent`; pointer motion and hover alone never change the
intentional source.

## Shared contracts

### Effective bindings and keyboard recovery

PR3 adds read-only effective-binding introspection to `dtx-input`. The public
surface must provide the equivalent of:

```rust
effective_keyboard_sources(profile, verb) -> effective keyboard sources
effective_midi_sources(profile, verb) -> effective MIDI sources
```

The returned values are ordered, displayable binding sources after migration
and fallback rules have been applied. Prompt rendering and runtime resolution
must use the same fallback logic; neither may reconstruct defaults
independently.

Menu fallback is evaluated per input profile:

- If a keyboard profile has no source for a recoverable menu verb, its built-in
  keyboard source is effective even when MIDI binds that verb.
- A MIDI binding therefore cannot suppress keyboard recovery.
- User-configured keyboard sources remain authoritative and are never padded
  with extra defaults.
- Live-system verbs such as Pause, Restart, and Open System Menu never receive
  guessed defaults beyond existing project policy.
- Effective-source queries do not mutate persisted profiles.

This makes `keyboard_ready` true by construction while preserving truthful
prompts and persisted user choices.

### Typed prompt model

The reusable prompt bar lives in `dtx-ui`. Screens describe intent; the widget
resolves labels. A prompt action can represent:

- a semantic `SystemVerb`;
- a semantic verb with a configuration modifier such as coarse adjustment;
- a typed screen-local accelerator, such as Song Select's practice shortcut;
- a pointer gesture such as click, wheel, or drag.

The model must not accept arbitrary preformatted key strings as its normal API.
That would recreate hard-coded footers behind a new type.

The renderer selects its source from `PromptSourcePreference`:

- `Automatic` uses `LastIntentionalInputSource`;
- an explicit accessibility preference forces Keyboard, Mouse, MIDI Kit, or a
  future supported source without changing actual routing.

The preference is a version-tolerant field of `AccessibilityConfig`, converted
to a runtime resource during config load. It is not a fourth persistence file
or transaction domain.

Display rules are deterministic:

- keyboard uses configured key labels, including modifiers;
- MIDI lane-owned notes use the lane short name where that is unambiguous;
- spare MIDI notes use a profile label when present, otherwise `N<number>`;
- mouse uses concise gesture labels;
- an unavailable binding is shown as `Unbound` or omitted only when the prompt
  also offers a clear Settings path;
- MIDI absence never hides keyboard or mouse prompts;
- no missing profile, note label, or binding may panic.

PR3 migrates Home, Song Select, Song Ready, Pause, Practice Setup, and Results,
including their relevant dialogs. The legacy full layout editor remains
isolated until its PR7/PR8 adapter work.

### Intentional input source

`LastIntentionalInputSource` changes only after accepted intent:

- an accepted keyboard verb selects Keyboard;
- a post-gate MIDI verb selects MIDI Kit;
- click, wheel, and drag handlers publish `MouseIntent`, selecting Mouse;
- pointer movement and hover do not select Mouse;
- suppressed raw input and rejected routed actions do not steal the source.

PR3 must add the missing `MouseIntent` writers to migrated interactive
surfaces. The resource and router reader already exist; without writers,
automatic mouse prompts cannot work.

### Readiness

PR4 owns the pure readiness model:

```rust
InputReadiness {
    keyboard_ready,
    midi_gameplay,
    throne,
}

MidiGameplay = Ready | NoProfileLanes | DeviceUnavailable | NoDevice
ThroneStatus = Ready | Incomplete { missing } | NoMidi
```

MIDI gameplay classification order is exact:

1. `NoDevice` when the selected profile configures no port.
2. `DeviceUnavailable` when the configured port is not connected.
3. `NoProfileLanes` when the device is connected but the profile has no
   playable lane sources.
4. `Ready` when the connected profile resolves at least one playable lane.

Throne navigation requires seven verbs: Navigate Up, Navigate Down, Navigate
Left, Navigate Right, Confirm, Back, and Open System Menu. Menu verbs may share
playable lanes according to existing resolver policy. Open System Menu remains
lane-free so it cannot steal a gameplay strike.

The assessment API consumes profile/configuration state and connection state;
it does not inspect UI entities. The guided API exposes:

- each required action and its current requirement status;
- assigned sources, missing assignments, and named conflicts;
- expected-action test outcomes;
- clear and rebind operations;
- the active device/profile identity.

`ActiveInputIdentity` is the runtime resource used by both readiness and the
Settings Kit page. PR4 wires Open System Menu into live and practice pause
behavior, but does not gate Play or replace keyboard Escape.

### Config descriptors

PR5 extracts application-setting metadata into a Bevy-free
`dtx_config::settings` module. A stable descriptor provides the equivalent of:

```text
id, label, description, keywords, group, kind,
value, adjust, raw-set, reset, and validation/clamping behavior
```

Descriptors own semantic metadata, value conversion, clamps, and defaults.
They do not own Settings page placement, Bevy entities, navigation state, input
profiles, runtime preview effects, or chart/editor concerns.

The old editor consumes the same descriptors while it still exposes relevant
application settings. This prevents clamp/default drift during migration.

### Settings row model

`game-settings` maps descriptors and runtime actions into a presentation model:

```rust
SettingsRow {
    id,
    label,
    description,
    keywords,
    kind,
    availability,
    source,
    preview_effect,
}

SettingsRowSource = Config(SettingId)
                  | KeyboardBinding(...)
                  | MidiBinding(...)
                  | RuntimeStatus(...)
                  | Action(...)
                  | Navigation(...)
```

`preview_effect` is a closed typed enum. Rows never store arbitrary Bevy
closures. Every disabled row supplies a user-visible reason.

Row IDs are stable within a page and are used for focus restoration, search
results, and deep links. Labels are not identifiers.

## Settings architecture

### Ownership and crate boundary

PR5 adds `AppState::Settings` and the Game-layer `game-settings` crate.
`game-settings` owns:

- category/page selection;
- Tabs, Rows, and Edit focus;
- the draft session presentation;
- row and category navigation;
- search and deep links;
- dirty-exit and capture overlays;
- page actions and screen entities;
- conversion from pure descriptors/runtime status to `SettingsRow`.

It depends on Pure configuration and Engine input/library APIs through explicit
models. Pure crates do not depend on Bevy or Game crates.

The category order is fixed:

```text
SETUP | CONTROLS | KIT | AUDIO | GAMEPLAY | VISUALS | LIBRARY | ACCESSIBILITY
```

At 1280×720 and 1920×1080 the categories fit on one line. Narrower layouts
scroll horizontally while keeping the selected tab visible. Focus always has
a shape, text, or motion cue and is never communicated by color alone.

### Entry and exit

Home opens Settings through `TransitionRequest` without selecting a chart,
creating an editor session, enabling autoplay, or entering Performance.
Settings must render with an empty SongDb and no MIDI device.

F1 in Song Select remains a temporary legacy editor route through PR7. PR8
removes it once the Visuals page is the sole full-editor launcher.

Settings can be entered with an optional `SettingsDeepLink { page, row }`.
Missing or stale row IDs fall back to the page's first valid row without
panicking.

### Focus and navigation

Focus follows one state machine:

- **Tabs:** Left/Right changes category; Down or Confirm enters Rows; Back
  requests exit to Home.
- **Rows:** Up/Down changes row; Up from the first row returns to Tabs; Confirm
  invokes an action or enters Edit; Back returns to Tabs.
- **Edit:** Left/Right decreases/increases; coarse modifiers use descriptor
  steps; Confirm accepts the row edit; Back cancels the row edit.

Each Settings focus publishes the corresponding navigation context during
`NavStackRefineSet`. Screen systems consume `NavAction`, not raw keys. Pointer
activation invokes the same commands and reports `MouseIntent`.

### Search

Typing while Settings owns normal input opens search. Search pushes
`ModalDialog` and sets `RawInputOwned`:

- raw keyboard text, arrow keys, Enter, and Escape are handled locally;
- the global keyboard-to-verb translator is suppressed;
- MIDI `NavAction`s continue to navigate and activate search results;
- pointer result clicks publish `MouseIntent`;
- results show category path and current value;
- selection stores a deep link, closes search, switches page, and focuses the
  real row.

Therefore `ModalDialog` is not globally synonymous with exclusive capture.
Only `BindingCapture` freezes the router.

Search ranking is deterministic and based on stable ID, label, description,
keywords, and category path. It never searches arbitrary debug text.

### Binding capture

Capture pushes `BindingCapture`, sets `RawInputOwned`, and freezes ordinary
semantic routing. Raw keyboard/MIDI capture is interpreted by the active row.
`LastMidiHit` continues updating so Kit diagnostics and capture feedback remain
truthful. Cancel restores the row's pre-capture draft value.

## Transactions and persistence

### Three domains

The Settings draft contains exactly three independently persisted domains:

```rust
SettingsDraft {
    config: Domain<Config>,
    keyboard_registry: Domain<KeyboardRegistry>,
    midi_registry: Domain<MidiRegistry>,
}

Domain<T> { entry: T, draft: T }
```

Accessibility, including prompt-source preference, belongs to Config. The
dirty count is therefore the number of unequal domains, from zero through
three. It is not a row count.

All Settings views and prompt previews resolve against the draft. Unsaved
keyboard/MIDI edits use a draft-local resolver and must not mutate global
routing before Apply.

### Apply

Apply is explicit and truthful:

1. Validate all three drafts, including cross-binding constraints.
2. If validation fails, write nothing and focus/report the failing row.
3. Attempt an atomic write for each dirty domain using its established storage
   path and persistence helper.
4. For each successful write, set that domain's `entry = draft`.
5. Leave each failed domain dirty and report its domain and path.
6. Rebuild runtime resources from successfully persisted entries, not from
   failed drafts.
7. Stay in Settings when any write fails; never display whole-session success.

The domains cannot be committed as one filesystem transaction, so partial
success is a supported first-class result. Reapplying retries only remaining
dirty domains.

### Discard and previews

Discard restores every draft from its entry snapshot and reapplies entry-state
runtime values.

Safe live previews include accessibility policy, prompt-source preference,
volume, visual opacity, and presentation-only values. Bindings, selected
profile/device, persistence paths, and changes that alter routing ownership are
Apply-only. Preview behavior is encoded by the typed effect enum and has tests
for edit, cancel, discard, apply, and failed apply.

### Dirty exit

An exit request stores a typed target:

```text
Home | FullLayoutEditor
```

When clean, exit proceeds immediately. When dirty, a modal offers Keep Editing,
Discard Changes, and Apply Changes. Discard proceeds to the stored target after
restoration. Apply proceeds only if all dirty domains save successfully.
Partial failure closes neither Settings nor the dirty modal flow.

## Page responsibilities

### Setup

Setup is an overview and recovery page. It renders keyboard, MIDI-gameplay,
throne, latency, and library status, with actions that deep-link to the owning
page/row. It never blocks Play.

PR5 renders only status rows backed by data available to the shell and omits
actions that are not wired yet. PR6 completes readiness, calibration entry,
library-management entry, and relevant tests.

### Controls

Controls owns keyboard-facing configuration:

- gameplay keyboard bindings;
- all `SystemVerb` bindings, including Pause and Restart;
- conflict names and recovery instructions;
- profile create, select, rename, duplicate, and delete workflows where the
  existing registry supports them;
- exclusive keyboard capture and clear/rebind operations.

Changes are draft-local until Apply. A registry load failure shows the existing
fallback state and a read-only banner; it never pretends saving is available.

### Kit

Kit owns MIDI-facing configuration and diagnostics:

- port and profile selection;
- threshold and existing persisted MIDI options;
- live note/velocity display from `LastMidiHit`;
- gameplay lane owner and menu owner for the struck note;
- pad/zone and menu-verb bindings;
- guided throne requirements, test outcomes, clear, and rebind;
- named lane conflicts and spare-note Open System Menu guidance.

No connected device is a status, not an error. Device/profile selection and
bindings are Apply-only.

### Audio, Gameplay, Visuals, Library, Accessibility

PR7 fills these pages using only options already persisted by the application.
The design does not invent settings merely to fill a category.

- **Audio:** existing volume/audio options and safe live preview.
- **Gameplay:** existing non-layout gameplay preferences.
- **Visuals:** existing presentation options plus Edit Full Layout.
- **Library:** resolved directory, status, diagnostics, rescan, and existing
  import flows. Scan timing/diagnostics move here from Song Select. There is no
  new watched-folder persistence.
- **Accessibility:** existing accessibility controls plus prompt-source
  preference, with live policy preview and Apply persistence.

Unavailable actions remain visible only when their explanation helps recovery;
they are disabled with an exact reason.

## Full layout editor adapter

PR7 adds a return-aware adapter rather than duplicating the editor:

1. A dirty Settings session uses the standard exit modal with
   `FullLayoutEditor` as its target.
2. The launcher selects the last-valid chart, otherwise the first available
   chart.
3. If no chart exists, the row is disabled with the exact reason that a chart
   is required for full-layout preview.
4. The adapter creates the existing `EditorSession`, sets
   `PendingCustomizeTab::Widgets`, stores `EditorReturnTo::Settings`, and uses
   SongLoading/Performance as the existing editor path requires.
5. Closing the editor restores the prior autoplay state, consumes/clears the
   return target, and transitions to Settings.

`EditorReturnTo` defaults to the current legacy behavior so other editor entry
paths do not change accidentally.

PR8 renames the launcher to `request_full_layout_editor` and restricts the old
editor's visible tabs to Lanes and Widgets. General Audio, Gameplay, Visual,
Library, and Accessibility settings exist only in Settings.

## Error and edge-case behavior

- No MIDI device: keyboard/mouse navigation and Settings remain fully usable;
  MIDI pages show status and recovery guidance.
- Read-only or failed profile registry: disable mutating rows and identify the
  storage path/reason in a persistent banner.
- Binding conflict: refuse lane-exclusive live-system collisions and name the
  owning lane; allowed menu lane-sharing remains labeled.
- Unbound prompt action: show `Unbound` or a Settings path; never fabricate a
  source.
- Library scan/import failure: remain in Settings and show actionable
  diagnostics; do not redirect to Song Select.
- Stale deep link: retain the requested page and choose its first enabled row.
- Missing chart for editor: disable the action before transition.
- State changes: feature crates emit `TransitionRequest`; they do not write
  `NextState<AppState>` directly.

## Pull-request boundaries

### PR3 — Dynamic prompt bar

Deliver:

- effective keyboard/MIDI source queries in `dtx-input`;
- per-keyboard-profile menu fallback even when MIDI binds the same verb;
- typed semantic/config-accelerator/pointer prompt model in `dtx-ui`;
- source preference and deterministic binding labels;
- prompt migration for Home, Song Select, Song Ready, Pause, Practice Setup,
  Results, and relevant dialogs;
- click/wheel/drag `MouseIntent` writers;
- explicit isolation of the legacy editor legend.

Acceptance: prompts follow configured effective bindings and intentional
source; keyboard recovery cannot be suppressed by MIDI; migrated screens have
no hard-coded normal footer bindings; automatic mouse prompts can be reached.

### PR4 — Input readiness and guided throne API

Deliver:

- `InputReadiness`, `MidiGameplay`, and `ThroneStatus`;
- exact classification order and pure assessment tests;
- seven required throne verbs with per-verb status;
- notes/conflicts, test outcomes, clear/rebind API;
- `ActiveInputIdentity`;
- Open System Menu live/practice wiring and regression coverage.

Acceptance: readiness is capability reporting only; keyboard Escape still
works; Open System Menu is lane-free; absence of hardware does not block Play.

### PR5 — Settings shell and descriptor foundation

Deliver:

- `AppState::Settings` and `game-settings` plugin/crate;
- category bar, responsive behavior, Tabs/Rows/Edit focus, contexts, stable row
  identity, row source model, typed preview effects, and deep-link resource;
- pure `dtx-config::settings` descriptor extraction;
- temporary old-editor descriptor consumer;
- Home entry, Back-to-Home, prompt/pointer support;
- truthful empty SongDb/no-MIDI states and initial page skeletons.

Acceptance: Settings opens without chart/editor/autoplay/Performance state,
navigates by keyboard/MIDI/mouse, and renders every category honestly even
before PR6/PR7 fill the rows.

### PR6 — Transactions, search, Setup, Controls, and Kit

Deliver:

- three-domain draft, validation, atomic per-domain writes, partial-failure
  truthfulness, discard, typed pending exit, and dirty modal;
- draft-local binding resolver;
- search, ranking, keyboard raw-input ownership, MIDI result navigation, and
  stable deep-link return;
- complete Setup readiness/calibration/library entries;
- complete Controls binding/profile/conflict workflows;
- complete Kit port/profile/threshold/live-hit/owner/guided-throne workflows;
- exclusive binding capture and cancellation.

Acceptance: unsaved bindings do not alter global routing; partial writes retain
only failed domains as dirty; search remains MIDI-navigable; capture cannot leak
ordinary navigation.

### PR7 — Remaining pages and editor return adapter

Deliver:

- Audio, Gameplay, Visuals, Library, and Accessibility rows for existing
  persisted options only;
- preview lifecycle and disabled-reason coverage;
- library directory/status/diagnostics/rescan/import with scan timing removed
  from Song Select;
- dirty-aware Full Layout Editor launch;
- last-valid/first-chart selection and no-chart reason;
- `EditorReturnTo`, autoplay restoration, return-target cleanup, and Settings
  restoration after editor close.

Acceptance: every persisted application-setting category has one Settings
surface; editor round trips preserve state; no new watched-folder feature is
introduced.

### PR8 — Home readiness, legacy retirement, and final documentation

Deliver:

- compact Home readiness panel with `SettingsDeepLink` actions;
- unconditional Play retained;
- removal of Song Select F1 legacy editor entry;
- editor restricted to Lanes/Widgets and launcher renamed
  `request_full_layout_editor`;
- layout editor migrated to `NavAction` in one atomic change with its local
  emitters and router exception removed;
- `LayoutEditor` removed from `is_edit`; reducers explicitly handle
  Navigate Left/Right for keyboard and MIDI;
- per-frame stack replacement retired; screens own contexts while gameplay
  publishes only live/pause/capture/editor/practice facts;
- stale-symbol sweep, architecture docs, ADR, and final QA matrix.

Acceptance: exactly one general Settings system exists; no transitional input
producer or router skip remains; keyboard, mouse, and MIDI all use the final
semantic route.

## Dependency ledger

| Consumer | Contract it waits for | Owning PR |
|---|---|---|
| Prompt renderer | Effective binding introspection and fallback | PR3 |
| Readiness UI | Pure readiness model and active identity | PR4 |
| Settings rows | Config descriptors and stable row model | PR5 |
| Draft prompts/binding pages | Draft-local resolver | PR6 |
| Visuals editor action | Dirty exit target and editor return adapter | PR7 |
| Home status links | Settings deep links plus complete readiness pages | PR8 |
| Router cleanup | Every screen/editor consuming final contexts/actions | PR8 |

No PR may reach forward by duplicating a later contract locally. Temporary
adapters must be named in the owning plan and removed by PR8.

## Verification strategy

### Test layers

1. **Pure reducers/models:** fallback, readiness, focus, row adjustment,
   transactions, search ranking, deep links, and editor target selection.
2. **Bevy App wiring:** state/context ownership, routed actions, raw-input
   suppression, source tracking, pointer intent, capture, and transitions.
3. **Persistence:** config and both registry round trips, validation failure,
   atomic-write failure, partial success, retry, and discard restoration.
4. **Runtime/manual:** keyboard-only, mouse, virtual MIDI, editor round trip,
   empty library, no device, read-only failure presentation, responsive
   1280/1920/narrow layouts, and available BRP/desktop inspection.

### Per-PR gates

Each PR runs the smallest relevant tests during TDD, then all tests for changed
packages before review. Required commands are selected from crate-specific
`AGENTS.md` guidance. Bevy-heavy test commands are serialized.

The PR8 final gate includes:

- all changed-package tests across the cumulative program;
- `cargo check --workspace`;
- `cargo clippy --workspace --all-targets -- -D warnings`;
- `cargo fmt --all -- --check` only, never a bare write-mode workspace fmt;
- targeted stale-symbol searches for retired routes/types/producers;
- the manual runtime matrix above where the environment supports it.

If a full workspace all-targets test is explicitly required, it runs with
`CARGO_BUILD_JOBS=1`; otherwise package tests follow the repository's RAM-safe
policy.

## Planning and integration deliverables

The planning package contains:

1. this cross-PR interface specification;
2. one detailed executable plan for each PR3–PR8;
3. the dependency ledger above;
4. per-PR and final verification matrices.

The package is prepared on a dedicated planning branch and locally integrated
before PR3 implementation starts again from updated `main`. The existing PR3
plan must be revised during implementation planning to reflect the approved
per-keyboard fallback, three-domain transaction boundary, and search/capture
semantics in this specification.
