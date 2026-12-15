//! 活动木管的外壳与灯保持在区块缓存中，移动的活塞和普通立方体货物按模型实例提交。
//! 带组件、染色或特殊显示变换的物品仍使用完整物品渲染。
use super::*;
use crate::silicon::plug::devices::logic;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
static VISIBLE: AtomicU32 = AtomicU32::new(0);
static REJECTED: AtomicU32 = AtomicU32::new(0);
pub fn reset() {
    VISIBLE.store(0, Ordering::Relaxed);
    REJECTED.store(0, Ordering::Relaxed);
}
pub fn stats() -> String {
    format!(
        "moving={} visible={} rejected={}",
        CLIENT.lock().unwrap().moving.len(),
        VISIBLE.load(Ordering::Relaxed),
        REJECTED.load(Ordering::Relaxed)
    )
}

// 使用原版 block/cube_all 显示方式的常见整块。白名单之外不猜测物品模型。
const CUBES: &[&str] = &[
    "stone",
    "cobblestone",
    "mossy_cobblestone",
    "granite",
    "diorite",
    "andesite",
    "polished_granite",
    "polished_diorite",
    "polished_andesite",
    "dirt",
    "gravel",
    "sand",
    "red_sand",
    "netherrack",
    "end_stone",
    "obsidian",
    "bricks",
    "stone_bricks",
    "oak_planks",
    "birch_planks",
    "spruce_planks",
    "jungle_planks",
    "acacia_planks",
    "dark_oak_planks",
    "iron_block",
    "gold_block",
    "diamond_block",
    "coal_block",
    "iron_ore",
    "gold_ore",
    "coal_ore",
    "diamond_ore",
    "cobbled_deepslate",
    "tuff",
];
static KEYS: OnceLock<HashMap<ItemKey, usize>> = OnceLock::new();
static MODELS: Mutex<Vec<Option<ModelRef>>> = Mutex::new(Vec::new());

pub fn register(r: &mut dyn Registrar) {
    let _ = KEYS.set(
        CUBES
            .iter()
            .enumerate()
            .map(|(i, id)| (r.item_key(&format!("minecraft:{id}")), i))
            .collect(),
    );
}
pub fn cube(stack: &ItemStack, colour: Option<u8>) -> Option<usize> {
    if colour.is_some()
        || stack.components().is_some()
        || stack.damage_component().is_some()
        || stack.count() != 1
    {
        return None;
    }
    KEYS.get()?.get(&stack.item()).copied()
}
fn form(id: &str) -> String {
    format!("buildcrafttransport:cargo/{id}")
}
pub fn forms(forms: &mut Vec<StandaloneModelForm>) {
    for id in CUBES {
        forms.push(StandaloneModelForm::Combined {
            id: form(id),
            parts: vec![format!("minecraft:block/{id}")],
        });
    }
}
pub fn baked(host: &mut dyn ClientHost) {
    *MODELS.lock().unwrap() = CUBES
        .iter()
        .map(|id| {
            Identifier::parse(&form(id))
                .ok()
                .and_then(|id| host.render_assets().model(&id).ok())
        })
        .collect();
    CLIENT.lock().unwrap().moving.clear();
}

pub(super) struct Motion {
    model: ModelRef,
    side: usize,
    slot: usize,
    light: LightCoords,
}
pub fn begin(pos: Pos, side: usize, slot: usize, model: ModelRef, light: u32) -> bool {
    let mut c = CLIENT.lock().unwrap();
    // 初次只在见到可合批的货物后切换。特殊物品会由服务端唤醒原来的逐帧路径。
    let Some(parts) = c.pipes.get(&pos) else {
        return false;
    };
    if parts.is_empty() || !parts.iter().all(|s| cube(&s.stack, s.colour).is_some()) {
        return false;
    }
    let light = LightCoords::new(((light >> 4) & 15) as u8, ((light >> 20) & 15) as u8).unwrap();
    c.moving.insert(
        pos,
        Motion {
            model,
            side,
            slot,
            light,
        },
    );
    true
}
pub fn expire(host: &dyn ClientHost) {
    let mut c = CLIENT.lock().unwrap();
    if c.moving.is_empty() {
        return;
    }
    let now = c.now;
    let Some(level) = host.local_player().and_then(|p| p.level(host)) else {
        return;
    };
    let Client { moving, pipes, .. } = &mut *c;
    moving.retain(|&pos, _| {
        if let Some(segments) = pipes.get_mut(&pos) {
            segments.retain(|s| !s.over(now));
            if segments.is_empty() {
                pipes.remove(&pos);
            }
        }
        level.block(host, pos) == Some(crate::transport::block_key())
    });
}
pub fn draw(event: &mut SubmitCustomGeometryEvent<'_>) {
    let c = CLIENT.lock().unwrap();
    if c.moving.is_empty() {
        VISIBLE.store(0, Ordering::Relaxed);
        return;
    }
    let before = event.draw.usage().instances_used;
    let models = MODELS.lock().unwrap();
    let mut batches: HashMap<ModelRef, Vec<ModelInstance>> = HashMap::new();
    let partial = event.view.partial_tick;
    for (&pos, m) in &c.moving {
        let origin = pos.map(f64::from);
        let phase = logic::phase_at(0, 20 + m.slot as i64, event.view.game_time);
        let distance = logic::stroke(phase, partial);
        let [x, y, z] = crate::util::NORMAL[m.side].map(|n| -(n as f32) * distance);
        let transform = [1., 0., 0., x, 0., 1., 0., y, 0., 0., 1., z];
        batches.entry(m.model).or_default().push(ModelInstance::new(
            origin,
            transform,
            0xffffffff,
            LightCoords::new(15, m.light.sky).unwrap(),
            Overlay::NONE,
        ));
        for s in c.pipes.get(&pos).into_iter().flatten() {
            let Some(model) =
                cube(&s.stack, s.colour).and_then(|n| models.get(n).copied().flatten())
            else {
                continue;
            };
            let [x, y, z] = s.at(c.now, partial).map(|v| v - 0.125);
            let transform = [0.25, 0., 0., x, 0., 0.25, 0., y, 0., 0., 0.25, z];
            batches.entry(model).or_default().push(ModelInstance::new(
                origin,
                transform,
                0xffffffff,
                m.light,
                Overlay::NONE,
            ));
        }
    }
    drop(models);
    drop(c);
    for (model, batch) in batches {
        if event.draw.draw_model_instances(model, &batch).is_err() {
            REJECTED.fetch_add(1, Ordering::Relaxed);
        }
    }
    VISIBLE.store(
        event.draw.usage().instances_used.saturating_sub(before),
        Ordering::Relaxed,
    );
}
