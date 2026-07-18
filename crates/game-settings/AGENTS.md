# crates/game-settings

Game-layer owner of chart-independent application Settings presentation and
transactions.

## Current contract

- One chart-independent surface owns Setup, Controls, Kit, Audio, Gameplay,
  Visuals, Library, and Accessibility pages plus exact deep-link targets.
- `SettingsDraft` contains exactly three entry/draft domains: `Config`, the
  keyboard profile registry, and the MIDI profile registry. Dirty count is a
  domain count, never a row count.
- Apply validates all drafts before writing, atomically replaces each dirty
  domain through its established path/helper, folds successes, leaves failures
  dirty with their paths, and rebuilds runtime state only from committed
  entries. Discard restores entry snapshots.
- Accessibility prompt-source preference belongs to `Config`; it is previewed
  live but is not a fourth persistence domain.
- Setup/readiness and Home deep links aid recovery without gating Play.
- Visuals is the sole launcher for the chart-backed full layout editor. It
  honors dirty-exit arbitration, always opens Widgets, and returns to Settings;
  the editor itself exposes only Lanes and Widgets.
- Settings owns its navigation contexts, consumes `NavAction`, and uses
  `BindingCapture` only while raw capture owns input.

## Ownership boundary

- May consume Pure and Engine APIs plus shared Game-layer shell/UI contracts.
- Must not own gameplay mechanics, chart loading, autoplay, or the legacy
  chart-backed editor. Its narrow full-layout adapter requests the existing
  loading/editor path but does not absorb editor persistence.
- Emits `TransitionRequest` for screen navigation; never writes
  `NextState<AppState>` directly.
- Settings must remain usable without a song database, selected chart, or MIDI
  device.

This boundary is binding under
[ADR-0017](../../docs/decisions/0017-unified-input-and-settings-boundary.md).

## Reference policy

Settings is redesigned product UX under ADR-0010 and ADR-0014. Do not port
legacy pixel layouts or transitions. No game mechanic is owned here.

## Verify

```sh
cargo test -p game-settings --lib
cargo check -p game-settings
cargo clippy -p game-settings --all-targets -- -D warnings
```

The library tests cover draft validation, partial Apply/retry, preview and
discard restoration, semantic navigation, deep links, capture ownership,
read-only recovery, library actions, dirty exit, and editor return behavior.
Physical MIDI, writable-path failures on the target platform, and responsive
visual layout still require manual checks.
