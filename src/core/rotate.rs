//! Turning blocks with the wrench: BCCE's `CustomRotationHelper` and `VanillaRotationHandlers`,
//! plus the engines' own manual rotation (`TileEngineBase_BC8.attemptManualRotation`).
//!
//! The wrench's right click reaches here only through `ItemPart::use_on`; BCCE has no other use
//! for the wrench on a block. Dismantling an engine or a pipe is a left-click break in BCCE
//! (`BlockPipeHolder.onDestroyedByPlayer` takes the aimed part off), not a wrench click; that is
//! why `src/transport/plug/edit.rs` no longer takes parts off on a right click (docs/wp01.md).
//!
//! Which click reaches the wrench is the engine's order, and it matches BCCE's: the block's own
//! use is asked first, so a plain click on a furnace, hopper, chest, dispenser or anvil opens its
//! menu and turns nothing; a sneaking click skips the block's use, so those turn only while
//! sneaking. A block with no use of its own (stairs, an observer) turns on a plain click. All eight
//! were measured both ways on a real client (docs/wp01.md, step 3; raw log in
//! `evidence/wp01/probe-wrench-rotate.log`): stairs and the observer turned plain and sneaking;
//! furnace, hopper, chest, dispenser and anvil turned only while sneaking, their menu taking the
//! plain click; the ladder turned neither way, because its handler refuses without a full cube
//! behind it (it was standing with air there). An engine turns on a plain click and while
//! sneaking, its own `use_item_on` (`src/energy/mod.rs`) handing the click to the wrench as BCCE's
//! `TileEngineStone_BC8.onActivated` passes it (PASS, no menu); measured in
//! `evidence/wp01/probe-wrench-engine.log`.
//!
//! The dispatch follows BCCE's classes by block id, because Horizon has no Java classes:
//!
//! - engines: the next of BCCE's `ROTATE_FACING` order (east, south, down, west, north, up),
//!   always, whether a receiver is there or not (a manual turn is the player's choice);
//! - the vanilla blocks BCCE registers: doors (the east side flips the hinge), trapdoors and stairs
//!   (the east side brings an upper one down), hoppers, chests (a paired chest turns as a whole), furnaces,
//!   pumpkins, glazed terracotta, anvils, ender chests, pistons (refused while extended),
//!   dispensers, observers, end rods, shulker boxes, buttons, tripwire hooks, ladders, cocoa,
//!   skulls, banners and signs;
//! - anything else passes, so the click falls through as BCCE's `PASS` does.
//!
//! Approximations, all documented in docs/wp01.md: Horizon exposes no `isFaceSturdy`, so the
//! "can this block's centre be supported" test is `is_solid_render` (the block itself for
//! `rotateDirection`, the neighbour for the manual handlers), and `set_block_property` replaces
//! `world.setBlockAndUpdate`. BCCE looks a handler up by the block's exact class, which leaves out
//! subclasses (dropper, blast furnace, smoker, trapped chest, carved pumpkin, copper doors and
//! stairs); here the whole family turns. Its skull handler drops the turned state it made and
//! answers `SUCCESS`; here the skull does turn.

use mod_api::*;

use crate::energy;
use crate::util::{self, NORMAL};

/// What a wrench click came to, BCCE's `InteractionResult` for the blocks it turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The block has no rotation handler (BCCE's `PASS`): no sound, nothing swings on the server.
    Pass,
    /// It turned (BCCE's `SUCCESS`).
    Rotated,
    /// It has a handler that refused (BCCE's `FAIL`): the "extend" sound.
    Failed,
}

/// BCCE's `VanillaRotationHandlers.ROTATE_FACING`, the order a free rotation walks.
pub const ROTATE_FACING: [usize; 6] = [5, 3, 0, 4, 2, 1];
/// BCCE's `ROTATE_HORIZONTAL`.
pub const ROTATE_HORIZONTAL: [usize; 4] = [5, 3, 4, 2];
/// BCCE's `ROTATE_HOPPER` (five entries: a hopper never points up).
pub const ROTATE_HOPPER: [usize; 5] = [5, 3, 4, 2, 0];

/// What the click needs to know about the block, read while the metadata borrow lasts.
struct Facts {
    name: String,
    facing: Option<String>,
    half: Option<String>,
    hinge: Option<String>,
    extended: bool,
    rotation: Option<String>,
    solid: bool,
}

fn facts(host: &dyn Host, state: BlockState) -> Option<Facts> {
    let states = host.block_states();
    let name = states.name(state.block()).ok()?.to_owned();
    let get = |key: &str| state.property(&states, key).ok().flatten().map(str::to_owned);
    Some(Facts {
        name,
        facing: get("facing"),
        half: get("half"),
        hinge: get("hinge"),
        extended: get("extended").as_deref() == Some("true"),
        rotation: get("rotation"),
        solid: states.is_solid_render(state).unwrap_or(false),
    })
}

/// Whether a wrench click on `state` is the wrench's at all: every arm of [`rotate`] but the last.
pub fn has_handler(host: &dyn Host, state: BlockState) -> bool {
    let states = host.block_states();
    let Ok(name) = states.name(state.block()) else { return false };
    if name == energy::BLOCK || name == energy::dynamo_block::BLOCK {
        return true;
    }
    if name == crate::factory::heat_exchange::BLOCK || name == crate::factory::distiller::BLOCK {
        return true;
    }
    let path = name.split_once(':').map_or(name, |(_, path)| path);
    const EXACT: [&str; 32] = [
        "chest", "trapped_chest", "ender_chest", "piston", "sticky_piston", "hopper", "dispenser",
        "dropper", "observer", "end_rod", "furnace", "blast_furnace", "smoker", "carved_pumpkin",
        "jack_o_lantern", "anvil", "chipped_anvil", "damaged_anvil", "shulker_box", "ladder",
        "tripwire_hook", "cocoa", "repeater", "comparator", "skeleton_skull",
        "wither_skeleton_skull", "zombie_head", "player_head", "creeper_head", "dragon_head",
        "piglin_head", "pumpkin",
    ];
    const FAMILIES: [&str; 9] = [
        "_door", "_trapdoor", "_stairs", "_shulker_box", "_glazed_terracotta", "_button",
        "_fence_gate", "_sign", "_banner",
    ];
    // `BlockMarkerBase.attemptRotation` is registered by the block's class, which both markers are.
    path == "marker_volume"
        || path == "marker_path"
        || EXACT.contains(&path)
        || (FAMILIES.iter().any(|suffix| path.ends_with(suffix)) && !path.ends_with("_hanging_sign"))
}

/// Turns the block at `pos` as BCCE's `BlockInteractionRuntime.rotate` does for a player's click.
pub fn rotate(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Outcome {
    let Some(state) = level.block_state(host, pos) else { return Outcome::Pass };
    let Some(facts) = facts(host, state) else { return Outcome::Pass };
    if facts.name == energy::BLOCK || facts.name == energy::dynamo_block::BLOCK {
        return rotate_engine(host, level, pos);
    }
    if facts.name == crate::factory::heat_exchange::BLOCK {
        return if crate::factory::heat_exchange::rotate(host, level, pos) {
            Outcome::Rotated
        } else {
            Outcome::Failed
        };
    }
    if facts.name == crate::factory::distiller::BLOCK {
        let horizontal = facts.facing.as_deref().and_then(util::direction);
        return match horizontal {
            Some(side) => cycle(host, pos, "facing", &ROTATE_HORIZONTAL, side),
            None => Outcome::Failed,
        };
    }
    let path = facts.name.split(':').nth(1).unwrap_or("");
    let horizontal = facts.facing.as_deref().and_then(util::direction);
    match path {
        // Doors: the lower half turns; the upper half's hinge flips when the door passes east.
        p if p.ends_with("_door") => {
            let upper = facts.half.as_deref() == Some("upper");
            let partner = [pos[0], pos[1] + if upper { -1 } else { 1 }, pos[2]];
            let lower_pos = if upper { partner } else { pos };
            let Some(lower) = level.block_state(host, lower_pos) else { return Outcome::Pass };
            let Some(lower_side) = level_element(host, lower, "facing") else { return Outcome::Pass };
            if lower_side == "east"
                && let Some(hinge) = facts.hinge
            {
                let flipped = if hinge == "left" { "right" } else { "left" };
                let _ = host.set_block_property(if upper { pos } else { partner }, "hinge", flipped);
            }
            match util::direction(&lower_side) {
                Some(side) => cycle(host, lower_pos, "facing", &ROTATE_HORIZONTAL, side),
                None => Outcome::Failed,
            }
        }
        // Trapdoors and stairs: turned on from the east, an upper one comes down. A lower one
        // stays: BCCE only ever sets `BOTTOM` here.
        p if p.ends_with("_trapdoor") || p.ends_with("_stairs") => {
            if facts.facing.as_deref() == Some("east")
                && facts.half.as_deref() == Some("top")
            {
                let _ = host.set_block_property(pos, "half", "bottom");
            }
            match horizontal {
                Some(side) => cycle(host, pos, "facing", &ROTATE_HORIZONTAL, side),
                None => Outcome::Failed,
            }
        }
        // A paired chest turns as one; a lone chest turns on its own.
        "chest" | "trapped_chest" => {
            if let Some(side) = horizontal
                && let Some(other_pos) = paired_chest(host, level, pos, state, side)
            {
                let _ = host.set_block_property(pos, "facing", util::SIDES[side ^ 1]);
                let _ = host.set_block_property(other_pos, "facing", util::SIDES[side ^ 1]);
                return Outcome::Rotated;
            }
            match horizontal {
                Some(side) => cycle(host, pos, "facing", &ROTATE_HORIZONTAL, side),
                None => Outcome::Failed,
            }
        }
        // A piston refuses to turn while extended.
        "piston" | "sticky_piston" => {
            if facts.extended {
                return Outcome::Failed;
            }
            match horizontal {
                Some(side) => cycle(host, pos, "facing", &ROTATE_FACING, side),
                None => Outcome::Failed,
            }
        }
        "hopper" => match horizontal {
            Some(side) => cycle(host, pos, "facing", &ROTATE_HOPPER, side),
            None => Outcome::Failed,
        },
        // Free rotation (BCCE's `rotateFreely`): one step, with nothing asked of the block or its
        // neighbours.
        "dispenser" | "dropper" | "observer" | "end_rod" => match horizontal {
            Some(side) => cycle(host, pos, "facing", &ROTATE_FACING, side),
            None => Outcome::Failed,
        },
        // Horizontal only, neighbours of a full cube (BCCE's `getHandlerHorizontalFreely`).
        "furnace" | "blast_furnace" | "smoker" | "carved_pumpkin" | "jack_o_lantern" | "pumpkin"
        | "ender_chest" | "anvil" | "chipped_anvil" | "damaged_anvil" => match horizontal {
            Some(side) => cycle(host, pos, "facing", &ROTATE_HORIZONTAL, side),
            None => Outcome::Failed,
        },
        p if p.ends_with("_shulker_box") || p == "shulker_box" => match horizontal {
            Some(side) => cycle(host, pos, "facing", &ROTATE_FACING, side),
            None => Outcome::Failed,
        },
        p if p.ends_with("_glazed_terracotta") => match horizontal {
            Some(side) => cycle(host, pos, "facing", &ROTATE_HORIZONTAL, side),
            None => Outcome::Failed,
        },
        // The manual handlers: the neighbour behind must be a full cube.
        "ladder" => match horizontal {
            Some(side) => cycle_supported(host, level, pos, side, Support::Behind),
            None => Outcome::Failed,
        },
        // A cocoa pod hangs on the jungle log it faces (`CocoaBlock.canSurvive`).
        "cocoa" => match horizontal {
            Some(side) => cycle_supported(host, level, pos, side, Support::JungleLog),
            None => Outcome::Failed,
        },
        p if p == "marker_volume" || p == "marker_path" => {
            // `BlockMarkerBase.attemptRotation` is `rotateDirection(..., FACING, ROTATE_FACING)`,
            // whose tester is `Block.canSupportCenter(world, pos, next)`: the marker block's own
            // face in the candidate direction, not a neighbour's. Ask the host rather than
            // guessing from `is_solid_render` (a marker is a partial shape).
            rotate_marker(host, level, pos, horizontal)
        }
        p if p.ends_with("_button") || p == "tripwire_hook" => {
            // BCCE's `rotateDirection` asks whether the block itself can support its centre. Neither
            // can, so both refuse.
            if !facts.solid {
                return Outcome::Failed;
            }
            match horizontal {
                Some(side) => cycle(host, pos, "facing", &ROTATE_FACING, side),
                None => Outcome::Failed,
            }
        }
        "repeater" | "comparator" => match horizontal {
            Some(side) => cycle(host, pos, "facing", &ROTATE_HORIZONTAL, side),
            None => Outcome::Failed,
        },
        p if p.ends_with("_fence_gate") => match horizontal {
            Some(side) => cycle(host, pos, "facing", &ROTATE_HORIZONTAL, side),
            None => Outcome::Failed,
        },
        // Signs, banners and skulls turn by one sixteenth.
        p if p.ends_with("_sign") && !p.contains("wall_") && !p.contains("hanging_") => {
            turn_sixteenth(host, facts.rotation.as_deref(), pos)
        }
        p if p.ends_with("_banner") && !p.contains("wall_") => {
            turn_sixteenth(host, facts.rotation.as_deref(), pos)
        }
        "skeleton_skull" | "wither_skeleton_skull" | "zombie_head" | "player_head" | "creeper_head"
        | "dragon_head" | "piglin_head" => {
            if facts.rotation.is_some() {
                turn_sixteenth(host, facts.rotation.as_deref(), pos)
            } else {
                match horizontal {
                    Some(side) => cycle(host, pos, "facing", &ROTATE_FACING, side),
                    None => Outcome::Failed,
                }
            }
        }
        // A wall sign or banner hangs on the block behind it. A hanging sign has no handler in BCCE.
        p if p.ends_with("_wall_sign") || p.ends_with("_wall_banner") => {
            match horizontal {
                Some(side) => cycle_supported(host, level, pos, side, Support::Behind),
                None => Outcome::Failed,
            }
        }
        _ => Outcome::Pass,
    }
}

/// BCCE's `VanillaRotationHandlers.rotateDirection` for a marker: the first next side whose own
/// face can support the marker's centre. `BlockMarkerBase.attemptRotation` is this exact call.
fn rotate_marker(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], current: Option<usize>) -> Outcome {
    let Some(index) = current.and_then(|side| ROTATE_FACING.iter().position(|step| *step == side)) else {
        return Outcome::Failed;
    };
    const FACES: [BlockFace; 6] = [
        BlockFace::Down, BlockFace::Up, BlockFace::North, BlockFace::South, BlockFace::West, BlockFace::East,
    ];
    for step in 1..ROTATE_FACING.len() {
        let side = ROTATE_FACING[(index + step) % ROTATE_FACING.len()];
        let supports = level.block_face_sturdy(host, pos, FACES[side], SupportType::Full).unwrap_or(false);
        if supports && host.set_block_property(pos, "facing", util::SIDES[side]) {
            return Outcome::Rotated;
        }
    }
    Outcome::Failed
}

/// One property of a state as text, without keeping the metadata borrow.
fn level_element(host: &dyn Host, state: BlockState, key: &str) -> Option<String> {
    let states = host.block_states();
    state.property(&states, key).ok().flatten().map(str::to_owned)
}

/// BCCE's `TileEngineBase_BC8.attemptManualRotation`: one step along `ROTATE_FACING`, whether a
/// receiver is there or not. The block state carries the facing; the block entity copies it from
/// there each tick.
fn rotate_engine(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Outcome {
    let Some(state) = level.block_state(host, pos) else { return Outcome::Failed };
    let Some(current) = level_element(host, state, "facing").and_then(|value| util::direction(&value)) else {
        return Outcome::Failed;
    };
    let index = ROTATE_FACING.iter().position(|side| *side == current).unwrap_or(0);
    let next = ROTATE_FACING[(index + 1) % ROTATE_FACING.len()];
    if host.set_block_property(pos, "facing", util::SIDES[next]) {
        // `TileEngineBase_BC8.attemptManualRotation` sets `manuallySelectedDirection`, so a
        // dynamo the player aimed stays aimed even when no receiver is on that face.
        if host
            .block_states()
            .name(state.block())
            .is_ok_and(|name| name == energy::BLOCK || name == energy::dynamo_block::BLOCK)
            && let Some(entity) = host.block_entity(level, pos)
        {
            let _ = entity.merge_data(host, Compound::from([("Manual".into(), Tag::Byte(1))]));
            if host.block_states().name(state.block()).is_ok_and(|name| name == energy::BLOCK) {
                energy::rotated(&*host, level, pos);
            }
            crate::gui::menu::reloaded(&*host, level, pos);
        }
        Outcome::Rotated
    } else {
        Outcome::Failed
    }
}

/// One step along `order` (BCCE's `rotateOnce`).
fn cycle(host: &mut dyn ServerHost, pos: [i32; 3], key: &str, order: &[usize], current: usize) -> Outcome {
    let Some(index) = order.iter().position(|side| *side == current) else { return Outcome::Failed };
    let next = order[(index + 1) % order.len()];
    if host.set_block_property(pos, key, util::SIDES[next]) {
        Outcome::Rotated
    } else {
        Outcome::Failed
    }
}

/// What a block that hangs on its neighbour needs of it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Support {
    /// A full cube behind it, opposite to where it faces.
    Behind,
    /// A jungle log in front, where a cocoa pod faces.
    JungleLog,
}

/// The next horizontal side its neighbour holds it on (BCCE's `rotateAnyTypeManual`).
fn cycle_supported(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], current: usize, needs: Support) -> Outcome {
    let order = &ROTATE_HORIZONTAL;
    let Some(index) = order.iter().position(|side| *side == current) else { return Outcome::Failed };
    for step in 1..order.len() {
        let side = order[(index + step) % order.len()];
        let toward = if needs == Support::Behind { side ^ 1 } else { side };
        let at = [pos[0] + NORMAL[toward][0], pos[1] + NORMAL[toward][1], pos[2] + NORMAL[toward][2]];
        let held = {
            let states = host.block_states();
            level.block_state(host, at).is_some_and(|state| match needs {
                Support::Behind => states.is_solid_render(state).unwrap_or(false),
                Support::JungleLog => states.name(state.block()).is_ok_and(|name| {
                    matches!(
                        name.strip_prefix("minecraft:").unwrap_or(""),
                        "jungle_log" | "jungle_wood" | "stripped_jungle_log" | "stripped_jungle_wood"
                    )
                }),
            })
        };
        if held && host.set_block_property(pos, "facing", util::SIDES[side]) {
            return Outcome::Rotated;
        }
    }
    Outcome::Failed
}

/// `BlockRotation` blocks turn by one sixteenth: BCCE's skull, banner and standing-sign handler.
fn turn_sixteenth(host: &mut dyn ServerHost, rotation: Option<&str>, pos: [i32; 3]) -> Outcome {
    let Some(rotation) = rotation else { return Outcome::Failed };
    let Ok(value) = rotation.parse::<i32>() else { return Outcome::Failed };
    let next = (value + 1) % 16;
    if host.set_block_property(pos, "rotation", &next.to_string()) {
        Outcome::Rotated
    } else {
        Outcome::Failed
    }
}

/// A chest's partner when both halves face the same way.
fn paired_chest(host: &dyn Host, level: LevelRef, pos: [i32; 3], state: BlockState, facing: usize) -> Option<[i32; 3]> {
    for step in ROTATE_HORIZONTAL {
        let at = [pos[0] + NORMAL[step][0], pos[1] + NORMAL[step][1], pos[2] + NORMAL[step][2]];
        let Some(other) = level.block_state(host, at) else { continue };
        if other.block() != state.block() {
            continue;
        }
        if level_element(host, other, "facing").and_then(|value| util::direction(&value)) == Some(facing) {
            return Some(at);
        }
    }
    None
}
