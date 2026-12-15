//! Host tests of the engine simulation and the client's piston animation.

#[path = "../src/energy/engine.rs"]
mod engine;
#[path = "../src/mj.rs"]
mod mj;
#[path = "../src/energy/piston.rs"]
mod piston;

use engine::{Battery, Engine, Fuel, Kind, Nothing, OIL, Stage, Supply, Tanks};
use mj::MICRO;

/// `Direction`'s step vectors, in its order (down, up, north, south, west, east).
const NORMALS: [[f32; 3]; 6] = [[0.0, -1.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
use piston::{PistonAnimation, facing_matrix, head_offset, render_progress};

const TANK: i32 = 10_000;

fn run(engine: &mut Engine, ticks: usize, powered: bool, supply: &mut dyn Supply, receiver: &mut dyn engine::Receiver) {
    for tick in 0..ticks {
        engine.tick(powered, tick as i64, 1.0, supply, receiver);
    }
}

/// An oil tank and a water tank, in milli buckets; 0 leaves the tank empty.
fn tanks(fuel: i32, coolant: i32) -> Tanks {
    Tanks {
        fuel: (fuel > 0).then_some((&OIL, fuel)),
        coolant,
        ..Tanks::default()
    }
}

fn burning_oil(coolant: i32) -> Engine {
    let mut engine = Engine::new(Kind::Combustion);
    let mut supply = tanks(TANK, coolant);
    // Oil heats it by 0.0069 degrees a tick: 12,000 ticks take it past the 100 it is held at.
    run(&mut engine, 12_000, true, &mut supply, &mut Battery::new(1_000_000, 1_000_000, false));
    engine
}

#[test]
fn stages_and_piston_speeds_follow_the_heat() {
    let mut engine = Engine::new(Kind::Stirling);
    for (heat, stage, level) in [
        (20.0, Stage::Blue, 0.0),
        (58.0, Stage::Blue, 0.1652),
        (80.0, Stage::Green, 0.2609),
        (125.0, Stage::Green, 0.4565),
        (180.0, Stage::Yellow, 0.6957),
        (200.0, Stage::Red, 0.7826),
        (220.0, Stage::Overheat, 0.8696),
    ] {
        engine.heat = heat;
        assert_eq!(engine.compute_stage(), stage, "{heat}");
        assert!((engine.heat_level() - level).abs() < 1e-3, "{heat}");
    }
    // The stages change at 77.5, 135, 192.5 and 215.5 degrees.
    engine.heat = 135.0;
    assert!((engine.piston_speed() - 0.08).abs() < 1e-6, "half heat is 0.08");
    let mut redstone = Engine::new(Kind::Redstone);
    redstone.heat = 135.0;
    assert!((redstone.piston_speed() - 0.04).abs() < 1e-6, "a redstone engine runs at half");
    redstone.heat = 20.0;
    assert_eq!(redstone.piston_speed(), 0.005, "half of the slowest any engine goes");
    let mut combustion = Engine::new(Kind::Combustion);
    for (stage, speed) in [
        (Stage::Blue, 0.04),
        (Stage::Green, 0.05),
        (Stage::Yellow, 0.06),
        (Stage::Red, 0.07),
        (Stage::Overheat, 0.0),
    ] {
        combustion.stage = stage;
        assert_eq!(combustion.piston_speed(), speed);
    }
}

#[test]
fn a_redstone_engine_heats_to_its_cap_and_pulses_a_wooden_pipe() {
    let mut engine = Engine::new(Kind::Redstone);
    let mut supply = Tanks::default();
    let mut pipe = Battery::new(100, 10_000, true);
    let mut hottest = 0.0_f64;
    let mut seen = [false; 5];
    for tick in 0..4000 {
        engine.tick(true, tick, 1.0, &mut supply, &mut pipe);
        hottest = hottest.max(engine.heat);
        seen[engine.stage as usize] = true;
        assert!(!engine.exploded);
    }
    // 4 degrees every 16 ticks while under 80 % of the range, so it stops at about 200.
    assert!(hottest > 190.0 && hottest < 210.0, "{hottest}");
    assert_eq!(engine.compute_stage(), Stage::Red);
    assert!(!seen[4], "a redstone engine never overheats");
    assert_eq!(engine.max_power(), MICRO);
    assert_eq!(engine.stats.generated, engine.stats.pushed + engine.power, "no MJ is lost or made");
    assert!(pipe.stored > 0);
    assert_eq!(pipe.stored, engine.stats.pushed, "the wooden pipe got everything pushed");
    // One push at the piston's midpoint per stroke, and never more than a stroke's 1 MJ.
    assert!(pipe.pushes > 100, "{}", pipe.pushes);
    assert!(pipe.stored as f64 / pipe.pushes as f64 <= MICRO as f64);
}

#[test]
fn an_unpowered_engine_loses_its_buffer() {
    let mut engine = Engine::new(Kind::Stirling);
    engine.power = 5 * MICRO;
    let mut supply = Tanks::default();
    for tick in 0..3 {
        engine.tick(false, tick, 1.0, &mut supply, &mut Nothing);
    }
    assert_eq!(engine.power, 5 * MICRO - 3 * MICRO - 3, "one MJ a tick, then the base class's microMJ");
    for tick in 3..12 {
        engine.tick(false, tick, 1.0, &mut supply, &mut Nothing);
    }
    assert_eq!(engine.power, 0, "the buffer is below one MJ and empties");
}

#[test]
fn a_stirling_engine_shuts_down_when_hot_and_only_explodes_if_told_to() {
    // A receiver with no room fills the buffer, and the buffer's level is the heat.
    let mut engine = Engine::new(Kind::Stirling);
    let mut supply = Tanks {
        items: 64,
        item_burn_time: 1600,
        ..Tanks::default()
    };
    let mut full = Battery::new(10, 0, false);
    let mut made_while_hot = 0;
    let mut first_overheat = None;
    for tick in 0..20_000 {
        let before = engine.stats.generated;
        engine.tick(true, tick, 1.0, &mut supply, &mut full);
        if engine.stage == Stage::Overheat {
            first_overheat.get_or_insert(tick);
            made_while_hot += engine.stats.generated - before;
        }
        assert!(!engine.exploded, "off by default: `enableStirlingEngineExplosion = false`");
    }
    let first = first_overheat.expect("it overheats");
    assert_eq!(made_while_hot, 0, "an overheated Stirling engine makes nothing");
    assert_eq!(engine.output, 0);
    // It makes nothing from 215.5 degrees on (85 % of the range), and a third of a MJ below
    // that, so it hovers just over the line with its piston at 85 % speed.
    assert!(engine.heat >= 215.5 && engine.heat < 216.0, "{}", engine.heat);
    assert!((engine.piston_speed() - 0.16 * 0.85).abs() < 0.002, "{}", engine.piston_speed());
    assert!(supply.items < 64, "it burned fuel until it was hot");
    assert!(first < 20_000, "{first}");

    // The same engine with the explosion enabled blows up on its first overheated tick.
    let mut engine = Engine::new(Kind::Stirling);
    engine.stirling_explodes = true;
    let mut supply = Tanks {
        items: 64,
        item_burn_time: 1600,
        ..Tanks::default()
    };
    let mut full = Battery::new(10, 0, false);
    let mut tick = 0;
    while !engine.exploded && tick < 20_000 {
        engine.tick(true, tick, 1.0, &mut supply, &mut full);
        tick += 1;
    }
    assert!(engine.exploded, "at tick {tick}");
    assert_eq!(engine.stage, Stage::Overheat);
    assert_eq!(engine.explosion_range(), 2.0);
    assert!(engine.block_damage);
}

#[test]
fn a_stirling_engine_draining_freely_stays_cool_and_makes_about_1_mj_a_tick() {
    let mut engine = Engine::new(Kind::Stirling);
    let mut supply = Tanks {
        items: 64,
        item_burn_time: 1600,
        ..Tanks::default()
    };
    let mut drain = Battery::new(1_000_000, 1_000_000, false);
    let mut seen = [false; 5];
    for tick in 0..4000 {
        engine.tick(true, tick, 1.0, &mut supply, &mut drain);
        seen[engine.stage as usize] = true;
    }
    assert!(!seen[4] && !seen[3], "{seen:?}");
    assert_eq!(engine.output, MICRO, "{}", engine.output);
    assert_eq!(supply.items, 61, "two and a half items of 1600 ticks are gone");
    let burned = (64 - supply.items - 1) * 1600 + (1600 - engine.burn_time);
    assert!((3990..=4010).contains(&burned), "{burned} ticks of burn in 4000 ticks");
    let per_tick = drain.stored as f64 / 4000.0 / MICRO as f64;
    assert!((0.95..=1.0).contains(&per_tick), "{per_tick}");
    assert_eq!(engine.stats.generated, engine.stats.pushed + engine.power);
    assert!(engine.heat < 40.0, "a cool engine: {}", engine.heat);
}

#[test]
fn a_combustion_engine_without_coolant_explodes_and_with_it_survives() {
    let mut engine = Engine::new(Kind::Combustion);
    let mut supply = tanks(TANK, 0);
    let mut drain = Battery::new(1_000_000, 1_000_000, false);
    let mut tick = 0;
    while !engine.exploded && tick < 100_000 {
        engine.tick(true, tick, 1.0, &mut supply, &mut drain);
        tick += 1;
    }
    assert!(engine.exploded, "no coolant: it overheats and blows up");
    // Oil adds 0.0069 degrees a tick: (215.5 - 20) / 0.0069 is about 28,300 ticks.
    assert!((28_000..28_600).contains(&tick), "{tick}");
    assert!(supply.coolant_taken == 0 && supply.fuel.is_some(), "it still has most of its oil");
    assert_eq!(engine.explosion_range(), 4.0);
    assert_eq!(engine.max_power_extracted(), 500 * MICRO);

    let mut engine = Engine::new(Kind::Combustion);
    // Water for the whole run: 3 milli buckets a tick once it is at 100 degrees.
    let mut supply = tanks(TANK, 200_000);
    let mut drain = Battery::new(100_000_000, 1_000_000, false);
    let mut seen = [false; 5];
    for tick in 0..40_000 {
        engine.tick(true, tick, 1.0, &mut supply, &mut drain);
        seen[engine.stage as usize] = true;
        assert!(!engine.exploded);
    }
    assert!(seen[1], "{seen:?}: water holds it between 20 and 100 degrees");
    assert!(!seen[3] && !seen[4], "{seen:?}");
    assert!(supply.coolant_taken > 100, "{}", supply.coolant_taken);
    assert!(supply.coolant_taken <= 40 * 40_000);
    // Oil is 3 MJ a tick; what it made is in the drain or the buffer.
    assert_eq!(engine.stats.generated, engine.stats.pushed + engine.power);
    let made = drain.stored as f64 / 40_000.0 / MICRO as f64;
    assert!((2.9..=3.0).contains(&made), "{made}");
}

#[test]
fn a_combustion_engine_takes_a_penalty_pause_when_the_signal_drops() {
    let mut engine = burning_oil(TANK);
    let mut supply = tanks(TANK, TANK);
    let heat = engine.heat;
    assert!(heat > 20.0, "it is burning: {heat}");
    let mut drain = Battery::new(1_000_000, 1_000_000, false);
    let fuel_before = supply.fuel;
    let mut resumed = None;
    for tick in 0..5000 {
        engine.tick(false, tick, 1.0, &mut supply, &mut drain);
        assert_eq!(engine.output, 0, "it makes nothing without a signal");
        assert_eq!(supply.fuel, fuel_before, "and burns no fuel");
        if tick >= 60 {
            // The stroke under way runs on; no new one starts.
            assert!(!engine.pumping, "{tick}");
        }
        if engine.penalty_cooling == 0 {
            resumed.get_or_insert(tick);
        } else {
            assert!(resumed.is_none(), "the penalty counts down once, at {tick}");
        }
    }
    // The penalty only counts down once the engine is back at minimum heat: 80 degrees of
    // cooling, by 40 milli buckets a tick and then by the passive 0.05 a tick, then ten ticks.
    let resumed = resumed.expect("the penalty ends");
    assert!((1000..=1300).contains(&resumed), "{resumed}");
    assert!(supply.coolant_taken > 9_900, "{}", supply.coolant_taken);
    assert_eq!(engine.heat, 20.0);
    // Powered again it burns at once: the penalty is spent.
    let before = engine.stats.generated;
    engine.tick(true, 5000, 1.0, &mut supply, &mut drain);
    assert_eq!(engine.output, 3 * MICRO, "{}", engine.output);
    assert_eq!(engine.stats.generated - before, 3 * MICRO);
}

#[test]
fn a_combustion_engine_pays_each_milli_bucket_exactly_once() {
    let mut engine = Engine::new(Kind::Combustion);
    let mut supply = tanks(1, 0);
    let mut drain = Battery::new(1_000_000, 1_000_000, false);
    for tick in 0..10 {
        engine.tick(true, tick, 1.0, &mut supply, &mut drain);
    }
    assert!(supply.fuel.is_none(), "one milli bucket is gone");
    // One milli bucket of oil is exactly 10 ticks at 3 MJ.
    let made = engine.stats.generated;
    assert_eq!(made, 30 * MICRO, "{made}");
    assert_eq!(engine.stats.pushed + engine.power, made);
    for tick in 10..20 {
        engine.tick(true, tick, 1.0, &mut supply, &mut drain);
    }
    assert_eq!(engine.stats.generated, made, "no fuel, no MJ");
    assert_eq!(engine.output, 0);
}

/// `TileEngineIron_BC8.burn`, written out again from the Java so the Rust copy has something
/// independent to be held against: fuel paid for whole and fractional ticks, a change of fuel
/// mid-burn, and the fractional residue debt it leaves.
struct ReferenceBurn {
    paid: f64,
    active_power: i64,
    active_heat: i64,
    residue: f64,
    residue_tank: i32,
}

impl ReferenceBurn {
    fn flush(&mut self) -> bool {
        if self.residue < 1.0 {
            return true;
        }
        let free = 10_000 - self.residue_tank;
        if free <= 0 {
            return false;
        }
        let whole = (self.residue.floor() as i32).min(free);
        if whole <= 0 {
            return true;
        }
        self.residue_tank += whole;
        self.residue -= f64::from(whole);
        self.residue < 1.0
    }

    /// One tick: the size of the MJ it makes and the heat that MJ adds.
    fn tick(&mut self, fuel: &mut Option<(&'static Fuel, i32)>) -> (i64, f64) {
        let mut tick_remaining: f64 = 1.0;
        let mut generated: f64 = 0.0;
        let mut generated_heat: f64 = 0.0;
        if self.paid > 0.0 {
            let used = tick_remaining.min(self.paid);
            generated += used * self.active_power as f64;
            generated_heat += used * self.active_heat as f64;
            self.paid -= used;
            tick_remaining -= used;
        }
        while tick_remaining > 1.0e-9 {
            let Some((next, held)) = *fuel else { break };
            if held <= 0 {
                break;
            }
            if next.residue_per_bucket > 0 {
                self.flush();
                let produced = f64::from(next.residue_per_bucket) / 1000.0;
                let needed = (self.residue + produced + 1.0e-9).floor() as i32;
                if needed > 10_000 - self.residue_tank {
                    break;
                }
            }
            *fuel = (held > 1).then_some((next, held - 1));
            self.active_power = next.power_per_tick;
            self.active_heat = next.heat_per_tick;
            let per_mb = f64::from(next.ticks_per_bucket) / 1000.0;
            if next.residue_per_bucket > 0 {
                self.residue += f64::from(next.residue_per_bucket) / 1000.0;
                self.flush();
            }
            let used = tick_remaining.min(per_mb);
            generated += used * self.active_power as f64;
            generated_heat += used * self.active_heat as f64;
            tick_remaining -= used;
            self.paid = per_mb - used;
        }
        if self.paid < 1.0e-9 {
            self.paid = 0.0;
        }
        (generated.round() as i64, generated_heat * engine::HEAT_PER_MJ / MICRO as f64)
    }
}

#[test]
fn a_combustion_engine_matches_bcce_tick_for_tick_through_a_fuel_change() {
    let mut engine = Engine::new(Kind::Combustion);
    let mut supply = Tanks { fuel: Some((&OIL, 400)), ..Tanks::default() };
    let mut drain = Battery::new(1_000_000_000, 1_000_000, false);
    let mut reference = ReferenceBurn { paid: 0.0, active_power: 0, active_heat: 0, residue: 0.0, residue_tank: 0 };
    let mut reference_fuel = Some((&OIL, 400));
    let mut reference_heat = engine.heat;
    // Oil burns a whole ten ticks a milli bucket; the gaseous fuel only 3.75, which leaves paid
    // fractions behind; the heavy oil leaves a fractional residue every milli bucket.
    let gaseous = engine::find_fuel("buildcraftenergy:fuel_gaseous").unwrap();
    let heavy = engine::find_fuel("buildcraftenergy:oil_heavy").unwrap();
    for tick in 0..900 {
        if tick == 300 {
            supply.fuel = Some((gaseous, 400));
            reference_fuel = Some((gaseous, 400));
        }
        if tick == 600 {
            supply.fuel = Some((heavy, 400));
            reference_fuel = Some((heavy, 400));
        }
        engine.tick(true, tick, 1.0, &mut supply, &mut drain);
        let (output, heat) = reference.tick(&mut reference_fuel);
        reference_heat += heat;
        assert_eq!(engine.output, output, "MJ at tick {tick}");
        assert!((engine.heat - reference_heat).abs() <= 1.0e-9, "heat at tick {tick}: {} vs {reference_heat}", engine.heat);
        assert!((engine.paid_ticks - reference.paid).abs() <= 1.0e-9, "paid ticks at {tick}: {} vs {}", engine.paid_ticks, reference.paid);
        assert_eq!(engine.active_power, reference.active_power, "fuel rate at {tick}");
        assert_eq!(engine.active_heat, reference.active_heat, "heat rate at {tick}");
        assert!((engine.residue_mb - reference.residue).abs() <= 1.0e-9, "residue at {tick}: {} vs {}", engine.residue_mb, reference.residue);
        assert_eq!(supply.residue_taken, reference.residue_tank, "residue tank at {tick}");
        assert_eq!(supply.fuel.map(|(_, held)| held), reference_fuel.map(|(_, held)| held), "fuel left at {tick}");
    }
    assert!(reference.paid > 0.0, "a fractional tick was carried");
    assert!(reference.residue > 0.0, "a fractional residue was carried");
}

#[test]
fn an_engine_pushes_no_more_a_tick_than_its_limit_and_nothing_into_a_full_receiver() {
    let mut engine = Engine::new(Kind::Combustion);
    engine.power = 10_000 * MICRO;
    let mut supply = tanks(0, 0);
    let mut small = Battery::new(1_000_000, 100, false);
    engine.tick(true, 0, 1.0, &mut supply, &mut small);
    assert_eq!(small.stored, 100 * MICRO, "the receiver's limit wins");
    let mut huge = Battery::new(1_000_000_000, 1_000_000, false);
    engine.tick(true, 1, 1.0, &mut supply, &mut huge);
    assert_eq!(huge.stored, 500 * MICRO, "the engine's own limit is 500 MJ a tick");
    let mut full = Battery::new(1, 1_000_000, false);
    full.stored = full.capacity;
    let mut engine = Engine::new(Kind::Stirling);
    engine.power = MICRO;
    let before = engine.power;
    engine.tick(true, 0, 1.0, &mut supply, &mut full);
    assert_eq!(engine.power, before, "a push that is refused takes nothing");
    assert!(!engine.pumping, "nothing to power, no stroke");
    // Still full on the next tick: the engine keeps its MJ.
    engine.tick(true, 1, 1.0, &mut supply, &mut full);
    assert_eq!(engine.power, before);
}

#[test]
fn a_stroke_pushes_once_at_its_midpoint_and_never_reverses() {
    let mut engine = Engine::new(Kind::Redstone);
    let mut supply = Tanks::default();
    let mut pipe = Battery::new(100, 1_000_000, true);
    let mut strokes = 0;
    let mut was_part = 0;
    let mut pushes_at_midpoint = 0;
    for tick in 0..4000 {
        let before = pipe.pushes;
        engine.tick(true, tick, 1.0, &mut supply, &mut pipe);
        if engine.part == 1 && was_part != 1 {
            strokes += 1;
        }
        if pipe.pushes != before {
            assert!(engine.part == 2 && engine.progress <= 0.5 + engine.piston_speed() * 2.0, "{} {}", engine.part, engine.progress);
            pushes_at_midpoint += 1;
        }
        was_part = engine.part;
    }
    assert!(strokes > 50, "{strokes}");
    assert_eq!(pushes_at_midpoint as u64, pipe.pushes);
    assert_eq!(pipe.pushes as usize, strokes, "one push for each stroke");
    assert_eq!(engine.stats.generated, engine.stats.pushed + engine.power, "a full buffer counts what it keeps");
}

#[test]
fn the_client_piston_returns_to_rest_and_never_turns_back() {
    let mut animation = PistonAnimation::default();
    let mut phase = animation.synchronize(0.0, 0.2, true);
    assert_eq!(phase, 0.2);
    assert!(animation.has_snapshot);
    for _ in 0..500 {
        phase = animation.tick(phase, true, 0.02);
        assert!((0.0..1.0).contains(&phase));
    }
    // The server is a quarter ahead: corrected by at most an eighth of the speed a tick.
    animation.synchronize(0.3, 0.55, true);
    let error = animation.phase_error;
    assert!((error - 0.25).abs() < 1e-5, "{error}");
    let next = animation.tick(0.3, true, 0.02);
    assert!((next - (0.3 + 0.02 + 0.0025)).abs() < 1e-5, "{next}");
    // Stopped: it comes back to the bottom from wherever it is, without running on past the top.
    let mut phase = 0.6;
    for _ in 0..100 {
        phase = animation.tick(phase, false, 0.02);
    }
    assert_eq!(phase, 0.0);
    let mut phase = 0.4;
    for tick in 0..30 {
        phase = animation.tick(phase, false, 0.02);
        assert!(phase <= 0.4, "it goes down, not up: {phase} at {tick}");
    }
    assert_eq!(phase, 0.0);
}

#[test]
fn the_piston_head_travels_half_a_block_and_returns() {
    assert!((head_offset(0.0) - 0.0).abs() < 1e-6);
    assert!((head_offset(0.5) - 0.4996875).abs() < 1e-6, "8 texels, a hundredth short");
    assert!((head_offset(0.75) - 0.24984375).abs() < 1e-6);
    assert!((head_offset(0.999) - 0.000999375).abs() < 1e-6);
    assert!((render_progress(0.25) - render_progress(0.75)).abs() < 1e-6, "the way back mirrors the way up");
}

#[test]
fn every_facing_turns_the_piston_axis_that_way() {
    let normals = NORMALS;
    for facing in 0..6 {
        let moved = piston::apply(&facing_matrix(facing), [0.0, 1.0, 0.0]);
        for axis in 0..3 {
            assert!((moved[axis] - normals[facing][axis]).abs() < 1e-6, "{facing}: {moved:?}");
        }
    }
    // The base stays a box of the block: turning a corner of the block gives another corner.
    for facing in 0..6 {
        for x in [0.0, 1.0] {
            for y in [0.0, 1.0] {
                for z in [0.0, 1.0] {
                    let moved = piston::apply(&facing_matrix(facing), [x - 0.5, y - 0.5, z - 0.5]);
                    assert!(moved.iter().all(|value| (value.abs() - 0.5).abs() < 1e-6));
                }
            }
        }
    }
    // Down is the up model turned over: its base, at the bottom, is at the top.
    let base_bottom = piston::apply(&facing_matrix(0), [-0.5, -0.5, -0.5]);
    assert!((base_bottom[1] - 0.5).abs() < 1e-6, "{base_bottom:?}");
    let south = piston::apply(&facing_matrix(3), [-0.5, -0.5, -0.5]);
    assert!((south[2] + 0.5).abs() < 1e-6, "the base is at the north for an engine facing south: {south:?}");
    let east = piston::apply(&facing_matrix(5), [-0.5, -0.5, -0.5]);
    assert!((east[0] + 0.5).abs() < 1e-6, "{east:?}");
}

#[test]
fn fuel_profiles_match_bcce() {
    let _: Fuel = OIL;
    assert_eq!(OIL.power_per_tick, 3 * MICRO);
    assert_eq!(OIL.heat_per_tick, 3 * MICRO);
    assert_eq!(OIL.ticks_per_bucket, 10_000);
    assert_eq!(OIL.residue_per_bucket, 125);
    assert_eq!(engine::find_fuel("buildcraftenergy:fuel_gaseous_heat_2").unwrap().power_per_tick, 12 * MICRO);
    assert_eq!(engine::find_fuel("buildcraftenergy:oil_heavy_heat_1").unwrap().residue_per_bucket, 333);
}

#[allow(dead_code)]
#[path = "config_runtime.rs"]
mod config;

#[test]
fn classic_oil_has_four_clean_profiles_and_no_modern_fuels() {
    config::apply("buildcraftenergy:oilIndustry/mode=CLASSIC");
    for id in ["oil", "oil_heat_1", "oil_heat_2", "fuel_dense"] {
        let f = engine::find_fuel(&format!("buildcraftenergy:{id}")).unwrap();
        let dense = id == "fuel_dense";
        assert_eq!(f.power_per_tick, if dense { 6 } else { 3 } * MICRO);
        assert_eq!(f.heat_per_tick, f.power_per_tick);
        assert_eq!(f.ticks_per_bucket, if dense { 100_000 } else { 10_000 });
        assert_eq!(f.residue_per_bucket, 0);
    }
    assert!(engine::find_fuel("buildcraftenergy:fuel_light").is_none());
    config::apply("");
    assert_eq!(engine::find_fuel("buildcraftenergy:oil").unwrap().residue_per_bucket, 125);
    assert!(engine::find_fuel("buildcraftenergy:fuel_light").is_some());
}
