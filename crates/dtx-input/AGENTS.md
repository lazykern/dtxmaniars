# crates/dtx-input

Engine-layer input vocabulary and persistence for keyboard and MIDI sources.
Gameplay crates own the mapping from emitted raw sources to their visual/judge
lanes.

## Current contract

- `LaneHit`, `LaneHitKind`, and opaque `LaneId` are shared event types.
- `SystemVerb` is the canonical persisted vocabulary for 16 non-lane menu and
  live-system actions. Keyboard and MIDI profiles store these beside the 12
  drum channels; there is no device-specific navigation vocabulary.
- Menu-scoped verbs may share a source with gameplay lanes because the active
  context separates their use. Live-system verbs remain lane-exclusive so one
  hit cannot both judge and mutate performance state.
- Defaults match the reference keyboard layout and General MIDI percussion
  notes. Per-keyboard semantic fallback keeps keyboard navigation reachable.
  The built-in MIDI profile assigns General MIDI notes to the common menu
  verbs (including floor tom for `NextTab`); live-system verbs
  `OpenSystemMenu`, `Pause`, and `Restart` are intentionally unbound because a
  safe spare kit note cannot be assumed.
- `keyboard-profiles.toml` and `midi-profiles.toml` are separate version-1,
  atomically replaced registries with built-ins, user profiles, copy/rename,
  migration, backup, and reset behavior.
- `bindings.toml` is the version-1 legacy migration source.
- The optional `midi` feature enables real `midir` ports. `MidiSource` and
  `VirtualSource` remain available for hardware-free tests; the desktop binary
  enables MIDI by default.
- `BindResolver`, active profiles/identity, and `InputReadiness` are the
  effective-binding and readiness authority. Readiness assesses keyboard,
  MIDI-gameplay, and throne navigation independently; it informs UI but does
  not gate Play.

## Ownership boundary

`dtx-core` and configuration/persistence crates are Pure dependencies. This
crate must not depend on Game crates or decide drum grouping, judgment, menus,
or hardware-specific pad meaning beyond stored note bindings. Input profiles
are the source of truth under
[ADR-0009](../../docs/decisions/0009-input-profiles-source-of-truth.md).
The semantic boundary and routing split are
[ADR-0017](../../docs/decisions/0017-unified-input-and-settings-boundary.md).
`game-settings` owns profile drafts and transactions; `game-shell` owns context
routing. This crate owns neither surface.

## Reference evidence

- `references/DTXmaniaNX/FDK/Input/` — device/input architecture
- `references/DTXmaniaNX/DTXMania/Core/Config/CConfigIni.cs` — legacy key assignments

## Verify

```sh
cargo test -p dtx-input --lib
cargo check -p dtx-input
cargo check -p dtx-input --features midi
```

The feature build is mechanical evidence only; real port enumeration and pad
NoteOn behavior require a manual hardware check.
