//! Bind-resolution re-exports + schedule wiring.
//!
//! The resolver moved to `dtx_input::resolver` (menu-nav extraction,
//! 2026-07-15 spec). This module keeps the `crate::bindings::…` paths alive
//! and owns the *when*: dtx-input cannot reference `game_shell::AppState`.

use bevy::prelude::*;
use dtx_input::readiness::refresh_input_readiness;

pub use dtx_input::resolver::{
    active_keyboard_profile, active_midi_profile, apply_live_bindings, compose_bindings,
    keyboard_registry_path, midi_registry_path, reload_profiles, ActiveInputIdentity,
    ActiveInputProfiles, BindResolver, LiveBindings, ProfileReloadSet,
};

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<BindResolver>()
        .init_resource::<LiveBindings>()
        .init_resource::<ActiveInputProfiles>()
        .init_resource::<ActiveInputIdentity>()
        .init_resource::<dtx_input::InputReadiness>()
        .init_resource::<dtx_input::MidiConnected>()
        // Seeded at boot too: pads navigate menus before any Performance enter.
        .add_systems(Startup, reload_profiles.in_set(ProfileReloadSet))
        .add_systems(Startup, refresh_input_readiness.after(ProfileReloadSet))
        .add_systems(
            OnEnter(game_shell::AppState::Performance),
            (
                reload_profiles.in_set(ProfileReloadSet),
                refresh_input_readiness.after(ProfileReloadSet),
            ),
        )
        .add_systems(Update, refresh_input_readiness)
        .add_systems(
            Update,
            apply_live_bindings
                .run_if(resource_changed::<LiveBindings>)
                .run_if(in_state(game_shell::AppState::Performance)),
        );
}

#[cfg(test)]
mod tests {
    use super::*;
    use dtx_input::{InputReadiness, MidiGameplay};

    #[derive(Resource, Default)]
    struct ReadinessChangeCount(usize);

    fn count_readiness_changes(mut count: ResMut<ReadinessChangeCount>) {
        count.0 += 1;
    }

    fn install_committed_reload_probe(
        mut profiles: ResMut<ActiveInputProfiles>,
        mut identity: ResMut<ActiveInputIdentity>,
    ) {
        let midi = dtx_input::profiles::MidiProfile {
            port: Some("reload-probe".to_owned()),
            ..Default::default()
        };
        *profiles = ActiveInputProfiles {
            keyboard: dtx_input::profiles::KeyboardProfile::default(),
            midi,
        };
        *identity = ActiveInputIdentity {
            configured_midi_port: Some("reload-probe".to_owned()),
            connected_midi_port: Some("reload-probe".to_owned()),
            ..Default::default()
        };
    }

    fn readiness_app() -> App {
        let mut app = App::new();
        let midi = dtx_input::profiles::MidiProfile {
            port: Some("TD-17".to_owned()),
            ..Default::default()
        };
        app.insert_resource(ActiveInputProfiles {
            keyboard: dtx_input::profiles::KeyboardProfile::default(),
            midi,
        })
        .insert_resource(ActiveInputIdentity {
            configured_midi_port: Some("TD-17".to_owned()),
            ..Default::default()
        })
        .init_resource::<InputReadiness>()
        .init_resource::<LiveBindings>()
        .add_systems(Update, refresh_input_readiness);
        app.update();
        app
    }

    #[test]
    fn readiness_refreshes_when_the_committed_identity_connects() {
        let mut app = readiness_app();
        assert_eq!(
            app.world().resource::<InputReadiness>().midi_gameplay,
            MidiGameplay::DeviceUnavailable,
        );

        app.world_mut()
            .resource_mut::<ActiveInputIdentity>()
            .connected_midi_port = Some("TD-17".to_owned());
        app.update();

        assert_eq!(
            app.world().resource::<InputReadiness>().midi_gameplay,
            MidiGameplay::Ready,
        );
    }

    #[test]
    fn readiness_ignores_uncommitted_binding_drafts() {
        let mut app = readiness_app();
        let before = app.world().resource::<InputReadiness>().clone();
        let identity_before = app.world().resource::<ActiveInputIdentity>().clone();
        app.init_resource::<ReadinessChangeCount>().add_systems(
            Update,
            count_readiness_changes
                .run_if(resource_changed::<InputReadiness>)
                .after(refresh_input_readiness),
        );
        app.update();
        let publications_before = app.world().resource::<ReadinessChangeCount>().0;

        app.world_mut().resource_mut::<LiveBindings>().0.midi.port = Some("Draft Kit".to_owned());
        app.update();

        assert_eq!(*app.world().resource::<InputReadiness>(), before);
        assert_eq!(
            *app.world().resource::<ActiveInputIdentity>(),
            identity_before,
        );
        assert_eq!(
            app.world().resource::<ReadinessChangeCount>().0,
            publications_before,
        );
    }

    #[test]
    fn readiness_refreshes_when_the_committed_profile_changes() {
        let mut app = readiness_app();
        app.world_mut()
            .resource_mut::<ActiveInputIdentity>()
            .connected_midi_port = Some("TD-17".to_owned());
        app.update();
        assert_eq!(
            app.world().resource::<InputReadiness>().midi_gameplay,
            MidiGameplay::Ready,
        );

        app.world_mut()
            .resource_mut::<ActiveInputProfiles>()
            .midi
            .map
            .clear();
        app.update();

        assert_eq!(
            app.world().resource::<InputReadiness>().midi_gameplay,
            MidiGameplay::NoProfileLanes,
        );
    }

    #[test]
    fn readiness_is_not_republished_when_committed_inputs_are_unchanged() {
        let mut app = readiness_app();
        app.init_resource::<ReadinessChangeCount>().add_systems(
            Update,
            count_readiness_changes
                .run_if(resource_changed::<InputReadiness>)
                .after(refresh_input_readiness),
        );
        app.update();
        let after_observer_start = app.world().resource::<ReadinessChangeCount>().0;
        assert!(after_observer_start > 0);

        app.update();

        assert_eq!(
            app.world().resource::<ReadinessChangeCount>().0,
            after_observer_start,
        );
    }

    #[test]
    fn readiness_is_not_republished_when_changed_identity_derives_the_same_value() {
        let mut app = readiness_app();
        app.init_resource::<ReadinessChangeCount>().add_systems(
            Update,
            count_readiness_changes
                .run_if(resource_changed::<InputReadiness>)
                .after(refresh_input_readiness),
        );
        app.update();
        let before_irrelevant_change = app.world().resource::<ReadinessChangeCount>().0;
        assert!(before_irrelevant_change > 0);

        app.world_mut()
            .resource_mut::<ActiveInputIdentity>()
            .keyboard_profile = "renamed-with-same-bindings".to_owned();
        app.update();

        assert_eq!(
            app.world().resource::<ReadinessChangeCount>().0,
            before_irrelevant_change,
        );
    }

    #[test]
    fn readiness_follows_reload_set_in_startup_and_performance_schedules() {
        let mut app = App::new();
        app.init_resource::<ActiveInputProfiles>()
            .init_resource::<ActiveInputIdentity>()
            .init_resource::<InputReadiness>()
            .add_systems(
                Startup,
                (
                    install_committed_reload_probe.in_set(ProfileReloadSet),
                    refresh_input_readiness.after(ProfileReloadSet),
                ),
            )
            .add_systems(
                OnEnter(game_shell::AppState::Performance),
                (
                    install_committed_reload_probe.in_set(ProfileReloadSet),
                    refresh_input_readiness.after(ProfileReloadSet),
                ),
            );

        app.world_mut().run_schedule(Startup);
        assert_eq!(
            app.world().resource::<InputReadiness>().midi_gameplay,
            MidiGameplay::Ready,
        );

        app.world_mut()
            .insert_resource(ActiveInputProfiles::default());
        app.world_mut()
            .insert_resource(ActiveInputIdentity::default());
        app.world_mut().insert_resource(InputReadiness::default());
        app.world_mut()
            .run_schedule(OnEnter(game_shell::AppState::Performance));
        assert_eq!(
            app.world().resource::<InputReadiness>().midi_gameplay,
            MidiGameplay::Ready,
        );
    }
}
