//! The filtered buffer (`TileFilteredBuffer`): nine filter slots, each one taking a copy of the
//! item it is shown, and nine storage slots that take only what their filter names. The storage
//! is an ordinary block container; the filters are ghost slots of its menu.

use mod_api::*;

use crate::gui::frame;
use crate::inventory::handler::{Access, Part};
use crate::inventory::host::{self, Filter, HandlerSpec, Layout};
use crate::transport::menu::{FILTERED, FILTERED_MENU};
use crate::util::Pos;

pub const BLOCK: &str = "buildcrafttransport:filtered_buffer";
const ENTITY: &str = "filtered_buffer";
const SIDES: [Part; 6] = [Part::Side(0), Part::Side(1), Part::Side(2), Part::Side(3), Part::Side(4), Part::Side(5)];

/// `TileFilteredBuffer`: the filter handler (nine phantom slots) and the storage handler, whose
/// slot `n` takes what filter slot `n` holds (`ItemHandlerFiltered(invFilter, false)`).
pub static LAYOUT: Layout = Layout {
    slots: 18,
    handlers: &[
        HandlerSpec { name: "filter", first: 0, slots: 9, access: Access::Phantom, parts: &[Part::Center], limit: 1, filter: None },
        HandlerSpec {
            name: "main",
            first: 9,
            slots: 9,
            access: Access::Both,
            parts: &SIDES,
            limit: u32::MAX,
            filter: Some(Filter { slot: 0, empty_is_anything: false }),
        },
    ],
};

/// The filtered buffer's block: opening its menu from either hand.
pub struct FilteredBlock;

#[mod_api::horizon_part]
impl BlockPart for FilteredBlock {
    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let level = host.player(event.click.player)?.level(&*host)?;
        crate::gui::menu::open(host, &event.click, level)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let level = host.player(event.click.player)?.level(&*host)?;
        crate::gui::menu::open(host, &event.click, level)
    }
}

/// The filtered buffer's block entity: its filters' data slots, its menu and its rules.
pub struct FilteredEntity;

#[mod_api::horizon_part]
impl BlockPart for FilteredEntity {}

#[mod_api::horizon_part]
impl BlockEntityPart for FilteredEntity {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_on_load(&self, side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        crate::gui::menu::on_load(side, event);
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        let mut data = Vec::with_capacity(18);
        for slot in 0..9 {
            let stack = event.entity.items.get(slot).and_then(Option::as_ref);
            crate::gui::items::publish(&*host, stack, &mut data);
        }
        if data != event.entity.data {
            event.entity.data = data;
        }
        *event.reply = BlockEntityTickReply::Changed;
        crate::gui::menu::grown(&*host, event);
    }

    /// BCCE's `ItemHandlerFiltered.canSet`: a filter slot takes nothing from the game's own slot
    /// click (it is a phantom slot), and a storage slot takes only what the filter above it names.
    fn can_place_item(&self, event: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        let slot = event.slot as usize;
        if slot >= 9 {
            let Some(filter) = event.entity.items.get(slot - 9).and_then(Option::as_ref) else { return Some(false) };
            return Some(crate::inventory::stack::can_merge(filter, event.stack));
        }
        Some(false)
    }

    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        (event.block == BLOCK).then(|| crate::gui::screen(&FILTERED_MENU))
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        frame::draw(host, event.draw, event.origin, event.data, &FILTERED_MENU);
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        frame::click(host, event.at, event.right, &FILTERED_MENU)
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        frame::tooltip(host, event.at, event.lines, &FILTERED_MENU);
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        frame::press(host, event, &FILTERED_MENU);
    }
}

/// Registers the block, its entity and container, and the `ITEMS` capability of its storage.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(BLOCK);
    let entity = r.block_entity_type(ENTITY).blocks(&[BLOCK]).build();
    r.block_entity_part(&entity, FilteredEntity).map_err(|error| format!("{error:?}"))?;
    r.block_part(block, FilteredBlock);
    let mut container = LAYOUT.container();
    container.menu = Some(FILTERED.to_owned());
    r.block_container(&block, container);
    crate::gui::menu::declare(BLOCK, FILTERED, crate::gui::menu::Rules::default());
    host::expose(r, &entity, &LAYOUT);
    Ok(())
}

/// A stack in a filter slot of the machine at `pos`, by its slot: for the tests' `bc pipe` probe.
pub fn filter(host: &dyn ServerHost, level: LevelRef, pos: Pos, slot: usize) -> Option<ItemStack> {
    let entity = host.block_entity(level, pos)?;
    entity.item_slot(host, slot as u32).ok().flatten()
}
