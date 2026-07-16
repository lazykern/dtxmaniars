use bevy::prelude::*;
use dtx_core::EChannel;
use dtx_input::KeyCode;
use dtx_input::{BindSource, InputBindings, SystemVerb};
use gameplay_drums::bindings::BindResolver;
use gameplay_drums::lane_map::{lane_channel, lane_of};
use gameplay_drums::lanes::Lanes;

#[test]
fn persisted_bindings_keep_logical_channels_across_lane_presets() {
    let dir = std::env::temp_dir().join(format!(
        "dtxmaniars-bindings-lane-pipeline-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("bindings.toml");

    let mut bindings = InputBindings::default();
    bindings.bind(EChannel::Snare, BindSource::Key(KeyCode::KeyQ));
    bindings.bind(EChannel::Snare, BindSource::Midi { note: 99 });
    dtx_input::save_bindings(&path, &bindings).expect("save test bindings");

    let loaded = dtx_input::load_bindings(&path);
    let resolver = BindResolver::from_bindings(&loaded);
    let snare_lane = lane_of(EChannel::Snare).expect("snare logical lane");

    assert_eq!(resolver.lane_for_key(KeyCode::KeyQ), Some(snare_lane));
    assert_eq!(resolver.lane_for_note(99), Some(snare_lane));
    assert_eq!(lane_channel(snare_lane), Some(EChannel::Snare));

    for arrangement in [
        dtx_layout::classic(),
        dtx_layout::nx_type_b(),
        dtx_layout::nx_type_d(),
    ] {
        let expected_col = arrangement
            .lane_index_of(EChannel::Snare)
            .expect("snare display column");
        let lanes = Lanes(arrangement);
        assert_eq!(lanes.col_of(EChannel::Snare), Some(expected_col));
    }

    let type_b = Lanes(dtx_layout::nx_type_b());
    assert_ne!(
        lane_of(EChannel::LeftPedal),
        lane_of(EChannel::LeftBassDrum)
    );
    assert_eq!(
        type_b.col_of(EChannel::LeftPedal),
        type_b.col_of(EChannel::LeftBassDrum)
    );

    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn lane_owned_open_system_menu_note_emits_lane_input_but_no_live_verb() {
    let mut bindings = InputBindings::default();
    bindings.bind_system(SystemVerb::OpenSystemMenu, BindSource::Midi { note: 38 });
    let resolver = BindResolver::from_bindings(&bindings);
    let snare_lane = lane_of(EChannel::Snare).expect("snare logical lane");

    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(resolver)
        .init_resource::<ButtonInput<KeyCode>>()
        .add_plugins(dtx_input::pump::plugin)
        .add_plugins(game_shell::navigation::plugin);
    app.world_mut()
        .resource_mut::<dtx_input::midi::VirtualSource>()
        .note_on(38, 100, 0);

    app.world_mut().run_schedule(FixedUpdate);

    let lane_inputs = app
        .world()
        .resource::<Messages<dtx_input::ResolvedInputHit>>()
        .iter_current_update_messages()
        .collect::<Vec<_>>();
    assert_eq!(lane_inputs.len(), 1);
    assert_eq!(lane_inputs[0].lanes, vec![snare_lane]);
    let system_verbs = app
        .world()
        .resource::<Messages<dtx_input::SystemVerbHit>>()
        .iter_current_update_messages()
        .map(|hit| hit.verb)
        .collect::<Vec<_>>();
    assert!(system_verbs.contains(&SystemVerb::Back));
    assert!(
        !system_verbs.contains(&SystemVerb::OpenSystemMenu),
        "the lane-owned note must not enter the live-system router path",
    );

    app.update();

    assert!(
        app.world()
            .resource::<Messages<game_shell::LiveVerb>>()
            .is_empty(),
        "lane ownership must prevent an OpenSystemMenu LiveVerb",
    );
}
