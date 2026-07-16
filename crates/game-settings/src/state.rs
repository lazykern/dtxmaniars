//! Ephemeral presentation state for the chart-independent Settings screen.

use bevy::prelude::*;

use crate::model::SettingsPage;

/// Primary semantic focus level within Settings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SettingsFocus {
    #[default]
    Tabs,
    Rows {
        index: usize,
    },
    Edit {
        index: usize,
    },
}

/// Per-visit Settings presentation state.
///
/// Page and focus fields are added with the stable navigation model. Keeping
/// this as a resource now establishes a chart-independent lifecycle boundary.
#[derive(Resource, Debug, PartialEq, Eq)]
pub struct SettingsState {
    pub page: SettingsPage,
    pub focus: SettingsFocus,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            page: SettingsPage::Setup,
            focus: SettingsFocus::Tabs,
        }
    }
}

pub(super) fn enter_settings(mut state: ResMut<SettingsState>) {
    *state = SettingsState::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_setup_tabs() {
        assert_eq!(
            SettingsState::default(),
            SettingsState {
                page: SettingsPage::Setup,
                focus: SettingsFocus::Tabs,
            }
        );
    }
}
