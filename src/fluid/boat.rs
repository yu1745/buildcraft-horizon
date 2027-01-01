//! BCCE's petroleum drag and fallback lift, from five samples under a boat.
use super::table;
use mod_api::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Boats {
    ids: BTreeSet<u32>,
    last: Option<u32>,
}
thread_local! {
    static LEVELS: RefCell<BTreeMap<String, Boats>> = const { RefCell::new(BTreeMap::new()) };
}

fn is_boat(kind: &str) -> bool {
    kind.strip_prefix("minecraft:")
        .is_some_and(|id| id.ends_with("_boat") || id.ends_with("_raft"))
}

pub fn joined(event: &EntityJoinLevelEvent<'_>) {
    if is_boat(event.kind) {
        LEVELS.with_borrow_mut(|levels| {
            levels
                .entry(event.dimension.to_owned())
                .or_default()
                .ids
                .insert(event.entity);
        });
    }
}
pub fn left(event: &EntityLeaveLevelEvent<'_>) {
    if is_boat(event.kind) {
        LEVELS.with_borrow_mut(|levels| {
            if let Some(boats) = levels.get_mut(event.dimension) {
                boats.ids.remove(&event.entity);
                if boats.ids.is_empty() {
                    levels.remove(event.dimension);
                }
            }
        });
    }
}
pub fn reset() {
    LEVELS.with_borrow_mut(BTreeMap::clear);
}

pub fn tick(host: &mut dyn ServerHost, level: LevelRef, dimension: &str) {
    // At most this many boats per callback. Usually all of them fit in one tick.
    const PER_TICK: usize = 32;
    use std::ops::Bound::{Excluded, Unbounded};
    let batch = LEVELS.with_borrow_mut(|levels| {
        let Some(boats) = levels.get_mut(dimension) else {
            return Vec::new();
        };
        let batch: Vec<_> = boats
            .ids
            .range((boats.last.map_or(Unbounded, Excluded), Unbounded))
            .chain(boats.ids.iter())
            .take(PER_TICK.min(boats.ids.len()))
            .copied()
            .collect();
        boats.last = batch.last().copied();
        batch
    });
    for id in batch {
        if let Some(boat) = host.entity(id) {
            apply(host, level, boat);
        }
    }
}

fn material(host: &dyn Host, level: LevelRef, at: [i32; 3]) -> Option<table::Fluid> {
    let state = level.fluid_state(host, at)?;
    if state.is_empty() {
        return None;
    }
    let id = state.fluid.id(host);
    let path = id.strip_prefix("buildcraftenergy:")?;
    let fluid = if let Some(path) = path.strip_prefix("flowing_") {
        table::by_id(&format!("buildcraftenergy:{path}"))
    } else {
        table::by_id(&id)
    }?;
    (!fluid.gas()).then_some(fluid)
}

fn apply(host: &mut dyn ServerHost, level: LevelRef, boat: EntityRef) {
    let Some([min, max]) = boat.bounding_box(host) else {
        return;
    };
    let y = (min[1] - 0.30).floor() as i32;
    let [x, z] = [0, 2].map(|i| (min[i] + max[i]) * 0.5);
    let samples = [
        [x, z],
        [min[0] + 0.15, min[2] + 0.15],
        [max[0] - 0.15, min[2] + 0.15],
        [min[0] + 0.15, max[2] - 0.15],
        [max[0] - 0.15, max[2] - 0.15],
    ];
    let mut surface = f64::NEG_INFINITY;
    let mut count = 0.;
    let mut drag = 0.;
    let mut lift = 0.;
    for [x, z] in samples {
        let [x, z] = [x.floor() as i32, z.floor() as i32];
        let at = [x, y, z];
        let Some(fluid) = material(host, level, at) else {
            continue;
        };
        let h = f64::from(y) + f64::from(level.fluid_height(host, at).unwrap_or_default());
        if h < min[1] - 0.35 {
            continue;
        }
        surface = surface.max(h);
        count += 1.;
        drag += (1. / (1. + 0.55 * (f64::from(fluid.viscosity()) / 1000. - 1.).max(0.)))
            .clamp(0.34, 0.99);
        lift += (f64::from(fluid.density()) / 950.).clamp(0.65, 1.2);
        for above in y + 1..=y + 5 {
            let at = [x, above, z];
            if material(host, level, at).is_none() {
                break;
            }
            surface = surface.max(
                f64::from(above)
                    + f64::from(level.fluid_height(host, at).unwrap_or_default()),
            );
        }
    }
    if count == 0. {
        return;
    }
    let Some(mut velocity) = boat.velocity(host) else {
        return;
    };
    let drag = 1. - (count - drag) / 5.;
    velocity[0] *= drag;
    velocity[2] *= drag;
    // Horizon has no FluidType.supportsBoating. Use BCCE's fallback
    // hydrostatic correction on the authoritative boat.
    if boat.on_ground(host) == Some(false) {
        let error = (surface - 0.18 - min[1]).clamp(-0.35, 2.);
        let acceleration = lift / 5. * (0.046 + error * 0.12) - 0.26 * velocity[1];
        velocity[1] = (velocity[1] + acceleration).clamp(-0.36, 0.13);
    }
    boat.set_velocity(host, velocity);
}
