//! 组装台的门共用一个物品键。工作台必须根据输入组件生成新组件。
use super::*;

pub struct Change;
fn flip(grid: &CraftingGrid) -> Option<ItemStack> {
    let mut items = grid.cells.iter().flatten();
    let item = items.next()?;
    let gate = &GATES[0];
    if items.next().is_some() || item.item() != gate.item()? {
        return None;
    }
    let data = gate.create_from(item);
    let source = item_gate(&data)?;
    let mut tag = Compound::new();
    for key in ["material", "modifier"] {
        util::put(&mut tag, key, Tag::Byte(util::byte(source, key)));
    }
    util::put(
        &mut tag,
        "logic",
        Tag::Byte(i8::from(util::byte(source, "logic") == 0)),
    );
    let mut output = Compound::new();
    util::put(&mut output, "gate", Tag::Compound(tag));
    gate.pick(&output)
}
impl CraftingRecipeKind for Change {
    type Value = String;
    fn codec(&self) -> Option<CraftingRecipeCodec<String>> {
        Some(CraftingRecipeCodec::wire())
    }
    fn decode(&self, json: &str) -> Result<String, String> {
        Ok(json.to_owned())
    }
    fn write(&self, data: &String) -> Result<String, String> {
        Ok(data.clone())
    }
    fn matches(&self, _: &String, grid: CraftingGrid) -> bool {
        flip(&grid).is_some()
    }
    fn assemble(&self, _: &String, grid: CraftingGrid) -> Option<ItemStack> {
        flip(&grid)
    }
}
