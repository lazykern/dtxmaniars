# crates/game-settings

Game-layer owner of chart-independent application Settings presentation and
transactions.

## Ownership boundary

- May consume Pure and Engine APIs plus shared Game-layer shell/UI contracts.
- Must not own gameplay mechanics, chart loading, autoplay, or the legacy
  chart-backed editor.
- Emits `TransitionRequest` for screen navigation; never writes
  `NextState<AppState>` directly.
- Settings must remain usable without a song database, selected chart, or MIDI
  device.

## Reference policy

Settings is redesigned product UX under ADR-0010 and ADR-0014. Do not port
legacy pixel layouts or transitions. No game mechanic is owned here.

## Verify

```sh
cargo test -p game-settings --lib
cargo check -p game-settings
cargo clippy -p game-settings --all-targets -- -D warnings
```
