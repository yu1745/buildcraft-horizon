//! Host tests for the host-independent robotics rules (`src/robotics/core.rs`).

#![allow(dead_code)]

#[path = "../src/robotics/core.rs"]
mod core;

use core::*;

#[test]
fn board_table_matches_bcce_order_and_values() {
    assert_eq!(BOARDS.len(), 21);
    assert_eq!(BOARDS[0].key, "empty");
    assert_eq!(BOARDS[0].model_value(), 0.0);
    assert_eq!(BOARDS[6].id, "buildcraft:miner");
    assert_eq!(BOARDS[6].model_value(), 0.06);
    assert_eq!(BOARDS[17].key, "builder");
    assert_eq!(BOARDS[17].energy_cost_mj, 51_200);
    assert_eq!(BOARDS[20].model_index, 20);
    assert_eq!(BOARDS[20].model_value(), 0.20);
    assert_eq!(BOARDS[1].color_value(), 0.10);
    assert_eq!(BOARDS[6].color_value(), 0.20);
    assert_eq!(BOARDS[14].color_value(), 0.30);
    assert_eq!(BOARDS[16].color_value(), 0.40);
    assert_eq!(BOARDS[0].color_value(), 0.0);
    assert_eq!(board_by_id("").key, "empty");
    assert_eq!(board_by_id("missing").key, "empty");
    assert_eq!(board_by_key("beekeeper").model_index, 20);
}

#[test]
fn energy_conversion_and_charge_remainder_match_bcce() {
    assert_eq!(robot_energy_to_micro_mj(100_000), 1_000_000_000);
    assert_eq!(robot_energy_to_micro_mj(1), 10_000);
    assert_eq!(robot_energy_to_micro_mj(0), 0);
    let mut battery = Battery::new(DEFAULT_CAPACITY);
    assert_eq!(battery.requested_micro(), 1_000_000_000);
    // One internal unit is 1/100 MJ = 10_000 microMJ. 5_000 microMJ does not make a
    // whole unit; the remainder survives and the next 5_000 completes it.
    assert_eq!(battery.accept_micro(5_000, true), 5_000);
    assert_eq!(battery.stored, 0);
    assert_eq!(battery.charge_remainder, 500_000);
    assert_eq!(battery.accept_micro(5_000, true), 5_000);
    assert_eq!(battery.stored, 1);
    assert_eq!(battery.charge_remainder, 0);
    // A request one microMJ short of a whole unit.
    let mut battery = Battery::new(DEFAULT_CAPACITY);
    assert_eq!(battery.accept_micro(9_999, true), 9_999);
    assert_eq!(battery.stored, 0);
    assert_eq!(battery.charge_remainder, 999_900);
    assert_eq!(battery.accept_micro(1, true), 1);
    assert_eq!(battery.stored, 1);
    assert_eq!(battery.charge_remainder, 0);
}

#[test]
fn receiving_more_than_asked_returns_the_surplus() {
    let mut battery = Battery::with_stored(DEFAULT_CAPACITY, DEFAULT_CAPACITY - 1);
    let remaining = battery.receive_power(10_000_000, true);
    assert_eq!(remaining, 10_000_000 - 10_000);
    assert_eq!(battery.stored, DEFAULT_CAPACITY);
    assert_eq!(battery.charge_remainder, 0);
    // Full battery takes nothing and clears a stale remainder.
    battery.charge_remainder = 123;
    assert_eq!(battery.receive_power(500, true), 500);
    assert_eq!(battery.charge_remainder, 0);
    assert_eq!(battery.accept_micro(500, true), 0);
    // Simulate does not change anything.
    let mut battery = Battery::new(DEFAULT_CAPACITY);
    assert_eq!(battery.accept_micro(1_000_000, false), 1_000_000);
    assert_eq!(battery.stored, 0);
    assert_eq!(battery.charge_remainder, 0);
}

#[test]
fn battery_set_and_tick_loss_and_damage() {
    let mut battery = Battery::new(DEFAULT_CAPACITY);
    battery.set_stored(999_999);
    assert_eq!(battery.stored, DEFAULT_CAPACITY);
    battery.set_stored(-10);
    assert_eq!(battery.stored, 0);
    assert_eq!(damage_units(1.0, []), 2_600);
    // One diamond chestplate (defense 8): 2600 * 2 / (2 + 8) = 520.
    assert_eq!(damage_units(1.0, [Wearable::Armor(8)]), 520);
    assert_eq!(damage_units(1.0, [Wearable::Other]), 1_820);
    // Integer truncation after each wearable, in list order, as BCCE's loop does.
    assert_eq!(damage_units(1.0, [Wearable::Armor(8), Wearable::Armor(8)]), 104);
    assert_eq!(damage_units(1.0, [Wearable::Armor(8), Wearable::Other]), 364);
    assert_eq!(damage_units(1.0, [Wearable::Armor(3), Wearable::Other]), 728);
    // BCCE requires stored - energy > 0 to survive: leaving exactly 0 converts to items.
    let battery = Battery::with_stored(DEFAULT_CAPACITY, 2_600);
    assert!(!battery.survives_hit(2_600));
    assert!(battery.survives_hit(2_599));
    assert!(!Battery::with_stored(DEFAULT_CAPACITY, 0).survives_hit(0));
}

#[test]
fn robot_item_data_round_trips_and_clamps() {
    let data = RobotItemData::new(board_by_key("miner"), 123_456);
    assert_eq!(data.energy, 100_000);
    let tag = data.to_data();
    let back = RobotItemData::from_data(&tag);
    assert_eq!(back, data);
    assert_eq!(back.board().key, "miner");
    // Missing capacity falls back to 100000; invalid capacity too.
    let mut raw = Data::compound();
    raw.insert("board", {
        let mut board = Data::compound();
        board.insert("id", Data::String("buildcraft:boardRobotPicker".into()));
        board
    });
    raw.insert("energy", Data::Int(50_000));
    raw.insert("energy_capacity", Data::Int(-1));
    let parsed = RobotItemData::from_data(&raw);
    assert_eq!(parsed.energy_capacity, 100_000);
    assert_eq!(parsed.energy, 50_000);
    assert_eq!(parsed.robot_key, "picker");
}

#[test]
fn packed_identity_is_one_use_and_survives_save() {
    let mut book = StationBook::default();
    let token = book.reserve_identity(7, "owner-uuid", "Owner", 42);
    assert!(book.identity_matches(7, &token, "owner-uuid", "Owner"));
    assert!(!book.identity_matches(7, "wrong", "owner-uuid", "Owner"));
    let saved = book.encode();
    let mut restored = StationBook::decode(&saved).unwrap();
    assert!(restored.consume_identity(7, &token, "owner-uuid", "Owner"));
    assert!(!restored.consume_identity(7, &token, "owner-uuid", "Owner"));
    // A failed placement restores the claim.
    restored.restore_identity(7, &token, "owner-uuid", "Owner");
    assert!(restored.identity_matches(7, &token, "owner-uuid", "Owner"));
    let item = RobotItemData {
        packed: Some(PackedRobot { id: 7, token: token.clone(), owner: "owner-uuid".into(), name: "Owner".into() }),
        ..RobotItemData::new(board_by_key("miner"), 500)
    };
    let back = RobotItemData::from_data(&item.to_data());
    assert_eq!(back.packed.unwrap().proof(), format!("{token}:owner-uuid:Owner"));
}

#[test]
fn station_states_and_home_links_follow_bcce() {
    let mut book = StationBook::default();
    let a = StationKey::new([10, 64, -3], Some(2));
    let b = StationKey::new([10, 64, -3], Some(5));
    assert_eq!(book.station_state(a), StationState::None);
    book.register_station(a);
    assert_eq!(book.station_state(a), StationState::Available);
    assert!(book.take_reserved(a, 1));
    assert_eq!(book.station_state(a), StationState::Reserved);
    assert!(!book.take_as_main(a, 2));
    assert!(book.release_dock(a, 1));
    assert_eq!(book.station_state(a), StationState::Available);
    assert!(book.take_as_main(a, 1));
    assert_eq!(book.station_state(a), StationState::Linked);
    // A second main station for the same robot is collapsed to the newest one.
    book.register_station(b);
    assert!(book.take_as_main(b, 1));
    assert_eq!(book.station_state(b), StationState::Linked);
    assert_eq!(book.station_state(a), StationState::Available);
    assert_eq!(book.resource_owner(&station_resource_key(a)), NULL_ROBOT_ID);
    assert_eq!(book.resource_owner(&station_resource_key(b)), 1);
}

#[test]
fn unload_keeps_main_and_kill_and_remove_clean_up() {
    let mut book = StationBook::default();
    let main = StationKey::new([1, 2, 3], Some(0));
    let dock = StationKey::new([4, 5, 6], Some(1));
    let temp = StationKey::new([7, 8, 9], Some(2));
    book.register_station(main);
    book.register_station(dock);
    book.register_station(temp);
    book.register_robot(1);
    assert!(book.take_as_main(main, 1));
    assert!(book.take_reserved(dock, 1));
    assert!(book.take_reserved(temp, 1));
    assert!(book.take_resource("work:area", 1));
    book.unload_robot(1, Some(dock));
    assert_eq!(book.station_state(main), StationState::Linked);
    assert_eq!(book.station_state(dock), StationState::Reserved);
    assert_eq!(book.station_state(temp), StationState::Available);
    assert_eq!(book.resource_owner("work:area"), 1);
    // Killing releases everything.
    book.register_robot(1);
    book.kill_robot(1);
    assert_eq!(book.station_state(main), StationState::Available);
    assert_eq!(book.station_state(dock), StationState::Available);
    assert_eq!(book.resource_owner("work:area"), NULL_ROBOT_ID);
    // Removing a station tells the caller which robot to undock, and clears its lease.
    book.register_robot(2);
    assert!(book.take_as_main(main, 2));
    assert_eq!(book.remove_station(main), Some((2, true)));
    assert_eq!(book.resource_owner(&station_resource_key(main)), NULL_ROBOT_ID);
    assert_eq!(book.station_state(main), StationState::None);
}

#[test]
fn manual_release_blocks_reclaim_and_restored_lease_expires() {
    let mut book = StationBook::default();
    let a = StationKey::new([0, 0, 0], Some(3));
    book.register_station(a);
    book.register_robot(5);
    assert!(book.take_as_main(a, 5));
    book.release_main_for_player(a, 5);
    assert_eq!(book.station_state(a), StationState::Available);
    assert!(book.was_manually_released(a, 5));
    assert!(!book.was_manually_released(a, 6));

    // A save with an unloaded robot and a station lease: the lease survives until the deadline.
    let mut saved = StationBook::default();
    let key = StationKey::new([9, 9, 9], Some(4));
    saved.register_station(key);
    saved.unloaded.insert(42);
    saved.resources.insert(station_resource_key(key), 42);
    saved.init_restored_deadlines(100);
    let bytes = saved.encode();
    let mut loaded = StationBook::decode(&bytes).unwrap();
    assert_eq!(loaded.restored_deadlines.get(&42), Some(&100));
    assert!(!loaded.expire_restored_lease(42, 99));
    assert!(loaded.expire_restored_lease(42, 100));
    assert_eq!(loaded.resource_owner(&station_resource_key(key)), NULL_ROBOT_ID);
}

#[test]
fn book_round_trips_through_binary() {
    let mut book = StationBook::default();
    let key = StationKey::new([-1, 2, -3], Some(4));
    book.register_station(key);
    book.register_robot(3);
    assert!(book.take_as_main(key, 3));
    book.next_robot_id = 99;
    book.reserve_identity(3, "o", "n", 1234);
    book.controllers.insert(3, "disk".into());
    book.unloaded.insert(77);
    let bytes = book.encode();
    let back = StationBook::decode(&bytes).unwrap();
    assert_eq!(back, book);
    assert!(StationBook::decode(&bytes[..bytes.len() - 1]).is_none());
}

#[test]
fn movement_steps_and_interpolation() {
    let step = step_toward([0.0, 0.5, 0.0], [3.0, 0.5, 0.0], MOVE_SPEED);
    assert!(!step.arrived);
    assert!((step.pos[0] - 0.15).abs() < 1e-12);
    assert_eq!(step.pos[1], 0.5);
    let step = step_toward([0.0, 0.0, 0.0], [3.0, 4.0, 0.0], 6.0);
    assert!(step.arrived);
    assert_eq!(step.pos, [3.0, 4.0, 0.0]);
    assert_eq!(step_toward([1.0, 2.0, 3.0], [1.0, 2.0, 3.0], 0.15).arrived, true);
    let mid = interpolate([0.0, 0.0, 0.0], [0.15, 0.0, 0.0], 0.5);
    assert!((mid[0] - 0.075).abs() < 1e-12);
}

#[test]
fn render_look_is_continuous_and_hidden_when_asleep_or_empty() {
    let empty = render_look(0, 100_000, false);
    assert!(!empty.overlays);
    let asleep = render_look(50_000, 100_000, true);
    assert!(!asleep.overlays);
    let full = render_look(100_000, 100_000, false);
    assert!(full.overlays && full.cyan);
    assert_eq!(full.red, 255);
    let half = render_look(50_000, 100_000, false);
    assert_eq!(half.red, 128);
    let quarter = render_look(25_000, 100_000, false);
    assert_eq!(quarter.red, 64);
    // Continuous: neighbouring values differ by at most one.
    assert!(render_look(50_100, 100_000, false).red - half.red <= 1);
    assert_eq!(red_overlay_tint(128), 0x808080);
}

#[test]
fn draw_input_has_only_body_and_overlays_never_cargo_or_wearables() {
    // The renderer's only input is the fixed 40-byte RobotView: board, energy, sleep and aim.
    // It has no cargo, held item, wearables, fluid, laser or itemActive fields, so none can
    // reach RenderRobot's draw list.
    let full = RobotView {
        board_index: 6,
        energy: 100_000,
        capacity: 100_000,
        ..RobotView::default()
    };
    assert_eq!(full.encode().len(), 40);
    assert_eq!(RobotView::decode(&full.encode()), Some(full));
    let layers = render_layers(&full);
    assert_eq!(layers.body.kind, RenderLayerKind::Body);
    assert_eq!(layers.body.texture, "robot_miner");
    assert_eq!(layers.body.tint, 0xFFFFFF);
    assert!(!layers.body.full_bright);
    let red = layers.red.expect("full awake robot draws the red side overlay");
    assert_eq!(red.kind, RenderLayerKind::RedOverlay);
    // RenderRobot's brightness is a grey vertex colour multiplying the red overlay texture.
    assert_eq!((red.texture, red.tint, red.full_bright), ("overlay_side", 0xFFFFFF, true));
    let cyan = layers.cyan.expect("full awake robot draws the cyan bottom overlay");
    assert_eq!(
        (cyan.kind, cyan.texture, cyan.tint, cyan.full_bright),
        (RenderLayerKind::CyanOverlay, "overlay_bottom", 0xFFFFFF, true)
    );
    // Asleep and zero charge draw the body alone.
    let asleep = render_layers(&RobotView { asleep: true, ..full });
    assert!(asleep.red.is_none() && asleep.cyan.is_none());
    let empty = render_layers(&RobotView { energy: 0, ..full });
    assert!(empty.red.is_none() && empty.cyan.is_none());
    // The cube geometry is RenderRobot.renderRobotCube's six 8x8x8 faces.
    assert_eq!(CUBE_FACES.len(), 6);
    assert_eq!(CUBE_FACES[2].uv, [4.0, 8.0, 8.0, 4.0]);
    for face in CUBE_FACES {
        for corner in face.corners {
            assert!(corner.iter().all(|value| value.abs() <= 0.25));
        }
    }
}

#[test]
fn configured_fe_uses_the_same_fraction_as_robot_charging() {
    for ratio in [100, 9900, 10100, 100000, 200000] {
        let mut b = Battery::new(37);
        let count = 370000 / ratio;
        assert_eq!(b.insert_fe(u32::MAX, ratio), count as u32);
        assert_eq!(b.stored_micro(), count * ratio);
        assert_eq!(b.extract_fe(1, ratio), 1);
        assert_eq!(b.stored_micro(), (count - 1) * ratio);
        assert_eq!(b.extract_fe(u32::MAX, ratio), (count - 1) as u32);
        assert_eq!(b, Battery::new(37));
    }
}

#[allow(dead_code)]
#[path = "config_runtime.rs"]
mod config;

#[test]
fn robot_balance_changes_new_batteries_and_damage() {
    config::apply("buildcraft:balance/robot/use_config=true\n\
        buildcraft:balance/robot/general/battery_capacity_mj=200\n\
        buildcraft:balance/robot/general/damage_mj_per_hit_point=5");
    assert_eq!(Battery::default().capacity, 20_000);
    assert_eq!(damage_units(1.5, []), 750);
}
