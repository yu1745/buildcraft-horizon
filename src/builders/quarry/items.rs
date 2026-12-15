//! 放置前的组件补丁随机器存档，钻石镐只继承附魔。
use super::*;
use crate::transport::{self, sim};

pub(super) struct MachineItem;
#[mod_api::horizon_part]
impl ItemPart for MachineItem {
    fn on_block_placed_by(&self, h: &mut dyn ServerHost, e: &mut OnBlockPlacedByEvent<'_>) {
        let Some(l) = h.level(h.dimension()) else {
            return;
        };
        let mut n = Compound::new();
        if let Some(player) = e.placer {
            let id = player.uuid();
            n.insert(
                "Owner".into(),
                Tag::LongArray(vec![(id >> 64) as i64, id as i64]),
            );
            crate::energy::advance::grant_player(h, player, "buildcraftbuilders:shaping_the_world");
        }
        if let Some(patch) = e.stack.components() {
            n.insert("Placed".into(), Tag::Compound(patch.as_nbt().clone()));
        }
        if let Some(be) = h.block_entity(l, e.pos) {
            let _ = be.merge_data(h, n);
        }
    }
}
pub fn drops(level: &dyn LevelHost, e: &mut BlockDropsEvent<'_>) {
    if KEYS.get().is_none_or(|k| k[0] != e.state.block()) {
        return;
    }
    if let Some(data) = e.block_entity.and_then(|be| level.block_entity_data(be))
        && let Some(Tag::Compound(patch)) = data.get(&"Placed".into())
        && let Some(drop) = e
            .drops
            .iter_mut()
            .find(|d| Some(&d.stack.item()) == ITEM.get())
    {
        let _ = drop.stack.apply_components(patch);
    }
}
pub(super) fn enchant(n: &Compound) -> Option<&Compound> {
    let Tag::Compound(patch) = n.get(&"Placed".into())? else {
        return None;
    };
    let Tag::Compound(ench) = patch.get(&"minecraft:enchantments".into())? else {
        return None;
    };
    Some(ench)
}
pub(super) fn efficiency(ench: Option<&Compound>) -> i32 {
    let Some(ench) = ench else { return 0 };
    let levels = match ench.get(&"levels".into()) {
        Some(Tag::Compound(v)) => v,
        _ => ench,
    };
    util::int(levels, "minecraft:efficiency").clamp(0, 5)
}
pub(super) fn excavate(
    h: &mut dyn ServerHost,
    l: LevelRef,
    p: P,
    ench: Option<&Compound>,
) -> Option<Vec<ItemStack>> {
    let Some(ench) = ench else {
        return place::excavate(h, l, p);
    };
    if !l.is_loaded(h, p) || !place::can_excavate(h, l, p) {
        return None;
    }
    let mut tool =
        ItemStack::of(h.item_key(&Identifier::parse("minecraft:diamond_pickaxe").ok()?)?);
    tool.apply_components(&Compound::from([(
        "minecraft:enchantments".into(),
        Tag::Compound(ench.clone()),
    )]))
    .ok()?;
    l.destroy_block(h, p, true, Some(&tool), true)
        .ok()
        .flatten()
}
// 自动输出端仅声明连接面，不提供可抽取的存货。
pub(super) struct Outlet;
impl ResourceHandler<ItemResource> for Outlet {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        1
    }
    fn resource(&self, _: &mut dyn ServerHost, _: usize) -> Option<ItemResource> {
        None
    }
    fn amount(&self, _: &mut dyn ServerHost, _: usize) -> u32 {
        0
    }
    fn capacity(&self, _: &mut dyn ServerHost, _: usize, _: &ItemResource) -> u32 {
        0
    }
    fn is_valid(&self, _: &mut dyn ServerHost, _: usize, _: &ItemResource) -> bool {
        false
    }
    fn insert(
        &self,
        _: &mut dyn ServerHost,
        _: &Transaction,
        _: usize,
        _: &ItemResource,
        _: u32,
    ) -> u32 {
        0
    }
    fn extract(
        &self,
        _: &mut dyn ServerHost,
        _: &Transaction,
        _: usize,
        _: &ItemResource,
        _: u32,
    ) -> u32 {
        0
    }
}
pub(super) fn pipe(h: &mut dyn ServerHost, l: LevelRef, at: P, stack: &ItemStack) -> bool {
    for (i, d) in NORMAL.into_iter().enumerate() {
        let p = offset(at, d);
        let side = (i ^ 1) as u8;
        if let Some(kind) = transport::kind_at_level(h.dimension(), p)
            && kind < sim::STRUCTURE
            && sim::MATERIALS[kind as usize].to_inventory
            && transport::plug::blocking(h.dimension(), p) & (1 << side) == 0
            && transport::inject(h, l, p, side, stack.clone(), sim::EXTRACT_SPEED).is_ok()
        {
            return true;
        }
    }
    false
}

type Active = BTreeMap<(String, u128), (i64, P)>;
static FULL: LazyLock<Mutex<Active>> = LazyLock::new(Default::default);
pub(super) fn reset() {
    if let Ok(mut a) = FULL.lock() {
        a.clear()
    }
}
pub(super) fn achievements(
    h: &mut dyn ServerHost,
    l: LevelRef,
    n: &Compound,
    s: Site,
    at: P,
    finished: bool,
    full: bool,
) {
    if s.hi[0] - s.lo[0] != 63 || s.hi[2] - s.lo[2] != 63 || !(finished || full) {
        return;
    }
    let Some(Tag::LongArray(v)) = n.get(&"Owner".into()) else {
        return;
    };
    let &[a, b] = v.as_slice() else { return };
    let id = ((a as u128) << 64) | (b as u64 as u128);
    let Some(player) = h.player(id) else { return };
    if finished {
        crate::energy::advance::grant_player(h, player, "buildcraftbuilders:diggy_diggy_hole");
    }
    if full {
        let tick = l.game_time(h).unwrap_or(0);
        let key = (h.dimension().to_owned(), id);
        let both = FULL
            .lock()
            .ok()
            .and_then(|mut a| a.insert(key, (tick, at)))
            .is_some_and(|(t, p)| t == tick && p != at);
        if both {
            crate::energy::advance::grant_player(
                h,
                player,
                "buildcraftbuilders:destroying_the_world",
            );
        }
    }
}
