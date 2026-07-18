# crates/game-results

Game-layer Results screen. It snapshots the completed drums run, presents
analysis and actions, and owns qualification-aware native and compatible score
persistence.

## Current contract

- On Result entry, snapshot score/judgments/combo/chart, normal-play timing
  analysis, PB delta, and weakest-section recommendation before saving.
- Rank and skill use `dtx-scoring` reference-derived formulas.
- Save normal `1.00x` runs to native history. No Fail entries carry
  `no_fail=true` and are excluded from PB/skill and compatible score history;
  Practice and modified-speed runs do not write native history.
- Qualifying runs append the versioned native store and merge
  `<chart>.score.ini`; No Fail never writes that compatible file, and write
  failures are visible as failed save status.
- The animated reveal is skippable. Continue/Retry/Practice share keyboard and
  kit navigation through `NavAction`; a weak-section Practice action carries
  loop/pre-roll intent through `game-shell`.
- Results pushes/pops only its own `Results` context and consumes semantic
  actions after the shell router. Prompt copy resolves from effective bindings
  rather than MIDI connection state or hard-coded pad legends.

## Ownership boundary

Reads gameplay snapshots but must not mutate gameplay mechanics. Navigation
emits `TransitionRequest`; only the shell transition director changes
`AppState`. Persistence format/math stays in `dtx-scoring`, and event collection
stays in `gameplay-drums`.
Input/context ownership follows
[ADR-0017](../../docs/decisions/0017-unified-input-and-settings-boundary.md).

## Reference evidence

- `references/DTXmaniaNX/DTXMania/Stage/07.Result/CStageResult.cs`
- `references/DTXmaniaNX/DTXMania/Stage/07.Result/CActResultParameterPanel.cs`
- `references/DTXmaniaNX/DTXMania/Stage/07.Result/ResultRankIcon.cs`
- `references/DTXmaniaNX/DTXMania/Score,Song/CScoreIni.cs`

Score qualification is [ADR-0016](../../docs/decisions/0016-qualified-score-persistence.md).

## Verify

```sh
cargo test -p game-results --lib
cargo check -p game-results
```
