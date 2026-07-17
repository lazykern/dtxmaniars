//! Ephemeral presentation state for the chart-independent Settings screen.

use bevy::prelude::*;
use game_shell::{NavContext, NavContextStack};

use crate::model::SettingsPage;
use crate::session::{load_settings_session, SettingsBanners, SettingsStorage};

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

pub(super) fn enter_settings(
    mut commands: Commands,
    storage: Res<SettingsStorage>,
    mut state: ResMut<SettingsState>,
    mut stack: ResMut<NavContextStack>,
    mut save_status: ResMut<crate::persistence::SettingsSaveStatus>,
    mut raw_input_owned: Option<ResMut<dtx_input::RawInputOwned>>,
) {
    *state = SettingsState::default();
    stack.pop(NavContext::ModalDialog);
    stack.pop(NavContext::BindingCapture);
    if let Some(raw_input_owned) = raw_input_owned.as_deref_mut() {
        raw_input_owned.0 = false;
    }
    *save_status = crate::persistence::SettingsSaveStatus::default();
    let loaded = load_settings_session(&storage);
    commands.insert_resource(loaded.draft);
    commands.insert_resource(loaded.access);
    commands.insert_resource(SettingsBanners(loaded.banners));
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
