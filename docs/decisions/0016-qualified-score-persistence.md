# ADR-0016 — Qualified Score Persistence

Status: Accepted (reconstructed 2026-07-13; clarified 2026-07-18)

## Context

Compatible `score.ini` has no modifier-aware schema, and native history has an
explicit No Fail marker but no general assist/speed schema. Treating arbitrary
assisted or speed-modified runs as ordinary would misrepresent personal bests
and compatible chart history.

## Decision

Only normal play at 1.00× writes native history. An eligible No Fail run is
stored there with `no_fail = true`, but is excluded from personal-best/player
skill calculations and never writes compatible `score.ini`. Modified-speed and
Practice results stay visible with an explicit non-qualifying reason and do not
write native or compatible history. Future assists remain non-qualifying until
a modifier-aware schema is designed.

## Evidence

- [`CompletedRunContext` and modifiers](../../crates/game-shell/src/states.rs)
- [result persistence gate](../../crates/game-results/src/lib.rs)
- [non-qualifying result copy](../../crates/game-results/src/ui.rs)
- [playback-rate source](../../crates/gameplay-drums/src/playback_rate.rs)

## Consequences

Personal-best comparison and compatible chart history remain meaningful while
native history can retain explicitly marked assisted runs. Any new modifier
must make an explicit qualification decision and carry that status into
Results.

## Supersedes / Superseded By

Introduces the binding record for implemented score qualification. The
2026-07-18 clarification corrects the native No Fail statement to match the
existing `no_fail` schema and executable tests; superseded by none.
