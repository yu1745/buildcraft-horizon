//! The fluid commons on the host: BCCE's table, and the tanks on work package 02's filters.

use crate::fluid::smoothing::{ClientSmoother, DEFAULT_UPDATE_RATE, ServerSmoother};
use crate::fluid::table::Fluid;
use crate::fluid::tank::{AnyFluid, Stack, Tank, TankManager, Validator};
use crate::fluid::{drops, table};
use crate::inventory::filter::{FluidFilter, InvertedFluid, PassThroughFluid, SimpleFluid};
use crate::inventory::fluid::FluidCompat;

/// A fluid by its registered id; no two ids are one type.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Id(String);

impl crate::inventory::fluid::Fluid for Id {
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn same_type(&self, other: &Self) -> bool {
        self == other
    }
}

type C = Option<u32>;

fn id(name: &str) -> Id {
    Id(format!("buildcraftenergy:{name}"))
}

fn stack(fluid: Id, amount: u64) -> Stack<Id, C> {
    Stack { fluid, components: None, amount }
}

/// `FluidCompatRegistry` as `registerFluidCompatibility` leaves it.
fn compat() -> FluidCompat<Id> {
    let mut compat = FluidCompat::new();
    for group in table::compat_groups() {
        let aliases = group.aliases.iter().map(|alias| id(alias)).collect();
        compat.register(&group.tag, id(table::FLUIDS[group.canonical].path().as_str()), aliases, |_: &Id| false);
    }
    compat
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
    assert_eq!(table::FLUIDS[15].id(), "buildcraftenergy:fuel_dense");
    assert_eq!(table::FLUIDS[17].id(), "buildcraftenergy:fuel_dense_heat_2");
    assert_eq!(table::FLUIDS[29].id(), "buildcraftenergy:fuel_gaseous_heat_2");
    assert_eq!(table::FLUIDS[30].id(), "buildcraftenergy:spout_oil");
    assert_eq!(table::by_id("buildcraftenergy:oil_heat_2").map(|fluid| fluid.heat), Some(2));
    assert_eq!(table::by_id("buildcraftenergy:oil_heat_3"), None);
    // A tank, a pump and a bucket take the spout's oil as crude oil; every other id is its own.
    for fluid in table::FLUIDS {
        let id = fluid.id();
        assert_eq!(table::stored_id(&id), if fluid.spout { "buildcraftenergy:oil" } else { &id });
    }
    assert_eq!(table::stored_id("minecraft:water"), "minecraft:water");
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
    let gas = |name: &str| table::by_id(name).unwrap().gas();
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
fn buckets_sprites_and_names_follow_bcce() {
    let oil = table::by_id("buildcraftenergy:oil").unwrap();
    assert_eq!(oil.bucket_id().as_deref(), Some("buildcraftenergy:oil/cool_bucket"));
    assert_eq!(oil.bucket_model().as_deref(), Some("item/oil/cool_bucket"));
    assert_eq!(oil.bucket_name_key().as_deref(), Some("item.buildcraftenergy.oil.cool_bucket"));
    assert_eq!(table::by_id("buildcraftenergy:oil_heat_2").unwrap().bucket_id().as_deref(), Some("buildcraftenergy:oil/searing_bucket"));
    assert_eq!(table::by_id("buildcraftenergy:oil_heat_2").unwrap().bucket_name_key().as_deref(), Some("item.buildcraftenergy.oil.searing_bucket"));
    assert_eq!(oil.name_key(), "fluid_type.buildcraftenergy.oil");
    assert_eq!(table::by_id("buildcraftenergy:oil_heat_1").unwrap().name_key(), "fluid_type.buildcraftenergy.oil_heat_1");
    assert_eq!(oil.still_sprite(), "buildcraftenergy:blocks/fluids/oil/cool_still");
    assert_eq!(oil.flowing_sprite(), "buildcraftenergy:blocks/fluids/oil/cool_flow");
    assert_eq!(
        table::by_id("buildcraftenergy:fuel_gaseous_heat_2").unwrap().still_sprite(),
        "buildcraftenergy:blocks/fluids/fuel_gaseous/searing_still"
    );
    let spout = table::by_id("buildcraftenergy:spout_oil").unwrap();
    assert_eq!(spout.bucket_id(), None);
    assert_eq!(spout.still_sprite(), "buildcraftenergy:blocks/fluids/oil/cool_still");
    assert_eq!(spout.name_key(), "fluid_type.buildcraftenergy.spout_oil");
    assert_eq!(table::by_bucket("buildcraftenergy:fuel_light_heat_1_bucket"), None, "that is not how BCCE names it");
    let mut buckets: Vec<String> = table::FLUIDS.iter().filter_map(|fluid| fluid.bucket_id()).collect();
    buckets.sort();
    assert_eq!(buckets.len(), 30, "a bucket for each of the thirty, none for the spout's oil");
    buckets.dedup();
    assert_eq!(buckets.len(), 30);
}

#[test]
fn the_compat_groups_are_registerfluidcompatibility_s() {
    let groups = table::compat_groups();
    assert_eq!(groups.len(), 31);
    assert_eq!(groups[0].tag, "c:oil");
    assert_eq!(table::FLUIDS[groups[0].canonical].id(), "buildcraftenergy:oil");
    assert_eq!(groups[1].tag, "c:hot_oil");
    assert_eq!(groups[2].tag, "c:searing_oil");
    assert_eq!(groups[3].tag, "c:oil_residue");
    assert_eq!(groups[29].tag, "c:searing_fuel_gaseous");
    let last = &groups[30];
    assert_eq!(last.tag, "c:oil");
    assert_eq!(table::FLUIDS[last.canonical].id(), "buildcraftenergy:oil");
    assert_eq!(last.aliases, &["spout_oil", "spout_oil_flowing"]);
}

// ---- a tank ------------------------------------------------------------------------------------

#[test]
fn a_tank_fills_what_fits_and_no_more() {
    let compat = compat();
    let oil = stack(id("oil"), 0);
    let mut tank = Tank::new("t", 16_000, &compat);
    assert_eq!(tank.fill(&Stack { amount: 20_000, ..oil.clone() }, true), 16_000);
    assert_eq!(tank.amount(), 0, "a simulated fill changes nothing");
    assert_eq!(tank.fill(&Stack { amount: 20_000, ..oil.clone() }, false), 16_000);
    assert_eq!(tank.amount(), 16_000);
    assert!(tank.is_full());
    assert_eq!(tank.fill(&Stack { amount: 1_000, ..oil.clone() }, false), 0, "a full tank takes nothing");
    let mut tank = Tank::new("t", 16_000, &compat);
    assert_eq!(tank.fill(&Stack { amount: 5_000, ..oil.clone() }, false), 5_000);
    assert_eq!(tank.fill(&Stack { amount: 20_000, ..oil.clone() }, true), 11_000);
    assert_eq!(tank.fill(&Stack { amount: 20_000, ..oil.clone() }, false), 11_000);
    assert_eq!(tank.amount(), 16_000);
    assert_eq!(tank.take_changes(), 2);
    assert_eq!(tank.take_changes(), 0);
}

#[test]
fn a_tank_holds_one_fluid_with_one_set_of_components() {
    let compat = compat();
    let mut tank = Tank::new("t", 16_000, &compat);
    tank.fill(&stack(id("oil"), 1_000), false);
    assert_eq!(tank.fill(&stack(id("fuel_light"), 1_000), false), 0, "another fluid");
    let dosed = Stack { fluid: id("oil"), components: Some(7), amount: 0 };
    assert_eq!(tank.fill(&Stack { amount: 1_000, ..dosed.clone() }, true), 0, "the same fluid with other components");
    assert_eq!(tank.fill(&Stack { amount: 1_000, ..dosed.clone() }, false), 0);
    assert_eq!(tank.amount(), 1_000);
    assert!(!tank.is_fluid_valid(&dosed));
    let mut tank = Tank::new("t", 16_000, &compat);
    tank.fill(&Stack { amount: 1_000, ..dosed.clone() }, false);
    assert_eq!(tank.fill(&stack(id("oil"), 1_000), false), 0, "the plain fluid is another fluid to it");
    assert_eq!(tank.drain_fluid(&stack(id("oil"), 1_000), true), None);
    assert_eq!(tank.drain_fluid(&Stack { amount: 1_000, ..dosed.clone() }, true), Some(Stack { amount: 1_000, ..dosed.clone() }));
    assert_eq!(tank.amount(), 1_000, "a simulated drain changes nothing");
    assert_eq!(tank.drain_fluid(&Stack { amount: 1_000, ..dosed.clone() }, false), Some(Stack { amount: 1_000, ..dosed.clone() }));
    assert!(tank.is_empty());
    assert_eq!(tank.fluid(), None);
    assert_eq!(tank.drain_fluid(&Stack { amount: 500, ..dosed }, false), None, "nothing left");
}

#[test]
fn a_filter_keeps_a_fluid_out() {
    let compat = compat();
    let mut tank = Tank::new("t", 16_000, &compat).filtered(Validator(|fluid: &Stack<Id, C>| fluid.fluid.0.ends_with(":oil")));
    assert_eq!(tank.fill(&stack(id("fuel_light"), 1_000), false), 0);
    assert_eq!(tank.fill(&stack(id("oil"), 1_000), false), 1_000);
    assert!(!tank.is_fluid_valid(&stack(id("fuel_light"), 0)));
    // Work package 02's own filter as the validator: only the light fuels.
    let fuels = SimpleFluid::new(Some(stack(id("fuel_light"), 1000)), &compat);
    let mut tank = Tank::new("t", 16_000, &compat).filtered(SimpleFluid::new(Some(stack(id("fuel_light"), 1000)), &compat));
    assert_eq!(tank.fill(&stack(id("oil"), 1_000), false), 0);
    assert_eq!(tank.fill(&stack(id("fuel_light"), 1_000), false), 1_000);
    let _: &dyn FluidFilter<Stack<Id, C>> = &fuels;
}

#[test]
fn an_input_only_tank_gives_nothing_and_an_output_only_tank_takes_nothing() {
    let compat = compat();
    let oil = stack(id("oil"), 0);
    let mut input = Tank::new("in", 16_000, &compat).io(true, false);
    assert_eq!(input.fill(&Stack { amount: 1_000, ..oil.clone() }, false), 1_000);
    assert_eq!(input.drain(1_000, false), None);
    assert_eq!(input.drain_fluid(&Stack { amount: 1_000, ..oil.clone() }, false), None);
    assert_eq!(input.drain_filtered(&AnyFluid, 1_000, false), None);
    assert_eq!(input.fill_internal(&Stack { amount: 1_000, ..oil.clone() }, false), 1_000, "fill_internal ignores the switch");
    let taken = input.drain_internal(500, false).expect("drain_internal ignores the switch");
    assert_eq!(taken.amount, 500);
    let mut output = Tank::new("out", 16_000, &compat).io(false, true);
    assert_eq!(output.fill(&Stack { amount: 1_000, ..oil }, false), 0);
    output.set_fluid(Some(stack(id("oil"), 5_000)));
    assert_eq!(output.drain(1_000, false), Some(stack(id("oil"), 1_000)));
    assert_eq!(output.fill_internal(&stack(id("oil"), 1_000), false), 1_000);
}

#[test]
fn a_tank_drains_what_it_has() {
    let compat = compat();
    let mut tank = Tank::new("t", 16_000, &compat);
    assert_eq!(tank.drain(1_000, false), None, "an empty tank gives nothing");
    tank.fill(&stack(id("oil"), 3_000), false);
    assert_eq!(tank.drain(10_000, true), Some(stack(id("oil"), 3_000)));
    assert_eq!(tank.amount(), 3_000);
    assert_eq!(tank.drain(10_000, false), Some(stack(id("oil"), 3_000)));
    assert_eq!(tank.amount(), 0);
    assert_eq!(tank.drain(10_000, false), None);
    tank.fill(&stack(id("oil"), 100), false);
    assert_eq!(tank.drain(0, false).map(|out| out.amount), Some(0), "BCCE's stack of 0 mB");
}

#[test]
fn the_spout_s_oil_is_the_crude_oil_to_a_tank() {
    let compat = compat();
    let mut tank = Tank::new("t", 16_000, &compat);
    assert_eq!(tank.fill(&stack(id("spout_oil"), 1_000), false), 1_000);
    assert_eq!(tank.fluid().map(|fluid| fluid.fluid.0.as_str()), Some("buildcraftenergy:oil"), "stored under the canonical fluid");
    assert_eq!(tank.fill(&stack(id("oil"), 1_000), false), 1_000);
    assert_eq!(tank.fill(&stack(id("oil_heat_1"), 1_000), false), 0, "hot oil is another fluid");
    assert_eq!(tank.drain_fluid(&stack(id("spout_oil"), 500), false).map(|out| out.amount), Some(500));
    assert!(compat.equivalent_fluids(&id("spout_oil_flowing"), &id("oil")));
    assert!(!compat.equivalent_fluids(&id("oil"), &id("oil_heat_1")));
    assert_eq!(compat.canonical_of(&id("fuel_light_heat_2")).map(|fluid| fluid.0.as_str()), Some("buildcraftenergy:fuel_light_heat_2"));
}

#[test]
fn what_was_loaded_is_cut_to_the_capacity_and_the_filter() {
    let compat = compat();
    let mut tank = Tank::new("t", 16_000, &compat).filtered(Validator(|fluid: &Stack<Id, C>| fluid.fluid.0.ends_with(":oil")));
    tank.set_fluid(Some(stack(id("oil"), 99_000)));
    tank.normalize_loaded();
    assert_eq!(tank.amount(), 16_000);
    tank.set_fluid(Some(stack(id("fuel_light"), 1_000)));
    tank.normalize_loaded();
    assert_eq!(tank.fluid(), None, "a fluid the filter refuses is dropped");
    tank.set_fluid(Some(stack(id("oil"), 0)));
    tank.normalize_loaded();
    assert_eq!(tank.fluid(), None, "nothing in it is nothing");
    tank.set_fluid(Some(stack(id("spout_oil"), 100)));
    assert_eq!(tank.fluid().map(|fluid| fluid.fluid.0.as_str()), Some("buildcraftenergy:oil"), "setFluid canonicalizes");
    assert!(!tank.set_capacity(0), "a capacity must be positive");
    assert_eq!(tank.capacity(), 16_000);
    tank.set_capacity(4_000);
    assert_eq!(tank.amount(), 100);
    let mut tank = Tank::new("t", 16_000, &compat);
    tank.set_capacity(8_000);
    tank.set_fluid(Some(stack(id("oil"), 12_000)));
    tank.set_capacity(4_000);
    assert_eq!(tank.amount(), 4_000);
}

// ---- a tank manager ----------------------------------------------------------------------------

fn machine(compat: &FluidCompat<Id>) -> TankManager<'_, Id, C> {
    TankManager::with(
        compat,
        vec![
            Tank::new("a", 8_000, compat),
            Tank::new("in", 8_000, compat).io(true, false),
            Tank::new("out", 8_000, compat).io(false, true),
            Tank::new("b", 8_000, compat),
        ],
    )
}

#[test]
fn filling_goes_through_the_input_only_tanks_first() {
    let compat = compat();
    let mut tanks = machine(&compat);
    assert_eq!(tanks.fill(&stack(id("oil"), 20_000), false), 20_000);
    // 8,000 in "in", then 8,000 in "a", then 4,000 in "b".
    assert_eq!(tanks.get(1).unwrap().amount(), 8_000);
    assert_eq!(tanks.get(0).unwrap().amount(), 8_000);
    assert_eq!(tanks.get(3).unwrap().amount(), 4_000);
    assert_eq!(tanks.get(2).unwrap().amount(), 0);
    assert_eq!(tanks.fill(&stack(id("oil"), 20_000), true), 4_000, "only the rest of b fits");
}

#[test]
fn draining_goes_through_the_output_only_tanks_first_and_keeps_to_one_fluid() {
    let compat = compat();
    let mut tanks = machine(&compat);
    tanks.get_mut(0).unwrap().set_fluid(Some(stack(id("oil"), 5_000)));
    tanks.get_mut(2).unwrap().set_fluid(Some(stack(id("oil"), 3_000)));
    tanks.get_mut(3).unwrap().set_fluid(Some(stack(id("fuel_light"), 4_000)));
    // "out" first (3,000), then "a" (5,000); "b" holds another fluid and is left alone.
    assert_eq!(tanks.drain(20_000, true), Some(stack(id("oil"), 8_000)));
    assert_eq!(tanks.get(2).unwrap().amount(), 3_000);
    assert_eq!(tanks.drain(20_000, false), Some(stack(id("oil"), 8_000)));
    assert_eq!(tanks.get(0).unwrap().amount(), 0);
    assert_eq!(tanks.get(3).unwrap().amount(), 4_000);
    // With "out" and "a" empty, "b" decides: fuel comes out.
    assert_eq!(tanks.drain(20_000, false), Some(stack(id("fuel_light"), 4_000)));
    assert_eq!(tanks.drain(20_000, false), None);
    // The input-only tank is never drained.
    assert_eq!(tanks.get(1).unwrap().amount(), 0);
}

#[test]
fn draining_a_named_fluid_takes_only_that_fluid() {
    let compat = compat();
    let mut tanks = machine(&compat);
    tanks.get_mut(0).unwrap().set_fluid(Some(stack(id("oil"), 5_000)));
    tanks.get_mut(3).unwrap().set_fluid(Some(stack(id("fuel_light"), 4_000)));
    assert_eq!(tanks.drain_fluid(&stack(id("fuel_light"), 10_000), false), Some(stack(id("fuel_light"), 4_000)));
    assert_eq!(tanks.drain_fluid(&stack(id("fuel_light"), 10_000), false), None);
    assert_eq!(tanks.drain_fluid(&stack(id("oil"), 2_000), false), Some(stack(id("oil"), 2_000)), "no more than the named stack holds");
    assert_eq!(tanks.get(0).unwrap().amount(), 3_000);
}

#[test]
fn draining_through_a_filter_takes_only_what_it_accepts() {
    let compat = compat();
    let mut tanks = machine(&compat);
    tanks.get_mut(0).unwrap().set_fluid(Some(stack(id("oil"), 5_000)));
    tanks.get_mut(3).unwrap().set_fluid(Some(stack(id("fuel_light"), 4_000)));
    let fuels = SimpleFluid::new(Some(stack(id("fuel_light"), 1000)), &compat);
    let filter: &dyn FluidFilter<Stack<Id, C>> = &fuels;
    assert_eq!(tanks.drain_filtered(filter, 10_000, false), Some(stack(id("fuel_light"), 4_000)));
    assert_eq!(tanks.drain_filtered(filter, 10_000, false), None);
    assert_eq!(tanks.get(0).unwrap().amount(), 5_000);
    let not_fuel: &dyn FluidFilter<Stack<Id, C>> = &InvertedFluid { delegate: &fuels };
    assert_eq!(tanks.drain_filtered(not_fuel, 10_000, false), Some(stack(id("oil"), 5_000)));
    let nothing = SimpleFluid::new(None, &compat);
    let nothing: &dyn FluidFilter<Stack<Id, C>> = &nothing;
    assert_eq!(tanks.drain_filtered(nothing, 10_000, false), None, "null matches no tank's fluid");
    let all: &dyn FluidFilter<Stack<Id, C>> = &PassThroughFluid;
    tanks.get_mut(0).unwrap().set_fluid(Some(stack(id("oil"), 5_000)));
    tanks.get_mut(2).unwrap().set_fluid(Some(stack(id("oil"), 5_000)));
    assert_eq!(tanks.drain_filtered(all, 10_000, true), Some(stack(id("oil"), 10_000)), "out and a together");
    assert_eq!(tanks.get(0).unwrap().amount(), 5_000, "asked, not taken");
}

#[test]
fn a_manager_saves_and_loads_by_tank_name() {
    let compat = compat();
    let mut tanks = machine(&compat);
    tanks.fill(&stack(id("spout_oil"), 10_000), false);
    let saved = tanks.save();
    assert_eq!(saved.iter().map(|(_, fluid)| fluid.as_ref().map_or(0, |fluid| fluid.amount)).collect::<Vec<_>>(), vec![2000, 8000, 0, 0], "8,000 into the input-only tank, the rest into a");
    let mut again = machine(&compat);
    again.load(&saved);
    assert_eq!(again.save(), saved);
    again.get_mut(1).unwrap().set_fluid(Some(stack(id("oil"), 1_000)));
    let mut wrong = machine(&compat);
    wrong.load(&[("b".to_owned(), Some(stack(id("oil"), 1_000)))]);
    assert_eq!(wrong.get(3).unwrap().amount(), 1_000, "a tank without its part is empty");
    assert_eq!(wrong.get(1).unwrap().amount(), 0);
}

// ---- the smoother ------------------------------------------------------------------------------

#[test]
fn the_server_sends_a_changed_tank_no_oftener_than_the_update_rate() {
    let mut server = ServerSmoother::<Id>::default();
    let mut sent = 0;
    for now in 0..100 {
        let amount = if now < 50 { 1_000 + now as u32 } else { 1_049 };
        if server.tick(now, Some((&id("oil"), amount)), DEFAULT_UPDATE_RATE) {
            server.sent(Some((&id("oil"), amount)));
            sent += 1;
        }
    }
    // Fifty ticks of change at one message every ten ticks, and one for the last change at tick 50.
    assert_eq!(sent, 6);
    let mut server = ServerSmoother::<Id>::default();
    assert!(server.tick(0, None, DEFAULT_UPDATE_RATE), "an empty tank is told once");
    server.sent(None);
    assert!(!server.tick(1, None, DEFAULT_UPDATE_RATE));
    assert!(!server.tick(1, Some((&id("oil"), 5)), DEFAULT_UPDATE_RATE), "a new fluid waits for the rate");
    assert!(server.tick(10, Some((&id("oil"), 5)), DEFAULT_UPDATE_RATE), "a new fluid is a change");
    server.sent(Some((&id("oil"), 5)));
    assert!(!server.tick(11, Some((&id("oil"), 5)), DEFAULT_UPDATE_RATE));
}

#[test]
fn the_client_walks_to_the_target_in_steps_of_the_message_interval() {
    let mut client = ClientSmoother::<Id>::default();
    client.message(0, Some(id("oil")), 0);
    assert_eq!(client.amount, 0, "the first message is the state as it is");
    // Messages ten ticks apart: each tick moves a tenth of what is left.
    client.message(10, Some(id("oil")), 1_000);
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
    let mut client = ClientSmoother::<Id>::default();
    client.message(0, Some(id("oil")), 0);
    client.message(1, Some(id("oil")), 500);
    client.tick();
    assert_eq!(client.amount, 500);
    // A difference smaller than the interval is taken whole.
    let mut client = ClientSmoother::<Id>::default();
    client.message(0, Some(id("oil")), 1_000);
    client.message(8, Some(id("oil")), 1_003);
    client.tick();
    assert_eq!(client.amount, 1_003);
}

#[test]
fn the_drawn_amount_is_interpolated_between_two_ticks() {
    let mut client = ClientSmoother::<Id>::default();
    client.message(0, Some(id("oil")), 0);
    client.message(10, Some(id("oil")), 1_000);
    client.tick();
    let (_, half) = client.for_render(0.5).unwrap();
    assert!((half - 50.0).abs() < 1e-9);
    let (_, whole) = client.for_render(1.0).unwrap();
    assert!((whole - 100.0).abs() < 1e-9);
    let mut empty = ClientSmoother::<Id>::default();
    empty.message(0, Some(id("oil")), 0);
    assert!(empty.for_render(0.5).is_none(), "nothing to draw");
}

#[test]
fn every_drop_is_a_shard_and_every_millibucket_is_in_a_drop() {
    for amount in [0u64, 1, 499, 500, 501, 999, 1_000, 16_000, 31_500, 100_000, u64::MAX / 8] {
        let shards = drops::shard_amounts(amount);
        assert_eq!(drops::total(&shards), amount, "{amount}");
        assert!(shards.len() <= drops::MAX_SHARDS, "{amount}");
        assert!(shards.iter().all(|shard| *shard > 0), "{amount}");
    }
}
