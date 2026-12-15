//! `RenderDistiller`: the two moving power bars of BCCE's BC8 variable model and the three fluid
//! tanks. The shell itself is the baked static model. Drawn from the client cache fed by the
//! synced `Visible` attachment and the fluid smokestack.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::factory::distiller::logic::TANK_CAPACITY;
use crate::factory::distiller::{block, VISIBLE, Visible};
use crate::factory::model::expr::Value;
use crate::factory::model::varmodel::{self, Instance, Model};
use crate::fluid::{geom, render, store, table};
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
    steps: usize,
    levels: store::Stored,
    heights: [f32; 2],
}

#[derive(Default)]
struct Cache {
    model: Option<Shared<Model>>,
    entries: HashMap<Pos, Entry>,
    bars: [Option<ModelRef>; 7],
    batches: [Vec<ModelInstance>; 7],
    changed: bool,
}

static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Default::default);

pub fn standalone_models(forms: &mut Vec<StandaloneModelForm>) {
    for power in 0..=6 {
        forms.push(StandaloneModelForm::Combined {
            id: format!("buildcraftfactory:distiller_bar/{power}"),
            parts: vec![format!("buildcraftfactory:block/distiller_bar_{power}")],
        });
    }
}

pub fn baked(host: &mut dyn ClientHost) {
    lock().bars = std::array::from_fn(|power| {
        Identifier::parse(&format!("buildcraftfactory:distiller_bar/{power}"))
            .ok().and_then(|id| host.render_assets().model(&id).ok())
    });
}

fn lock() -> std::sync::MutexGuard<'static, Cache> {
    CACHE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn reset() {
    let mut cache = lock();
    cache.entries.clear();
    cache.batches.iter_mut().for_each(Vec::clear);
}

pub fn forget_chunk(chunk: [i32; 2]) {
    let mut cache = lock();
    cache.changed = true;
    cache.entries.retain(|pos, _| [pos[0] >> 4, pos[2] >> 4] != chunk);
}

pub fn client_tick(host: &mut dyn ClientHost, pos: Pos, state: BlockState) {
    let levels = store::told(host, pos).unwrap_or_default();
    let visible = VISIBLE.get_existing(host, Holder::BlockEntity(pos)).ok().flatten().unwrap_or_default();
    let states = host.block_states();
    let facing = state
        .property(&states, "facing")
        .ok()
        .flatten()
        .and_then(util::direction)
        .unwrap_or(util::direction("west").unwrap_or(4));
    let mut cache = lock();
    let Cache { model, entries, changed, .. } = &mut *cache;
    if model.is_none() {
        if let Ok(loaded) = varmodel::load(DISTILLER_MODEL, &|_| None) {
            *model = Some(Shared(loaded));
        }
    }
    let Some(model) = model.as_ref().map(|shared| &shared.0) else { return };
    let steps = match facing { 2 => 1, 5 => 2, 3 => 3, _ => 0 };
    let entry = entries.entry(pos).or_insert_with(|| {
        *changed = true;
        Entry { visible, instance: Shared(Instance::new(model)), steps, levels: Default::default(), heights: [0.; 2] }
    });
    *changed |= entry.steps != steps || entry.visible != visible;
    entry.steps = steps;
    entry.levels = levels;
    entry.visible = visible;
    entry.instance.0.set("active", Value::Bool(visible.active));
    entry.instance.0.set("power_average", Value::Long(i64::from(visible.power_average)));
    entry.instance.0.set("power_max", Value::Long(i64::from(visible.power_max.max(1))));
    entry.instance.0.set("direction", Value::Enum(&crate::factory::model::expr::FACING, facing as u8));
}

// 两根条共用一份烘焙几何。BC8 变量每客户端刻推进一次，位移精度为 1/16 纹素。
pub fn animate(host: &dyn ClientHost) {
    let mut cache = lock();
    let Cache { model, entries, batches, changed, .. } = &mut *cache;
    let Some(model) = model.as_ref().map(|shared| &shared.0) else { return };
    let Some(level) = host.level(host.dimension()) else { return };
    entries.retain(|pos, entry| {
        if level.block(host, *pos) != Some(block()) {
            *changed = true;
            return false;
        }
        if entry.visible.active || entry.heights != [0.; 2] {
            entry.instance.0.tick(model);
            let values = entry.instance.0.values(model);
            let heights = ["y1", "y2"].map(|name| {
                let y = model.names.iter().position(|key| key == name)
                    .and_then(|i| values[i].as_f64()).unwrap_or_default();
                (y * 192.).round() as f32 / 256.
            });
            *changed |= heights != entry.heights;
            entry.heights = heights;
        }
        true
    });
    if !std::mem::take(changed) { return }
    batches.iter_mut().for_each(Vec::clear);
    for (pos, entry) in entries.iter() {
        let v = entry.visible;
        let power = if v.power_average <= 0 { 0 } else { (v.power_average * 6 / v.power_max.max(1)).clamp(1, 6) };
        let (c, s) = [(1., 0.), (0., 1.), (-1., 0.), (0., -1.)][entry.steps];
        for (z, y) in [0.75, 0.].into_iter().zip(entry.heights) {
            let mut bar = ModelInstance::at(pos.map(f64::from), 0xffffffff);
            bar.transform = [
                c, 0., -s, (1. - c + s) * 0.5 - s * z,
                0., 1., 0., y,
                s, 0., c, (1. - c - s) * 0.5 + c * z,
            ];
            batches[power as usize].push(bar);
        }
    }
}

pub fn draw_bars(draw: &mut dyn WorldDrawContext) {
    let cache = lock();
    for (model, batch) in cache.bars.iter().zip(&cache.batches) {
        if let Some(model) = model && !batch.is_empty() {
            let _ = draw.draw_model_instances(*model, batch);
        }
    }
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

pub fn submit(_: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    if !crate::factory::track(event.pos, event.state) { return }
    let cache = lock();
    let Some(entry) = cache.entries.get(&event.pos) else { return };
    if entry.levels.visual_key() != util::long(&event.entity.nbt, "BcVisual") as u32 { return }
    let light = event.draw.light();
    event.draw.set_light(light | 0xf000);
    for (name, (min, max)) in ["in", "gasOut", "liquidOut"].into_iter().zip(base_boxes()) {
        let Some(stack) = super::stored_stack(&entry.levels, name) else { continue };
        let id = &stack.fluid.0;
        let Some(look) = render::look(id) else { continue };
        let (mut min, mut max) = rotate_box(min, max, entry.steps);
        (min[1], max[1]) = geom::tank_level(table::is_gas(id), stack.amount as f64 / f64::from(TANK_CAPACITY), min[1], max[1]);
        render::prism(event.draw, &look, min, max, 0);
    }
    event.draw.set_light(light);
    crate::factory::settled(event.pos);
    event.draw.keep();
}
