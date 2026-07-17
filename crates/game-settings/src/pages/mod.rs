//! Pure row construction for each Settings category.

pub mod accessibility;
pub mod audio;
pub mod controls;
pub mod gameplay;
pub mod kit;
pub mod library;
pub mod library_import;
pub mod setup;
pub mod visuals;

use bevy::{ecs::system::SystemParam, prelude::*};
use dtx_config::settings::SettingId;
use dtx_input::{ActiveInputIdentity, InputReadiness, LastMidiHit};

use crate::{
    draft::SettingsDraft,
    model::{PreviewEffect, SettingsPage, SettingsRow},
    session::SettingsAccess,
};

pub use accessibility::ACCESSIBILITY_SETTINGS;
pub use audio::AUDIO_SETTINGS;
pub use gameplay::GAMEPLAY_SETTINGS;
pub use visuals::VISUAL_SETTINGS;

/// Classify the reversible live-preview domain owned by a persisted setting.
pub const fn preview_effect(id: SettingId) -> PreviewEffect {
    match id {
        SettingId::MasterVolume | SettingId::BgmVolume | SettingId::DrumVolume => {
            PreviewEffect::Volume
        }
        SettingId::BgaOpacity | SettingId::MovieOpacity => PreviewEffect::VisualOpacity,
        SettingId::Vsync => PreviewEffect::Presentation,
        SettingId::TextScale
        | SettingId::ReduceMotion
        | SettingId::ReduceFlashes
        | SettingId::BackgroundMotion => PreviewEffect::Accessibility,
        SettingId::PromptSource => PreviewEffect::PromptSource,
        _ => PreviewEffect::None,
    }
}

fn config_rows(ids: &[SettingId], config: &dtx_config::Config) -> Vec<SettingsRow> {
    ids.iter()
        .copied()
        .map(|id| {
            let mut row = crate::rows::config_row(id, preview_effect(id));
            row.value = (dtx_config::settings::descriptor(id).value)(config);
            row
        })
        .collect()
}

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
    pub library_state: Option<&'a library::LibraryPageState>,
    pub ports: Option<&'a crate::model::AvailableMidiPorts>,
    pub guided: Option<&'a crate::kit::GuidedThroneState>,
}

#[derive(SystemParam)]
pub struct PageRuntimeSignals<'w> {
    identity: Option<Res<'w, ActiveInputIdentity>>,
    midi_connected: Option<Res<'w, dtx_input::MidiConnected>>,
    last_midi_hit: Option<Res<'w, LastMidiHit>>,
    song_db: Option<Res<'w, dtx_library::SongDb>>,
    library_state: Option<Res<'w, library::LibraryPageState>>,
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
            library_state: self.library_state.as_deref(),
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
            || self
                .library_state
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
        SettingsPage::Audio => audio::rows(context),
        SettingsPage::Gameplay => gameplay::rows(context),
        SettingsPage::Visuals => visuals::rows(context),
        SettingsPage::Library => {
            library::rows(context.song_db, &library::LibraryPageState::default())
        }
        SettingsPage::Accessibility => accessibility::rows(context),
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
    if page == SettingsPage::Library {
        let fallback = library::LibraryPageState::default();
        return library::rows(runtime.song_db, runtime.library_state.unwrap_or(&fallback));
    }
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
    use std::collections::BTreeSet;

    use dtx_config::settings::{SettingId, SETTING_DESCRIPTORS};

    use super::*;

    #[test]
    fn application_pages_cover_every_descriptor_once() {
        let ids = AUDIO_SETTINGS
            .iter()
            .chain(GAMEPLAY_SETTINGS)
            .chain(VISUAL_SETTINGS)
            .chain(ACCESSIBILITY_SETTINGS)
            .copied()
            .collect::<Vec<_>>();
        let unique = ids.iter().copied().collect::<BTreeSet<_>>();
        let described = SETTING_DESCRIPTORS
            .iter()
            .map(|descriptor| descriptor.id)
            .collect::<BTreeSet<_>>();

        assert_eq!(ids.len(), unique.len());
        assert_eq!(unique, described);
    }

    #[test]
    fn preview_classification_is_closed_and_safe() {
        assert_eq!(
            preview_effect(SettingId::MasterVolume),
            crate::model::PreviewEffect::Volume
        );
        assert_eq!(
            preview_effect(SettingId::BgaOpacity),
            crate::model::PreviewEffect::VisualOpacity
        );
        assert_eq!(
            preview_effect(SettingId::Vsync),
            crate::model::PreviewEffect::Presentation
        );
        assert_eq!(
            preview_effect(SettingId::ReduceMotion),
            crate::model::PreviewEffect::Accessibility
        );
        assert_eq!(
            preview_effect(SettingId::PromptSource),
            crate::model::PreviewEffect::PromptSource
        );
        assert_eq!(
            preview_effect(SettingId::ScrollSpeed),
            crate::model::PreviewEffect::None
        );
    }

    #[test]
    fn library_page_is_available_without_runtime_resources() {
        let rows = rows(SettingsPage::Library, &InputReadiness::default());

        assert_eq!(
            rows.iter().map(|row| row.id.0).collect::<Vec<_>>(),
            [
                "library.directory",
                "library.status",
                "library.rescan",
                "library.import",
            ]
        );
    }
}
