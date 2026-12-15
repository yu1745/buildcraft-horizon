//! Host tests of work package 24's pure laser, recipe and table logic.

#[path = "../src/silicon/laser.rs"]
mod laser;
#[path = "../src/silicon/recipe.rs"]
mod recipe;
#[path = "../src/silicon/table.rs"]
mod table;
#[path = "../src/silicon/table_base.rs"]
mod table_base;

use laser::{AverageLong, SafeTimeTracker};
use recipe::{Ingredient, RecipeDef, ResultSpec, StackView, consume, possible_in_slots};
use table::{RecipeState, TableState};

fn stack(item: &str, count: u32) -> Option<StackView> {
    Some(StackView { item: item.to_owned(), count, nbt: None })
}

fn recipe(id: &str, energy: i64, inputs: &[(&str, u32)], output: &str, count: u32) -> RecipeDef {
    RecipeDef {
        id: id.to_owned(),
        energy,
        ingredients: inputs
            .iter()
            .map(|(item, count)| Ingredient::Item { item: (*item).to_owned(), count: *count })
            .collect(),
        result: ResultSpec { item: output.to_owned(), count, nbt: None },
    }
}

#[test]
fn ramp_reaches_full_at_half_the_buffer() {
    let capacity = laser::BATTERY_CAPACITY;
    assert_eq!(laser::ramped_power(laser::MAX_OUTPUT_PER_TICK, 0, capacity, 0.5), 80_000);
    assert_eq!(
        laser::ramped_power(laser::MAX_OUTPUT_PER_TICK, capacity / 2, capacity, 0.5),
        laser::MAX_OUTPUT_PER_TICK
    );
    assert_eq!(
        laser::ramped_power(laser::MAX_OUTPUT_PER_TICK, capacity / 4, capacity, 0.5),
        laser::MAX_OUTPUT_PER_TICK * (capacity / 4 + laser::MAX_OUTPUT_PER_TICK) / (capacity / 2)
    );
}

#[test]
fn average_long_uses_bcce_ring_and_signed_word_storage() {
    let mut average = AverageLong::new(3);
    average.push(30);
    average.tick();
    average.push(60);
    average.tick();
    average.push(90);
    average.tick();
    assert_eq!(average.get_average_long(), 60);
    let words = average.write_to_ints();
    let mut restored = AverageLong::new(3);
    restored.read_from_ints(&words);
    assert_eq!(restored.get_average_long(), 60);
    assert_eq!(restored.get_average(), 60.0);
}

#[test]
fn laser_snapshot_keeps_partial_tick_and_ring_position() {
    let mut average = AverageLong::new(laser::AVERAGE_WINDOW);
    for _ in 0..117 {
        average.tick_value(laser::MAX_OUTPUT_PER_TICK);
    }
    average.tick_value(75);
    average.push(37);
    let saved = average.laser_snapshot();
    assert_eq!(saved.len(), 5);
    let mut restored = AverageLong::new(laser::AVERAGE_WINDOW);
    restored.restore_laser(&saved);
    for _ in 0..=laser::AVERAGE_WINDOW {
        average.tick();
        restored.tick();
        assert_eq!(average.write_to_ints(), restored.write_to_ints());
        assert_eq!(average.get_average_long(), restored.get_average_long());
    }
}

#[test]
fn safe_time_tracker_first_mark_and_random_delay() {
    let mut tracker = SafeTimeTracker::with_random(10, 20);
    assert!(tracker.mark_time_if_delay(100, 7));
    assert!(!tracker.mark_time_if_delay(109, 0));
    assert!(tracker.mark_time_if_delay(110 + 7, 0));
    let mut fixed = SafeTimeTracker::new(10);
    assert!(fixed.mark_time_if_delay(50, 0));
    assert!(!fixed.mark_time_if_delay(59, 0));
    assert!(fixed.mark_time_if_delay(60, 0));
}

#[test]
fn cone_and_path_follow_bcce_geometry() {
    let cone = laser::square_cone([0, 0, 0], 5, 2); // east
    assert_eq!(cone.len(), 1 + 9);
    assert_eq!(cone[0], [1, 0, 0]);
    assert!(cone.contains(&[2, -1, -1]));
    assert!(cone.contains(&[2, 1, 1]));
    let path = laser::path_on([0, 0, 0], [3, 0, 0]);
    assert_eq!(path, vec![[1, 0, 0], [2, 0, 0], [3, 0, 0]]);
    let path = laser::path_on([0, 0, 0], [2, 1, 0]);
    assert_eq!(path.last(), Some(&[2, 1, 0]));
    assert!(!path.contains(&[0, 0, 0]));
}

#[test]
fn power_bands_and_rescan_conditions_match_render_laser() {
    assert_eq!(laser::power_index(0, 6_400_000), None);
    assert_eq!(laser::power_index(100_000, 6_400_000), Some(0));
    assert_eq!(laser::power_index(2_000_000, 6_400_000), Some(1));
    assert_eq!(laser::power_index(4_100_000, 6_400_000), Some(2));
    assert_eq!(laser::power_index(6_200_000, 6_400_000), Some(3));
    assert_eq!(laser::power_index(9_000_000, 6_400_000), Some(3));
    assert!(laser::should_rescan(i64::MIN, 0, false, 100, 0, [0, 0, 0]));
    assert!(!laser::should_rescan(100, 0, false, 101, 0, [0, 0, 0]));
    assert!(laser::should_rescan(100, 0, false, 101, 1, [0, 0, 0]));
    // (0 + BlockPos.asLong(0,0,0)) % 100 == 0 triggers periodic rescan.
    assert!(laser::should_rescan(100, 0, false, 0, 0, [0, 0, 0]));
}

#[test]
fn discovery_is_single_slot_but_consumption_accumulates_across_slots() {
    let recipe = recipe("x", 10, &[("stone", 4)], "slab", 1);
    let split = vec![stack("stone", 2), stack("stone", 2)];
    assert!(!possible_in_slots(&recipe, &split));
    assert!(consume(&recipe, &mut split.clone(), true, false));
    let single = vec![stack("stone", 4)];
    assert!(possible_in_slots(&recipe, &single));
    let mut slots = vec![stack("stone", 3), stack("stone", 1)];
    assert!(consume(&recipe, &mut slots, false, false));
    assert!(slots.iter().flatten().next().is_none());
}

#[test]
fn table_states_activate_and_rotate() {
    let a = recipe("a", 10, &[("a", 1)], "out_a", 1);
    let b = recipe("b", 20, &[("b", 1)], "out_b", 1);
    let slots = vec![stack("a", 1), stack("b", 1)];
    let mut state = TableState::new();
    assert!(state.discover(&[a.clone(), b.clone()], &slots));
    state.refresh(&slots, true);
    assert_eq!(state.target(), 0);
    state.entries[0].state = RecipeState::Saved;
    state.entries[1].state = RecipeState::Saved;
    state.refresh(&slots, true);
    assert_eq!(state.target(), 10);
    assert_eq!(state.active().unwrap().recipe.id, "a");
    assert!(state.activate_next());
    assert_eq!(state.target(), 20);
    assert_eq!(state.active().unwrap().recipe.id, "b");
    let empty = vec![None, None];
    state.refresh(&empty, true);
    assert_eq!(state.target(), 0);
    assert!(state.entries.iter().all(|entry| entry.state == RecipeState::Saved));
    let tag = Ingredient::Tag {
        tag: "minecraft:stone_tool_materials".into(),
        count: 1,
        members: vec!["minecraft:cobblestone".into(), "minecraft:stone".into()],
    };
    assert!(recipe::matches_ingredient(&tag, &StackView {
        item: "minecraft:stone".into(),
        count: 1,
        nbt: None,
    }));
    assert!(!recipe::matches_ingredient(&tag, &StackView {
        item: "minecraft:dirt".into(),
        count: 1,
        nbt: None,
    }));
    let strict = Ingredient::StrictNbt {
        item: "buildcraftsilicon:plug/gate".into(),
        count: 1,
        nbt: "{gate:{logic:0b,material:1b,modifier:0b}}".into(),
        components: Some("gate0".into()),
    };
    assert!(recipe::matches_ingredient(&strict, &StackView {
        item: "buildcraftsilicon:plug/gate".into(),
        count: 1,
        nbt: Some("gate0".into()),
    }));
    assert!(!recipe::matches_ingredient(&strict, &StackView {
        item: "buildcraftsilicon:plug/gate".into(),
        count: 1,
        nbt: Some("gate1".into()),
    }));
}

#[test]
fn reload_preserves_selected_outputs_and_refreshes_costs() {
    let mut table = TableState::new();
    let slots = [stack("glass", 3)];
    let mut lens = recipe("lens", 500, &[("glass", 1)], "white", 1);
    let facade = recipe("facade", 64, &[("glass", 1)], "cover", 6);
    let removed = recipe("old", 20, &[("glass", 1)], "old_item", 1);
    table.discover(&[lens.clone(), facade.clone(), removed], &slots);
    assert!(table.toggle_saved("lens"));
    table.refresh(&slots, true);
    assert_eq!(table.target(), 500);
    lens.energy = 750;
    assert!(table.reload(&[lens.clone()], "facade"));
    assert_eq!(table.target(), 750);
    assert_eq!(table.entries.len(), 2);
    assert!(table.position(&facade).is_some());
    lens.result.item = "blue".into();
    assert!(table.reload(&[lens], "facade"));
    assert_eq!(table.target(), 0);
    assert_eq!(table.entries.len(), 1);
}

#[test]
fn laser_table_base_matches_the_port_and_ledger_rounding() {
    let mut base = table_base::LaserTableBase::new();
    base.set_target(10_000_000);
    assert_eq!(base.requested(), 10_000_000);
    assert_eq!(base.receive(4_000_000), 4_000_000);
    assert_eq!(base.power, 4_000_000);
    assert_eq!(base.capacity(), 10_000_000);
    assert_eq!(base.requested(), 6_000_000);
    assert_eq!(base.receive(9_000_000), 6_000_000);
    assert_eq!(base.power, 10_000_000);
    base.average.clear();
    for _ in 0..table_base::AVERAGE_WINDOW {
        base.average.push(160_000);
        base.average.tick();
    }
    assert_eq!(base.average.get_average(), 160_000.0);
    assert_eq!(base.ledger_average(), 2);
    assert_eq!(base.ledger_average_micro(), 200_000);
    base.set_target(0);
    base.tick();
    assert_eq!(base.power, 0);
    assert_eq!(base.average.get_average_long(), 0);
}

#[path = "../src/silicon/tables/logic.rs"]
mod machines;

#[path = "../src/silicon/json.rs"]
mod json;
#[allow(dead_code)]
#[path = "config_runtime.rs"]
mod config;

#[test]
fn configured_assembly_cost_scales_once_after_recipe_selection() {
    config::apply("buildcraft:balance/machine/use_config=true\n\
        buildcraft:balance/machine/buildcraftsilicon/assembly_table/energy_cost_multiplier=1.5");
    let mut table = TableState::new();
    let slots = [stack("glass", 3)];
    table.discover(&[recipe("lens", 501, &[("glass", 1)], "white", 1)], &slots);
    assert!(table.toggle_saved("lens"));
    table.refresh(&slots, true);
    assert_eq!(table.target(), 752);
    assert_eq!(table.active().unwrap().recipe.energy, 501);
}
