//! 四种激光台不依赖宿主的规则。
use super::json::{self, Json};
use super::recipe::{self, Ingredient, RecipeDef, ResultSpec, StackView};

pub fn integration(id: &str, text: &str) -> Option<RecipeDef> {
    let root = json::parse(text).ok()?;
    let Json::Number(mj) = root.get("energy")?.get("mj")? else {
        return None;
    };
    if *mj <= 0. || mj.fract() != 0. || *mj > 281474976. {
        return None;
    }
    fn count(v: &Json) -> Option<u32> {
        match v.get("count") {
            None => Some(1),
            Some(Json::Number(n)) if n.fract() == 0. && (1.0..=64.0).contains(n) => Some(*n as u32),
            _ => None,
        }
    }
    let ring = root.get("ingredients")?.array()?;
    if !(1..=8).contains(&ring.len()) {
        return None;
    }
    let mut ingredients = Vec::new();
    for v in std::iter::once(root.get("center")?).chain(ring) {
        let count = count(v)?;
        ingredients.push(match (v.get("item"), v.get("tag")) {
            (Some(item), None) => Ingredient::Item {
                item: item.string()?.into(),
                count,
            },
            (None, Some(tag)) => Ingredient::Tag {
                tag: tag.string()?.into(),
                count,
                members: vec![],
            },
            _ => return None,
        });
    }
    let result = root.get("result")?;
    Some(RecipeDef {
        id: id.into(),
        energy: *mj as i64 * COST,
        ingredients,
        result: ResultSpec {
            item: result.get("item")?.string()?.into(),
            count: count(result)?,
            nbt: None,
        },
    })
}

pub fn matches(def: &RecipeDef, slots: &[Option<StackView>]) -> Option<u32> {
    if slots.len() != 9 {
        return None;
    }
    let center = slots[0].as_ref()?;
    let first = def.ingredients.first()?;
    if !recipe::matches_ingredient(first, center) || center.count < first.count() {
        return None;
    }
    let mut ring = def.clone();
    ring.ingredients.remove(0);
    recipe::consume(&ring, &mut slots[1..].to_vec(), true, true).then_some(first.count())
}

#[test]
fn exact_ring() {
    let raw = r#"{"center":{"item":"a","count":2},"ingredients":[{"item":"b","count":3}],"result":{"item":"c"},"energy":{"mj":7}}"#;
    let def = integration("test", raw).unwrap();
    let mut slots = vec![None; 9];
    let stack = |id: &str, n| {
        Some(StackView {
            item: id.into(),
            count: n,
            nbt: None,
        })
    };
    slots[0] = stack("a", 4);
    slots[3] = stack("b", 1);
    slots[8] = stack("b", 2);
    assert_eq!(matches(&def, &slots), Some(2));
    slots[6] = stack("b", 1);
    assert_eq!(matches(&def, &slots), None);
    assert!(integration("test", &raw.replace("7", "7.5")).is_none());
}

pub const COST: i64 = 1_000_000;
pub fn demand(capacity: u32, stored: u32) -> i64 {
    i64::from(capacity.saturating_sub(stored).min(i32::MAX as u32)) * COST
}
pub fn available(power: i64) -> u32 {
    (power / COST).clamp(0, i32::MAX as i64) as u32
}
#[test]
fn charge_limits() {
    assert_eq!(available(6_400_000), 6);
    assert_eq!(available(999_999), 0);
    assert_eq!(available(i64::MAX), i32::MAX as u32);
    assert_eq!(demand(32, 33), 0);
    assert_eq!(demand(32, 7), 25_000_000);
}

pub const CRAFT: i64 = 500 * COST;

/// 黑名单先于去重。相同板可以有多种不同费用。
pub fn options<'a>(
    rows: impl IntoIterator<Item = (&'a str, &'a str, i64)>,
    denied: impl Fn(&str) -> bool,
) -> Vec<(i64, String)> {
    let mut list = rows
        .into_iter()
        .filter(|(id, key, cost)| !denied(id) && !key.is_empty() && *cost > 0)
        .map(|(_, key, cost)| (cost, key.to_owned()))
        .collect::<Vec<_>>();
    list.sort();
    list.dedup();
    list.truncate(512);
    list
}

/// 编程选择以页内下标存盘，负数代表取消。越界或损坏的存档不能选中其它板。
pub fn selection(page: i32, slot: i32, count: usize) -> Option<usize> {
    if !(0..24).contains(&slot) {
        return None;
    }
    usize::try_from(page)
        .ok()?
        .checked_mul(24)?
        .checked_add(slot as usize)
        .filter(|i| *i < count)
}

/// 计算蓝图中每个物品在材料槽的扣除量，缺料时指出第一个缺少的样品。
pub fn allocate<S>(
    pattern: &[Option<S>],
    slots: &[Option<S>],
    same: impl Fn(&S, &S) -> bool,
    count: impl Fn(&S) -> u32,
) -> Result<Vec<u32>, usize> {
    let mut used = vec![0; slots.len()];
    for (i, sample) in pattern.iter().enumerate() {
        let Some(sample) = sample else { continue };
        let Some(j) = slots.iter().enumerate().position(|(j, s)| {
            s.as_ref()
                .is_some_and(|s| same(s, sample) && used[j] < count(s))
        }) else {
            return Err(i);
        };
        used[j] += 1;
    }
    Ok(used)
}

#[test]
fn variants_and_pages() {
    let variants = options(
        [
            ("a", "miner", 5),
            ("b", "miner", 5),
            ("c", "miner", 2),
            ("d", "builder", 2),
            ("e", "picker", 1),
        ],
        |id| matches!(id, "a" | "e"),
    );
    assert_eq!(
        variants,
        [
            (2, "builder".into()),
            (2, "miner".into()),
            (5, "miner".into())
        ]
    );
    assert_eq!(selection(1, 1, 26), Some(25));
    assert_eq!(selection(1, 2, 26), None);
    assert_eq!(selection(0, -1, 26), None);
}
#[test]
fn chained_materials() {
    let allocate_for = |a: &[Option<(u8, u32)>], b: &[Option<(u8, u32)>]| {
        allocate(a, b, |x, y| x.0 == y.0, |x| x.1)
    };
    let wood = Some((1, 1));
    let plank = Some((2, 1));
    assert_eq!(allocate_for(&[wood], &[None, wood]), Ok(vec![0, 1]));
    assert_eq!(allocate_for(&[plank, None, plank], &[plank]), Err(2));
    assert_eq!(
        allocate_for(&[plank, None, plank], &[Some((2, 4))]),
        Ok(vec![2])
    );
    assert_eq!(CRAFT * 2, 1_000_000_000);
}

/// 选项按页和页内下标存盘。无选择也要保留当前页，非法页不能映射到其它有效配方。
pub fn program_state(page: i32, slot: Option<i32>) -> (i32, i32) {
    if !(0..=21).contains(&page) {
        return (0, -1);
    }
    (
        page,
        slot.filter(|s| selection(page, *s, 512).is_some())
            .unwrap_or(-1),
    )
}

#[test]
fn program_roundtrip() {
    for index in 0..512 {
        let (page, slot) = program_state(index / 24, Some(index % 24));
        assert_eq!(selection(page, slot, 512), Some(index as usize));
    }
    assert_eq!(program_state(3, None), (3, -1));
    assert_eq!(program_state(21, Some(8)), (21, -1));
    assert_eq!(program_state(-2, Some(2)), (0, -1));
    assert_eq!(program_state(22, Some(0)), (0, -1));
}
