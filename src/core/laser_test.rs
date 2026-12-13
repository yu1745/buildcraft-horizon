//! The debug block `buildcraftcore:laser_test`: it draws this package's lasers, so that
//! `tests/wp01.py` can photograph a beam and compare it with BCCE's sprite.
//!
//! It is for debugging only: it is in no creative tab and has no recipe, and `setblock` makes one.
//! A beam runs along each of the six axes from the block's centre, `length` blocks long, so one
//! block shows the four power colours and every direction a laser takes. Its block entity keeps
//! nothing: what it draws is its state and the level's time, and it caches the geometry with
//! `draw.keep()` because nothing of it moves.
//!
//! Its `kind` property picks what it draws:
//!
//! | `kind` | beams |
//! | --- | --- |
//! | `power` | the four power beams (red, yellow, green, blue) along +x, -x, +z, -z |
//! | `marker` | the volume and path marker beams along the six axes |
//! | `stripes` | the read, write and write-direction stripes |

use mod_api::*;

use super::laser::{self, Beam};

/// The debug block's id.
pub const BLOCK: &str = "buildcraftcore:laser_test";
/// How far a beam reaches from the block, in blocks.
const LENGTH: f32 = 4.0;
/// Half a block up: a beam starts at the block's centre.
const CENTRE: f32 = 0.5;

/// The block: it draws nothing itself.
pub struct LaserTest;

#[mod_api::horizon_part]
impl BlockPart for LaserTest {}

/// The block entity, which draws the beams. `BlockEntityPart` needs a `BlockPart`, so this type
/// has one too; it answers nothing, and registering it as a block part as well would attach the
/// part to the block twice.
pub struct LaserTestEntity;

#[mod_api::horizon_part]
impl BlockPart for LaserTestEntity {}

#[mod_api::horizon_part]
impl BlockEntityPart for LaserTestEntity {
    fn block_entity_submit(
        &self,
        host: &dyn ClientHost,
        event: &mut BlockEntitySubmitEvent<'_>,
    ) {
        let kind = event
            .state
            .property(&host.block_states(), "kind")
            .ok()
            .flatten()
            .unwrap_or("power")
            .to_owned();
        let from = [CENTRE, CENTRE, CENTRE];
        let mut drawn = 0;
        for (index, direction) in crate::util::NORMAL.iter().enumerate() {
            let to: [f32; 3] = std::array::from_fn(|axis| from[axis] + f32::from(direction[axis] as i8) * LENGTH);
            let Some(kind) = beam_of(&kind, index) else { continue };
            drawn += laser::draw(event.draw, Beam::new(kind, from, to));
        }
        if drawn > 0 {
            event.draw.keep();
        }
    }
}

/// The beam the debug block draws toward direction `index` (`util::NORMAL`'s order) for `kind`.
fn beam_of(kind: &str, index: usize) -> Option<&'static laser::Type> {
    Some(match kind {
        "power" => laser::POWERS[index % 4],
        "marker" => [
            &laser::MARKER_VOLUME_CONNECTED,
            &laser::MARKER_VOLUME_POSSIBLE,
            &laser::MARKER_VOLUME_SIGNAL,
            &laser::MARKER_PATH_CONNECTED,
            &laser::MARKER_PATH_POSSIBLE,
            &laser::MARKER_DEFAULT_POSSIBLE,
        ][index],
        "stripes" => [&laser::STRIPES_READ, &laser::STRIPES_WRITE, &laser::STRIPES_WRITE_DIRECTION][index % 3],
        _ => return None,
    })
}

/// Registers the debug block and its block entity. From `Hooks::register`.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(BLOCK);
    let kind = r.block_entity_type("laser_test").blocks(&[BLOCK]).build();
    r.block_entity_part(&kind, LaserTestEntity).map_err(|error| format!("{error:?}"))?;
    r.block_part(block, LaserTest);
    Ok(())
}
