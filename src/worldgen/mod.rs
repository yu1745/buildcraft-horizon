pub mod oil_spot;
mod oil;
pub mod spring;

use mod_api::*;

pub fn register(r: &mut dyn Registrar) {
    crate::fluid::declare::register_contact(r);
    let block = r.block_key(gel::ID);
    r.block_part(block, gel::Gel);
    let item = r.item_key(gel::ID);
    r.item_part(item, gel::Gel);
    for variant in ["water", "oil"] {
        let item = r.item_key(&format!("buildcraftcore:spring_{variant}"));
        r.item_part(item, spring::Item(variant));
    }
    let oil = r.block_key("buildcraftenergy:oil");
    let spout = r.block_key("buildcraftenergy:spout_oil");
    let air = r.block_key("minecraft:air");
    let spring = r.block_key("buildcraftcore:spring");
    r.register_structure_type("oil_well", oil::structure::OilWell { oil, spout, air, spring });
    let entity = r
        .block_entity_type(spring::ENTITY)
        .blocks(&[spring::BLOCK])
        .build();
    r.block_entity_part(&entity, spring::Spring)
        .expect("注册泉方块实体");
}

mod gel;
fn place(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    level: LevelRef,
    hand: Hand,
    stack: &ItemStack,
    pos: [i32; 3],
    face: BlockFace,
    state: BlockState,
) -> InteractionResult {
    let Some(slot) = crate::core::hand_slot(host, &player, hand) else {
        return InteractionResult::Fail;
    };
    if player.may_use_item_at(host, pos, face, stack) != Some(true)
        || level.set_block(
            host,
            pos,
            state,
            BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS,
        ) != Ok(true)
    {
        return InteractionResult::Fail;
    }
    if player.is_creative(host) != Some(true) {
        let _ = player.set_inventory_slot(host, slot, stack.clone().shrink(1));
    }
    InteractionResult::Success
}

/// 用宿主记录每个钩子的单次最大值。结构工作线程是否进入该记录由宿主决定。
pub fn trace(host: &mut dyn ServerHost, action: Option<&str>) -> Result<String, String> {
    if action == Some("start") {
        return host
            .event_trace_start(None, 4096)
            .map(|_| "started".to_owned())
            .map_err(|e| format!("{e:?}"));
    }
    let entries = host.event_trace_take();
    if action != Some("take") {
        host.event_trace_stop();
    }
    let mut peaks = std::collections::BTreeMap::new();
    for row in &entries {
        if row.mod_id == "buildcraft" {
            let peak = peaks.entry(&row.hook_name).or_insert(0_u64);
            *peak = (*peak).max(row.nanos);
        }
    }
    Ok(format!("calls={} peaks_ns={peaks:?}", entries.len()))
}
