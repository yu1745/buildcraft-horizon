//! 一行的 Fp、Ft、Fm 分别占 1、2、4 位。物品标签由宿主读取。
fn parts(tag: &str) -> Option<(&str, &str)> {
    let (ns, path) = tag.split_once(':')?;
    if !matches!(ns, "c" | "forge") {
        return None;
    }
    let (kind, mat) = path.rsplit_once('/')?;
    (matches!(
        kind,
        "ingots"
            | "nuggets"
            | "dusts"
            | "gems"
            | "ores"
            | "raw_materials"
            | "storage_blocks"
            | "plates"
            | "rods"
            | "gears"
            | "wires"
            | "sheets"
            | "crystals"
    ) && !mat.is_empty())
    .then_some((kind, mat))
}
pub fn matches(flags: u8, same: bool, exact: bool, a: &[String], b: &[String]) -> bool {
    let mode = flags & 6;
    if mode == 0 {
        return same && (flags & 1 == 0 || exact);
    }
    let mut handled = false;
    for tag in a {
        if let Some((form, mat)) = parts(tag) {
            handled = true;
            if b.iter().any(|other| {
                parts(other).is_some_and(|(f, m)| match mode {
                    2 => form == f,
                    4 => mat == m,
                    _ => tag == other,
                })
            }) {
                return true;
            }
        }
    }
    if mode == 2 {
        let tools = [
            "minecraft:axes",
            "minecraft:pickaxes",
            "minecraft:shovels",
            "minecraft:hoes",
            "minecraft:swords",
            "bc:shears",
        ];
        let mask = |tags: &[String]| {
            tools.iter().enumerate().fold(0, |bits, (i, t)| {
                if tags.iter().any(|v| v == t) {
                    bits | (1 << i)
                } else {
                    bits
                }
            })
        };
        let x = mask(a);
        let y = mask(b);
        if x != 0 {
            handled = true;
            if if flags & 1 != 0 { x == y } else { x & y == x } {
                return true;
            }
        }
        for tag in a {
            if matches!(
                tag.as_str(),
                "minecraft:head_armor"
                    | "minecraft:chest_armor"
                    | "minecraft:leg_armor"
                    | "minecraft:foot_armor"
                    | "bc:food"
                    | "bc:bucket"
            ) {
                handled = true;
                if b.contains(tag) {
                    return true;
                }
            }
        }
        if !handled {
            return same;
        }
    }
    false
}
#[test]
fn filters() {
    let iron = ["c:ingots/iron".into()];
    let gold = ["forge:ingots/gold".into()];
    let nugget = ["c:nuggets/iron".into()];
    assert!(matches(0, true, false, &iron, &iron));
    assert!(!matches(1, true, false, &iron, &iron));
    assert!(matches(2, false, false, &iron, &gold));
    assert!(!matches(2, false, false, &iron, &nugget));
    assert!(matches(4, false, false, &iron, &nugget));
    assert!(!matches(4, false, false, &iron, &gold));
    assert!(matches(6, false, false, &iron, &iron));
    assert!(!matches(6, false, false, &iron, &nugget));
    assert!(!matches(
        4,
        true,
        true,
        &["minecraft:logs".into()],
        &["minecraft:logs".into()]
    ));
    assert!(matches(2, true, false, &[], &[]));
    assert!(!matches(6, true, true, &[], &[]));
}
