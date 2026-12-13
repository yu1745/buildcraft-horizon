//! Painting a block: BCCE's `CustomPaintHelper`, `SoundUtil.playChangeColour`, and the sign
//! half of `ItemPaintbrush_BC8`.
//!
//! A colour goes on by block id, because Horizon has no Java classes to switch on. A block whose
//! id begins with a dye's name (`red_wool`, `light_gray_glazed_terracotta`) becomes the same name
//! under the new dye, and the six undyed families gain or lose one: `glass`, `glass_pane`,
//! `terracotta`, `candle`, `candle_cake` and `shulker_box` (the clean brush, BCCE's
//! `DyeColor`-less brush, washes those six back). Every property the new block shares with the old
//! one is copied, so a turned stair stays turned and a waterlogged block stays logged; a bed turns
//! both halves together, and the block entity's saved data is carried over, so a shulker box keeps
//! its items and a banner its patterns. A write that cannot find its block entity again is undone.
//!
//! BCCE's `RECOLOR_MAP` names block *classes*; every class it names (`GlazedTerracottaBlock`,
//! `CandleBlock`, `CandleCakeBlock`, `StainedGlassBlock`, `StainedGlassPaneBlock`,
//! `WoolCarpetBlock`, `BannerBlock`, `WallBannerBlock`, `BedBlock`, `ShulkerBoxBlock`,
//! `ConcretePowderBlock`) already has a dye-prefixed or a plain id, so switching on the id reaches
//! the same blocks. BCCE's `ICustomPaintHandler` (a package painting its own block) has no
//! horizon hook: such a package answers before this file runs (docs/wp01.md).
//!
//! Approximations, all in docs/wp01.md: BCCE writes with `2 | 16 | 32` and then calls
//! `updateNeighborsAt` itself, where `set_block` takes the neighbour flag instead; BCCE's
//! `level.mayInteract` (spawn protection, permissions) has no Horizon read, so only `mayBuild`
//! is asked.

use mod_api::*;

use super::items;
use crate::util::{self, Pos};

/// What a paint came to, BCCE's `InteractionResult` for one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The block took the colour (BCCE's `SUCCESS`).
    Painted,
    /// Nothing changed: no such colour, the same colour, a waxed sign, or a refused write.
    Refused,
}

/// BCCE's `ItemPaintbrush_BC8.useOn`: the visible sign face first, the block's own colour else.
pub fn paint(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    dye: Option<usize>,
    player: &PlayerRef,
    player_pos: [f64; 3],
) -> Outcome {
    let Some(state) = level.block_state(host, pos) else { return Outcome::Refused };
    if let Some(outcome) = paint_sign(host, level, pos, state, dye, player, player_pos) {
        return outcome;
    }
    if recolor(host, level, pos, state, dye) { Outcome::Painted } else { Outcome::Refused }
}

/// BCCE's `SoundUtil.playChangeColour`: a slime block's own volume and pitch ((1 + 1) / 2 and
/// 1 * 0.8), the squish for a colour and the empty bucket for the clean brush, whatever was painted.
pub fn play_change_colour(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, dye: Option<usize>) {
    let sound =
        if dye.is_some() { "minecraft:entity.slime.squish" } else { "minecraft:item.bucket.empty" };
    let at = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5];
    level.play_sound(host, sound, at, SoundSource::Blocks, 1.0, 0.8);
}

/// BCCE's `CustomPaintHelper.recoloredState`: the same block in `dye`'s colour, or washed for
/// `None`, with every property the two share. `None` when the block has no such colour.
pub fn recolored_state(host: &dyn Host, state: BlockState, dye: Option<usize>) -> Option<BlockState> {
    let states = host.block_states();
    let name = states.name(state.block()).ok()?.to_owned();
    let (namespace, path) = name.split_once(':')?;
    let suffix = suffix(path)?;
    let destination = match dye {
        Some(dye) => format!("{}_{suffix}", items::DYES[dye]),
        None => match suffix {
            "stained_glass" => "glass".to_owned(),
            "stained_glass_pane" => "glass_pane".to_owned(),
            "candle" | "candle_cake" | "terracotta" | "shulker_box" => suffix.to_owned(),
            _ => return None,
        },
    };
    let target = host.block_key(&format!("{namespace}:{destination}"))?;
    if target == state.block() {
        return None;
    }
    let mut colored: BlockState = states.of(target, &[]).ok()?.into();
    for property in states.definition(state.block())? {
        let Some(value) = state.property(&states, &property.name).ok().flatten() else { continue };
        if let Ok(next) = colored.with(&states, &property.name, value) {
            colored = next;
        }
    }
    Some(colored)
}

/// The block id's part after the dye's name, or the plain family a dye can join.
fn suffix(path: &str) -> Option<&str> {
    for dye in items::DYES {
        if let Some(rest) = path.strip_prefix(dye).and_then(|rest| rest.strip_prefix('_')) {
            return Some(rest);
        }
    }
    match path {
        "glass" => Some("stained_glass"),
        "glass_pane" => Some("stained_glass_pane"),
        "terracotta" | "candle" | "candle_cake" | "shulker_box" => Some(path),
        _ => None,
    }
}

/// BCCE's `CustomPaintHelper.recolorBlock`.
fn recolor(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, state: BlockState, dye: Option<usize>) -> bool {
    let (path, colored, keeps_entity) = {
        let states = host.block_states();
        let Ok(name) = states.name(state.block()) else { return false };
        let path = name.split_once(':').map_or(name, |(_, path)| path).to_owned();
        let Some(colored) = recolored_state(&*host, state, dye) else { return false };
        let keeps_entity = states.has_block_entity(colored) == Some(true);
        (path, colored, keeps_entity)
    };
    let previous = host.block_entity(level, pos);
    // A block entity that the new block cannot hold would lose what it keeps.
    if previous.is_some() && !keeps_entity {
        return false;
    }
    let saved = previous.and_then(|entity| entity.data(&*host));
    if path.ends_with("_bed") {
        return recolor_bed(host, level, pos, state, colored, dye);
    }
    if !write(host, level, pos, colored) {
        return false;
    }
    let Some(saved) = saved else { return true };
    let Some(entity) = host.block_entity(level, pos) else {
        write(host, level, pos, state);
        return false;
    };
    if entity.merge_data(host, saved.clone()).is_ok() {
        return true;
    }
    // The data did not load: put the block back, and its data with it.
    write(host, level, pos, state);
    if let Some(reverted) = host.block_entity(level, pos) {
        let _ = reverted.merge_data(host, saved);
    }
    false
}

/// A bed turns as a pair: both halves take the colour, or neither does.
fn recolor_bed(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    original: BlockState,
    colored: BlockState,
    dye: Option<usize>,
) -> bool {
    let (facing, part, partner_pos) = {
        let states = host.block_states();
        let get = |key: &str| original.property(&states, key).ok().flatten().map(str::to_owned);
        let (Some(facing), Some(part)) = (get("facing"), get("part")) else { return false };
        let Some(side) = util::direction(&facing) else { return false };
        // `BedBlock`: the foot's partner is toward `facing`, the head's the other way.
        let step = if part == "foot" { util::NORMAL[side] } else { util::NORMAL[side ^ 1] };
        (facing, part, [pos[0] + step[0], pos[1] + step[1], pos[2] + step[2]])
    };
    let (partner_facing, partner_part) = {
        let states = host.block_states();
        let Some(partner) = level.block_state(host, partner_pos) else { return false };
        if partner.block() != original.block() {
            return false;
        }
        let get = |key: &str| partner.property(&states, key).ok().flatten().map(str::to_owned);
        (get("facing"), get("part"))
    };
    if partner_facing.as_deref() != Some(facing.as_str()) || partner_part.as_deref() == Some(part.as_str()) {
        return false;
    }
    let Some(partner) = level.block_state(host, partner_pos) else { return false };
    let Some(colored_partner) = recolored_state(&*host, partner, dye) else { return false };
    if colored_partner.block() != colored.block() {
        return false;
    }
    if !write(host, level, pos, colored) {
        return false;
    }
    if !write(host, level, partner_pos, colored_partner) {
        write(host, level, pos, original);
        return false;
    }
    true
}

/// The world write, BCCE's `setBlock(pos, state, 2 | 16 | 32)` and its `updateNeighborsAt`:
/// clients are told, shape updates wait, nothing drops, neighbours hear of it once.
fn write(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, state: BlockState) -> bool {
    let flags = BlockUpdateFlags::CLIENTS
        | BlockUpdateFlags::KNOWN_SHAPE
        | BlockUpdateFlags::SUPPRESS_DROPS
        | BlockUpdateFlags::NEIGHBORS;
    level.set_block(host, pos, state, flags).unwrap_or(false)
}

/// BCCE's `paintSignText`: the colour of the face the player looks at, its lines and glow kept.
/// `None` for a block with no sign to paint, which is BCCE's `PASS`.
fn paint_sign(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: Pos,
    state: BlockState,
    dye: Option<usize>,
    player: &PlayerRef,
    player_pos: [f64; 3],
) -> Option<Outcome> {
    let entity = host.block_entity(level, pos)?;
    let saved = entity.data(&*host)?;
    let has_sign = ["front_text", "back_text"].iter().any(|key| saved.get(&(*key).into()).is_some());
    if !has_sign {
        return None;
    }
    // A clean brush has no colour to give, a waxed sign keeps the one it has, and a player who
    // may not build may not change it (BCCE's `type == null`, `sign.isWaxed()`, `mayBuild`).
    let Some(dye) = dye else { return Some(Outcome::Refused) };
    if player.may_build(&*host) != Some(true) || flag(&saved, "is_waxed") {
        return Some(Outcome::Refused);
    }
    let side = if faces_front(&*host, state, pos, player_pos) { "front_text" } else { "back_text" };
    let current = match saved.get(&side.into()) {
        Some(Tag::Compound(text)) => match text.get(&"color".into()) {
            Some(Tag::String(color)) => color.to_string().ok(),
            _ => None,
        },
        _ => None,
    };
    if current.as_deref() == Some(items::DYES[dye]) {
        return Some(Outcome::Refused);
    }
    let mut text = Compound::new();
    text.insert("color".into(), Tag::String(items::DYES[dye].into()));
    let mut patch = Compound::new();
    patch.insert(side.into(), Tag::Compound(text));
    match entity.merge_data(host, patch) {
        Ok(true) => Some(Outcome::Painted),
        _ => Some(Outcome::Refused),
    }
}

/// Whether the player stands on the side the front text faces (vanilla's
/// `SignBlockEntity.isFacingFrontText`). The renderer puts the front at the model's `+z` turned by
/// the sign's angle (`block_entity_render::sign`), so a standing sign's front faces south at
/// rotation 0 and a wall sign's front faces its `facing`.
fn faces_front(host: &dyn Host, state: BlockState, pos: Pos, player_pos: [f64; 3]) -> bool {
    let front = {
        let states = host.block_states();
        let get = |key: &str| state.property(&states, key).ok().flatten().map(str::to_owned);
        match get("facing").as_deref().and_then(util::direction) {
            Some(side) => Some(side),
            None => get("rotation")
                .and_then(|rotation| rotation.parse::<f32>().ok())
                .map(|rotation| front_of(rotation * 22.5)),
        }
    };
    let Some(side) = front else { return true };
    let normal = util::NORMAL[side];
    let dx = player_pos[0] - (f64::from(pos[0]) + 0.5);
    let dz = player_pos[2] - (f64::from(pos[2]) + 0.5);
    dx * f64::from(normal[0]) + dz * f64::from(normal[2]) >= 0.0
}

/// The direction a sign's front faces, from its angle in degrees: 0 south, 90 west, 180 north.
fn front_of(degrees: f32) -> usize {
    const QUARTER: [usize; 4] = [3, 4, 2, 5];
    QUARTER[(degrees / 90.0).round().max(0.0) as usize % 4]
}

/// `getBoolean`: any number whose byte is not zero.
fn flag(tag: &Compound, key: &str) -> bool {
    match tag.get(&key.into()) {
        Some(Tag::Byte(value)) => *value != 0,
        Some(Tag::Int(value)) => *value != 0,
        Some(Tag::Short(value)) => *value != 0,
        Some(Tag::Long(value)) => *value != 0,
        _ => false,
    }
}

/// BCCE's `ItemPaintbrush_BC8.shouldOverrideBlockUse`: a bed, a sign, a shulker box or a banner
/// answers the right click itself, so a **coloured** brush has to ask for the click back before
/// the item sees it. A clean brush is not asked for: BCCE's `brush.type == null` returns false,
/// so the sign still opens its editor and the shulker box still opens. (`ICustomPaintHandler`
/// blocks would join this list; this package has none.)
pub fn override_block_use(host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
    let click = *event.click;
    let Some(stack) = click.stack else { return Flow::Continue };
    let takes = match host {
        HostSide::Client(host) => {
            items::dye_of(&*host, stack.item()).is_some() && answers_itself(&*host, &click)
        }
        HostSide::Server(host) => {
            items::dye_of(&*host, stack.item()).is_some() && answers_itself(&*host, &click)
        }
    };
    if !takes {
        return Flow::Continue;
    }
    *event.use_block = TriState::False;
    *event.use_item = TriState::True;
    Flow::Continue
}

/// Whether the block clicked paints through the brush rather than opening, sleeping or editing.
fn answers_itself(host: &dyn Host, click: &BlockClick<'_>) -> bool {
    let Some(level) = host.level(click.dimension.key().id()) else { return false };
    let states = host.block_states();
    let Some(state) = level.block_state(host, click.pos) else { return false };
    let Ok(name) = states.name(state.block()) else { return false };
    let path = name.split_once(':').map_or(name, |(_, path)| path);
    ["_sign", "_bed", "_shulker_box", "_banner", "_wall_banner"].iter().any(|suffix| path.ends_with(suffix))
}
