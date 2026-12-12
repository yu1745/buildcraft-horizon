//! The blocks the acceptance script drives the fluid code with: a tank, a small tank, a tank open
//! on two faces only, and a tank that takes less than it says it will. No creative tab, no recipe;
//! `/setblock` puts them down.
#![allow(dead_code)]

use mod_api::*;

use crate::fluid::store::{self, Face, MachineSpec, TankSpec};
use crate::fluid::{items, render};
use crate::util::Pos;

pub const TANK: &str = "buildcraftlib:fluid_tank";
pub const SMALL: &str = "buildcraftlib:fluid_small";
pub const PORT: &str = "buildcraftlib:fluid_port";
pub const PARTIAL: &str = "buildcraftlib:fluid_partial";

/// `tank_capacity_mb`.
pub const CAPACITY: u32 = 16_000;
pub const SMALL_CAPACITY: u32 = 4_000;
/// What `buildcraftlib:fluid_partial` takes in one `insert` call, however much room it says it has.
pub const PARTIAL_STEP: u32 = 250;

pub const BLOCKS: [&str; 4] = [TANK, SMALL, PORT, PARTIAL];

/// The declaration of each debug block.
pub fn spec(block: &str) -> MachineSpec {
    match block {
        SMALL => MachineSpec::new(vec![TankSpec::new("tank", SMALL_CAPACITY)]),
        PORT => MachineSpec::new(vec![TankSpec::new("tank", CAPACITY)]).face(0, Face::Out).face(1, Face::In).faces([Face::Out, Face::In, Face::Closed, Face::Closed, Face::Closed, Face::Closed]),
        PARTIAL => MachineSpec::new(vec![TankSpec::new("tank", CAPACITY).per_call(PARTIAL_STEP)]),
        _ => MachineSpec::new(vec![TankSpec::new("tank", CAPACITY)]),
    }
}

/// The block entity of the debug blocks: it keeps its tanks in the attachment, tells the clients
/// when it loads, smooths and draws its fluid, and lets its fluid drop when it breaks.
pub struct Entity;

#[mod_api::horizon_part]
impl BlockPart for Entity {}

#[mod_api::horizon_part]
impl BlockEntityPart for Entity {
    fn block_entity_on_load(&self, side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        if let HostSide::Server(host) = side
            && let Some(pos) = event.entity.position(host)
        {
            store::refresh(host, pos);
        }
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, event: &mut BlockEntityClientTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, event: &mut BlockEntityClientTickEvent<'_>) {
        render::client_tick(host, event.pos);
    }

    fn block_entity_submit(&self, _: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let Some(spec) = store::spec(event.state.block()) else {
            return;
        };
        let capacity = spec.tanks.first().map_or(CAPACITY, |tank| tank.capacity);
        render::tank(event.draw, event.pos, 0, capacity, [0.13, 0.01, 0.13], [0.86, 0.99, 0.86], 0);
    }

    fn pre_remove_side_effects(&self, level: &mut dyn LevelRandomHost, event: &mut PreRemoveSideEffectsEvent<'_>) {
        let pos: Pos = [event.pos.x, event.pos.y, event.pos.z];
        if let Some(stored) = store::held(level, pos) {
            for tank in stored.tanks {
                if tank.amount > 0 && !tank.fluid.is_empty() {
                    event.drops.extend(items::fluid_drops(&items::Content { fluid: tank.fluid, amount: tank.amount as u32, components: tank.components }));
                }
            }
        }
    }
}

/// Declares the debug blocks and their tanks.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let kind = r.block_entity_type("fluid_tank").blocks(&BLOCKS).build();
    r.block_entity_part(&kind, Entity).map_err(|error| format!("{error:?}"))?;
    for block in BLOCKS {
        let key = r.block_key(block);
        store::declare(r, key, spec(block));
    }
    Ok(())
}
