//! The map location (`buildcraftcore:map_location`): BCCE's `ItemMapLocation`.
//!
//! Right-click a block and the item records that block: a spot (position and clicked face), or,
//! when the block entity is an area or a path provider, the whole box or path. Shift-right-click
//! clears it. The recorded kind picks the item's picture (the model's `range_dispatch` asks this
//! file for BCCE's `(8 - meta) / 8`), and the tooltip reads back what was recorded.
//!
//! **What belongs to other packages.** BCCE asks the block entity whether it is an
//! `IAreaProvider`/`IPathProvider`/`IZone`. Horizon has no Java interfaces, so this file asks the
//! block entity's saved data with the keys the future packages write, and a provider registers its
//! key here:
//!
//! - `VOLUME` — `buildcraftcore:marker_volume` and the zone planner (19, 28): an int array
//!   `Vol = [xMin, yMin, zMin, xMax, yMax, zMax]`, the shape spike-04 wrote;
//! - `PATHS` — the path markers (19): a list of block positions under `Path`;
//! - `ZONE` — the zone planner (28): a `ZonePlan`'s own data.
//!
//! Until those packages exist, a block without one of these keys records a spot, exactly as BCCE
//! does for a block that is none of the providers.

use mod_api::*;

use super::data;

/// BCCE's `MapLocationType`; its ordinal is the damage BCCE gives a recorded stack.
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

/// BCCE's `ItemMapLocation.STORAGE_TAGS`, the keys shift-right-click removes.
const STORAGE_TAGS: [&str; 14] = [
    "kind", "Damage", "x", "y", "z", "side", "xMin", "xMax", "yMin", "yMax", "zMin", "zMax", "path",
    "chunkMapping",
];

/// The stack's recorded kind.
pub fn kind(stack: &ItemStack) -> Kind {
    let tag = data::custom_data(stack);
    match tag.get(&"kind".into()) {
        Some(Tag::Byte(value)) => Kind::from_saved(*value),
        _ => Kind::Clean,
    }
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
                lines.push(Text::literal(format!("{{{x}, {y}, {z}, {}}}", crate::util::SIDES[side])));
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
                let size = match tag.get(&"path".into()) {
                    Some(Tag::List(list)) => list.len(),
                    _ => 0,
                };
                if size > 0 {
                    let first = match tag.get(&"path".into()) {
                        Some(Tag::List(list)) => list.first().and_then(|entry| match entry {
                            Tag::IntArray(values) if values.len() == 3 => {
                                Some([values[0], values[1], values[2]])
                            }
                            Tag::LongArray(values) if values.len() == 1 => Some([
                                (values[0] >> 38) as i32,
                                (values[0] << 52 >> 52) as i32,
                                (values[0] << 26 >> 38) as i32,
                            ]),
                            _ => None,
                        }),
                        _ => None,
                    };
                    if let Some([x, y, z]) = first {
                        lines.push(Text::literal(format!("{{{x}, {y}, {z}}}, (+{} elements)", size - 1)));
                    }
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
}

/// BCCE's `getPointFace`: the saved `side` byte, up when out of range.
fn side_of(tag: &Compound) -> Option<usize> {
    let side = data::byte(tag, "side");
    (0..6).contains(&(side as i32)).then_some(side as usize)
}
