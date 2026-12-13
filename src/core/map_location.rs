//! The map location (`buildcraftcore:map_location`): BCCE's `ItemMapLocation`.
//!
//! Right-click a block and the item records it: a spot (position and clicked face), or, when the
//! block entity is an area or a path provider, the whole box or path. Shift-right-click (on a block
//! or in the air) clears it. The recorded kind picks the item's picture (the model's
//! `range_dispatch` asks this file for BCCE's `(8 - meta) / 8`), and the tooltip reads back what
//! was recorded.
//!
//! **Where a provider's box or path comes from.** Horizon has no Java interfaces, so a package that
//! marks out an area or a path registers a `Reader` here and answers for its own block entity. With
//! no reader, this file reads the block entity's own saved data the way BCCE's `Box` saves it:
//! `min` and `max`, each a block position (`NbtUtils.writeBlockPos`'s packed long, or three
//! ints), and a path under `path`, a list of block positions. Package 19 (the volume and path
//! markers) and 28 (the zone planner, a `Located::Zone`) call `register_reader`; until they do, a
//! marker block records as a spot, exactly as BCCE does for a block that is neither provider.
//!
//! **What BCCE keeps that this file does not.** BCCE's `MapLocationType.setToStack` puts the kind
//! in the stack's damage value as well as in `kind`, because a 1.20 damage value is what its model
//! predicate reads. Here the kind lives in the custom data alone and the model reads it through
//! `MAP_PROPERTY`: the damage value would make two recorded stacks of the same colour stop
//! stacking for nothing, and the item's declared limit is 16 until it is recorded (1 after).

use mod_api::*;

use super::data;
use crate::util::{self, Pos};

/// BCCE's `MapLocationType`; its ordinal is the picture the item model asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Clean = 0,
    Spot = 1,
    Area = 2,
    Path = 3,
    Zone = 4,
    PathRepeating = 5,
}

impl Kind {
    /// The `kind` byte BCCE saves in the custom data.
    fn saved(self) -> Option<i8> {
        match self {
            Self::Clean => None,
            Self::Spot => Some(0),
            Self::Area => Some(1),
            Self::Path => Some(2),
            Self::Zone => Some(3),
            Self::PathRepeating => Some(4),
        }
    }

    fn from_saved(value: i8) -> Self {
        match value {
            0 => Self::Spot,
            1 => Self::Area,
            2 => Self::Path,
            3 => Self::Zone,
            4 => Self::PathRepeating,
            _ => Self::Clean,
        }
    }

    /// BCCE's item model property: `(8 - meta) / 8`, which picks the picture.
    pub fn picture_value(self) -> f32 {
        (8.0 - self as i32 as f32) / 8.0
    }
}

/// What a provider block reports, BCCE's `IAreaProvider` and `IPathProvider`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Located {
    /// A box's two corners, both inclusive (`IAreaProvider.min`/`max`).
    Area { min: Pos, max: Pos },
    /// A path's markers in order (`IPathProvider.getPath`).
    Path(Vec<Pos>),
    /// A zone planner's plan (28): the plan's own saved data, kept in the stack as it is.
    Zone(Compound),
}

/// What one package's provider block entity records: `None` when the block is not its provider.
pub type Reader = fn(&dyn Host, BlockEntityRef) -> Option<Located>;

static READERS: std::sync::LazyLock<std::sync::Mutex<Vec<Reader>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(Vec::new()));

/// Registers a provider's reader. Called from the owning package's `Hooks::register`.
pub fn register_reader(reader: Reader) {
    if let Ok(mut readers) = READERS.lock()
        && !readers.contains(&reader)
    {
        readers.push(reader);
    }
}

/// BCCE's `ItemMapLocation.STORAGE_TAGS`, the keys shift-right-click removes.
const STORAGE_TAGS: [&str; 15] = [
    "kind", "Damage", "x", "y", "z", "side", "xMin", "xMax", "yMin", "yMax", "zMin", "zMax", "path",
    "chunkMapping", "name",
];

/// The stack's recorded kind.
pub fn kind(stack: &ItemStack) -> Kind {
    let tag = data::custom_data(stack);
    match tag.get(&"kind".into()) {
        Some(Tag::Byte(value)) => Kind::from_saved(*value),
        _ => Kind::Clean,
    }
}

/// What the block at `pos` records: a registered provider's answer first, then the block
/// entity's own saved `min`/`max` box or `path`.
pub fn located(host: &dyn Host, level: LevelRef, pos: Pos) -> Option<Located> {
    let entity = host.block_entity(level, pos)?;
    let readers = READERS.lock().map(|readers| readers.clone()).unwrap_or_default();
    for reader in readers {
        if let Some(located) = reader(host, entity) {
            return Some(located);
        }
    }
    saved(host, entity)
}

/// The default reader: BCCE's `Box.writeToNBT` (`min`/`max`) and a `path` list.
fn saved(host: &dyn Host, entity: BlockEntityRef) -> Option<Located> {
    let tag = entity.data(host)?;
    if let Some(Tag::List(path)) = tag.get(&"path".into()) {
        let path: Vec<Pos> = path.iter().filter_map(read_pos).collect();
        if !path.is_empty() {
            return Some(Located::Path(path));
        }
    }
    let min = read_pos(tag.get(&"min".into())?)?;
    let max = read_pos(tag.get(&"max".into())?)?;
    Some(Located::Area { min, max })
}

/// A saved block position: `NbtUtils.readBlockPos`'s packed long, or three ints.
fn read_pos(tag: &Tag) -> Option<Pos> {
    match tag {
        Tag::LongArray(values) if values.len() == 1 => {
            let packed = values[0];
            Some([
                (packed >> 38) as i32,
                (packed << 52 >> 52) as i32,
                (packed << 26 >> 38) as i32,
            ])
        }
        Tag::IntArray(values) if values.len() == 3 => Some([values[0], values[1], values[2]]),
        _ => None,
    }
}

/// `NbtUtils.writeBlockPos`: x's low 26 bits, z's next 26, y's low 12.
fn write_pos(pos: Pos) -> i64 {
    ((i64::from(pos[0]) & 0x3FF_FFFF) << 38)
        | ((i64::from(pos[2]) & 0x3FF_FFFF) << 12)
        | (i64::from(pos[1]) & 0xFFF)
}

/// `Direction.get3DDataValue` of the clicked face's normal.
fn face_index(face: [i32; 3]) -> i8 {
    (0..6).find(|side| util::NORMAL[*side] == face).unwrap_or(1) as i8
}

/// The tooltip BCCE builds from the recorded data.
pub struct MapPart;

#[mod_api::horizon_part]
impl ItemPart for MapPart {
    fn tooltip(&self, _: &dyn ClientHost, event: &mut TooltipEvent<'_>) {
        let tag = data::custom_data(event.stack);
        let mut lines = Vec::new();
        if let Some(Tag::String(name)) = tag.get(&"name".into())
            && let Ok(name) = name.to_string()
            && !name.is_empty()
        {
            lines.push(Text::literal(name));
        }
        let kind = kind(event.stack);
        match kind {
            Kind::Spot => {
                let (x, y, z) = (data::int(&tag, "x"), data::int(&tag, "y"), data::int(&tag, "z"));
                let side = side_of(&tag).unwrap_or(1);
                lines.push(Text::literal(format!("{{{x}, {y}, {z}, {}}}", util::SIDES[side])));
            }
            Kind::Area => {
                let (x, y, z) = (data::int(&tag, "xMin"), data::int(&tag, "yMin"), data::int(&tag, "zMin"));
                let (x_length, y_length, z_length) = (
                    data::int(&tag, "xMax") - x + 1,
                    data::int(&tag, "yMax") - y + 1,
                    data::int(&tag, "zMax") - z + 1,
                );
                lines.push(Text::literal(format!(
                    "{{{x}, {y}, {z}}} + {{{x_length} x {y_length} x {z_length}}}"
                )));
            }
            Kind::Path | Kind::PathRepeating => {
                if let Some(Tag::List(path)) = tag.get(&"path".into())
                    && let Some([x, y, z]) = path.first().and_then(read_pos)
                {
                    lines.push(Text::literal(format!(
                        "{{{x}, {y}, {z}}}, (+{} elements)",
                        path.len() - 1
                    )));
                }
            }
            Kind::Clean | Kind::Zone => {}
        }
        if kind != Kind::Clean {
            lines.push(Text::translate("buildcraft.item.nonclean.usage", vec![]));
        }
        for line in lines {
            event.lines.push((line, u32::MAX));
        }
    }

    fn use_on(&self, host: HostSide<'_>, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        // BCCE's `onItemUseFirst`/`useOn`: the client predicts nothing.
        let HostSide::Server(host) = host else { return None };
        let player = host.player(event.player)?;
        if player.is_secondary_use_active(&*host) == Some(true) {
            return Some(clear(host, &player, event.hand, event.stack));
        }
        Some(write_location(host, &player, event.hand, event.stack, event.pos, event.face))
    }

    fn use_item(&self, host: HostSide<'_>, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        // BCCE's `use`: shift-right-click in the air clears the item.
        let HostSide::Server(host) = host else { return None };
        let player = host.player(event.player)?;
        if player.is_secondary_use_active(&*host) != Some(true) {
            return None;
        }
        Some(clear(host, &player, event.hand, event.stack))
    }

    fn on_item_use_first(
        &self,
        host: &mut dyn ServerHost,
        event: &mut OnItemUseFirstEvent<'_>,
    ) -> Option<InteractionResult> {
        // BCCE's `ItemMapLocation.onItemUseFirst`: the same answer before the block's own use, so
        // a block that would open a menu (a chest, a furnace) still records the spot.
        let click = *event.click;
        let player = host.player(click.player)?;
        if player.is_secondary_use_active(&*host) == Some(true) {
            return Some(clear(host, &player, click.hand, event.stack));
        }
        Some(write_location(host, &player, click.hand, event.stack, click.pos, click.hit.face))
    }
}

/// BCCE's `clearMarkerData`: every recorded key goes, the stack limit returns to the item's 16.
fn clear(host: &mut dyn ServerHost, player: &PlayerRef, hand: Hand, stack: &ItemStack) -> InteractionResult {
    if kind(stack) == Kind::Clean {
        return InteractionResult::Pass;
    }
    let mut tag = data::custom_data(stack);
    for key in STORAGE_TAGS {
        tag.remove(&key.into());
    }
    let tag = (!tag.is_empty()).then_some(tag);
    let Some(next) = data::stack_with_optional_data(&*host, stack, tag, None) else {
        return InteractionResult::Fail;
    };
    write_hand(host, player, hand, next);
    InteractionResult::SuccessServer
}

/// BCCE's `writeLocationToMap`: the spot, box or path the block at `pos` gives.
fn write_location(
    host: &mut dyn ServerHost,
    player: &PlayerRef,
    hand: Hand,
    stack: &ItemStack,
    pos: Pos,
    face: [i32; 3],
) -> InteractionResult {
    if kind(stack) != Kind::Clean {
        return InteractionResult::Fail;
    }
    let Some(level) = player.level(&*host) else { return InteractionResult::Fail };
    // One is split off a stack outside creative mode, so the rest stay blank (BCCE's
    // `splitFromStack`).
    let split = stack.count() > 1 && player.is_creative(&*host) != Some(true);
    let mut tag = data::custom_data(stack);
    let kind = match located(&*host, level, pos) {
        Some(Located::Area { min, max }) => {
            tag.insert("xMin".into(), Tag::Int(min[0]));
            tag.insert("yMin".into(), Tag::Int(min[1]));
            tag.insert("zMin".into(), Tag::Int(min[2]));
            tag.insert("xMax".into(), Tag::Int(max[0]));
            tag.insert("yMax".into(), Tag::Int(max[1]));
            tag.insert("zMax".into(), Tag::Int(max[2]));
            Kind::Area
        }
        Some(Located::Path(path)) => {
            // A path that ends where it began runs on around (BCCE's `PATH_REPEATING`).
            let repeating = path.len() > 1 && path.first() == path.last();
            let list = path.iter().map(|at| Tag::LongArray(vec![write_pos(*at)])).collect();
            tag.insert("path".into(), Tag::List(list));
            if repeating { Kind::PathRepeating } else { Kind::Path }
        }
        Some(Located::Zone(plan)) => {
            for (key, value) in plan {
                tag.insert(key, value);
            }
            Kind::Zone
        }
        None => {
            tag.insert("side".into(), Tag::Byte(face_index(face)));
            tag.insert("x".into(), Tag::Int(pos[0]));
            tag.insert("y".into(), Tag::Int(pos[1]));
            tag.insert("z".into(), Tag::Int(pos[2]));
            Kind::Spot
        }
    };
    let Some(saved) = kind.saved() else { return InteractionResult::Fail };
    tag.insert("kind".into(), Tag::Byte(saved));
    let Some(mut recorded) = data::stack_with_optional_data(&*host, stack, Some(tag), Some(1)) else {
        return InteractionResult::Fail;
    };
    if split {
        let Some(rest) = stack.clone().shrink(1) else { return InteractionResult::Fail };
        write_hand(host, player, hand, rest);
        let _ = player.give_stack(host, recorded);
    } else {
        let _ = recorded.set_count(stack.count());
        write_hand(host, player, hand, recorded);
    }
    InteractionResult::SuccessServer
}

/// BCCE's `player.setItemInHand` and `inventoryMenu.broadcastChanges`: the slot the click used.
fn write_hand(host: &mut dyn ServerHost, player: &PlayerRef, hand: Hand, stack: ItemStack) {
    let Some(slot) = super::hand_slot(&*host, player, hand) else { return };
    let _ = player.set_inventory_slot(host, slot, Some(stack));
}

/// BCCE's `getPointFace`: the saved `side` byte, up when out of range.
fn side_of(tag: &Compound) -> Option<usize> {
    let side = data::byte(tag, "side");
    (0..6).contains(&(side as i32)).then_some(side as usize)
}
