---
score: 10
nielsen: 26
p0: 0
p1: 5
p2: 6
method: dual-agent
timestamp: 2026-07-28T02-33-15Z
slug: app-dtxmaniars-desktop-src-main-rs
---
Method: dual-agent (A: ux_a2 · B: ux_b2)

# DTXManiaRS whole-game UX/UI critique

## Verdict

DTXManiaRS is interaction-specific but visually semi-generic. Its semantic keyboard/MIDI architecture, readiness model, rhythm data, gameplay feedback, and Results-to-Practice loop are unusually well authored. The visible product is held back by a fragmented dark-theme language, excessive simultaneous choice, weak narrow/high-DPI behavior, tiny editor controls, and several runtime implementation defects.

Native audit score: 10/20 — needs work.

| Dimension | Score | Summary |
|---|---:|---|
| Accessibility | 2/4 | Strong text/motion settings and non-color markers; no assistive semantics, tiny/low-contrast editor controls, and a verified focus-scroll crop. |
| Performance | 2/4 | Good text-write guards, but the song wheel is O(n) UI and notifications rebuild every visible frame. |
| Appearance/theming | 2/4 | Clear hierarchy in several screens, but home/stage, utility screens, and editor read as three visual systems. |
| Desktop conventions | 3/4 | Keyboard, mouse, MIDI, cancel, and transactional patterns are generally strong; some prompts and control semantics are inaccurate. |
| Adaptivity | 1/4 | An actual 800×720 X11 window rendered Song Select at roughly 500 px wide; Song Ready and editor also have source-proven narrow clipping. |

## Nielsen heuristic score

| Heuristic | Score /4 |
|---|---:|
| Visibility of system status | 3 |
| Match between system and real world | 3 |
| User control and freedom | 3 |
| Consistency and standards | 2 |
| Error prevention | 3 |
| Recognition rather than recall | 2 |
| Flexibility and efficiency | 3 |
| Aesthetic and minimalist design | 2 |
| Error recognition and recovery | 3 |
| Help and documentation | 2 |
| **Total** | **26/40** |

## Strengths to protect

1. Semantic keyboard/MIDI navigation, device-aware prompts, pointer parity, readiness deep links, and non-color focus markers are a serious product advantage.
2. Loading, Settings persistence, run qualification, and Results save status mostly make system state explicit.
3. Results → weakest section → Practice creates a distinctive improvement loop rather than a generic score screen.

## Priority backlog

### P1 — Responsive and DPI behavior breaks the player funnel

At an actual 800×720 X11 window, Song Select occupied only about 500 px of the width and its labels became tiny. Song Ready's compact row is still 1,268 px wide, cannot shrink, and is clipped. The editor reserves fixed 480 px and 240 px side panels and can reduce the preview to one pixel. Add an explicit minimum supported window size or true stacked/drawer breakpoints; test physical and logical pixel sizes under at least 1.0× and 1.5× scale. Suggested command: `adapt`.

### P1 — Progressive disclosure is not consistently honored

Song Ready shows five peer cards. Settings shows eight top-level tabs and flat 37–44-row Controls/Kit pages. Practice exposes a 22-item model and up to eight live prompt concepts. Search and advanced accelerators are hidden until the user types or already knows them. Split routine setup from advanced editing, add sections/collapsible groups, cap or virtualize search results, and reduce live prompts to state-relevant actions. Suggested command: `distill`.

### P1 — The distance e-drum persona cannot safely interrupt by default

Pause/Open System Menu/Restart have no safe default kit binding. Home detects incomplete throne readiness but still permits Play, and Practice can advertise an unbound Pause. Do not invent a high-risk note default; before a kit-originated run, state the limitation and offer a short guided binding path. Suggested command: `clarify`.

### P1 — Custom controls and editor microcopy miss the accessibility floor

Shared sliders and toggles are generic unnamed `Button`s at 110×14 and 30×16. Editor copy is authored at 9–12 px, reaches only 13.5 px at XLarge, and muted text measures 2.98–3.33:1 on its common backgrounds. A 1280×720 live pass also showed focus-follow cropping the selected Accessibility row's label. Add accessible name/value/state semantics, use at least 44 px hit regions, establish a real minimum text size, raise muted contrast, and repair reveal math. Suggested command: `harden`.

### P1 — Large-library UI and notifications do avoidable work

Song Select builds a full image/text entity tree for every filtered folder, hides all but the nearby rows, scans every row each frame, and rebuilds all rows on filter/sort changes. Global notifications are despawned and rebuilt every frame while visible. Pool/virtualize 13–17 wheel rows, debounce search, update content in place, and render notification diffs only on queue changes. Suggested command: `optimize`.

## Secondary issues

- Song Select's bordered search field is not a Button and pointer input never handles it; typing edits globally. It looks clickable but is not.
- Home readiness refreshes only on screen entry, so a kit connected while Home remains open leaves stale status.
- Loading hard-codes `Esc / SD — cancel` even though the action uses remappable `SystemVerb::Back`.
- `ScreenFade` is ticked by both `game-shell` and `dtx-ui`, making the nominal 300/120 ms transition roughly twice as fast.
- Library diagnostics expose long filesystem paths and enum-style terms such as `ParserWarning`; present a plain-language summary with expandable technical detail.
- Results starts an overflowing XL card at the bottom action row and advertises only wheel scrolling, although Home/End/PageUp/PageDown work.
- Stage clear/fail remains an emotionally flat 1.6-second static handoff between the strongest parts of the loop.
- The core theme is navy/teal/amber, Song Select is black/amber, and the editor has a separate blue palette. No identity asset or distinctive typographic voice exists yet.

## Design specificity verdict

The independent design review found product specificity high and visual specificity moderate: the mechanics-adjacent interaction model could only belong to this rhythm game, but the card, type, and color language could belong to many dark desktop utilities. The deterministic detector returned zero findings only because it scans zero Rust files; this is not a clean bill of health.

## Persona red flags

- First-timer: unexplained DTX abbreviations, hidden search/filter shortcuts, and five-card/flat-list configuration surfaces create early competence debt.
- Keyboard expert: shortcuts are fast, but recall-heavy and sometimes semantically inconsistent, especially Song Ready's immediate persistence versus MIDI Apply/Back behavior.
- MIDI/e-drum distance player: kit navigation is unusually complete outside active play, but default pause interruption is unavailable, small prompts remain hard to read, and physical-MIDI verification is still pending.

## July audit delta

The earlier audit should not be used as a current backlog without reconciliation. The survival gauge is now present, Results has strong hierarchy and explicit save state, Practice has adaptive setup/transport structure, pause selection is no longer color-only, and widget layouts recover from off-screen positions. Search gained a visible box but still lacks pointer semantics.

## Provocative questions

1. Is 800×720 truly supported, or should the app enforce a 1024×720 minimum and optimize for 1280×720+?
2. Should the durable visual identity be stage-black/amber or utility-navy/teal?
3. Should kit-only readiness require a user-bound Pause verb, or merely warn and allow play?
4. Should Settings become Quick Setup plus Advanced, or keep eight peer categories?

## Run notes

- Stable target slug: `app-dtxmaniars-desktop-src-main-rs` from `app/dtxmaniars-desktop/src/main.rs`.
- Scope: home, discovery, ready, loading, gameplay HUD, pause/stage end, practice, Results, Settings and pages, editor, dialogs/notifications; experimental unreachable guitar excluded.
- Dual-agent independence preserved: A used source/product reasoning without detector output; B ran detector/source checks without holistic design judgment.
- Detector command: `node .agents/skills/impeccable/scripts/detect.mjs --json app/dtxmaniars-desktop crates/dtx-ui crates/game-shell crates/game-menu crates/game-settings crates/game-results crates/gameplay-drums`; exit 0, `[]`, 0 of 207 Rust files scannable.
- Native runtime inspected through X11 and ImageMagick at 1280×720 and 800×720. No browser, DOM overlay, or live server was applicable.
- Tests/checks: `cargo check -p dtxmaniars-desktop`; `cargo test -p dtx-ui --lib` (151); `cargo test -p game-menu --lib` (118) all passed.
- No critique ignore file. No source edits. Existing dirty/untracked workspace items preserved.
- Limits: fixture-sized library, no physical MIDI, no audible-sync assessment, no platform screen-reader claim, and incomplete full Large/XLarge/reduced-effects runtime matrix.
- Prior trend: none.
