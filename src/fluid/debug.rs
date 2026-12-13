//! The blocks the acceptance script drives the fluid code with: a tank, a small tank, a tank open on
//! two faces only, a tank that takes less than it says it will, and one whose `capacity` answers its
//! total rather than its free room (a handler shape other mods have). No creative tab, no recipe;
//! `/setblock` puts them down. All five carry one block entity kind and declare their tanks apart
//! (`store::declare`), which is what `store::declared` looks a face's rule up by.
#![allow(dead_code)]

use mod_api::*;

use crate::fluid::store::{self, Face, MachineSpec, TankSpec};
use crate::fluid::{items, render};
use crate::util::Pos;

pub const TANK: &str = "buildcraftlib:fluid_tank";
pub const SMALL: &str = "buildcraftlib:fluid_small";
pub const PORT: &str = "buildcraftlib:fluid_port";
pub const PARTIAL: &str = "buildcraftlib:fluid_partial";
pub const TOTAL: &str = "buildcraftlib:fluid_totalcap";

/// `tank_capacity_mb`.
pub const CAPACITY: u32 = 16_000;
pub const SMALL_CAPACITY: u32 = 4_000;
/// What `buildcraftlib:fluid_partial` takes in one `insert` call, however much room it says it has.
pub const PARTIAL_STEP: u32 = 250;

pub const BLOCKS: [&str; 5] = [TANK, SMALL, PORT, PARTIAL, TOTAL];

/// The box a debug tank's fluid stands in, BCCE's tank block's own (`RenderTank`).
pub const MIN: [f64; 3] = [0.13, 0.01, 0.13];
pub const MAX: [f64; 3] = [0.86, 0.99, 0.86];

/// The declaration of each debug block.
pub fn spec(block: &str) -> MachineSpec {
    match block {
        SMALL => MachineSpec::new(vec![TankSpec::new("tank", SMALL_CAPACITY)]),
        // Down drains and up fills; the four sides and nothing else are shut.
        PORT => MachineSpec::new(vec![TankSpec::new("tank", CAPACITY)])
            .faces([Face::Out, Face::In, Face::Closed, Face::Closed, Face::Closed, Face::Closed]),
        PARTIAL => MachineSpec::new(vec![TankSpec::new("tank", CAPACITY).per_call(PARTIAL_STEP)]),
        TOTAL => MachineSpec::new(vec![TankSpec::new("tank", CAPACITY).total_capacity()]),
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

    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        crate::fluid::gui::tick(host, event.pos, event);
        crate::gui::menu::grown(host, event);
    }

    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        (event.block == crate::fluid::debug::TANK).then(|| crate::gui::screen(&crate::fluid::gui::SCREEN))
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        crate::gui::frame::draw(host, event.draw, event.origin, event.data, &crate::fluid::gui::SCREEN);
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        crate::gui::frame::click(host, event.at, event.right, &crate::fluid::gui::SCREEN)
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        crate::gui::frame::tooltip(host, event.at, event.lines, &crate::fluid::gui::SCREEN);
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        crate::gui::frame::press(host, event, &crate::fluid::gui::SCREEN);
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, event: &mut BlockEntityClientTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_client_tick(&self, host: &mut dyn ClientHost, event: &mut BlockEntityClientTickEvent<'_>) {
        render::client_tick(host, event.pos, event.state.block());
    }

    fn block_entity_submit(&self, _: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        let Some(spec) = store::declared(event.state.block()) else {
            return;
        };
        let capacity = spec.tanks.first().map_or(CAPACITY, |tank| tank.capacity);
        // A block entity's draw starts with the light the host reports; a fluid is drawn with the
        // block's own, and a block in daylight has sky light 15.
        let light = event.draw.light();
        event.draw.set_light(light | 0xf000);
        render::tank(&mut *event.draw, event.pos, 0, capacity, MIN, MAX, 0);
        event.draw.set_light(light);
    }

    /// The tanks of a broken block drop with it: every millibucket of them, as a fragile shard
    /// where one is registered and a canister otherwise (`FluidDropRuntime`).
    fn pre_remove_side_effects(&self, level: &mut dyn LevelRandomHost, event: &mut PreRemoveSideEffectsEvent<'_>) {
        let pos: Pos = [event.pos.x, event.pos.y, event.pos.z];
        let Some(stored) = store::held_in(level, pos) else {
            return;
        };
        for (_, fluid) in stored.tanks {
            let Some(fluid) = fluid else { continue };
            if fluid.amount == 0 || fluid.fluid.0.is_empty() {
                continue;
            }
            let content = items::Content {
                fluid: fluid.fluid.0,
                amount: u32::try_from(fluid.amount).unwrap_or(u32::MAX),
                components: fluid.components,
            };
            event.drops.extend(items::fluid_drops(&content));
        }
    }
}

/// Declares the debug blocks and their tanks.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let kind = r.block_entity_type("fluid_tank").blocks(&BLOCKS).build();
    r.block_entity_part(&kind, Entity).map_err(|error| format!("{error:?}"))?;
    for block in BLOCKS {
        let key = r.block_key(block);
        store::declare(r, kind, key, spec(block));
    }
    Ok(())
}
