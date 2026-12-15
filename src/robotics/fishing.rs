//! Horizon 的 NPC 鱼漂只处理轨迹，不能报告咬钩。用原版无附魔等待区间，
//! 到期后必须仍有鱼漂且水面有效，才按世界数据包的钓鱼表收竿。
use super::ai::Pos;
use mod_api::*;

pub fn cast(h: &mut dyn ServerHost, l: LevelRef, e: EntityRef, p: Pos) -> Option<u16> {
    let at = e.position(&*h)?;
    let delta = [p[0] as f64 + 0.5 - at[0], p[2] as f64 + 0.5 - at[2]];
    let wait = l.with_random(h, |rng| {
        100 + rng.next_int_bound(501).unwrap_or(0) + 20 + rng.next_int_bound(61).unwrap_or(0)
    })?;
    e.launch_fishing_hook(h, [delta[0] * 0.25, 0.08, delta[1] * 0.25])?;
    Some(crate::config::robot_work().cast + wait as u16)
}

pub fn reel(
    h: &mut dyn ServerHost,
    l: LevelRef,
    dim: &str,
    e: EntityRef,
    p: Pos,
    mut rod: ItemStack,
) {
    if !e.reel_in_fishing_hook(h) {
        return;
    }
    let origin = p.map(|x| f64::from(x) + 0.5);
    let Ok(Some(loot)) = l.roll_loot(h, "minecraft:gameplay/fishing", origin, Some(&rod), Some(e))
    else {
        return;
    };
    for stack in loot {
        let _ = l.spawn_item(h, origin[0], origin[1] + 0.6, origin[2], stack, 10);
    }
    rod.set_damage(rod.damage().saturating_add(1));
    let next = (rod.damage() < h.max_damage(rod.item()).unwrap_or(64)).then_some(rod);
    super::entity::with_state_in(h, dim, e, |s| s.item_in_use = next);
}
