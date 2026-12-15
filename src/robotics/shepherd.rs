//! 活体目标不进存档，到达时重查范围、羊的年龄和剪毛状态。
use super::ai::Pos;
use mod_api::*;

fn sheep(h: &mut dyn ServerHost, l: LevelRef, lo: Pos, hi: Pos) -> Vec<(EntityRef, Pos)> {
    let entities = l
        .entities_in(&*h, lo.map(f64::from), hi.map(|x| f64::from(x) + 1.))
        .unwrap_or_default();
    entities
        .into_iter()
        .take(256)
        .filter_map(|e| {
            if e.kind(&*h)?.id(&*h) != "minecraft:sheep" {
                return None;
            }
            let p = e.block_position(&*h)?;
            if !(0..3).all(|i| (lo[i]..=hi[i]).contains(&p[i])) {
                return None;
            }
            let living = h.living(e)?;
            if !living.alive(&*h)? || living.baby(&*h)? {
                return None;
            }
            let data = e.nbt(h)?;
            if matches!(data.get(&"Sheared".into()),Some(Tag::Byte(v)) if *v!=0) {
                return None;
            }
            Some((e, p))
        })
        .collect()
}
pub fn candidates(h: &mut dyn ServerHost, l: LevelRef, lo: Pos, hi: Pos) -> Vec<Pos> {
    sheep(h, l, lo, hi).into_iter().map(|(_, p)| p).collect()
}
pub fn shear(h: &mut dyn ServerHost, l: LevelRef, robot: EntityRef, p: Pos) -> bool {
    let Some(at) = robot.position(&*h) else {
        return false;
    };
    for (e, _) in sheep(h, l, p, p) {
        let Some(pos) = e.position(&*h) else { continue };
        if (0..3).map(|i| (at[i] - pos[i]).powi(2)).sum::<f64>() <= 2.25
            && h.mob(e).is_some_and(|m| m.shear(h))
        {
            return true;
        }
    }
    false
}
