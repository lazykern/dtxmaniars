//! Ephemeral presentation state for the chart-independent Settings screen.

use bevy::prelude::*;
use game_shell::{NavContext, NavContextStack};

use crate::model::{resolve_target, SettingsDeepLink, SettingsPage, SettingsRow, SettingsTarget};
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

#[allow(clippy::too_many_arguments)]
pub(super) fn enter_settings(
    mut commands: Commands,
    storage: Res<SettingsStorage>,
    mut state: ResMut<SettingsState>,
    mut stack: ResMut<NavContextStack>,
    mut save_status: ResMut<crate::persistence::SettingsSaveStatus>,
    mut raw_input_owned: Option<ResMut<dtx_input::RawInputOwned>>,
    mut deep_link: ResMut<SettingsDeepLink>,
    readiness: Option<Res<dtx_input::InputReadiness>>,
    runtime: crate::pages::PageRuntimeSignals,
) {
    *state = SettingsState::default();
    stack.pop(NavContext::ModalDialog);
    stack.pop(NavContext::BindingCapture);
    if let Some(raw_input_owned) = raw_input_owned.as_deref_mut() {
        raw_input_owned.0 = false;
    }
    *save_status = crate::persistence::SettingsSaveStatus::default();
    let loaded = load_settings_session(&storage);
    if let Some(target) = deep_link.take() {
        let fallback = dtx_input::InputReadiness::default();
        let rows = crate::pages::runtime_rows(
            target.page,
            readiness.as_deref().unwrap_or(&fallback),
            Some(&loaded.draft),
            Some(&loaded.access),
            runtime.view(),
        );
        focus_entry_target(&mut state, target, &rows);
    }
    commands.insert_resource(loaded.draft);
    commands.insert_resource(loaded.access);
    commands.insert_resource(SettingsBanners(loaded.banners));
}

/// Resolve a consumed cross-screen target against the rows available now.
pub fn focus_entry_target(state: &mut SettingsState, target: SettingsTarget, rows: &[SettingsRow]) {
    state.page = target.page;
    state.focus = resolve_target(target, rows)
        .and_then(|row| rows.iter().position(|candidate| candidate.id == row))
        .map_or(SettingsFocus::Tabs, |index| SettingsFocus::Rows { index });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled(id: &'static str) -> crate::model::SettingsRow {
        crate::model::SettingsRow::action(crate::model::RowId(id), id)
    }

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

    #[test]
    fn entry_target_resolves_requested_row_and_stale_fallback() {
        let rows = [enabled("kit.port"), enabled("kit.threshold")];
        let mut state = SettingsState::default();

        focus_entry_target(
            &mut state,
            crate::model::SettingsTarget::row(SettingsPage::Kit, "kit.threshold"),
            &rows,
        );
        assert_eq!(state.page, SettingsPage::Kit);
        assert_eq!(state.focus, SettingsFocus::Rows { index: 1 });

        focus_entry_target(
            &mut state,
            crate::model::SettingsTarget::row(SettingsPage::Library, "stale"),
            &rows,
        );
        assert_eq!(state.page, SettingsPage::Library);
        assert_eq!(state.focus, SettingsFocus::Rows { index: 0 });
    }

    #[test]
    fn entry_target_uses_tabs_when_page_has_no_enabled_rows() {
        let rows = [crate::model::SettingsRow::status(
            crate::model::RowId("setup.status"),
            "Status",
        )];
        let mut state = SettingsState::default();

        focus_entry_target(
            &mut state,
            crate::model::SettingsTarget::row(SettingsPage::Setup, "setup.status"),
            &rows,
        );

        assert_eq!(state.page, SettingsPage::Setup);
        assert_eq!(state.focus, SettingsFocus::Tabs);
    }

    #[test]
    fn settings_entry_consumes_pending_target_once() {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .insert_state(game_shell::AppState::Title)
            .init_resource::<game_shell::NavContextStack>()
            .add_message::<game_shell::NavAction>()
            .add_message::<game_shell::TransitionRequest>()
            .insert_resource(SettingsDeepLink(Some(SettingsTarget::row(
                SettingsPage::Gameplay,
                "gameplay.input-offset",
            ))))
            .add_plugins(crate::GameSettingsPlugin);
        app.world_mut()
            .resource_mut::<NextState<game_shell::AppState>>()
            .set(game_shell::AppState::Settings);

        app.update();

        assert_eq!(app.world().resource::<SettingsDeepLink>().0, None);
        assert_eq!(
            *app.world().resource::<SettingsState>(),
            SettingsState {
                page: SettingsPage::Gameplay,
                focus: SettingsFocus::Rows { index: 1 },
            }
        );
    }
}
