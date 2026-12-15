//! 条纹管的方向、处理顺序和回缩约束。
pub fn facing(dir: i8, mask: u8) -> i8 {
    if (0..6).contains(&dir) && mask & (1 << dir) == 0 {
        dir
    } else if mask.count_ones() == 1 {
        (mask.trailing_zeros() as i8) ^ 1
    } else {
        -1
    }
}
pub fn retract(mask: u8, machines: u8, back: u8) -> bool {
    machines == 0 && mask & (1 << back) != 0 && mask.count_ones() <= 2
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Plant,
    Shear,
    Extend,
    Retract,
    Hoe,
    Bucket,
    BoneMeal,
    Place,
    Drop,
}
pub fn action(id: &str, pipe: Option<&str>, block: bool) -> Action {
    if id.ends_with("_seeds")
        || matches!(
            id,
            "minecraft:potato" | "minecraft:carrot" | "minecraft:nether_wart"
        )
    {
        Action::Plant
    } else if id == "minecraft:shears" {
        Action::Shear
    } else if let Some(k) = pipe {
        match k {
            "void_item" => Action::Retract,
            _ if k.ends_with("_item") => Action::Extend,
            _ => Action::Drop,
        }
    } else if id.ends_with("_hoe") {
        Action::Hoe
    } else if matches!(
        id,
        "minecraft:water_bucket" | "minecraft:lava_bucket" | "minecraft:bucket"
    ) {
        Action::Bucket
    } else if id=="minecraft:bone_meal"{Action::BoneMeal
    } else if block {
        Action::Place
    } else {
        Action::Drop
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn faces() {
        for s in 0..6 {
            assert_eq!(facing(-1, 1 << s), s ^ 1);
            assert_eq!(facing(s, 1 << s), s ^ 1);
        }
        assert_eq!(facing(5, 9), 5);
        assert_eq!(facing(3, 9), -1);
        assert_eq!(facing(-1, 0), -1)
    }
    #[test]
    fn extension() {
        assert!(retract(36, 0, 5));
        for (m, t) in [(4, 0), (36, 4), (37, 0)] {
            assert!(!retract(m, t, 5))
        }
    }
    #[test]
    fn handlers() {
        use Action::*;
        for (id, kind, block, a) in [
            ("wheat_seeds", None, true, Plant),
            ("shears", None, false, Shear),
            ("x", Some("stone_item"), true, Extend),
            ("x", Some("void_item"), true, Retract),
            ("x", Some("stone_fluid"), true, Drop),
            ("stone_hoe", None, false, Hoe),
            ("bucket", None, false, Bucket),
            ("stone", None, true, Place),
            ("stick", None, false, Drop),
        ] {
            assert_eq!(action(&format!("minecraft:{id}"), kind, block), a)
        }
    }
}
