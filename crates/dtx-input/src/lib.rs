//! Keyboard + MIDI input sources (Engine layer).
//!
//! Per ADR-0009 this crate was deferred from M2 to M6. M6c extracts
//! `gameplay-drums/src/input.rs` here and adds a MIDI source abstraction.
//!
//! ## Module map
//!
//! - [`events`] — `LaneHit`, `LaneHitKind` (moved here from gameplay-drums)
//! - [`keyboard`] — keyboard → LaneHit system (BEVY_SYSTEM)
//! - [`midi`] — `MidiSource` trait + `VirtualSource` + (optional) real-device impl
//! - [`lane_map`] — fixed BocuD lane order
//! - [`resolver`] — bind resolution (`BindResolver`)
//! - [`pump`] — the MIDI pump; emits `ResolvedInputHit`, `SystemVerbHit`
//!
//! ## Lane resolution lives here
//!
//! Since the menu-nav extraction (2026-07-15 spec), this crate owns the fixed
//! BocuD lane order (`lane_map`), bind resolution (`resolver`), and the MIDI
//! pump (`pump`). It emits device-level messages (`ResolvedInputHit`,
//! `SystemVerbHit`); it knows nothing about application
//! contexts (SongSelect, Settings, Practice) — those belong to game-shell.

#![warn(missing_docs)]

use bevy::prelude::*;

// Ported from dtx-config (which did not require item docs). Keep them exempt
// from this crate's `#![warn(missing_docs)]` rather than back-fill ~76 docs.
#[allow(missing_docs)]
pub mod bindings;
pub mod events;
pub mod keyboard;
pub mod lane_map;
pub mod midi;
pub mod pad;
#[allow(missing_docs)]
pub mod profiles;
pub mod pump;
/// Pure keyboard, MIDI-gameplay, and throne-navigation readiness assessment.
pub mod readiness;
pub mod resolver;

pub use events::{LaneHit, LaneHitKind, LaneId};
pub use profiles::{
    validate_keyboard_bindings, validate_keyboard_registry, validate_midi_bindings,
    validate_midi_registry, BindingProfileError,
};
pub use pump::{
    InputPumpSet, LastMidiHit, MidiConnected, RawInputOwned, ResolvedInputHit, SystemVerbHit,
    VerbSource,
};
pub use readiness::{
    assess_input_readiness, InputReadiness, MidiGameplay, ThroneStatus, THRONE_VERBS,
};
pub use resolver::{
    effective_keyboard_sources, effective_midi_sources, ActiveInputIdentity, ActiveInputProfiles,
    BindResolver, CommittedInputProfilesChanged, LiveBindings, ProfileReloadSet,
};

/// Key/MIDI binding schema (moved here from dtx-config: it serializes bevy's
/// `KeyCode`, so it belongs in the Engine layer, not Pure config).
pub use bindings::{
    default_bindings_path, lane_owner, load_bindings, save_bindings, BindSource, BindingsFile,
    InputBindings, MidiDeviceConfig, SystemVerb, BINDABLE_CHANNELS, SYSTEM_VERBS,
};

/// Re-export so binding/profile code (and external callers) name `KeyCode`
/// without a direct bevy dependency.
pub use bevy::input::keyboard::KeyCode;

/// Plugin assembly: registers LaneHit message. The keyboard-to-LaneHit
/// system lives in each gameplay crate (which owns the concrete LaneMap).
pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<LaneHit>();
    }
}

/// Re-export for callers that prefer `add_plugins(...)` syntax.
pub use InputPlugin as DtxInputPlugin;
