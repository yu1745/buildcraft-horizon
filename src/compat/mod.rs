//! Compatibility blocks. This package adds `buildcraftcompat:mj_converter`, a bridge between
//! Minecraft Joules and the game's `ENERGY` (Forge Energy, which IC2 Horizon's EU also is).
//!
//! BCCE has no such block: its engines and dynamos convert at their own faces. This one is new in
//! this port, so its look is deliberately plain (a full cube) and it has no menu. Both sides reach
//! one Forge Energy buffer of 10,000 FE: `block_energy` answers `ENERGY` on every face, and the
//! `MJ` handler is the same buffer seen in microMJ at 1 MJ = 10 FE. Only whole FE crosses either
//! boundary, so the fraction of an MJ never leaves the MJ side and neither direction creates or
//! loses energy. All writes go through the caller's transaction: the game's energy buffer is
//! journalled, so an aborted push changes nothing.

use mod_api::*;

use crate::energy::mj::{energy_at, MjToFeAutoConverter};
use crate::energy::MjHandler;
use crate::mj::{self, MICRO_PER_FE};

pub const BLOCK: &str = "buildcraftcompat:mj_converter";
/// The Forge Energy buffer, in FE: 10,000 FE = 1,000 MJ.
pub const CAPACITY_FE: u32 = 10_000;

/// The block's `MJ` view of its Forge Energy buffer.
struct ConverterPort {
    at: BlockSide,
}

impl MjHandler for ConverterPort {
    fn amount(&self, host: &mut dyn ServerHost) -> i64 {
        energy_at(host, self.at.level, self.at.pos, self.at.side).map_or(0, |fe| mj::fe_to_micro(i64::from(fe.amount(host))))
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> i64 {
        energy_at(host, self.at.level, self.at.pos, self.at.side).map_or(0, |fe| mj::fe_to_micro(i64::from(fe.capacity(host))))
    }

    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, micro: i64) -> i64 {
        let Some(fe) = energy_at(host, self.at.level, self.at.pos, self.at.side) else { return 0 };
        MjToFeAutoConverter::new(fe).insert(host, tx, micro)
    }

    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, micro: i64) -> i64 {
        let Some(fe) = energy_at(host, self.at.level, self.at.pos, self.at.side) else { return 0 };
        MjToFeAutoConverter::new(fe).extract(host, tx, micro)
    }

    fn can_insert(&self) -> bool {
        true
    }
}

/// Whether `pos` holds the converter.
pub fn is_converter(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
    level
        .block_state(host, pos)
        .and_then(|state| host.block_states().name(state.block()).ok().map(str::to_owned))
        .is_some_and(|name| name == BLOCK)
}

/// The converter's block entity: the game's energy buffer lives here; it has no tick.
pub struct ConverterPart;

#[mod_api::horizon_part]
impl BlockPart for ConverterPart {}

#[mod_api::horizon_part]
impl BlockEntityPart for ConverterPart {}

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(BLOCK);
    let entity = r.block_entity_type("mj_converter").blocks(&[BLOCK]).build();
    r.block_entity_part(&entity, ConverterPart).map_err(|error| format!("{error:?}"))?;
    // `SimpleEnergyHandler` on every face: a fill may come through and a drain may leave by any.
    r.block_energy(
        &block,
        ModEnergyBuffer {
            capacity: CAPACITY_FE as i32,
            max_insert: CAPACITY_FE as i32,
            max_extract: CAPACITY_FE as i32,
            insert_faces: [true; 6],
            extract_faces: [true; 6],
        },
    );
    r.block_capability(&crate::energy::MJ, &block, |_, at, _, _| Some(Box::new(ConverterPort { at }) as Box<dyn MjHandler>));
    Ok(())
}

/// The buffer in FE, for the debug command.
pub fn fe_stored(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<u32> {
    energy_at(host, level, pos, None).map(|fe| fe.amount(host))
}

/// The buffer's capacity in FE, for the debug command.
pub fn fe_capacity(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<u32> {
    energy_at(host, level, pos, None).map(|fe| fe.capacity(host))
}

/// The ratio the block converts at, for the debug command.
pub fn micro_per_fe() -> i64 {
    MICRO_PER_FE
}

pub mod screen;
pub mod hud;
pub mod physics;
mod text;
