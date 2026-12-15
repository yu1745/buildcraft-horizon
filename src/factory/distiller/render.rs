//! `RenderDistiller`: the two moving power bars of BCCE's BC8 variable model and the three fluid
//! tanks. The shell itself is the baked static model. Drawn from the client cache fed by the
//! synced `Visible` attachment and the fluid smokestack.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::factory::distiller::logic::TANK_CAPACITY;
use crate::factory::distiller::{block, read_visible, Visible};
use crate::factory::model::expr::Value;
use crate::factory::model::varmodel::{self, Instance, Model};
use crate::fluid::render;
use crate::util::{self, Pos};

const DISTILLER_MODEL: &str = include_str!("../../models/fixtures/distiller.json");

struct Shared<T>(T);
// SAFETY: the guest is one thread of execution and every callback runs to completion before the
// next; `Rc` inside the model is never shared across threads.
unsafe impl<T> Send for Shared<T> {}
unsafe impl<T> Sync for Shared<T> {}

struct Entry {
    visible: Visible,
    instance: Shared<Instance>,
    state: f64,
    previous: f64,
}

struct Cache {
    model: Option<Shared<Model>>,
    entries: HashMap<Pos, Entry>,
    baked: HashMap<(usize, i32, u64, u64), Vec<Vec<varmodel::Quad>>>,
    partial: u32,
}

static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(|| Mutex::new(Cache {
    model: None, entries: HashMap::new(), baked: HashMap::new(), partial: 0,
}));

fn lock() -> std::sync::MutexGuard<'static, Cache> {
    CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn reset() {
    let mut cache = lock();
    cache.entries.clear();
    cache.baked.clear();
}

pub fn forget_chunk(chunk: [i32; 2]) {
    lock().entries.retain(|pos, _| [pos[0] >> 4, pos[2] >> 4] != chunk);
}

pub fn client_tick(host: &mut dyn ClientHost, pos: Pos, state: BlockState) {
    render::client_tick(host, pos, block());
    let visible = read_visible(host, pos);
    let states = host.block_states();
    let facing = state
        .property(&states, "facing")
        .ok()
        .flatten()
        .and_then(util::direction)
        .unwrap_or(util::direction("west").unwrap_or(4));
    let mut cache = lock();
    let Cache { model, entries, .. } = &mut *cache;
    if model.is_none() {
        if let Ok(loaded) = varmodel::load(DISTILLER_MODEL, &|_| None) {
            *model = Some(Shared(loaded));
        }
    }
    let Some(model) = model.as_ref().map(|shared| &shared.0) else { return };
    let entry = entries.entry(pos).or_insert_with(|| Entry {
        visible: Visible { active: false, power_average: 0, power_max: 6 },
        instance: Shared(Instance::new(model)),
        state: 0.0,
        previous: 0.0,
    });
    entry.visible = visible;
    entry.instance.0.set("active", Value::Bool(visible.active));
    entry.instance.0.set("power_average", Value::Long(i64::from(visible.power_average)));
    entry.instance.0.set("power_max", Value::Long(i64::from(visible.power_max.max(1))));
    entry.instance.0.set("direction", Value::Enum(&crate::factory::model::expr::FACING, facing as u8));
    entry.instance.0.tick(model);
    entry.previous = entry.state;
    entry.state = entry.instance.0.value(model, "state").and_then(|value| value.as_f64()).unwrap_or(0.0);
}

/// Rotate a box `steps` clockwise quarter turns about the block's centre, as `RenderDistiller`'s
/// `rotateY` does: `(x, y, z)` goes to `(1 - z, y, x)` for one step from the western base.
fn rotate_box(min: [f64; 3], max: [f64; 3], steps: usize) -> ([f64; 3], [f64; 3]) {
    let rotate = |point: [f64; 3]| -> [f64; 3] { [1.0 - point[2], point[1], point[0]] };
    let (mut low, mut high) = (min, max);
    for _ in 0..steps % 4 {
        let a = rotate(low);
        let b = rotate(high);
        low = std::array::from_fn(|axis| a[axis].min(b[axis]));
        high = std::array::from_fn(|axis| a[axis].max(b[axis]));
    }
    (low, high)
}

fn base_boxes() -> [([f64; 3], [f64; 3]); 3] {
    let shrink = 1.0 / 64.0;
    let make = |a: [f64; 3], b: [f64; 3]| -> ([f64; 3], [f64; 3]) {
        (
            std::array::from_fn(|axis| a[axis] / 16.0 + shrink),
            std::array::from_fn(|axis| b[axis] / 16.0 - shrink),
        )
    };
    [
        make([0.0, 0.0, 4.0], [8.0, 16.0, 12.0]),
        make([8.0, 8.0, 0.0], [16.0, 16.0, 16.0]),
        make([8.0, 0.0, 0.0], [16.0, 8.0, 16.0]),
    ]
}

pub fn submit(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let ready = crate::factory::track(event.pos, event.state);
    let partial = event.draw.partial();
    let states = host.block_states();
    let facing = event
        .state
        .property(&states, "facing")
        .ok()
        .flatten()
        .and_then(util::direction)
        .unwrap_or(util::direction("west").unwrap_or(4));
    // Steps clockwise from west: west=0, north=1, east=2, south=3.
    let steps = match facing {
        2 => 1, // north
        5 => 2, // east
        3 => 3, // south
        _ => 0, // west
    };

    let light = event.draw.light();
    event.draw.set_light(light | 0xf000);
    let stopped = {
        let mut cache = lock();
        if cache.partial != partial.to_bits() {
            cache.baked.clear();
            cache.partial = partial.to_bits();
        }
        let Cache { model, entries, baked, .. } = &mut *cache;
        let Some(entry) = entries.get(&event.pos) else { return };
        let Some(shared) = model.as_ref() else { return };
        let key = (steps, entry.visible.power_average, entry.previous.to_bits(), entry.state.to_bits());
        let quads = baked.entry(key).or_insert_with(|| entry.instance.0.bake(&shared.0, partial).unwrap_or_default());
        for quad in quads.iter().flatten() {
            let corners = quad.corners.map(|corner| corner.map(|value| value / 16.0));
            let _ = event.draw.quad(&quad.sprite, corners, quad.uv, quad.colour);
        }
        !entry.visible.active && entry.previous == 0.0 && entry.state == 0.0
    };
    let boxes = base_boxes();
    let mut settled = stopped && ready;
    for (index, (min, max)) in boxes.iter().enumerate() {
        let (min, max) = rotate_box(*min, *max, steps);
        if settled && render::shown(event.pos, index, f64::from(partial))
            .is_some_and(|(_, amount, target)| (amount - f64::from(target)).abs() > 0.001) {
            settled = false;
        }
        render::tank(&mut *event.draw, event.pos, index, TANK_CAPACITY, min, max, 0);
    }
    event.draw.set_light(light);
    if settled {
        crate::factory::settled(event.pos);
        event.draw.keep();
    }
}
