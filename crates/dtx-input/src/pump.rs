//! MIDI device pump: connection, drain, velocity filter, and resolution into
//! device-level messages (`ResolvedInputHit`, `SystemVerbHit`).
//!
//! Moved from gameplay-drums `midi_consumer` (menu-nav extraction,
//! 2026-07-15 spec). The consuming game crate adds [`plugin`] and orders
//! [`InputPumpSet`] against its own input sets; gameplay readiness gating is
//! the consumer's job, not the pump's.

use std::time::Instant;

use bevy::prelude::*;
#[cfg(feature = "midi")]
use bevy::time::common_conditions::on_real_timer;

use crate::events::LaneId;
use crate::midi::{MidiSource, VirtualSource};
#[cfg(any(feature = "midi", test))]
use crate::resolver::ActiveInputProfiles;
#[cfg(feature = "midi")]
use crate::resolver::ProfileReloadSet;
use crate::resolver::{ActiveInputIdentity, BindResolver};
use crate::SystemVerb;

/// A velocity-accepted MIDI hit resolved to lanes, before any gameplay gating.
///
/// The gameplay crate decides whether gameplay is ready and converts this to
/// its own judged input event with a clock restamp. Menus never read this —
/// they consume router-delivered `NavAction`s built from [`SystemVerbHit`].
#[derive(Debug, Clone, PartialEq, Eq, Message)]
pub struct ResolvedInputHit {
    /// Primary lane followed by accepted alternates (atomic multi-target hit).
    pub lanes: Vec<LaneId>,
    /// The event's own stamp; 0 for real-device events (consumer restamps).
    pub audio_ms: i64,
    /// Monotonic wall-clock timestamp captured at the physical input.
    pub captured_at: Instant,
}

/// A bound system verb fired by a key or a pad. Emitted before any
/// gameplay-ready gate so it works during live play; consumers gate
/// themselves.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SystemVerbHit {
    /// The verb that fired.
    pub verb: SystemVerb,
    /// The device that fired it.
    pub source: VerbSource,
}

/// Which device fired a bound system verb.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerbSource {
    /// Physical keyboard key.
    Keyboard,
    /// MIDI note (pad/zone).
    Midi,
}

/// Last MIDI NoteOn observed by the pump, written before the threshold gate.
/// Drives the bindings-tab velocity meter and MIDI note capture, avoiding a
/// second drain that would race the pump.
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct LastMidiHit {
    /// Raw MIDI note number.
    pub note: u8,
    /// Raw NoteOn velocity.
    pub velocity: u8,
    /// True when the hit was at or below the profile's velocity threshold.
    pub below_threshold: bool,
    /// When the hit was observed; `None` until the first hit.
    pub at: Option<Instant>,
}

/// True while a real MIDI device is connected. Written by the pump's connect
/// system; read by legend bars (hidden when false).
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct MidiConnected(pub bool);

/// True while a binding-capture surface owns raw input exclusively.
/// Written by the surface that owns it (the gameplay-drums editor); read by
/// the keyboard system-verb translator, which emits nothing while set. The
/// MIDI pump deliberately does NOT check this: `LastMidiHit` must keep
/// updating during capture (note capture reads it), and pad-nav/calibration
/// suppression happens at the context level instead.
#[derive(Resource, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RawInputOwned(pub bool);

/// FixedUpdate set the pump systems run in. Consumers order their input sets
/// after this (`configure_sets(FixedUpdate, InputPumpSet.before(MyInputSet))`).
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InputPumpSet;

/// Holds the live real-MIDI connection. Stored as a **non-send** resource
/// because `midir` connections are not `Sync`; systems touching it run on
/// the main thread only.
#[cfg(feature = "midi")]
#[derive(Default)]
struct MidiConnection {
    source: Option<crate::midi::RealMidiSource>,
    port_filter: Option<String>,
}

/// Registers the pump. Deliberately a bare `fn` plugin: the consuming game
/// crate adds it and orders [`InputPumpSet`] against its own input sets.
/// The caller must also provide the [`BindResolver`],
/// [`crate::resolver::ActiveInputProfiles`], and [`crate::resolver::ActiveInputIdentity`]
/// resources (gameplay-drums registers them via its `bindings` plugin) — the
/// pump reads them but does not own their lifecycle. The caller's Startup
/// profile reload must run in [`crate::resolver::ProfileReloadSet`], which this
/// plugin orders the first real-MIDI connection after. [`MidiConnected`] is
/// initialized here and updated atomically with the identity.
pub fn plugin(app: &mut App) {
    app.init_resource::<LastMidiHit>()
        .init_resource::<MidiConnected>()
        .init_resource::<RawInputOwned>()
        .init_resource::<VirtualSource>()
        .add_message::<ResolvedInputHit>()
        .add_message::<SystemVerbHit>()
        .add_systems(FixedUpdate, poll_midi.in_set(InputPumpSet));

    #[cfg(feature = "midi")]
    {
        app.insert_non_send(MidiConnection::default())
            .add_systems(Startup, connect_midi.after(ProfileReloadSet))
            .add_systems(
                Update,
                connect_midi.after(ProfileReloadSet).run_if(
                    resource_changed::<ActiveInputProfiles>
                        .or_else(on_real_timer(std::time::Duration::from_secs(1))),
                ),
            )
            .add_systems(
                FixedUpdate,
                drain_real_midi.in_set(InputPumpSet).before(poll_midi),
            );
    }
}

/// Connect (or reconnect) the real MIDI source using the port filter from
/// the committed [`ActiveInputProfiles`]. Runs at startup, whenever the
/// committed selected port changes,
/// and once per second so devices plugged in after boot are discovered.
/// Reconnect overwrites, dropping the old
/// connection. Non-send: runs on the main thread only.
#[cfg(feature = "midi")]
fn connect_midi(
    mut conn: NonSendMut<MidiConnection>,
    profiles: Res<ActiveInputProfiles>,
    mut connected: ResMut<MidiConnected>,
    mut identity: ResMut<ActiveInputIdentity>,
) {
    let Some(filter) = committed_port_filter(&profiles).map(str::to_owned) else {
        conn.source = None;
        conn.port_filter = None;
        update_connection_state(&mut identity, &mut connected, None);
        return;
    };
    let connected_name = identity.connected_midi_port.clone();
    let available_ports = crate::midi::available_ports();
    if connection_is_live(
        conn.source.is_some(),
        conn.port_filter.as_deref(),
        Some(&filter),
        connected_name.as_deref(),
        &available_ports,
    ) {
        update_connection_state(&mut identity, &mut connected, connected_name);
        return;
    }

    conn.source = None;
    conn.port_filter = Some(filter.clone());
    update_connection_state(&mut identity, &mut connected, None);
    match crate::midi::RealMidiSource::connect(Some(&filter)) {
        Ok((src, name)) => {
            info!("MIDI connected: {name}");
            conn.source = Some(src);
            update_connection_state(&mut identity, &mut connected, Some(name));
        }
        Err(e) => {
            warn!("MIDI connect failed: {e}");
            conn.source = None;
            update_connection_state(&mut identity, &mut connected, None);
        }
    }
}

#[cfg(any(feature = "midi", test))]
fn committed_port_filter(profiles: &ActiveInputProfiles) -> Option<&str> {
    profiles
        .midi
        .port
        .as_deref()
        .filter(|port| !port.is_empty())
}

pub(crate) fn update_connection_state(
    identity: &mut ActiveInputIdentity,
    connected: &mut MidiConnected,
    port: Option<String>,
) {
    identity.connected_midi_port = port;
    connected.0 = identity.connected_midi_port.is_some();
}

#[cfg(any(feature = "midi", test))]
fn connection_is_live(
    source_present: bool,
    previous_filter: Option<&str>,
    configured_filter: Option<&str>,
    connected_name: Option<&str>,
    available_ports: &[String],
) -> bool {
    source_present
        && previous_filter == configured_filter
        && connected_name.is_some_and(|name| available_ports.iter().any(|port| port == name))
}

/// Drain the real MIDI source into `VirtualSource` so real events are
/// indistinguishable from virtual ones downstream. Real events carry
/// `audio_ms == 0`; the consumer restamps them with its own clock.
/// Non-send: runs on the main thread only.
#[cfg(feature = "midi")]
fn drain_real_midi(mut conn: NonSendMut<MidiConnection>, mut virt: ResMut<VirtualSource>) {
    let Some(src) = conn.source.as_mut() else {
        return;
    };
    let mut buf: Vec<crate::midi::MidiEvent> = Vec::new();
    src.poll(&mut buf);
    for ev in buf {
        virt.push(ev);
    }
}

fn poll_midi(
    mut source: ResMut<VirtualSource>,
    resolver: Res<BindResolver>,
    mut hits: MessageWriter<ResolvedInputHit>,
    mut verb_hits: MessageWriter<SystemVerbHit>,
    mut last: ResMut<LastMidiHit>,
) {
    if source.is_empty() {
        return;
    }
    let mut buf: Vec<crate::midi::MidiEvent> = Vec::new();
    (*source).poll(&mut buf);
    let consumed = consume_midi_events(buf, &resolver, &mut last);
    for hit in consumed.hits {
        hits.write(hit);
    }
    for (verb, source) in consumed.verbs {
        verb_hits.write(SystemVerbHit { verb, source });
    }
}

struct ConsumedMidi {
    hits: Vec<ResolvedInputHit>,
    /// System verbs fired by this batch. Emitted before any gameplay-ready
    /// gate — the verb must work mid-song, and menus ride these outside a run.
    verbs: Vec<(SystemVerb, VerbSource)>,
}

fn consume_midi_events(
    events: impl IntoIterator<Item = crate::midi::MidiEvent>,
    resolver: &BindResolver,
    last: &mut LastMidiHit,
) -> ConsumedMidi {
    let mut hits = Vec::new();
    let mut verbs = Vec::new();
    for ev in events {
        let crate::midi::MidiEvent::NoteOn {
            note,
            velocity,
            audio_ms,
            captured_at,
        } = ev
        else {
            continue;
        };
        *last = LastMidiHit {
            note,
            velocity,
            below_threshold: velocity <= resolver.velocity_threshold,
            at: Some(Instant::now()),
        };
        if velocity == 0 || velocity <= resolver.velocity_threshold {
            continue;
        }
        // Verbs fire before any gameplay gate: they must work mid-song, and a
        // system note was never gameplay input.
        verbs.extend(
            resolver
                .system_for_note(note)
                .map(|v| (v, VerbSource::Midi)),
        );
        let lanes: Vec<_> = resolver.lanes_for_note(note).collect();
        if !lanes.is_empty() {
            hits.push(ResolvedInputHit {
                lanes,
                audio_ms,
                captured_at,
            });
        }
    }
    ConsumedMidi { hits, verbs }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_state_some_sets_identity_and_marker_together() {
        let mut identity = crate::resolver::ActiveInputIdentity {
            ..Default::default()
        };
        let mut connected = MidiConnected(false);

        update_connection_state(&mut identity, &mut connected, Some("TD-17".into()));

        assert_eq!(identity.connected_midi_port.as_deref(), Some("TD-17"));
        assert!(connected.0);
    }

    #[test]
    fn connection_state_none_clears_identity_and_marker_together() {
        let mut identity = crate::resolver::ActiveInputIdentity {
            connected_midi_port: Some("old".into()),
            ..Default::default()
        };
        let mut connected = MidiConnected(true);

        update_connection_state(&mut identity, &mut connected, None);

        assert_eq!(identity.connected_midi_port, None);
        assert!(!connected.0);
    }

    #[test]
    fn committed_none_or_empty_port_never_requests_a_connection() {
        let none = crate::resolver::ActiveInputProfiles::default();
        let empty = crate::resolver::ActiveInputProfiles {
            midi: crate::profiles::MidiProfile {
                port: Some(String::new()),
                ..Default::default()
            },
            ..Default::default()
        };

        assert_eq!(committed_port_filter(&none), None);
        assert_eq!(committed_port_filter(&empty), None);
    }

    #[test]
    fn committed_port_filter_does_not_read_live_binding_drafts() {
        let profiles = crate::resolver::ActiveInputProfiles {
            midi: crate::profiles::MidiProfile {
                port: Some("Committed Kit".to_owned()),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut draft = crate::resolver::LiveBindings::default();
        draft.0.midi.port = Some("Draft Kit".to_owned());

        assert_eq!(committed_port_filter(&profiles), Some("Committed Kit"));
    }

    #[test]
    fn live_connection_is_kept_only_for_same_filter_and_available_actual_name() {
        let ports = vec!["TD-17 MIDI".to_owned(), "USB Keyboard".to_owned()];

        assert!(connection_is_live(
            true,
            Some("TD-17"),
            Some("TD-17"),
            Some("TD-17 MIDI"),
            &ports,
        ));
    }

    #[test]
    fn unplugged_actual_port_requires_reconnect() {
        assert!(!connection_is_live(
            true,
            Some("TD-17"),
            Some("TD-17"),
            Some("TD-17 MIDI"),
            &["USB Keyboard".to_owned()],
        ));
    }

    #[test]
    fn source_with_missing_identity_requires_reconnect() {
        assert!(!connection_is_live(
            true,
            Some("TD-17"),
            Some("TD-17"),
            None,
            &["TD-17 MIDI".to_owned()],
        ));
    }

    #[test]
    fn filter_change_requires_reconnect() {
        assert!(!connection_is_live(
            true,
            Some("TD-17"),
            Some("TD-27"),
            Some("TD-17 MIDI"),
            &["TD-17 MIDI".to_owned()],
        ));
    }

    #[test]
    fn midi_updates_last_hit_and_always_resolves() {
        let resolver = BindResolver::default();
        let mut last = LastMidiHit::default();

        let hits = consume_midi_events(
            [crate::midi::MidiEvent::NoteOn {
                note: 38,
                velocity: 90,
                audio_ms: 0,
                captured_at: Instant::now(),
            }],
            &resolver,
            &mut last,
        );

        assert_eq!((last.note, last.velocity), (38, 90));
        assert!(last.at.is_some());
        assert_eq!(hits.hits.len(), 1);
    }

    #[test]
    fn shared_note_emits_one_atomic_hit() {
        use crate::{BindSource, InputBindings};
        let mut b = InputBindings::default();
        b.bind_shared(
            dtx_core::EChannel::LeftBassDrum,
            BindSource::Midi { note: 36 },
        );
        let resolver = BindResolver::from_bindings(&b);
        let mut last = LastMidiHit::default();
        let captured_at = Instant::now();
        let out = consume_midi_events(
            [crate::midi::MidiEvent::NoteOn {
                note: 36,
                velocity: 100,
                audio_ms: 10,
                captured_at,
            }],
            &resolver,
            &mut last,
        );
        assert_eq!(out.hits.len(), 1, "one physical MIDI note is atomic");
        assert_eq!(out.hits[0].lanes, vec![2, 11]);
        assert_eq!(out.hits[0].captured_at, captured_at);
        assert_eq!(out.hits[0].audio_ms, 10);
    }

    #[test]
    fn system_verb_fires_and_never_resolves_a_lane() {
        use crate::{BindSource, InputBindings, SystemVerb};
        let mut b = InputBindings::default();
        b.bind_system(SystemVerb::Pause, BindSource::Midi { note: 37 });
        let resolver = BindResolver::from_bindings(&b);
        let mut last = LastMidiHit::default();

        let out = consume_midi_events(
            [crate::midi::MidiEvent::NoteOn {
                note: 37,
                velocity: 90,
                audio_ms: 0,
                captured_at: Instant::now(),
            }],
            &resolver,
            &mut last,
        );

        assert_eq!(out.verbs, vec![(SystemVerb::Pause, VerbSource::Midi)]);
        assert!(out.hits.is_empty(), "a system note is not a lane");
    }

    #[test]
    fn verb_hits_carry_their_device_source() {
        use crate::{BindSource, InputBindings, SystemVerb};
        let mut b = InputBindings::default();
        b.bind_system(SystemVerb::Pause, BindSource::Midi { note: 37 });
        let resolver = BindResolver::from_bindings(&b);
        let mut last = LastMidiHit::default();

        let out = consume_midi_events(
            [crate::midi::MidiEvent::NoteOn {
                note: 37,
                velocity: 90,
                audio_ms: 0,
                captured_at: Instant::now(),
            }],
            &resolver,
            &mut last,
        );

        assert_eq!(out.verbs, vec![(SystemVerb::Pause, VerbSource::Midi)]);
    }

    #[test]
    fn sub_threshold_system_note_emits_nothing() {
        use crate::{BindSource, InputBindings, SystemVerb};
        let mut b = InputBindings::default();
        b.midi.velocity_threshold = 20;
        b.bind_system(SystemVerb::Pause, BindSource::Midi { note: 37 });
        let resolver = BindResolver::from_bindings(&b);
        let mut last = LastMidiHit::default();

        let out = consume_midi_events(
            [crate::midi::MidiEvent::NoteOn {
                note: 37,
                velocity: 15,
                audio_ms: 0,
                captured_at: Instant::now(),
            }],
            &resolver,
            &mut last,
        );

        assert!(out.verbs.is_empty(), "noise must not pause the song");
    }

    #[test]
    fn a_lane_note_never_emits_a_system_verb() {
        use crate::{BindSource, InputBindings, SystemVerb};
        let mut b = InputBindings::default();
        // The footgun: 38 is the Snare's note, also hand-bound to Pause.
        b.bind_system(SystemVerb::Pause, BindSource::Midi { note: 38 });
        let resolver = BindResolver::from_bindings(&b);
        let mut last = LastMidiHit::default();

        let out = consume_midi_events(
            [crate::midi::MidiEvent::NoteOn {
                note: 38,
                velocity: 90,
                audio_ms: 0,
                captured_at: Instant::now(),
            }],
            &resolver,
            &mut last,
        );

        let verbs: Vec<SystemVerb> = out.verbs.iter().map(|(v, _)| *v).collect();
        assert!(
            !verbs.contains(&SystemVerb::Pause),
            "a lane hit must never pause: {:?}",
            out.verbs
        );
        assert!(
            verbs.contains(&SystemVerb::Back),
            "the default menu convention (SD = Back) is lane-shared on purpose"
        );
        assert_eq!(out.hits.len(), 1, "it still judges");
    }

    #[test]
    fn last_midi_hit_updates_regardless_of_raw_input_owned() {
        // RawInputOwned gates the keyboard verb translator only. The pump has no
        // such parameter at all — this test documents that on purpose: note
        // capture reads LastMidiHit, so the pump must never go quiet during
        // capture. consume_midi_events' signature is the proof.
        let resolver = crate::resolver::BindResolver::default();
        let mut last = LastMidiHit::default();
        consume_midi_events(
            [crate::midi::MidiEvent::NoteOn {
                note: 38,
                velocity: 90,
                audio_ms: 0,
                captured_at: Instant::now(),
            }],
            &resolver,
            &mut last,
        );
        assert_eq!((last.note, last.velocity), (38, 90));
    }
}
