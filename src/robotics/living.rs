//! 活体目标不进存档，到达时重查范围、羊的年龄和剪毛状态。
use super::ai::Pos;
use mod_api::*;

fn targets(
    board: &str,
    h: &mut dyn ServerHost,
    l: LevelRef,
    lo: Pos,
    hi: Pos,
) -> Vec<(EntityRef, Pos)> {
    let entities = l
        .entities_in(&*h, lo.map(f64::from), hi.map(|x| f64::from(x) + 1.))
        .unwrap_or_default();
    entities
        .into_iter()
        .take(256)
        .filter_map(|e| {
            let kind = e.kind(&*h)?.id(&*h);
            match board {
                "shepherd" if kind == "minecraft:sheep" => {}
                "butcher"
                    if h.entity_type_is_animal(&kind)
                        && !matches!(
                            kind.as_str(),
                            "minecraft:cat" | "minecraft:wolf" | "minecraft:ocelot"
                        ) => {}
                "knight" if h.entity_type_is_enemy(&kind) || kind == "minecraft:wolf" => {}
                _ => return None,
            }
            let p = e.block_position(&*h)?;
            if !(0..3).all(|i| (lo[i]..=hi[i]).contains(&p[i])) {
                return None;
            }
            let living = h.living(e)?;
            if !living.alive(&*h)? || (board == "shepherd" && living.baby(&*h)?) {
                return None;
            }
            let data = e.nbt(h)?;
            match board {
                "shepherd" if crate::core::data::byte(&data, "Sheared") != 0 => return None,
                "butcher"
                    if data.get(&"CustomName".into()).is_some()
                        || data.get(&"Owner".into()).is_some()
                        || crate::core::data::byte(&data, "Tame") != 0 =>
                {
                    return None;
                }
                "knight"
                    if kind == "minecraft:wolf"
                        && crate::core::data::int(&data, "AngerTime") <= 0 =>
                {
                    return None;
                }
                _ => {}
            }
            Some((e, p))
        })
        .collect()
}
pub fn candidates(board: &str, h: &mut dyn ServerHost, l: LevelRef, lo: Pos, hi: Pos) -> Vec<Pos> {
    targets(board, h, l, lo, hi)
        .into_iter()
        .map(|(_, p)| p)
        .collect()
}
pub fn perform(
    board: &str,
    held: &ItemStack,
    h: &mut dyn ServerHost,
    l: LevelRef,
    robot: EntityRef,
    p: Pos,
) -> bool {
    let Some(at) = robot.position(&*h) else {
        return false;
    };
    for (e, _) in targets(board, h, l, p, p) {
        let Some(pos) = e.position(&*h) else { continue };
        let distance = (0..3).map(|i| (at[i] - pos[i]).powi(2)).sum::<f64>();
        if board == "shepherd" {
            return distance <= 2.25 && h.mob(e).is_some_and(|m| m.shear(h));
        }
        if distance > 4.0 {
            continue;
        }
        let damage = attack_damage(&*h, held);
        return damage > 0.
            && e.hurt(h, "minecraft:mob_attack", damage, Some(robot), Some(robot)) == Some(true);
    }
    false
}

fn attack_damage(h: &dyn Host, held: &ItemStack) -> f32 {
    let mut value = 2.;
    let Some(component) = ComponentId::new("minecraft:attribute_modifiers") else {
        return value;
    };
    if let Some(Tag::List(entries)) = ItemResource::of(held).value(h, &component) {
        for entry in entries {
            let Tag::Compound(n) = entry else { continue };
            if !matches!(n.get(&"type".into()),Some(Tag::String(id)) if id.to_string_lossy()=="minecraft:attack_damage")
            {
                continue;
            }
            let amount = match n.get(&"amount".into()) {
                Some(Tag::Double(v)) => f64::from_bits(*v) as f32,
                Some(Tag::Float(v)) => f32::from_bits(*v),
                Some(Tag::Int(v)) => *v as f32,
                _ => continue,
            };
            if matches!(n.get(&"operation".into()),Some(Tag::String(op)) if op.to_string_lossy()!="add_value")
            {
                value *= 1. + amount;
            } else {
                value += amount;
            }
        }
    }
    value
}
