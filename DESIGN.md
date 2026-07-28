---
name: DTXManiaRS
description: A precise performance console for keyboard and electronic-drum rhythm play.
colors:
  stage-black: "#050505"
  surface-black: "#0d0f12"
  raised-black: "#171a20"
  structural-border: "#444444"
  focus-amber: "#ffad1a"
  status-teal: "#00d4aa"
  text-primary: "#ffffff"
  text-secondary: "#b8bdc7"
  danger-red: "#ef4444"
typography:
  display:
    fontFamily: "system-ui, sans-serif"
    fontSize: "48px"
    fontWeight: 600
  title:
    fontFamily: "system-ui, sans-serif"
    fontSize: "36px"
    fontWeight: 600
  body:
    fontFamily: "system-ui, sans-serif"
    fontSize: "16px"
    fontWeight: 400
  label:
    fontFamily: "system-ui, sans-serif"
    fontSize: "16px"
    fontWeight: 600
rounded:
  square: "0px"
  control: "4px"
spacing:
  xs: "4px"
  sm: "8px"
  md: "16px"
  lg: "24px"
components:
  button-primary:
    backgroundColor: "{colors.focus-amber}"
    textColor: "{colors.stage-black}"
    rounded: "{rounded.control}"
    padding: "12px 18px"
  button-secondary:
    backgroundColor: "{colors.surface-black}"
    textColor: "{colors.text-primary}"
    rounded: "{rounded.control}"
    padding: "12px 18px"
---

# Design System: DTXManiaRS

## Overview

**Creative North Star: “The Performance Console”**

DTXManiaRS is operated at a desk or from behind an electronic drum kit, often
in a dim room where state must be legible at a glance. Its interface behaves
like stage equipment: dark structural surfaces recede, amber identifies the
one active control, and teal confirms healthy system state. Density is earned
only by live performance data; setup surfaces disclose detail in groups.

The system is precise, energetic, and confident without copying legacy arcade
clutter. Rhythm-specific motion and data carry personality; decorative chrome
does not compete with the chart, current task, or next action.

**Key characteristics:** stage-black foundation, amber focus, teal status,
square instrument geometry, explicit state markers, and distance-readable type.

## Colors

The palette separates interaction from operational state so focus and success
never compete.

- **Stage Black** (`#050505`): full-screen canvas and gameplay-adjacent surfaces.
- **Surface Black** (`#0d0f12`): cards, controls, and navigation regions.
- **Raised Black** (`#171a20`): selected or nested utility surfaces.
- **Structural Border** (`#444444`): neutral separation without elevation theater.
- **Focus Amber** (`#ffad1a`): keyboard, pointer, and MIDI focus or selection only.
- **Status Teal** (`#00d4aa`): readiness, saved state, success, and healthy operation.
- **Text Primary** (`#ffffff`): primary labels and values.
- **Text Secondary** (`#b8bdc7`): supporting copy; never lower its contrast for decoration.
- **Danger Red** (`#ef4444`): errors, failed states, and destructive confirmation only.

**The One Cursor Rule.** Amber identifies the current interactive target. Teal
never substitutes for focus, and amber never means success.

## Typography

Use the native sans-serif stack as a workhorse instrument face. Hierarchy comes
from size and weight, not tracked all-caps microcopy.

- **Display** (48px): product title and singular outcome moments.
- **Title** (36px): screen identity.
- **Heading** (24px): major groups and result hierarchy.
- **Body / Label** (16px): ordinary player-facing text and controls.
- **Hint** (14px minimum): secondary explanations only.
- **Prompt** (18px): device bindings readable from kit-throne distance.

Player-facing editor text follows the same 14px minimum. Measurement labels may
be compact only when redundant with a larger value and never below 12px.

## Layout

The supported logical window floor is 1024×720. Reference gameplay geometry is
1280×720 and scales uniformly; surrounding UI restructures instead of clipping.
At the minimum width, pre-song preparation uses compact cards, editor inspectors
collapse or reduce, and Settings retains its eight categories with horizontally
revealed navigation plus grouped rows inside each category.

Use an 8px base rhythm. Interactive targets are at least 44px high or receive a
44px hit region. Dense performance overlays may be smaller when they are not
pointer targets.

## Elevation & Depth

The system is flat by default. Tonal layering and structural borders establish
depth. Shadows are reserved for the active song, modal protection, and one
authored performance moment; colored zero-offset halos are not general chrome.

## Shapes

Instrument geometry is square or lightly rounded. Controls use a 4px radius;
large generic rounded cards and pill-shaped ordinary buttons are avoided.
Selected regions use an amber border plus a textual marker when state is critical.

## Components

### Buttons

- Primary actions use amber with black text and a minimum 44px target.
- Secondary actions use Surface Black, white text, and Structural Border.
- Focus uses amber border/background plus a marker where distance matters.
- Success state changes to teal only after the action completes.

### Cards / Containers

Cards group one decision or one coherent data set. They do not become the page
structure by default, and nested cards are replaced with headings or dividers.

### Inputs / Fields

Fields must be genuinely interactive. Focus uses amber; placeholder copy uses
Text Secondary. Passive type-to-search instructions are rendered as shortcut
guidance, not as an input-shaped box.

### Navigation

Settings retains Setup, Controls, Kit, Audio, Gameplay, Visuals, Library, and
Accessibility. Progressive disclosure happens through section headings and
advanced groups within those stable categories, never through a second settings
hierarchy.

## Do's and Don'ts

### Do:

- **Do** keep the next action obvious from kit-throne distance.
- **Do** pair color with text or shape for critical state.
- **Do** show the effective configured binding in every prompt.
- **Do** virtualize long song and settings result lists.

### Don't:

- **Don't** use blue, teal, and amber as competing focus languages.
- **Don't** clip a full-width control strip at the supported window floor.
- **Don't** expose raw diagnostics before a plain-language recovery summary.
- **Don't** invent a default live-system MIDI note that may collide with play.
