//! BCCE's fluids in the game (`BCEnergyFluids`): the world fluid with its block and bucket, how
//! fire treats the block (`BCLiquidBlock`), and how a client draws the fluid.
#![allow(dead_code)]

use mod_api::*;

use crate::fluid::table::{self, Fluid};

/// A part on each fluid's block: how fire treats it. The flowing form
/// (`buildcraftenergy:flowing_<path>`) is a fluid state of the same block, not a block: asking
/// for its block key is refused, and a refused key stops the game's load.
pub struct FluidBlock {
    pub fire: Option<(i32, i32)>,
}

#[mod_api::horizon_part]
impl BlockPart for FluidBlock {
    fn fire_odds(&self, _: &dyn LevelHost, _: &mut FireOddsEvent) -> Option<(i32, i32)> {
        self.fire
    }
}

/// Declares every fluid as a world fluid with its bucket (`declare_world_fluid`), under BCCE's
/// names: `buildcraftenergy:oil`, `buildcraftenergy:oil_heat_1`, ..., `buildcraftenergy:spout_oil`.
/// The spout's oil has no bucket of its own (it shares the crude oil's).
pub fn declare(r: &mut dyn Registrar) {
    for fluid in table::FLUIDS {
        let mut world = WorldFluid::default();
        world.tick_delay = fluid.tick_delay();
        world.drop_off = fluid.drop_off();
        world.slope_find_distance = 4;
        world.source_conversion = false;
        world.bucket = !fluid.spout;
        r.declare_world_fluid(&fluid.id(), world);
    }
}

/// The part on each fluid's block.
pub fn register_blocks(r: &mut dyn Registrar) {
    for fluid in table::FLUIDS {
        let key = r.block_key(&fluid.id());
        let (ignite, burn) = fluid.fire();
        r.block_part(key, FluidBlock { fire: (ignite > 0 || burn > 0).then_some((ignite, burn)) });
    }
}

/// How a client draws each fluid: its still and flowing sprites, BCCE's own files.
pub fn register_models(event: &mut RegisterFluidModelsEvent<'_>) {
    for fluid in table::FLUIDS {
        let mut model = FluidModel::default();
        model.fluid = fluid.id();
        model.still = Some(format!("{}:block/fluid/{}_still", table::NS, fluid.path()));
        model.flowing = Some(format!("{}:block/fluid/{}_flow", table::NS, fluid.path()));
        event.models.push(model);
    }
}

/// The fluid a registered id names, when it is one of BCCE's.
pub fn known(id: &str) -> Option<Fluid> {
    table::by_id(id)
}
