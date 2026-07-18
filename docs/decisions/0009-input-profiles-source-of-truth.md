# ADR-0009 — Input Profiles as Source of Truth

Status: Accepted (reconstructed 2026-07-13)

## Context

Legacy single-file bindings and layout snapshots cannot safely represent named
keyboard, MIDI, and lane configurations or transactional Customize edits.

## Decision

Versioned keyboard and MIDI `ProfileRegistry` files and the lane
`LaneProfileRegistry` are authoritative. Legacy files are migration input only.
The chart-independent Settings transaction drafts and commits keyboard and MIDI
registries explicitly. The chart-backed full layout editor drafts and commits
lane profiles; lane arrangement changes display mapping without changing
logical judgment identity.

## Evidence

- [Input profile registries and migrations](../../crates/dtx-input/src/profiles.rs)
- [Lane profile registry](../../crates/dtx-layout/src/profiles.rs)
- [Keyboard/MIDI Settings transactions](../../crates/game-settings/src/persistence.rs)
- [Lane-profile editor transactions](../../crates/gameplay-drums/src/editor/profile_state.rs)

## Consequences

Failed saves preserve the affected draft, migrations are idempotent, and
compatibility snapshots cannot silently overwrite authoritative registries.

## Supersedes / Superseded By

Supersedes the historical “input deferred” interpretation of ADR-0009. The
transaction owner and general Settings/editor split are refined by
[ADR-0017](0017-unified-input-and-settings-boundary.md).
