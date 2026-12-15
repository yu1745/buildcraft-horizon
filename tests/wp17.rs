//! Host tests of work package 17's pure rules: recipe data/matching, distiller energy and
//! progress/refund, heat-exchanger chains, integer flow balance and warm-up.

#[path = "../src/factory/recipe/mod.rs"]
mod recipe;
#[path = "../src/factory/distiller/logic.rs"]
mod distiller;
#[path = "../src/factory/heat_exchange/logic.rs"]
mod heat_exchange;

#[test]
fn all_imported_recipes_match_their_fluid_and_energy_balances() {
    use distiller::*;
    use recipe::{Industry, RecipeSet};
    let distill = include_str!("../data/buildcraftfactory/refinery/recipe/distiller.json");
    let heat = include_str!("../data/buildcraftfactory/refinery/recipe/heat_exchange.json");
    let registered = |id: &str| !id.starts_with("forestry:");
    let set = RecipeSet::new(
        recipe::parse_distiller(distill, Industry::Modern, registered).unwrap(),
        recipe::parse_heat_exchange(heat, Industry::Modern, registered).unwrap(),
    );
    assert_eq!((set.distiller.len(), set.disabled_distill().count()), (15, 5));
    assert_eq!((set.heat.len(), set.disabled_heat().count()), (42, 0));
    for row in &set.heat {
        let found = match row.kind {
            recipe::HeatKind::Cooling => set.find_cooling(&row.input.fluid),
            recipe::HeatKind::Heating => set.find_heating(&row.input.fluid),
        };
        assert_eq!(found.unwrap().id, row.id);
    }
    for row in set.distiller.iter().filter(|row| row.enabled) {
        let (found, identity) = set.distill_match(&row.input.fluid).unwrap();
        assert_eq!(found.id, row.id);
        assert_eq!(identity, row.identity());
        let job = DistillJob {
            key: identity,
            input_fluid: &found.input.fluid,
            input_mb: found.input.mb,
            gas: found.gas.as_ref().map(|gas| (gas.fluid.as_str(), gas.mb)),
            liquid: found.liquid.as_ref().map(|liquid| (liquid.fluid.as_str(), liquid.mb)),
            power_required: found.power_micro_mj,
        };
        let empty = TankView { capacity: TANK_CAPACITY, ..Default::default() };
        let input = TankView { fluid: Some(&row.input.fluid), amount: row.input.mb, ..empty };
        let mut state = DistillerState { battery: BATTERY_CAPACITY, ..Default::default() };
        let ticks = (row.power_micro_mj + MAX_MJ_PER_TICK - 1) / MAX_MJ_PER_TICK;
        for elapsed in 1..=ticks {
            let result = tick(&mut state, input, empty, empty, Some(&job), BATTERY_CAPACITY,
                              MAX_MJ_PER_TICK, FULL_POWER_BUFFER_FRACTION, 1.0);
            assert_eq!(result.completed, elapsed == ticks, "{}", row.id);
            if result.completed {
                assert_eq!(result.input_after, 0);
                assert_eq!(result.gas_after, row.gas.as_ref().unwrap().mb);
                assert_eq!(result.liquid_after, row.liquid.as_ref().unwrap().mb);
                assert_eq!(BATTERY_CAPACITY - state.battery - state.distill_power - state.pending_refund,
                           row.power_micro_mj);
            }
        }
    }
}

#[allow(dead_code)]
#[path = "config_runtime.rs"]
mod config;
