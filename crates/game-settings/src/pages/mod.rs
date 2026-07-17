//! Pure row construction for each Settings category.

pub mod controls;
pub mod kit;
pub mod setup;

use bevy::{ecs::system::SystemParam, prelude::*};
use dtx_input::{ActiveInputIdentity, InputReadiness, LastMidiHit};

use crate::{
    draft::SettingsDraft,
    model::{SettingsPage, SettingsRow},
    session::SettingsAccess,
};

/// Complete chart-independent data exposed to page row builders.
pub struct PageContext<'a> {
    pub draft: &'a SettingsDraft,
    pub access: &'a SettingsAccess,
    pub readiness: &'a InputReadiness,
    pub identity: &'a ActiveInputIdentity,
    pub midi_connected: bool,
    pub last_midi_hit: &'a LastMidiHit,
    pub song_db: Option<&'a dtx_library::SongDb>,
    pub ports: &'a [String],
    pub guided: Option<&'a crate::kit::GuidedThroneState>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PageRuntime<'a> {
    pub identity: Option<&'a ActiveInputIdentity>,
    pub midi_connected: Option<&'a dtx_input::MidiConnected>,
    pub last_midi_hit: Option<&'a LastMidiHit>,
    pub song_db: Option<&'a dtx_library::SongDb>,
    pub ports: Option<&'a crate::model::AvailableMidiPorts>,
    pub guided: Option<&'a crate::kit::GuidedThroneState>,
}

#[derive(SystemParam)]
pub struct PageRuntimeSignals<'w> {
    identity: Option<Res<'w, ActiveInputIdentity>>,
    midi_connected: Option<Res<'w, dtx_input::MidiConnected>>,
    last_midi_hit: Option<Res<'w, LastMidiHit>>,
    song_db: Option<Res<'w, dtx_library::SongDb>>,
    ports: Option<Res<'w, crate::model::AvailableMidiPorts>>,
    guided: Option<Res<'w, crate::kit::GuidedThroneState>>,
}

impl PageRuntimeSignals<'_> {
    pub fn view(&self) -> PageRuntime<'_> {
        PageRuntime {
            identity: self.identity.as_deref(),
            midi_connected: self.midi_connected.as_deref(),
            last_midi_hit: self.last_midi_hit.as_deref(),
            song_db: self.song_db.as_deref(),
            ports: self.ports.as_deref(),
            guided: self.guided.as_deref(),
        }
    }

    pub fn is_changed(&self) -> bool {
        self.identity
            .as_ref()
            .is_some_and(|value| value.is_changed())
            || self
                .midi_connected
                .as_ref()
                .is_some_and(|value| value.is_changed())
            || self
                .song_db
                .as_ref()
                .is_some_and(|value| value.is_changed())
            || self.ports.as_ref().is_some_and(|value| value.is_changed())
            || self.guided.as_ref().is_some_and(|value| value.is_changed())
            || self
                .last_midi_hit
                .as_ref()
                .is_some_and(|value| value.is_changed())
    }
}

impl<'a> PageContext<'a> {
    pub fn without_library(
        draft: &'a SettingsDraft,
        access: &'a SettingsAccess,
        readiness: &'a InputReadiness,
        identity: &'a ActiveInputIdentity,
        midi_connected: bool,
        last_midi_hit: &'a LastMidiHit,
    ) -> Self {
        Self {
            draft,
            access,
            readiness,
            identity,
            midi_connected,
            last_midi_hit,
            song_db: None,
            ports: &[],
            guided: None,
        }
    }
}

/// Build rows from the live Settings draft and runtime context.
pub fn rows_with_context(page: SettingsPage, context: &PageContext<'_>) -> Vec<SettingsRow> {
    match page {
        SettingsPage::Setup => setup::rows(context),
        SettingsPage::Controls => controls::rows(context),
        SettingsPage::Kit => kit::rows(context),
        _ => Vec::new(),
    }
}

/// Build rows from optional live Settings resources, with truthful startup
/// fallbacks for isolated plugin tests.
pub fn runtime_rows(
    page: SettingsPage,
    readiness: &InputReadiness,
    draft: Option<&SettingsDraft>,
    access: Option<&SettingsAccess>,
    runtime: PageRuntime<'_>,
) -> Vec<SettingsRow> {
    let fallback_draft;
    let draft = if let Some(draft) = draft {
        draft
    } else {
        fallback_draft = SettingsDraft::from_entries(
            dtx_config::Config::default(),
            dtx_input::profiles::keyboard_registry(),
            dtx_input::profiles::midi_registry(),
        );
        &fallback_draft
    };
    let fallback_access;
    let access = if let Some(access) = access {
        access
    } else {
        fallback_access = SettingsAccess {
            keyboard: crate::session::RegistryAccess::Writable,
            midi: crate::session::RegistryAccess::Writable,
        };
        &fallback_access
    };
    let fallback_identity = ActiveInputIdentity::default();
    let identity = runtime.identity.unwrap_or(&fallback_identity);
    let fallback_last = LastMidiHit::default();
    let last = runtime.last_midi_hit.unwrap_or(&fallback_last);
    rows_with_context(
        page,
        &PageContext {
            draft,
            access,
            readiness,
            identity,
            midi_connected: runtime.midi_connected.is_some_and(|connected| connected.0),
            last_midi_hit: last,
            song_db: runtime.song_db,
            ports: runtime.ports.map_or(&[], |ports| ports.0.as_slice()),
            guided: runtime.guided,
        },
    )
}

/// Build the rows currently backed by real application data.
pub fn rows(page: SettingsPage, readiness: &InputReadiness) -> Vec<SettingsRow> {
    runtime_rows(page, readiness, None, None, PageRuntime::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn later_pages_remain_truthfully_empty() {
        let readiness = InputReadiness::default();

        for page in SettingsPage::ALL.into_iter().filter(|page| {
            !matches!(
                page,
                SettingsPage::Setup | SettingsPage::Controls | SettingsPage::Kit
            )
        }) {
            assert!(
                rows(page, &readiness).is_empty(),
                "{} must be empty",
                page.key()
            );
            assert!(!page.empty_message().is_empty());
        }
    }
}
