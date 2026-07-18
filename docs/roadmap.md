# Roadmap

Purpose: canonical status index for the approved end-to-end improvement program.

Audience: players, contributors, and maintainers deciding what is current.

Status: Maintained. Implementation and automated gates for cycles 0–9 are
complete. Manual desktop visual, audio, and physical-MIDI verification for
cycle 9 remains pending because the bounded launch attempts did not finish the
cold dynamic-linking build. The PR1–PR8 implementation and cumulative automated
gates are complete. Desktop keyboard/mouse checks cover Home, Settings, Play,
Pause, the full-layout editor round trip, and responsive 1920×1080, 1280×720,
1024×720, and 800×720 windows; hardware MIDI, audible synchronization, and
the remaining recovery/accessibility runtime permutations remain pending.
Earlier verification evidence is recorded in the [documentation
inventory](notes/2026-07-13-documentation-inventory.md).

Neighboring guides: [player guide](player-guide.md),
[compatibility](compatibility.md), [data and persistence](data-and-persistence.md),
[contributing](contributing.md), and [decision records](decisions/README.md).

## Program status

| Cycle | Outcome | Status | Approved design and plan |
|---|---|---|---|
| 0 | Truthful local quality baseline | Complete | [Plan](superpowers/plans/2026-07-13-cycle-0-quality-baseline.md) |
| 1 | Playback-rate and score integrity | Complete | [Plan](superpowers/plans/2026-07-13-cycle-1-playback-score-integrity.md) |
| 2 | Core DTX and audio compatibility | Complete | [Design](superpowers/specs/2026-07-13-player-trust-compatibility-design.md), [parser plan](superpowers/plans/2026-07-13-cycle-2a-parser-channel-discovery.md), [audio plan](superpowers/plans/2026-07-13-cycle-2b-audio-diagnostics-fixtures.md) |
| 3 | Reliable guided-calibration implementation (later retired from the visible Settings route by PR8) | Historical implementation complete; visible route retired | [Design](superpowers/specs/2026-07-13-guided-calibration-design.md), [plan](superpowers/plans/2026-07-13-guided-calibration.md) |
| 4 | Results analysis and weakest-section practice handoff | Complete | [Design](superpowers/specs/2026-07-13-results-analysis-practice-handoff-design.md), [plan](superpowers/plans/2026-07-13-results-analysis-practice-handoff.md) |
| 5 | Large-library discovery and measured scan performance | Complete | [Design](superpowers/specs/2026-07-13-library-discovery-design.md), [plan](superpowers/plans/2026-07-13-library-discovery.md) |
| 6 | Accessibility and design-system consolidation | Complete | [Design](superpowers/specs/2026-07-13-accessibility-design-system-design.md), [plan](superpowers/plans/2026-07-13-cycle-6-accessibility-design-system.md) |
| 7 | Extended format/media compatibility | Complete | [Design](superpowers/specs/2026-07-13-extended-compatibility-design.md), [plan](superpowers/plans/2026-07-13-cycle-7-extended-compatibility.md) |
| 8 | Documentation and repository truth repair | Complete | [Design](superpowers/specs/2026-07-13-documentation-truth-repair-design.md), [plan](superpowers/plans/2026-07-13-cycle-8-documentation-truth-repair.md) |
| 9 | Mandatory Practice Setup, non-judged preview, saved loops, and completed-attempt Progress | Implementation and automated gates complete; manual desktop QA pending | [Design](superpowers/specs/2026-07-14-practice-mode-overhaul-design.md), [plan](superpowers/plans/2026-07-14-practice-mode-overhaul.md) |
| PR1–PR8 | Unified semantic input, binding-aware prompts/readiness, one chart-independent Settings surface, and legacy-route retirement | Implementation and cumulative automated gates complete; desktop keyboard/mouse and responsive-layout smoke complete; hardware MIDI/audio and remaining manual permutations pending | [Design](superpowers/specs/2026-07-16-unified-input-settings-program-design.md), [handoff](superpowers/plans/2026-07-16-pr3-pr8-handoff.md), [PR8 plan](superpowers/plans/2026-07-16-pr8-input-settings-retirement.md) |

Two approved supporting initiatives have complete implementations: [distant-kit system
binds design](superpowers/specs/2026-07-13-distant-kit-system-binds-design.md)
and [plan](superpowers/plans/2026-07-13-distant-kit-system-binds.md).

The PR1–PR8 implementation now uses persisted `SystemVerb` bindings, one
context router, binding-aware prompt bars, committed-profile readiness, and
the chart-independent `game-settings` owner. Home readiness links are
informational and Play remains unconditional. The full layout editor exposes
only Lanes and Widgets. The cumulative package, workspace, clippy, documentation,
and stale-symbol gates passed on 2026-07-18. Desktop keyboard/mouse smoke covered
the supported full-HD/reference sizes and narrower 1024/800-pixel layouts; the
hardware-dependent and remaining recovery/accessibility permutations stay open.

## Completion criteria

The program can be marked complete after all of the following hold:

- chart time, audio, visuals, seeking, and stage completion share one effective
  playback rate;
- modified, practice, and No Fail runs cannot overwrite ordinary records;
- supported charts are discovered independent of extension case and
  conditionals select one deterministic branch;
- supported media plays or produces an explicit diagnosis and recovery path;
- input latency remains an explicit persisted setting with a manual
  familiar-chart verification path;
- Results explains a weakness and can open Practice at the recommended loop;
- every Practice request opens stopped, non-judged Setup before a run; Pause
  resumes exactly, while Settings continues from pre-roll;
- trainer mode is Off, Wait, or Ramp; only completed loop attempts enter
  Progress;
- saved practice loops require explicit lifecycle actions and remain isolated
  by canonical chart hash and selected difficulty;
- large libraries have explicit, composable discovery controls;
- focus and state never rely on color alone, motion can be reduced, and
  critical text can be scaled;
- player, contributor, compatibility, persistence, and decision documentation
  matches executable behavior;
- local documentation, formatting, workspace check, warnings-as-errors clippy,
  package tests, and workspace library tests pass;
- desktop checks cover the supported window sizes, visual layout, audible
  synchronization, saved-loop interaction, and physical MIDI navigation;
- `references/` remains unchanged and CI/CD files remain outside this program.

Cycle 8 passed this contract on 2026-07-13. Cycle 9 passed its focused package
tests, formatting check, workspace check, and warnings-as-errors clippy on
2026-07-15. Three bounded desktop launch attempts timed out while compiling, so
the required 1280x720 and 1920x1080 visual checks, audible synchronization,
mouse interaction, saved-loop interaction, and physical MIDI-kit checks remain
open. The earlier command and manual-check record is preserved in the
[documentation inventory](notes/2026-07-13-documentation-inventory.md).
PR1–PR8 passed its cumulative package/workspace gates on 2026-07-18. The same
session exercised keyboard and mouse navigation across Home and every Settings
page, readiness deep links with unconditional Play, Song Select/Ready,
Performance/Pause, and Settings → full-layout editor → Settings restoration.
Responsive smoke covered 1920×1080, 1280×720, 1024×720, and 800×720. Virtual
and physical MIDI, audible synchronization, Results completion, read-only and
partial-save failure injection, and the full Large/XLarge/reduced-effects matrix
remain explicit manual follow-ups; their automated contracts are green.
