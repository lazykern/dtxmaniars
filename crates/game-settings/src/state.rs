//! Ephemeral presentation state for the chart-independent Settings screen.

use bevy::prelude::*;

/// Per-visit Settings presentation state.
///
/// Page and focus fields are added with the stable navigation model. Keeping
/// this as a resource now establishes a chart-independent lifecycle boundary.
#[derive(Resource, Debug, Default, PartialEq, Eq)]
pub struct SettingsState {
    reserved: (),
}

pub(super) fn enter_settings(mut state: ResMut<SettingsState>) {
    *state = SettingsState::default();
}
