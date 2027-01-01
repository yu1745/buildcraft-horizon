//! BCCE's fluids in the game (`BCEnergyFluids`): the world fluid with its block and bucket, how
//! fire treats the block (`BCLiquidBlock`), and how a client draws the fluid.
#![allow(dead_code)]

use mod_api::*;
use std::sync::OnceLock;

use crate::fluid::table::{self, Fluid};

static SPOUT: OnceLock<BlockKey> = OnceLock::new();

pub fn is_spout(block: BlockKey) -> bool {
    SPOUT.get() == Some(&block)
}

/// A part on each fluid's block: how fire treats it. The flowing form
/// (`buildcraftenergy:flowing_<path>`) is a fluid state of the same block, not a block: asking
/// for its block key is refused, and a refused key stops the game's load.
pub struct FluidBlock {
    pub fire: Option<(i32, i32)>,
}

#[mod_api::horizon_part]
impl BlockPart for FluidBlock {
    fn fire_odds(&self, _: &dyn LevelHost, _: &mut FireOddsEvent) -> Option<(i32, i32)> {
        if crate::config::get().oil_burns { self.fire } else { Some((0, 0)) }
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
        if fluid.spout {
            world.bucket_item = Some("buildcraftenergy:oil_bucket".into());
        }
        r.declare_world_fluid(&fluid.id(), world);
    }
}

/// The part on each fluid's block.
pub fn register_blocks(r: &mut dyn Registrar) {
    for fluid in table::FLUIDS {
        let key = r.block_key(&fluid.id());
        if fluid.spout {
            let _ = SPOUT.set(key);
        }
        let (ignite, burn) = fluid.fire();
        // BCLiquidBlock 把第 8 列交给 getFlammability，第 9 列交给 getFireSpreadSpeed。
        // Horizon 元组顺序相反。103 整池首轮实际烧掉比例约为 burn/250 的一半。
        let (ignite, burn) = (burn, 2 * ignite);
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

/// BCLiquidBlock.entityInside。与流速、桶和原有方块注册共用同一张流体表。
struct Contact {
    sticky: bool,
    hot: bool,
}

#[mod_api::horizon_part]
impl BlockPart for Contact {
    fn entity_inside(&self, _: &mut dyn LevelRandomHost, event: &mut EntityInsideEvent<'_>) {
        if self.sticky && crate::config::get().oil_is_dense {
            event.effects.run_before(
                InsideEffect::LavaIgnite,
                EntityWrite::StuckIn([0.25, 0.05, 0.25]),
            );
        }
        if self.hot {
            event.effects.apply(InsideEffect::LavaIgnite);
            event.effects.run_after(
                InsideEffect::LavaIgnite,
                EntityWrite::Hurt {
                    source: None,
                    amount: 4.0,
                },
            );
        }
    }
}

pub fn register_contact(r: &mut dyn Registrar) {
    for fluid in table::FLUIDS {
        // BCEnergyConfig.oilIsDense 默认关闭，开启时只作用于标记为 sticky 的油品。
        let sticky = fluid.sticky();
        // BCLiquidBlock 查的是世界流体类型 300 + 50 * heat，物品显示温度另计。
        let hot = 300 + 50 * fluid.heat as i32 > 350;
        if sticky || hot {
            let key = r.block_key(&fluid.id());
            r.block_part(key, Contact { sticky, hot });
        }
    }
}

/// Spout oil only spreads into cells within five Manhattan steps of one of
/// its sources. All reads are restricted to already loaded terrain.
pub fn spread(level: &dyn LevelHost, event: &mut BlockSpreadEvent<'_>) -> Flow {
    if event.kind != "fluid" {
        return Flow::Continue;
    }
    let from = [event.from.x, event.from.y, event.from.z];
    let Some(state) = level.block_state(from).filter(|state| is_spout(state.block())) else {
        return Flow::Continue;
    };
    let Some(source) = level.state_with_property(state, "level", "0") else {
        return Flow::Continue;
    };
    if source == state {
        return Flow::Continue;
    }
    let target = [event.to.x, event.to.y, event.to.z];
    for distance in 1..=table::SPOUT_OIL_SPREAD_LIMIT {
        for x in -distance..=distance {
            let yz = distance - x.abs();
            for y in -yz..=yz {
                let z = yz - y.abs();
                if level.block_state([target[0] + x, target[1] + y, target[2] + z]) == Some(source)
                    || z != 0 && level.block_state([target[0] + x, target[1] + y, target[2] - z]) == Some(source)
                {
                    return Flow::Continue;
                }
            }
        }
    }
    Flow::Cancel
}
