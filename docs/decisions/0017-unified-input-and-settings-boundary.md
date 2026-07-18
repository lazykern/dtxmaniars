# ADR-0017 — Unified Input and Settings Boundary

Status: Accepted (2026-07-18)

## Context

Navigation previously depended on device-specific messages, hard-coded drum
lane meanings, screen-local keyboard emitters, and a chart-backed Customize
surface that also presented ordinary application settings. That split made the
visible prompts, effective bindings, readiness status, routing ownership, and
persistence transactions disagree.

The PR1–PR8 unified-input program establishes one final boundary without
changing reference-derived chart or gameplay mechanics. This is product UX and
application architecture under ADR-0010, not reference-mechanics evidence.

## Decision

- `SystemVerb` is the persisted non-lane vocabulary for keyboard and MIDI
  profiles. Lane bindings remain gameplay inputs rather than navigation
  commands.
- `dtx-input` owns effective binding resolution and input readiness.
  Configured keyboard/MIDI semantic intent resolves there and routes exactly
  once through `game-shell`'s active context to `NavAction` or live-gameplay
  delivery.
- Pointer handlers invoke the equivalent screen action directly and publish
  intentional mouse-source evidence. Pointer gestures are typed prompt
  triggers, not configured bindings and not resolver/router inputs.
- Screens and context-owning overlays push and pop only the navigation
  contexts they own, then consume keyboard/MIDI `NavAction`. A guarded local
  modal that does not own a stack entry must suppress background consumers and
  consume its active-frame actions exactly once; the full-layout profile
  dialogs are the current exception. No owner replaces the whole stack or
  translates drum lanes into menu commands.
- `game-settings` is the only general Settings surface. It owns one draft with
  exactly three independently persisted domains: application config, keyboard
  profile registry, and MIDI profile registry.
- The chart-backed full layout editor exposes only Lanes and Widgets. General
  configuration, controls, kit setup, latency, library actions, and
  accessibility belong to Settings.
- Readiness is explanatory and provides exact Settings deep links, but it
  never hides, disables, or gates Play.

## Evidence

- [Approved unified-input and Settings design](../superpowers/specs/2026-07-16-unified-input-settings-program-design.md)
- [`SystemVerb` persistence and resolver tests](../../crates/dtx-input/src/bindings.rs)
- [Readiness model and precedence tests](../../crates/dtx-input/src/readiness.rs)
- [Context stack, router, and source-tracking tests](../../crates/game-shell/src/navigation)
- [Three-domain draft and validation tests](../../crates/game-settings/src/draft.rs)
- [Atomic apply, partial-success, retry, and runtime-sync tests](../../crates/game-settings/src/persistence.rs)
- [Settings navigation, dirty-exit, and editor handoff tests](../../crates/game-settings/src)
- [Home readiness/deep-link tests](../../crates/game-menu/src/home.rs)
- [Full-layout visibility and semantic-navigation tests](../../crates/game-shell/src/states.rs)
  and [`gameplay-drums` editor tests](../../crates/gameplay-drums/src/editor)

## Consequences

Configured keyboard and MIDI intent reaches UI consumers through one resolver
and semantic router path, and prompt rendering can describe those effective
bindings. Pointer handlers produce equivalent screen actions plus intentional
source tracking while prompts describe their typed gestures. Adding a bound
navigation verb requires persistence, fallback, routing, prompt, and readiness
coverage rather than a new lane convention.

Settings validates all three drafts before writing. Each dirty domain then
uses its established atomic replacement independently. Successful domains
become clean immediately; failed domains remain dirty with their path and can
be retried without rewriting successes. Prompt-source preference remains a
version-tolerant field of `AccessibilityConfig`, not a fourth transaction
domain or file.

The full layout editor still requires a chart for preview and continues to own
lane-profile and widget-layout persistence. Internal compatibility types may
remain compiled, but no ordinary route, tab cycle, deep link, or launcher may
expose its retired general-settings tabs.

Readiness failures remain visible recovery information. Players can always
choose Play because keyboard fallback is part of the effective input contract
and MIDI availability can change independently of menu reachability.

## Supersedes

This record supersedes the transitional device-specific navigation contracts
and the chart-backed editor's former role as the ordinary Settings surface. It
refines ADR-0009 by moving keyboard/MIDI draft transactions to `game-settings`;
ADR-0009 remains authoritative for profile registries and lane-profile source
of truth. It does not supersede the mechanics/UX boundary in ADR-0010.
