//! Runtime bind resolution: `InputBindings` → per-frame lookup tables.
//!
//! Moved from gameplay-drums (menu-nav extraction, 2026-07-15 spec).
//! `BindResolver` flattens channel-keyed bindings into KeyCode→LaneIds and
//! note→LaneId maps using the fixed BocuD lane order (`crate::lane_map`).
//! Scheduling (when to reload/apply) is wired by the consuming game crate.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::profiles::{
    keyboard_builtins, keyboard_registry, load_keyboard_registry, load_midi_registry,
    midi_builtins, midi_registry, KeyboardProfile, MidiProfile, ProfileRegistry, RegistryStartup,
};
use crate::pump::{update_connection_state, MidiConnected};
use crate::{lane_owner, BindSource, InputBindings, SystemVerb, BINDABLE_CHANNELS, SYSTEM_VERBS};
use bevy::prelude::*;

use crate::lane_map::{lane_of, LaneId};

/// The committed active input profiles. Changes only after a registry write
/// succeeds; editor previews rebuild `BindResolver` from drafts instead.
#[derive(Resource, Debug, Clone, Default)]
pub struct ActiveInputProfiles {
    /// The active keyboard profile.
    pub keyboard: KeyboardProfile,
    /// The active MIDI profile.
    pub midi: MidiProfile,
}

/// Names and MIDI-port identity for the committed runtime input selection.
#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub struct ActiveInputIdentity {
    /// Selected keyboard profile name.
    pub keyboard_profile: String,
    /// Selected MIDI profile name.
    pub midi_profile: String,
    /// Port name configured by the selected MIDI profile.
    pub configured_midi_port: Option<String>,
    /// Actual port name held by the live MIDI connection, when connected.
    pub connected_midi_port: Option<String>,
}

/// Startup ordering boundary for loading committed profiles and identity.
/// Real MIDI connection startup runs after this set.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProfileReloadSet;

/// Requests publication of the canonical keyboard/MIDI registries after a
/// successful editor transaction. Multiple requests in one frame are
/// deliberately coalesced into one filesystem reload.
#[derive(Message, Debug, Clone, Copy, Default)]
pub struct CommittedInputProfilesChanged;

fn committed_reload_requested(request_count: usize) -> bool {
    request_count != 0
}

/// Live, editable bindings — the Bindings tab mutates this; the resolver +
/// disk follow. Seeded from bindings.toml on Performance enter.
#[derive(Resource, Debug, Clone, Default)]
pub struct LiveBindings(pub InputBindings);

/// Flattened lookup tables derived from `InputBindings`.
#[derive(Resource, Debug, Clone)]
pub struct BindResolver {
    key_to_lanes: HashMap<KeyCode, Vec<LaneId>>,
    note_to_lanes: HashMap<u8, Vec<LaneId>>,
    /// System verbs a key fires. A source a lane owns never reaches this table.
    key_to_system: HashMap<KeyCode, Vec<SystemVerb>>,
    /// System verbs a MIDI note fires. A source a lane owns never reaches this table.
    note_to_system: HashMap<u8, Vec<SystemVerb>>,
    /// NoteOn velocities at or below this are ignored.
    pub velocity_threshold: u8,
}

/// Return the configured keyboard sources for `verb`, or its built-in menu
/// fallback when the keyboard profile leaves that verb unbound.
pub fn effective_keyboard_sources(profile: &KeyboardProfile, verb: SystemVerb) -> Vec<KeyCode> {
    let configured = profile.system.get(&verb).cloned().unwrap_or_default();
    if !configured.is_empty() {
        return configured;
    }
    crate::bindings::default_menu_keyboard_sources(verb)
        .iter()
        .filter_map(|source| match source {
            BindSource::Key(key) => Some(*key),
            BindSource::Midi { .. } => None,
        })
        .collect()
}

/// Return the configured MIDI sources for `verb`; MIDI has no injected
/// fallback sources.
pub fn effective_midi_sources(profile: &MidiProfile, verb: SystemVerb) -> Vec<u8> {
    profile.system.get(&verb).cloned().unwrap_or_default()
}

fn compose_effective_bindings(keyboard: &KeyboardProfile, midi: &MidiProfile) -> InputBindings {
    let mut bindings = compose_bindings(keyboard, midi);
    bindings.system = SYSTEM_VERBS
        .into_iter()
        .filter_map(|verb| {
            let mut sources: Vec<BindSource> = effective_keyboard_sources(keyboard, verb)
                .into_iter()
                .map(BindSource::Key)
                .collect();
            sources.extend(
                effective_midi_sources(midi, verb)
                    .into_iter()
                    .map(|note| BindSource::Midi { note }),
            );
            (!sources.is_empty()).then_some((verb, sources))
        })
        .collect();
    bindings
}

impl Default for BindResolver {
    fn default() -> Self {
        Self::from_bindings(&InputBindings::default())
    }
}

impl BindResolver {
    /// Build lookup tables from independent keyboard and MIDI profiles.
    /// Lane ids come from the fixed logical order (`lane_map::lane_of`) and
    /// never depend on the display lane arrangement.
    pub fn from_profiles(keyboard: &KeyboardProfile, midi: &MidiProfile) -> Self {
        Self::from_bindings(&compose_effective_bindings(keyboard, midi))
    }

    /// Build lookup tables from channel-keyed bindings.
    pub fn from_bindings(b: &InputBindings) -> Self {
        let mut key_to_lanes = HashMap::new();
        let mut note_to_lanes = HashMap::new();
        for ch in BINDABLE_CHANNELS {
            let Some(lane) = lane_of(ch) else { continue };
            let Some(sources) = b.map.get(&ch) else {
                continue;
            };
            for src in sources {
                match src {
                    BindSource::Key(k) => {
                        key_to_lanes.entry(*k).or_insert_with(Vec::new).push(lane);
                    }
                    BindSource::Midi { note } => {
                        note_to_lanes
                            .entry(*note)
                            .or_insert_with(Vec::new)
                            .push(lane);
                    }
                }
            }
        }
        let mut key_to_system: HashMap<KeyCode, Vec<SystemVerb>> = HashMap::new();
        let mut note_to_system: HashMap<u8, Vec<SystemVerb>> = HashMap::new();
        for verb in SYSTEM_VERBS {
            let bound = b.system.get(&verb).map(Vec::as_slice).unwrap_or(&[]);
            let configured_keyboard: Vec<&BindSource> = bound
                .iter()
                .filter(|source| matches!(source, BindSource::Key(_)))
                .collect();
            // A menu verb with no keyboard source (e.g. a migrated version-1
            // profile or a MIDI-only custom bind) falls back to the built-in
            // keyboard defaults so navigation never bricks. Live-system
            // verbs have no defaults and are never injected.
            let keyboard_sources: Vec<&BindSource> = if configured_keyboard.is_empty() {
                crate::bindings::default_menu_keyboard_sources(verb)
                    .iter()
                    .collect()
            } else {
                configured_keyboard
            };
            let midi_sources = bound
                .iter()
                .filter(|source| matches!(source, BindSource::Midi { .. }));
            for src in keyboard_sources.into_iter().chain(midi_sources) {
                // Lanes win ties for live-system verbs only: one hit must not
                // both judge and pause. Menu verbs may share a lane source —
                // menus own input while judging is inactive.
                if !verb.allows_lane_sharing() {
                    if let Some(owner) = lane_owner(b, src) {
                        warn!(
                            "system bind {verb:?} ignored: {src:?} already drives lane {owner:?}"
                        );
                        continue;
                    }
                }
                match src {
                    BindSource::Key(k) => key_to_system.entry(*k).or_default().push(verb),
                    BindSource::Midi { note } => {
                        note_to_system.entry(*note).or_default().push(verb)
                    }
                }
            }
        }
        Self {
            key_to_lanes,
            note_to_lanes,
            key_to_system,
            note_to_system,
            velocity_threshold: b.midi.velocity_threshold,
        }
    }

    /// First lane for a keyboard key, if bound.
    pub fn lane_for_key(&self, key: KeyCode) -> Option<LaneId> {
        self.key_to_lanes
            .get(&key)
            .and_then(|lanes| lanes.first().copied())
    }

    /// Lanes for a keyboard key, if bound.
    pub fn lanes_for_key(&self, key: KeyCode) -> impl Iterator<Item = LaneId> + '_ {
        self.key_to_lanes
            .get(&key)
            .into_iter()
            .flat_map(|lanes| lanes.iter().copied())
    }

    /// First lane for a MIDI note, if bound.
    pub fn lane_for_note(&self, note: u8) -> Option<LaneId> {
        self.lanes_for_note(note).next()
    }

    /// Lanes for a MIDI note (a note may be shared by several channels).
    pub fn lanes_for_note(&self, note: u8) -> impl Iterator<Item = LaneId> + '_ {
        self.note_to_lanes
            .get(&note)
            .into_iter()
            .flat_map(|lanes| lanes.iter().copied())
    }

    /// System verbs a MIDI note fires (empty unless bound and lane-free).
    pub fn system_for_note(&self, note: u8) -> impl Iterator<Item = SystemVerb> + '_ {
        self.note_to_system
            .get(&note)
            .into_iter()
            .flat_map(|verbs| verbs.iter().copied())
    }

    /// System verbs a keyboard key fires (empty unless bound and lane-free).
    pub fn system_for_key(&self, key: KeyCode) -> impl Iterator<Item = SystemVerb> + '_ {
        self.key_to_system
            .get(&key)
            .into_iter()
            .flat_map(|verbs| verbs.iter().copied())
    }
}

/// Path to the on-disk keyboard profile registry.
pub fn keyboard_registry_path() -> PathBuf {
    let mut p = dtx_config::default_path();
    p.set_file_name("keyboard-profiles.toml");
    p
}

/// Path to the on-disk MIDI profile registry.
pub fn midi_registry_path() -> PathBuf {
    let mut p = dtx_config::default_path();
    p.set_file_name("midi-profiles.toml");
    p
}

/// Unwrap a registry startup for runtime use: a failed migration write still
/// yields a usable in-memory registry for this session; an unreadable or
/// invalid registry falls back to built-ins without touching the file.
fn startup_registry<T>(
    what: &str,
    startup: RegistryStartup<ProfileRegistry<T>>,
    fallback: ProfileRegistry<T>,
) -> ProfileRegistry<T> {
    match startup {
        RegistryStartup::Ready(registry) => registry,
        RegistryStartup::LegacySession {
            registry,
            write_error,
        } => {
            error!("{what} profile registry migration write failed: {write_error}");
            registry
        }
        RegistryStartup::ReadOnlyBuiltins(error) => {
            error!("{what} profile registry unusable, using built-ins: {error}");
            fallback
        }
    }
}

/// Look up a registry's active profile value, falling back to built-ins then
/// the code default. Shared with the profile bar (Select/SaveAs/Rename/
/// Delete all need the resulting active value to refresh the session draft).
///
/// Called from gameplay-drums's `editor::profile_bar_ui` via the
/// `crate::bindings::` shim.
pub fn active_keyboard_profile(registry: &ProfileRegistry<KeyboardProfile>) -> KeyboardProfile {
    registry
        .profiles
        .get(&registry.active)
        .cloned()
        .or_else(|| keyboard_builtins().get(&registry.active).cloned())
        .unwrap_or_default()
}

/// Look up a registry's active MIDI profile value, falling back to
/// built-ins then the code default.
///
/// Called from gameplay-drums's `editor::profile_bar_ui` via the
/// `crate::bindings::` shim.
pub fn active_midi_profile(registry: &ProfileRegistry<MidiProfile>) -> MidiProfile {
    registry
        .profiles
        .get(&registry.active)
        .cloned()
        .or_else(|| midi_builtins().get(&registry.active).cloned())
        .unwrap_or_default()
}

/// Compose channel-keyed bindings from independent keyboard/MIDI profile
/// values so the legacy editor panels (chip list, capture, resolver) keep
/// working against `LiveBindings`. Shared by boot/reload and the profile
/// bar, which recomposes `LiveBindings` from the session drafts after every
/// Select/Save/SaveAs/Rename/Delete/Revert so the panel and resolver never
/// lag behind the committed profile.
///
/// Called from gameplay-drums's `editor::profile_bar_ui` via the
/// `crate::bindings::` shim.
pub fn compose_bindings(keyboard: &KeyboardProfile, midi: &MidiProfile) -> InputBindings {
    let mut bindings = InputBindings {
        midi: crate::MidiDeviceConfig {
            port: midi.port.clone(),
            velocity_threshold: midi.velocity_threshold,
        },
        map: HashMap::new(),
        system: HashMap::new(),
    };
    for ch in BINDABLE_CHANNELS {
        let mut sources = Vec::new();
        for key in keyboard.map.get(&ch).into_iter().flatten() {
            sources.push(BindSource::Key(*key));
        }
        for note in midi.map.get(&ch).into_iter().flatten() {
            sources.push(BindSource::Midi { note: *note });
        }
        if !sources.is_empty() {
            bindings.map.insert(ch, sources);
        }
    }
    // Without this the profiles' system binds would be wiped on every
    // `reload_profiles` — i.e. the moment a song starts.
    for verb in SYSTEM_VERBS {
        let mut sources = Vec::new();
        for key in keyboard.system.get(&verb).into_iter().flatten() {
            sources.push(BindSource::Key(*key));
        }
        for note in midi.system.get(&verb).into_iter().flatten() {
            sources.push(BindSource::Midi { note: *note });
        }
        if !sources.is_empty() {
            bindings.system.insert(verb, sources);
        }
    }
    bindings
}

/// Load (or migrate) the keyboard and MIDI profile registries and resolve the
/// active profiles into the committed resources. Runs at boot (pads navigate
/// menus before any Performance enter) and on Performance enter.
///
/// Scheduled by gameplay-drums's `bindings::plugin` (dtx-input cannot
/// reference `game_shell::AppState`).
pub fn reload_profiles(
    mut profiles: ResMut<ActiveInputProfiles>,
    mut resolver: ResMut<BindResolver>,
    mut live: ResMut<LiveBindings>,
    mut identity: ResMut<ActiveInputIdentity>,
    mut connected: ResMut<MidiConnected>,
) {
    let legacy = crate::default_bindings_path();
    reload_profiles_from_paths(
        &keyboard_registry_path(),
        &midi_registry_path(),
        &legacy,
        ReloadTargets {
            profiles: &mut profiles,
            resolver: &mut resolver,
            live: &mut live,
            identity: &mut identity,
            connected: &mut connected,
        },
    );
}

/// Reload committed input state after one or more successful registry writes.
/// Failed transactions never send this message; an idle frame does no I/O.
pub fn reload_profiles_on_commit(
    mut requests: MessageReader<CommittedInputProfilesChanged>,
    profiles: ResMut<ActiveInputProfiles>,
    resolver: ResMut<BindResolver>,
    live: ResMut<LiveBindings>,
    identity: ResMut<ActiveInputIdentity>,
    connected: ResMut<MidiConnected>,
) {
    if !committed_reload_requested(requests.read().count()) {
        return;
    }
    reload_profiles(profiles, resolver, live, identity, connected);
}

struct ReloadTargets<'a> {
    profiles: &'a mut ActiveInputProfiles,
    resolver: &'a mut BindResolver,
    live: &'a mut LiveBindings,
    identity: &'a mut ActiveInputIdentity,
    connected: &'a mut MidiConnected,
}

fn reload_profiles_from_paths(
    keyboard_path: &Path,
    midi_path: &Path,
    legacy_path: &Path,
    targets: ReloadTargets<'_>,
) {
    let ReloadTargets {
        profiles,
        resolver,
        live,
        identity,
        connected,
    } = targets;
    let keyboard = startup_registry(
        "keyboard",
        load_keyboard_registry(keyboard_path, legacy_path),
        keyboard_registry(),
    );
    let midi = startup_registry(
        "MIDI",
        load_midi_registry(midi_path, legacy_path),
        midi_registry(),
    );
    *profiles = ActiveInputProfiles {
        keyboard: active_keyboard_profile(&keyboard),
        midi: active_midi_profile(&midi),
    };
    let configured_midi_port = profiles.midi.port.clone();
    let connected_midi_port = identity.connected_midi_port.take().filter(|connected| {
        configured_midi_port
            .as_deref()
            .is_some_and(|configured| crate::midi::configured_port_matches(configured, connected))
    });
    *identity = ActiveInputIdentity {
        keyboard_profile: keyboard.active,
        midi_profile: midi.active,
        configured_midi_port,
        connected_midi_port: None,
    };
    update_connection_state(identity, connected, connected_midi_port);
    *resolver = BindResolver::from_profiles(&profiles.keyboard, &profiles.midi);
    live.0 = compose_bindings(&profiles.keyboard, &profiles.midi);
}

/// Rebuild `BindResolver` whenever `LiveBindings` changes (editor preview
/// feedback). Does NOT save — committed profiles change only after a
/// registry write succeeds.
///
/// Scheduled by gameplay-drums's `bindings::plugin` (dtx-input cannot
/// reference `game_shell::AppState`).
pub fn apply_live_bindings(live: Res<LiveBindings>, mut resolver: ResMut<BindResolver>) {
    *resolver = BindResolver::from_bindings(&live.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use dtx_core::EChannel;

    #[test]
    fn committed_reload_requests_are_coalesced_and_idle_frames_do_nothing() {
        assert!(!committed_reload_requested(0));
        assert!(committed_reload_requested(1));
        assert!(committed_reload_requested(3));
    }

    fn identity_registry_dir(name: &str) -> PathBuf {
        std::env::temp_dir()
            .join("dtx-input-identity-tests")
            .join(std::process::id().to_string())
            .join(name)
    }

    fn write_identity_registries(root: &std::path::Path, port: Option<&str>) {
        use crate::profiles::{save_keyboard_registry, save_midi_registry, ProfileRegistry};

        let _ = std::fs::remove_dir_all(root);
        std::fs::create_dir_all(root).expect("identity test directory creates");

        let mut keyboard = ProfileRegistry {
            active: "Desk".to_owned(),
            ..Default::default()
        };
        keyboard
            .profiles
            .insert("Desk".to_owned(), KeyboardProfile::default());
        save_keyboard_registry(&root.join("keyboard.toml"), &keyboard)
            .expect("keyboard registry writes");

        let mut midi = ProfileRegistry {
            active: "Kit".to_owned(),
            ..Default::default()
        };
        midi.profiles.insert(
            "Kit".to_owned(),
            MidiProfile {
                port: port.map(str::to_owned),
                ..Default::default()
            },
        );
        save_midi_registry(&root.join("midi.toml"), &midi).expect("MIDI registry writes");
    }

    fn reload_identity_from(
        root: &std::path::Path,
        identity: &mut ActiveInputIdentity,
        connected: &mut crate::pump::MidiConnected,
    ) {
        let mut profiles = ActiveInputProfiles::default();
        let mut resolver = BindResolver::default();
        let mut live = LiveBindings::default();
        reload_profiles_from_paths(
            &root.join("keyboard.toml"),
            &root.join("midi.toml"),
            &root.join("legacy.toml"),
            ReloadTargets {
                profiles: &mut profiles,
                resolver: &mut resolver,
                live: &mut live,
                identity,
                connected,
            },
        );
    }

    #[test]
    fn active_identity_publishes_selected_profiles_and_configured_port() {
        let root = identity_registry_dir("publishes");
        write_identity_registries(&root, Some("TD-17"));
        let mut identity = ActiveInputIdentity::default();
        let mut connected = crate::pump::MidiConnected(false);

        reload_identity_from(&root, &mut identity, &mut connected);

        assert_eq!(identity.keyboard_profile, "Desk");
        assert_eq!(identity.midi_profile, "Kit");
        assert_eq!(identity.configured_midi_port.as_deref(), Some("TD-17"));
        assert_eq!(identity.connected_midi_port, None);
        assert!(!connected.0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn active_identity_preserves_only_matching_connected_port_on_reload() {
        let root = identity_registry_dir("preserves-matching");
        write_identity_registries(&root, Some("TD-17"));
        let mut identity = ActiveInputIdentity {
            connected_midi_port: Some("TD-17".to_owned()),
            ..Default::default()
        };
        let mut connected = crate::pump::MidiConnected(false);

        reload_identity_from(&root, &mut identity, &mut connected);

        assert_eq!(identity.connected_midi_port.as_deref(), Some("TD-17"));
        assert!(connected.0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn active_identity_preserves_substring_matched_actual_port_on_reload() {
        let root = identity_registry_dir("preserves-substring");
        write_identity_registries(&root, Some("TD-17"));
        let mut identity = ActiveInputIdentity {
            connected_midi_port: Some("Roland TD-17 MIDI".to_owned()),
            ..Default::default()
        };
        let mut connected = crate::pump::MidiConnected(false);

        reload_identity_from(&root, &mut identity, &mut connected);

        assert_eq!(
            identity.connected_midi_port.as_deref(),
            Some("Roland TD-17 MIDI"),
        );
        assert!(connected.0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn active_identity_preserves_changed_alsa_address_on_reload() {
        let root = identity_registry_dir("preserves-alsa-address");
        write_identity_registries(&root, Some("MEDELI DD510:MEDELI DD510 MIDI 1 24:0"));
        let mut identity = ActiveInputIdentity {
            connected_midi_port: Some("MEDELI DD510:MEDELI DD510 MIDI 1 32:0".to_owned()),
            ..Default::default()
        };
        let mut connected = crate::pump::MidiConnected(false);

        reload_identity_from(&root, &mut identity, &mut connected);

        assert_eq!(
            identity.connected_midi_port.as_deref(),
            Some("MEDELI DD510:MEDELI DD510 MIDI 1 32:0"),
        );
        assert!(connected.0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn active_identity_clears_stale_connected_port_on_reload() {
        let root = identity_registry_dir("clears-stale");
        write_identity_registries(&root, Some("TD-27"));
        let mut identity = ActiveInputIdentity {
            connected_midi_port: Some("TD-17".to_owned()),
            ..Default::default()
        };
        let mut connected = crate::pump::MidiConnected(true);

        reload_identity_from(&root, &mut identity, &mut connected);

        assert_eq!(identity.connected_midi_port, None);
        assert!(!connected.0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn midi_binding_does_not_suppress_keyboard_menu_fallback() {
        let keyboard = KeyboardProfile {
            map: HashMap::new(),
            system: HashMap::new(),
        };
        let mut midi = MidiProfile::default();
        midi.system.insert(SystemVerb::Confirm, vec![36]);

        assert_eq!(
            effective_keyboard_sources(&keyboard, SystemVerb::Confirm),
            vec![KeyCode::Enter],
        );
        assert_eq!(effective_midi_sources(&midi, SystemVerb::Confirm), vec![36]);
        let resolver = BindResolver::from_profiles(&keyboard, &midi);
        assert_eq!(
            resolver.system_for_key(KeyCode::Enter).collect::<Vec<_>>(),
            vec![SystemVerb::Confirm],
        );
    }

    #[test]
    fn configured_keyboard_binding_replaces_fallback_and_live_verbs_stay_unbound() {
        let mut keyboard = KeyboardProfile {
            map: HashMap::new(),
            system: HashMap::new(),
        };
        keyboard
            .system
            .insert(SystemVerb::Confirm, vec![KeyCode::KeyQ]);

        assert_eq!(
            effective_keyboard_sources(&keyboard, SystemVerb::Confirm),
            vec![KeyCode::KeyQ],
        );
        assert!(effective_keyboard_sources(&keyboard, SystemVerb::Pause).is_empty());
    }

    #[test]
    fn effective_queries_do_not_mutate_profiles() {
        let keyboard = KeyboardProfile {
            map: HashMap::new(),
            system: HashMap::new(),
        };
        let before = keyboard.clone();
        let _ = effective_keyboard_sources(&keyboard, SystemVerb::NavigateUp);
        assert_eq!(keyboard, before);
    }

    #[test]
    fn profile_resolution_materializes_shared_effective_sources() {
        let keyboard = KeyboardProfile {
            map: HashMap::new(),
            system: HashMap::new(),
        };
        let midi = MidiProfile {
            port: None,
            velocity_threshold: 0,
            map: HashMap::new(),
            system: HashMap::from([(SystemVerb::Confirm, vec![36, 35])]),
        };

        let bindings = compose_effective_bindings(&keyboard, &midi);
        assert_eq!(
            bindings.system_sources(SystemVerb::Confirm),
            [
                BindSource::Key(KeyCode::Enter),
                BindSource::Midi { note: 36 },
                BindSource::Midi { note: 35 },
            ]
        );
        assert!(bindings.system_sources(SystemVerb::Pause).is_empty());
    }

    #[test]
    fn default_resolver_matches_bocud_keys() {
        let r = BindResolver::default();
        assert_eq!(r.lane_for_key(KeyCode::KeyX), Some(0)); // HH
        assert_eq!(r.lane_for_key(KeyCode::KeyC), Some(1)); // SD
        assert_eq!(r.lane_for_key(KeyCode::KeyD), Some(1)); // SD alt
        assert_eq!(r.lane_for_key(KeyCode::Space), Some(2)); // BD
        assert_eq!(r.lane_for_key(KeyCode::KeyS), Some(7)); // HHO
        assert_eq!(r.lane_for_key(KeyCode::AltLeft), Some(11)); // LBD
        assert_eq!(r.lane_for_key(KeyCode::KeyQ), None);
    }

    #[test]
    fn default_resolver_maps_gm_notes_to_lanes() {
        let r = BindResolver::default();
        assert_eq!(r.lane_for_note(36), Some(2)); // BD
        assert_eq!(r.lane_for_note(38), Some(1)); // SD
        assert_eq!(r.lane_for_note(42), Some(0)); // HH close
        assert_eq!(r.lane_for_note(46), Some(7)); // HH open
        assert_eq!(r.lane_for_note(49), Some(9)); // Crash 1 → LC (GM fix)
        assert_eq!(r.lane_for_note(51), Some(8)); // Ride
        assert_eq!(r.lane_for_note(48), Some(3)); // High tom — newly mapped
        assert_eq!(r.lane_for_note(43), Some(5)); // Floor tom — newly mapped
        assert_eq!(r.lane_for_note(20), None);
    }

    #[test]
    fn custom_binding_reroutes_lane() {
        let mut b = InputBindings::default();
        b.bind(EChannel::Snare, crate::BindSource::Key(KeyCode::KeyX));
        let r = BindResolver::from_bindings(&b);
        assert_eq!(r.lane_for_key(KeyCode::KeyX), Some(1)); // now SD
    }

    #[test]
    fn shared_key_binding_maps_to_multiple_lanes() {
        let mut b = InputBindings::default();
        b.bind_shared(EChannel::Snare, crate::BindSource::Key(KeyCode::KeyX));
        let r = BindResolver::from_bindings(&b);
        assert_eq!(
            r.lanes_for_key(KeyCode::KeyX).collect::<Vec<_>>(),
            vec![0, 1]
        );
    }

    #[test]
    fn resolver_tracks_live_binding_edit() {
        let mut ib = crate::InputBindings::default();
        let sd = dtx_core::EChannel::Snare;
        ib.bind(sd, crate::BindSource::Key(KeyCode::KeyP));
        let resolver = BindResolver::from_bindings(&ib);
        assert_eq!(
            resolver.lane_for_key(KeyCode::KeyP),
            crate::lane_map::lane_of(sd)
        );
    }

    /// The reload path (`reload_profiles`) rebuilds `LiveBindings` from the
    /// profiles alone. A system bind that does not survive split → compose is a
    /// bind wiped the moment the drummer starts a song.
    #[test]
    fn system_binds_survive_split_and_compose() {
        use crate::{profiles::split_bindings, SystemVerb};

        let mut b = InputBindings::default();
        b.bind_system(SystemVerb::Pause, BindSource::Midi { note: 37 });
        b.bind_system(SystemVerb::Restart, BindSource::Key(KeyCode::F9));
        let (keyboard, midi) = split_bindings(&b);

        let composed = compose_bindings(&keyboard, &midi);
        assert_eq!(
            composed.system_sources(SystemVerb::Pause),
            [BindSource::Midi { note: 37 }]
        );
        assert_eq!(
            composed.system_sources(SystemVerb::Restart),
            [BindSource::Key(KeyCode::F9)]
        );
        assert_eq!(composed.map, b.map, "lane map survives the round trip");
    }

    #[test]
    fn note_bound_to_a_lane_and_a_verb_resolves_to_the_lane_only() {
        use crate::SystemVerb;
        let mut b = InputBindings::default();
        // 38 is the Snare default: a hand-edited file binding it to Pause too.
        b.bind_system(SystemVerb::Pause, BindSource::Midi { note: 38 });
        let r = BindResolver::from_bindings(&b);
        assert_eq!(r.lane_for_note(38), Some(1), "the lane still judges");
        assert!(
            !r.system_for_note(38).any(|v| v == SystemVerb::Pause),
            "the colliding live-system source is skipped"
        );
    }

    #[test]
    fn free_note_resolves_to_the_verb_and_no_lane() {
        use crate::SystemVerb;
        let mut b = InputBindings::default();
        b.bind_system(SystemVerb::Pause, BindSource::Midi { note: 37 });
        let r = BindResolver::from_bindings(&b);
        assert_eq!(r.lane_for_note(37), None);
        assert_eq!(
            r.system_for_note(37).collect::<Vec<_>>(),
            vec![SystemVerb::Pause]
        );
    }

    #[test]
    fn free_key_resolves_to_the_verb_and_no_lane() {
        use crate::SystemVerb;
        let mut b = InputBindings::default();
        b.bind_system(SystemVerb::Restart, BindSource::Key(KeyCode::F9));
        let r = BindResolver::from_bindings(&b);
        assert_eq!(r.lane_for_key(KeyCode::F9), None);
        assert_eq!(
            r.system_for_key(KeyCode::F9).collect::<Vec<_>>(),
            vec![SystemVerb::Restart]
        );
    }

    #[test]
    fn key_bound_to_a_lane_and_a_verb_resolves_to_the_lane_only() {
        use crate::SystemVerb;
        let mut b = InputBindings::default();
        // KeyX is the HiHatClose default.
        b.bind_system(SystemVerb::Restart, BindSource::Key(KeyCode::KeyX));
        let r = BindResolver::from_bindings(&b);
        assert_eq!(r.lane_for_key(KeyCode::KeyX), Some(0));
        assert_eq!(r.system_for_key(KeyCode::KeyX).count(), 0);
    }

    #[test]
    fn from_profiles_builds_system_tables_and_skips_lane_collisions() {
        use crate::SystemVerb;
        let mut keyboard = KeyboardProfile::default();
        let mut midi = MidiProfile::default();
        keyboard.add_system_key(SystemVerb::Restart, KeyCode::F9);
        keyboard.add_system_key(SystemVerb::Pause, KeyCode::KeyX); // HH's key: refused
        midi.bind_system_note(SystemVerb::Pause, 37); // free zone note
        midi.bind_system_note(SystemVerb::Pause, 38); // Snare's note: refused
        let r = BindResolver::from_profiles(&keyboard, &midi);
        assert_eq!(
            r.system_for_note(37).collect::<Vec<_>>(),
            vec![SystemVerb::Pause]
        );
        assert!(
            !r.system_for_note(38).any(|v| v == SystemVerb::Pause),
            "lane wins the tie"
        );
        assert_eq!(r.lane_for_note(38), Some(1));
        assert!(
            !r.system_for_key(KeyCode::KeyX)
                .any(|v| v == SystemVerb::Pause),
            "lane wins"
        );
        assert_eq!(r.lane_for_key(KeyCode::KeyX), Some(0));
        assert_eq!(
            r.system_for_key(KeyCode::F9).collect::<Vec<_>>(),
            vec![SystemVerb::Restart]
        );
    }

    #[test]
    fn menu_verb_may_share_a_lane_source() {
        let b = InputBindings::default();
        let r = BindResolver::from_bindings(&b);
        // 38 = Snare default AND the default menu Back note.
        assert_eq!(r.lane_for_note(38), Some(1), "the lane still judges");
        assert!(
            r.system_for_note(38).any(|v| v == SystemVerb::Back),
            "menu verbs keep lane-shared sources"
        );
        // KeyX drives the HH lane; share NavigateUp onto it explicitly.
        let mut b = InputBindings::default();
        b.bind_system(SystemVerb::NavigateUp, BindSource::Key(KeyCode::KeyX));
        let r = BindResolver::from_bindings(&b);
        assert_eq!(r.lane_for_key(KeyCode::KeyX), Some(0));
        assert!(r
            .system_for_key(KeyCode::KeyX)
            .any(|v| v == SystemVerb::NavigateUp));
    }

    #[test]
    fn live_system_verb_still_loses_a_lane_tie() {
        let mut b = InputBindings::default();
        b.bind_system(SystemVerb::OpenSystemMenu, BindSource::Midi { note: 38 });
        let r = BindResolver::from_bindings(&b);
        assert!(
            !r.system_for_note(38)
                .any(|v| v == SystemVerb::OpenSystemMenu),
            "OpenSystemMenu must stay lane-exclusive"
        );
    }

    #[test]
    fn unbound_menu_verb_falls_back_to_builtin_keyboard_defaults() {
        // A migrated version-1 profile has no menu binds at all.
        let mut b = InputBindings::default();
        b.system.clear();
        let r = BindResolver::from_bindings(&b);
        assert!(r
            .system_for_key(KeyCode::ArrowUp)
            .any(|v| v == SystemVerb::NavigateUp));
        assert!(r
            .system_for_key(KeyCode::Enter)
            .any(|v| v == SystemVerb::Confirm));
        assert!(r
            .system_for_key(KeyCode::Escape)
            .any(|v| v == SystemVerb::Back));
        // Live-system verbs are never injected.
        assert_eq!(
            r.key_to_system
                .values()
                .flatten()
                .filter(|v| !v.allows_lane_sharing())
                .count(),
            0
        );
        // A custom bind suppresses the fallback for that verb.
        let mut b = InputBindings::default();
        b.system.clear();
        b.bind_system(SystemVerb::Confirm, BindSource::Key(KeyCode::Space)); // shares BD lane: fine
        let r = BindResolver::from_bindings(&b);
        assert!(!r
            .system_for_key(KeyCode::Enter)
            .any(|v| v == SystemVerb::Confirm));
        assert!(r
            .system_for_key(KeyCode::Space)
            .any(|v| v == SystemVerb::Confirm));
    }

    #[test]
    fn midi_only_menu_binding_keeps_keyboard_fallback() {
        let mut b = InputBindings::default();
        b.system
            .insert(SystemVerb::Confirm, vec![BindSource::Midi { note: 36 }]);

        let r = BindResolver::from_bindings(&b);
        assert_eq!(
            r.system_for_key(KeyCode::Enter).collect::<Vec<_>>(),
            vec![SystemVerb::Confirm]
        );
        assert_eq!(
            r.system_for_note(36).collect::<Vec<_>>(),
            vec![SystemVerb::Confirm]
        );
    }

    #[test]
    fn threshold_copied_from_bindings() {
        let mut b = InputBindings::default();
        b.midi.velocity_threshold = 30;
        let r = BindResolver::from_bindings(&b);
        assert_eq!(r.velocity_threshold, 30);
    }

    #[test]
    fn active_profiles_compose_keyboard_and_midi() {
        let keyboard = KeyboardProfile::default();
        let midi = MidiProfile {
            velocity_threshold: 25,
            ..Default::default()
        };
        let r = BindResolver::from_profiles(&keyboard, &midi);
        assert_eq!(r.lane_for_key(KeyCode::KeyX), Some(0)); // HH
        assert_eq!(r.lane_for_key(KeyCode::Space), Some(2)); // BD
        assert_eq!(r.lane_for_note(38), Some(1)); // SD
        assert_eq!(r.lane_for_note(36), Some(2)); // BD
        assert_eq!(r.velocity_threshold, 25);
    }

    #[test]
    fn shared_key_emits_all_fixed_logical_lanes() {
        let mut keyboard = KeyboardProfile::default();
        keyboard.add_key(EChannel::HiHatClose, KeyCode::KeyQ);
        keyboard.add_key(EChannel::Snare, KeyCode::KeyQ);
        let r = BindResolver::from_profiles(&keyboard, &MidiProfile::default());
        assert_eq!(
            r.lanes_for_key(KeyCode::KeyQ).collect::<Vec<_>>(),
            vec![0, 1]
        );
    }

    #[test]
    fn exclusive_note_emits_one_fixed_logical_lane() {
        let mut midi = MidiProfile::default();
        midi.bind_note(EChannel::Snare, 36); // steal BD's note
        let r = BindResolver::from_profiles(&KeyboardProfile::default(), &midi);
        assert_eq!(r.lane_for_note(36), Some(1)); // now SD, exactly one lane
        assert_eq!(midi.note_owner(36), Some(EChannel::Snare));
    }

    #[test]
    fn changing_lane_arrangement_does_not_change_resolver_lane_id() {
        // The resolver only consults the fixed logical order (lane_of); the
        // display arrangement is not an input, so ids match lane_of exactly.
        let r = BindResolver::from_profiles(&KeyboardProfile::default(), &MidiProfile::default());
        assert_eq!(r.lane_for_note(38), lane_of(EChannel::Snare));
        assert_eq!(r.lane_for_note(36), lane_of(EChannel::BassDrum));
        assert_eq!(r.lane_for_key(KeyCode::KeyX), lane_of(EChannel::HiHatClose));
    }

    #[test]
    fn note_shared_by_two_channels_resolves_both_lanes() {
        let mut b = InputBindings::default();
        b.bind_shared(EChannel::LeftBassDrum, BindSource::Midi { note: 36 });
        let r = BindResolver::from_bindings(&b);
        let lanes: Vec<_> = r.lanes_for_note(36).collect();
        assert_eq!(lanes.len(), 2, "36 owned by BD and LBD: {lanes:?}");
        assert_eq!(r.lanes_for_note(42).count(), 1);
        assert_eq!(r.lanes_for_note(99).count(), 0);
    }

    #[test]
    fn note_shared_by_three_channels_resolves_three_lanes() {
        let mut midi = MidiProfile::default();
        midi.bind_note_shared(EChannel::LeftBassDrum, 36); // 36 already on BD
        midi.bind_note_shared(EChannel::Snare, 36);
        let r = BindResolver::from_profiles(&KeyboardProfile::default(), &midi);
        assert_eq!(r.lanes_for_note(36).count(), 3);
    }

    #[test]
    fn note_repeated_within_channel_resolves_one_lane() {
        // Within-channel duplicates are deduped when the profile deserializes,
        // so a saved [38, 38] fires the lane once (no double scoring).
        let midi: MidiProfile =
            toml::from_str("velocity_threshold = 0\n[map]\nSD = [38, 38]").expect("profile parses");
        let r = BindResolver::from_profiles(&KeyboardProfile::default(), &midi);
        assert_eq!(r.lanes_for_note(38).count(), 1);
    }

    #[test]
    fn failed_registry_selection_keeps_active_resolver() {
        use crate::profiles::{reduce_registry, RegistryAction};
        let registry = crate::profiles::keyboard_registry();
        let before = ActiveInputProfiles::default();
        let resolver = BindResolver::from_profiles(&before.keyboard, &before.midi);
        let result = reduce_registry(
            &registry,
            &keyboard_builtins(),
            RegistryAction::Select("no such profile".to_owned()),
        );
        assert!(result.is_err());
        let after = BindResolver::from_profiles(&before.keyboard, &before.midi);
        assert_eq!(
            resolver.lane_for_key(KeyCode::KeyX),
            after.lane_for_key(KeyCode::KeyX)
        );
        assert_eq!(resolver.lane_for_note(38), after.lane_for_note(38));
    }
}
