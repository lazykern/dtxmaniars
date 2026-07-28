//! Stable semantic vocabulary for Settings pages and rows.

use bevy::prelude::Resource;
use dtx_config::settings::SettingId;
use dtx_core::EChannel;
use dtx_input::profiles::{KeyboardProfile, MidiProfile};
use dtx_input::SystemVerb;

/// Settings-local active draft profiles used only for rendering and prompts.
/// Committed runtime profiles remain untouched until Apply succeeds.
#[derive(Resource, Debug, Clone, Default, PartialEq)]
pub struct SettingsDraftProfiles {
    pub keyboard: KeyboardProfile,
    pub midi: MidiProfile,
}

/// Last enumerated MIDI input ports supplied to Settings page builders.
#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub struct AvailableMidiPorts(pub Vec<String>);

/// Fixed top-level Settings categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsPage {
    Setup,
    Controls,
    Kit,
    Audio,
    Gameplay,
    Visuals,
    Library,
    Accessibility,
}

impl SettingsPage {
    /// Categories in their stable presentation order.
    pub const ALL: [Self; 8] = [
        Self::Setup,
        Self::Controls,
        Self::Kit,
        Self::Audio,
        Self::Gameplay,
        Self::Visuals,
        Self::Library,
        Self::Accessibility,
    ];

    /// Stable category identity for persistence and deep links.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Setup => "setup",
            Self::Controls => "controls",
            Self::Kit => "kit",
            Self::Audio => "audio",
            Self::Gameplay => "gameplay",
            Self::Visuals => "visuals",
            Self::Library => "library",
            Self::Accessibility => "accessibility",
        }
    }

    /// Human-readable category label. Never use this as identity.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Setup => "Setup",
            Self::Controls => "Controls",
            Self::Kit => "Kit",
            Self::Audio => "Audio",
            Self::Gameplay => "Gameplay",
            Self::Visuals => "Visuals",
            Self::Library => "Library",
            Self::Accessibility => "Accessibility",
        }
    }

    /// Present-tense copy for a category with no rows; each names a next step.
    pub const fn empty_message(self) -> &'static str {
        match self {
            Self::Setup => "No setup status available — connect a keyboard or MIDI device to begin.",
            Self::Controls => {
                "No controls available — connect a keyboard or select a keyboard profile."
            }
            Self::Kit => "No kit settings available — connect a MIDI device or select a MIDI profile.",
            Self::Audio => "No audio settings available — restore the default configuration.",
            Self::Gameplay => "No gameplay settings available — restore the default configuration.",
            Self::Visuals => "No visual settings available — restore the default configuration.",
            Self::Library => "No library settings available — add a songs folder and rescan.",
            Self::Accessibility => {
                "No accessibility settings available — restore the default configuration."
            }
        }
    }
}

/// Stable row identity. Display labels may change independently.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RowId(pub &'static str);

/// Semantic presentation/control kind for a Settings row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsRowKind {
    Toggle,
    Choice,
    Stepper,
    Slider,
    Action,
    Link,
    BindingCapture,
    ReadOnlyStatus,
}

/// Whether a row may receive focus and commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowAvailability {
    Enabled,
    Disabled { reason: String },
}

/// Domain owner of a row's value or command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsRowSource {
    Config(SettingId),
    KeyboardBinding {
        lane: Option<EChannel>,
        verb: Option<SystemVerb>,
    },
    MidiBinding {
        lane: Option<EChannel>,
        verb: Option<SystemVerb>,
    },
    RuntimeStatus(&'static str),
    Action(&'static str),
    Navigation(SettingsTarget),
}

/// Reversible live-preview domain associated with a row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PreviewEffect {
    #[default]
    None,
    Accessibility,
    PromptSource,
    Volume,
    VisualOpacity,
    Presentation,
}

/// One semantic row independent of its Bevy entity and visual label.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingsRow {
    pub id: RowId,
    pub label: String,
    /// Current draft value rendered independently from the stable label.
    pub value: String,
    pub description: String,
    pub keywords: Vec<&'static str>,
    pub kind: SettingsRowKind,
    pub availability: RowAvailability,
    pub source: SettingsRowSource,
    pub preview_effect: PreviewEffect,
}

impl SettingsRow {
    pub fn status(id: RowId, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            value: String::new(),
            description: String::new(),
            keywords: Vec::new(),
            kind: SettingsRowKind::ReadOnlyStatus,
            availability: RowAvailability::Disabled {
                reason: "Status only".into(),
            },
            source: SettingsRowSource::RuntimeStatus(id.0),
            preview_effect: PreviewEffect::None,
        }
    }

    pub fn action(id: RowId, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            value: String::new(),
            description: String::new(),
            keywords: Vec::new(),
            kind: SettingsRowKind::Action,
            availability: RowAvailability::Enabled,
            source: SettingsRowSource::Action(id.0),
            preview_effect: PreviewEffect::None,
        }
    }
}

/// A page and optional stable row requested by navigation or search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingsTarget {
    pub page: SettingsPage,
    pub row: Option<RowId>,
}

impl SettingsTarget {
    pub const fn row(page: SettingsPage, row: &'static str) -> Self {
        Self {
            page,
            row: Some(RowId(row)),
        }
    }
}

/// Pending cross-page navigation request.
#[derive(Resource, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SettingsDeepLink(pub Option<SettingsTarget>);

impl SettingsDeepLink {
    /// Replace any pending cross-screen destination with the latest request.
    pub fn request(&mut self, target: SettingsTarget) {
        self.0 = Some(target);
    }

    /// Consume the pending destination exactly once on Settings entry.
    pub fn take(&mut self) -> Option<SettingsTarget> {
        self.0.take()
    }
}

/// Resolve a target by stable ID, falling back to the first enabled row.
pub fn resolve_target(target: SettingsTarget, rows: &[SettingsRow]) -> Option<RowId> {
    target
        .row
        .filter(|wanted| {
            rows.iter()
                .any(|row| row.id == *wanted && row.availability == RowAvailability::Enabled)
        })
        .or_else(|| {
            rows.iter()
                .find(|row| row.availability == RowAvailability::Enabled)
                .map(|row| row.id)
        })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn pages_have_fixed_order_labels_and_unique_keys() {
        assert_eq!(
            SettingsPage::ALL,
            [
                SettingsPage::Setup,
                SettingsPage::Controls,
                SettingsPage::Kit,
                SettingsPage::Audio,
                SettingsPage::Gameplay,
                SettingsPage::Visuals,
                SettingsPage::Library,
                SettingsPage::Accessibility,
            ]
        );
        assert_eq!(
            SettingsPage::ALL.map(SettingsPage::label),
            [
                "Setup",
                "Controls",
                "Kit",
                "Audio",
                "Gameplay",
                "Visuals",
                "Library",
                "Accessibility",
            ]
        );

        let keys = SettingsPage::ALL.map(SettingsPage::key);
        assert_eq!(
            keys,
            [
                "setup",
                "controls",
                "kit",
                "audio",
                "gameplay",
                "visuals",
                "library",
                "accessibility",
            ]
        );
        assert_eq!(keys.into_iter().collect::<BTreeSet<_>>().len(), 8);
    }

    #[test]
    fn empty_messages_describe_the_current_page_without_promises() {
        assert_eq!(
            SettingsPage::Controls.empty_message(),
            "No controls available — connect a keyboard or select a keyboard profile."
        );
        for page in SettingsPage::ALL {
            let message = page.empty_message();
            assert!(!message.is_empty());
            assert!(!message.contains("coming"));
            assert!(!message.contains("soon"));
            assert!(message.contains(" — "), "each empty state names a next step");
        }
    }

    #[test]
    fn stale_deep_link_keeps_page_and_chooses_first_enabled_row() {
        let rows = vec![
            SettingsRow::status(RowId("offline"), "Offline"),
            SettingsRow::action(RowId("rescan"), "Rescan"),
        ];
        let target = SettingsTarget {
            page: SettingsPage::Library,
            row: Some(RowId("missing")),
        };

        assert_eq!(resolve_target(target, &rows), Some(RowId("rescan")));
        assert_eq!(target.page, SettingsPage::Library);
    }

    #[test]
    fn target_resolution_uses_ids_not_labels_and_skips_disabled_rows() {
        let wanted = SettingsRow::action(RowId("library.rescan"), "Duplicate label");
        let mut disabled = SettingsRow::action(RowId("library.disabled"), "Duplicate label");
        disabled.availability = RowAvailability::Disabled {
            reason: "Unavailable".into(),
        };
        let rows = vec![disabled, wanted];

        assert_eq!(
            resolve_target(
                SettingsTarget::row(SettingsPage::Library, "library.rescan"),
                &rows,
            ),
            Some(RowId("library.rescan"))
        );
    }

    #[test]
    fn target_resolution_returns_none_when_every_row_is_status_only() {
        let rows = vec![
            SettingsRow::status(RowId("setup.keyboard"), "Keyboard"),
            SettingsRow::status(RowId("setup.midi-gameplay"), "MIDI Gameplay"),
        ];
        let target = SettingsTarget::row(SettingsPage::Setup, "setup.keyboard");
        let link = SettingsDeepLink(Some(target));

        assert_eq!(resolve_target(target, &rows), None);
        assert_eq!(link.0.map(|value| value.page), Some(SettingsPage::Setup));
    }

    #[test]
    fn deep_link_defaults_to_no_pending_target() {
        assert_eq!(SettingsDeepLink::default().0, None);
    }

    #[test]
    fn deep_link_request_is_consumed_once() {
        let target = SettingsTarget::row(SettingsPage::Kit, "kit.port");
        let mut link = SettingsDeepLink::default();

        link.request(target);

        assert_eq!(link.take(), Some(target));
        assert_eq!(link.take(), None);
    }
}
