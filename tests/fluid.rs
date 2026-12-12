//! Host tests of the fluid commons: BCCE's fluid table and what is derived from it, the tank and
//! the tank manager, and the smoother. Nothing here needs the game.

#[path = "../src/fluid/table.rs"]
mod table;
#[path = "../src/fluid/tank.rs"]
mod tank;
#[path = "../src/fluid/smoother.rs"]
mod smoother;

use smoother::{ClientSmoother, ServerSmoother, DEFAULT_UPDATE_RATE};
use table::Fluid;
use tank::{FluidFilter, FluidId, Tank, TankManager};

fn oil() -> FluidId {
    FluidId::new("buildcraftenergy:oil")
}

fn fuel() -> FluidId {
    FluidId::new("buildcraftenergy:fuel_light")
}

// ---- the table ---------------------------------------------------------------------------------

#[test]
fn there_are_thirty_product_fluids_and_the_spout_oil() {
    assert_eq!(table::FLUIDS.len(), 31);
    let mut ids: Vec<String> = table::FLUIDS.iter().map(Fluid::id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 31);
    assert_eq!(table::FLUIDS[0].id(), "buildcraftenergy:oil");
    assert_eq!(table::FLUIDS[1].id(), "buildcraftenergy:oil_heat_1");
    assert_eq!(table::FLUIDS[2].id(), "buildcraftenergy:oil_heat_2");
    assert_eq!(table::FLUIDS[30].id(), "buildcraftenergy:spout_oil");
    assert_eq!(table::by_id("buildcraftenergy:oil_heat_2").map(|fluid| fluid.heat), Some(2));
    assert_eq!(table::by_id("buildcraftenergy:oil_heat_3"), None);
}

#[test]
fn a_liquid_takes_ten_plus_ten_times_two_minus_heat_ticks_a_step() {
    for fluid in table::FLUIDS.iter().filter(|fluid| !fluid.gas()) {
        assert_eq!(fluid.tick_delay(), 10 + 10 * (2 - i32::from(fluid.heat)), "{}", fluid.id());
    }
    assert_eq!(table::by_id("buildcraftenergy:oil").unwrap().tick_delay(), 30);
    assert_eq!(table::by_id("buildcraftenergy:oil_heat_1").unwrap().tick_delay(), 20);
    assert_eq!(table::by_id("buildcraftenergy:oil_heat_2").unwrap().tick_delay(), 10);
}

#[test]
fn a_gas_takes_its_viscosity_over_two_hundred_ticks_a_step_and_never_less_than_one() {
    // Gaseous fuel: 500, 375 and 250 mPa·s at the three heats.
    assert_eq!(table::by_id("buildcraftenergy:fuel_gaseous").unwrap().viscosity(), 500);
    assert_eq!(table::by_id("buildcraftenergy:fuel_gaseous").unwrap().tick_delay(), 2);
    assert_eq!(table::by_id("buildcraftenergy:fuel_gaseous_heat_1").unwrap().viscosity(), 375);
    assert_eq!(table::by_id("buildcraftenergy:fuel_gaseous_heat_1").unwrap().tick_delay(), 1);
    assert_eq!(table::by_id("buildcraftenergy:fuel_gaseous_heat_2").unwrap().tick_delay(), 1);
    for fluid in table::FLUIDS.iter().filter(|fluid| fluid.gas()) {
        assert!(fluid.tick_delay() >= 1, "{}", fluid.id());
        assert_eq!(fluid.tick_delay(), (fluid.viscosity() / 200).max(1), "{}", fluid.id());
    }
}

#[test]
fn a_fluid_at_or_past_its_boil_tier_is_a_gas() {
    let gas = |id: &str| table::by_id(id).unwrap().gas();
    // Boil tier 3: never a gas, crude oil and the heavy oils.
    for heat in ["", "_heat_1", "_heat_2"] {
        for name in ["oil", "oil_residue", "oil_heavy", "oil_dense"] {
            assert!(!gas(&format!("buildcraftenergy:{name}{heat}")), "{name}{heat}");
        }
    }
    // Boil tier 2: searing only.
    assert!(!gas("buildcraftenergy:oil_distilled_heat_1"));
    assert!(gas("buildcraftenergy:oil_distilled_heat_2"));
    assert!(!gas("buildcraftenergy:fuel_dense_heat_1"));
    assert!(gas("buildcraftenergy:fuel_dense_heat_2"));
    assert!(gas("buildcraftenergy:fuel_mixed_heavy_heat_2"));
    // Boil tier 1: hot and searing.
    assert!(!gas("buildcraftenergy:fuel_light"));
    assert!(gas("buildcraftenergy:fuel_light_heat_1"));
    assert!(gas("buildcraftenergy:fuel_light_heat_2"));
    assert!(gas("buildcraftenergy:fuel_mixed_light_heat_1"));
    // Boil tier 0: always.
    for heat in ["", "_heat_1", "_heat_2"] {
        assert!(gas(&format!("buildcraftenergy:fuel_gaseous{heat}")));
    }
    assert!(table::is_gas("buildcraftenergy:fuel_gaseous"));
    assert!(!table::is_gas("minecraft:water"));
    assert_eq!(table::by_id("buildcraftenergy:fuel_light_heat_1").unwrap().density(), -400);
    assert_eq!(table::by_id("buildcraftenergy:fuel_light").unwrap().density(), 400);
}

#[test]
fn fire_odds_are_bcce_s() {
    assert_eq!(table::by_id("buildcraftenergy:oil").unwrap().fire(), (10, 40));
    assert_eq!(table::by_id("buildcraftenergy:oil_residue").unwrap().fire(), (0, 0));
    assert_eq!(table::by_id("buildcraftenergy:fuel_dense").unwrap().fire(), (30, 60));
    assert_eq!(table::by_id("buildcraftenergy:fuel_light").unwrap().fire(), (60, 100));
    assert_eq!(table::by_id("buildcraftenergy:fuel_gaseous").unwrap().fire(), (100, 250));
    assert_eq!(table::by_id("buildcraftenergy:spout_oil").unwrap().fire(), (10, 40));
}

#[test]
fn every_world_fluid_has_a_usable_flow_step() {
    for fluid in &table::FLUIDS {
        assert!((1..=7).contains(&fluid.drop_off()), "{}", fluid.id());
        assert!(fluid.tick_delay() >= 1, "{}", fluid.id());
        assert!([300, 400, 500].contains(&fluid.temperature()));
    }
    assert_eq!(table::by_id("buildcraftenergy:oil_residue").unwrap().drop_off(), 2);
    assert_eq!(table::by_id("buildcraftenergy:fuel_light").unwrap().drop_off(), 1);
}

#[test]
fn buckets_and_names_follow_bcce() {
    let oil = table::by_id("buildcraftenergy:oil").unwrap();
    assert_eq!(oil.bucket_id().as_deref(), Some("buildcraftenergy:oil_bucket"));
    assert_eq!(oil.bucket_name_key().as_deref(), Some("item.buildcraftenergy.oil.cool_bucket"));
    assert_eq!(table::by_id("buildcraftenergy:oil_heat_2").unwrap().bucket_name_key().as_deref(), Some("item.buildcraftenergy.oil.searing_bucket"));
    assert_eq!(oil.name_key(), "fluid_type.buildcraftenergy.oil");
    assert_eq!(table::by_id("buildcraftenergy:oil_heat_1").unwrap().name_key(), "fluid_type.buildcraftenergy.oil_heat_1");
    assert_eq!(table::by_id("buildcraftenergy:spout_oil").unwrap().bucket_id(), None);
    assert_eq!(table::by_bucket("buildcraftenergy:fuel_light_heat_1_bucket").map(|fluid| fluid.id()), Some("buildcraftenergy:fuel_light_heat_1".to_owned()));
}

// ---- a tank ------------------------------------------------------------------------------------

#[test]
fn a_tank_fills_what_fits_and_no_more() {
    let mut tank = Tank::new("t", 16_000);
    assert_eq!(tank.fill(&oil(), 20_000, true), 16_000);
    assert_eq!(tank.amount(), 0, "a simulated fill changes nothing");
    assert_eq!(tank.fill(&oil(), 20_000, false), 16_000);
    assert_eq!(tank.amount(), 16_000);
    assert!(tank.is_full());
    assert_eq!(tank.fill(&oil(), 1_000, false), 0, "a full tank takes nothing");
    let mut tank = Tank::new("t", 16_000);
    assert_eq!(tank.fill(&oil(), 5_000, false), 5_000);
    assert_eq!(tank.fill(&oil(), 20_000, true), 11_000);
    assert_eq!(tank.fill(&oil(), 20_000, false), 11_000);
    assert_eq!(tank.amount(), 16_000);
    assert_eq!(tank.take_changes(), 2);
    assert_eq!(tank.take_changes(), 0);
}

#[test]
fn a_tank_holds_one_fluid_with_one_set_of_components() {
    let mut tank = Tank::new("t", 16_000);
    tank.fill(&oil(), 1_000, false);
    assert_eq!(tank.fill(&fuel(), 1_000, false), 0, "another fluid");
    let dosed = FluidId::with_components("buildcraftenergy:oil", "PotionContents { custom: 1 }");
    assert_eq!(tank.fill(&dosed, 1_000, true), 0, "the same fluid with other components");
    assert_eq!(tank.fill(&dosed, 1_000, false), 0);
    assert_eq!(tank.amount(), 1_000);
    let mut tank = Tank::new("t", 16_000);
    tank.fill(&dosed, 1_000, false);
    assert_eq!(tank.fill(&oil(), 1_000, false), 0, "the plain fluid is another fluid to it");
    assert_eq!(tank.drain_fluid(&oil(), 1_000, true), None);
    assert_eq!(tank.drain_fluid(&dosed, 1_000, true), Some((dosed.clone(), 1_000)));
    assert_eq!(tank.amount(), 1_000, "a simulated drain changes nothing");
    assert_eq!(tank.drain_fluid(&dosed, 1_000, false), Some((dosed, 1_000)));
    assert!(tank.is_empty());
    assert_eq!(tank.fluid(), None);
}

#[test]
fn a_filter_keeps_a_fluid_out() {
    let only_oil = |fluid: &FluidId| fluid.id.ends_with(":oil");
    let mut tank = Tank::new("t", 16_000).filtered(only_oil);
    assert_eq!(tank.fill(&fuel(), 1_000, false), 0);
    assert_eq!(tank.fill(&oil(), 1_000, false), 1_000);
    assert!(!tank.is_fluid_valid(&fuel()));
}

#[test]
fn an_input_only_tank_gives_nothing_and_an_output_only_tank_takes_nothing() {
    let mut input = Tank::new("in", 16_000).io(true, false);
    assert_eq!(input.fill(&oil(), 1_000, false), 1_000);
    assert_eq!(input.drain(1_000, false), None);
    assert_eq!(input.drain_fluid(&oil(), 1_000, false), None);
    let anything = |_: &FluidId| true;
    assert_eq!(input.drain_filtered(&anything, 1_000, false), None);
    assert_eq!(input.fill_internal(&oil(), 1_000, false), 1_000, "fill_internal ignores the switch");
    let mut output = Tank::new("out", 16_000).io(false, true);
    assert_eq!(output.fill(&oil(), 1_000, false), 0);
    output.set_fluid(Some((oil(), 5_000)));
    assert_eq!(output.drain(1_000, false), Some((oil(), 1_000)));
}

#[test]
fn a_tank_drains_what_it_has() {
    let mut tank = Tank::new("t", 16_000);
    assert_eq!(tank.drain(1_000, false), None, "an empty tank gives nothing");
    tank.fill(&oil(), 3_000, false);
    assert_eq!(tank.drain(10_000, true), Some((oil(), 3_000)));
    assert_eq!(tank.amount(), 3_000);
    assert_eq!(tank.drain(10_000, false), Some((oil(), 3_000)));
    assert_eq!(tank.amount(), 0);
    assert_eq!(tank.drain(10_000, false), None);
}

#[test]
fn what_was_loaded_is_cut_to_the_capacity_and_the_filter() {
    let mut tank = Tank::new("t", 16_000).filtered(|fluid: &FluidId| fluid.id.ends_with(":oil"));
    tank.set_fluid(Some((oil(), 99_000)));
    tank.normalize_loaded();
    assert_eq!(tank.amount(), 16_000);
    tank.set_fluid(Some((fuel(), 1_000)));
    tank.normalize_loaded();
    assert_eq!(tank.fluid(), None, "a fluid the filter refuses is dropped");
    tank.set_capacity(4_000);
    assert_eq!(tank.amount(), 0);
    let mut tank = Tank::new("t", 16_000);
    tank.set_capacity(8_000);
    tank.set_fluid(Some((oil(), 12_000)));
    tank.set_capacity(4_000);
    assert_eq!(tank.amount(), 4_000);
}

// ---- a tank manager ----------------------------------------------------------------------------

fn machine() -> TankManager<FluidId> {
    TankManager::new(vec![
        Tank::new("a", 8_000),
        Tank::new("in", 8_000).io(true, false),
        Tank::new("out", 8_000).io(false, true),
        Tank::new("b", 8_000),
    ])
}

#[test]
fn filling_goes_through_the_input_only_tanks_first() {
    let mut tanks = machine();
    assert_eq!(tanks.fill(&oil(), 20_000, false), 20_000);
    // 8,000 in "in", then 8,000 in "a", then 4,000 in "b".
    assert_eq!(tanks.get(1).unwrap().amount(), 8_000);
    assert_eq!(tanks.get(0).unwrap().amount(), 8_000);
    assert_eq!(tanks.get(3).unwrap().amount(), 4_000);
    assert_eq!(tanks.get(2).unwrap().amount(), 0);
    assert_eq!(tanks.fill(&oil(), 20_000, true), 4_000, "only the rest of b fits");
}

#[test]
fn draining_goes_through_the_output_only_tanks_first_and_keeps_to_one_fluid() {
    let mut tanks = machine();
    tanks.get_mut(0).unwrap().set_fluid(Some((oil(), 5_000)));
    tanks.get_mut(2).unwrap().set_fluid(Some((oil(), 3_000)));
    tanks.get_mut(3).unwrap().set_fluid(Some((fuel(), 4_000)));
    // "out" first (3,000), then "a" (5,000); "b" holds another fluid and is left alone.
    assert_eq!(tanks.drain(20_000, true), Some((oil(), 8_000)));
    assert_eq!(tanks.get(2).unwrap().amount(), 3_000);
    assert_eq!(tanks.drain(20_000, false), Some((oil(), 8_000)));
    assert_eq!(tanks.get(0).unwrap().amount(), 0);
    assert_eq!(tanks.get(3).unwrap().amount(), 4_000);
    // With "out" and "a" empty, "b" decides: fuel comes out.
    assert_eq!(tanks.drain(20_000, false), Some((fuel(), 4_000)));
}

#[test]
fn draining_a_named_fluid_takes_only_that_fluid() {
    let mut tanks = machine();
    tanks.get_mut(0).unwrap().set_fluid(Some((oil(), 5_000)));
    tanks.get_mut(3).unwrap().set_fluid(Some((fuel(), 4_000)));
    assert_eq!(tanks.drain_fluid(&fuel(), 10_000, false), Some((fuel(), 4_000)));
    assert_eq!(tanks.drain_fluid(&fuel(), 10_000, false), None);
    assert_eq!(tanks.drain_fluid(&oil(), 10_000, false), Some((oil(), 5_000)));
}

#[test]
fn draining_through_a_filter_takes_only_what_it_accepts() {
    let mut tanks = machine();
    tanks.get_mut(0).unwrap().set_fluid(Some((oil(), 5_000)));
    tanks.get_mut(3).unwrap().set_fluid(Some((fuel(), 4_000)));
    let fuels = |fluid: &FluidId| fluid.id.ends_with(":fuel_light");
    let filter: &dyn FluidFilter<FluidId> = &fuels;
    assert_eq!(tanks.drain_filtered(filter, 10_000, false), Some((fuel(), 4_000)));
    assert_eq!(tanks.drain_filtered(filter, 10_000, false), None);
    assert_eq!(tanks.get(0).unwrap().amount(), 5_000);
    let nothing = |_: &FluidId| false;
    let filter: &dyn FluidFilter<FluidId> = &nothing;
    assert_eq!(tanks.drain_filtered(filter, 10_000, false), None);
}

#[test]
fn a_manager_saves_and_loads_by_tank_name() {
    let mut tanks = machine();
    tanks.fill(&oil(), 10_000, false);
    let parts = tanks.to_parts();
    let mut again = machine();
    again.load_parts(&parts);
    assert_eq!(again.to_parts(), parts);
    let mut wrong = machine();
    wrong.load_parts(&[("b".to_owned(), Some(oil()), 1_000)]);
    assert_eq!(wrong.get(3).unwrap().amount(), 1_000, "a part without its name goes by position");
}

// ---- the smoother ------------------------------------------------------------------------------

#[test]
fn the_server_sends_a_changed_tank_no_oftener_than_the_update_rate() {
    let mut server = ServerSmoother::<FluidId>::default();
    let mut sent = 0;
    for now in 0..100 {
        let amount = if now < 50 { 1_000 + now as u32 } else { 1_049 };
        if server.tick(now, Some((&oil(), amount)), DEFAULT_UPDATE_RATE) {
            server.sent(Some((&oil(), amount)));
            sent += 1;
        }
    }
    // Fifty ticks of change at one message every ten ticks, and one for the last change at tick 50.
    assert_eq!(sent, 6);
    let mut server = ServerSmoother::<FluidId>::default();
    assert!(server.tick(0, None, DEFAULT_UPDATE_RATE), "an empty tank is told once");
    server.sent(None);
    assert!(!server.tick(1, None, DEFAULT_UPDATE_RATE));
    assert!(!server.tick(1, Some((&oil(), 5)), DEFAULT_UPDATE_RATE), "a new fluid waits for the rate");
    assert!(server.tick(10, Some((&oil(), 5)), DEFAULT_UPDATE_RATE), "a new fluid is a change");
    server.sent(Some((&oil(), 5)));
    assert!(!server.tick(11, Some((&oil(), 5)), DEFAULT_UPDATE_RATE));
}

#[test]
fn the_client_walks_to_the_target_in_steps_of_the_message_interval() {
    let mut client = ClientSmoother::<FluidId>::default();
    client.message(0, Some(oil()), 0);
    assert_eq!(client.amount, 0, "the first message is the state as it is");
    // Messages ten ticks apart: each tick moves a tenth of what is left.
    client.message(10, Some(oil()), 1_000);
    let mut steps = Vec::new();
    for _ in 0..20 {
        client.tick();
        steps.push(client.amount);
    }
    assert_eq!(steps[0], 100);
    assert_eq!(steps[1], 190);
    assert_eq!(steps[9], 649, "each step is the whole-number tenth of what is left");
    // It keeps taking tenths until less than the interval of ten is left, which then goes at once.
    for _ in 20..120 {
        client.tick();
    }
    assert!(client.settled(), "{:?}", client.amount);
    // Messages one tick apart: all at once.
    let mut client = ClientSmoother::<FluidId>::default();
    client.message(0, Some(oil()), 0);
    client.message(1, Some(oil()), 500);
    client.tick();
    assert_eq!(client.amount, 500);
    // A difference smaller than the interval is taken whole.
    let mut client = ClientSmoother::<FluidId>::default();
    client.message(0, Some(oil()), 1_000);
    client.message(8, Some(oil()), 1_003);
    client.tick();
    assert_eq!(client.amount, 1_003);
}

#[test]
fn the_drawn_amount_is_interpolated_between_two_ticks() {
    let mut client = ClientSmoother::<FluidId>::default();
    client.message(0, Some(oil()), 0);
    client.message(10, Some(oil()), 1_000);
    client.tick();
    let (_, half) = client.for_render(0.5).unwrap();
    assert!((half - 50.0).abs() < 1e-9);
    let (_, whole) = client.for_render(1.0).unwrap();
    assert!((whole - 100.0).abs() < 1e-9);
    let mut empty = ClientSmoother::<FluidId>::default();
    empty.message(0, Some(oil()), 0);
    assert!(empty.for_render(0.5).is_none(), "nothing to draw");
}
