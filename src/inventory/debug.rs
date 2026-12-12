//! The block and the commands the acceptance test (`tests/wp02.py`) drives the inventories
//! through. The block is for debugging only: `buildcraftlib:inv_test` is in no creative tab and
//! has no recipe; `setblock` or `/give` makes one.
//!
//! Its twelve slots, and what reaches them:
//!
//! | slots | handler | access | reached from | note |
//! | --- | --- | --- | --- | --- |
//! | 0..3 | `in` | insert | every side | 16 a slot, so a destination soon takes only part |
//! | 3..6 | `out` | extract | every side | gives, takes nothing |
//! | 6 | `fuel` | both | the centre alone | on no side |
//! | 7 | `ghost` | phantom | the centre | never shown, never dropped |
//! | 8..10 | `filtered` | both | every side | takes only what slots 10 and 11 hold |
//! | 10..12 | `filter` | phantom | the centre | the filter slots of `filtered` |
//!
//! `bc inv` commands, all of them for operators:
//!
//! | command | what it does |
//! | --- | --- |
//! | `bc inv put <pos> <slot> <item> <count>` | writes a stack into one slot of the test block |
//! | `bc inv fill <pos> <side> <item> <count>` | puts a stack into any container through `ITEMS` |
//! | `bc inv dump <pos>` | every slot, as the stack's own NBT |
//! | `bc inv empty <pos>` | takes everything out |
//! | `bc inv move <from> <fromside> <to> <toside> <max> <mode> [filter]` | a move that is committed |
//! | `bc inv abort <from> <fromside> <to> <toside> <max> <mode> [filter]` | the same move, undone |
//! | `bc inv storage <pos> <side> <item>` | what `ITEMS` and `STORAGE` answer there |

use std::fmt::Write as _;

use mod_api::*;

use crate::inventory::filter::{SameItem, StackFilter};
use crate::inventory::handler::{Access, Handler, Part, set_stack};
use crate::inventory::stack::Stack;
use crate::inventory::host::{self, BeView, End, Filter, HandlerSpec, Layout, Route};
use crate::util::{self, Pos};

/// The block, and the block entity type it carries.
pub const BLOCK: &str = "buildcraftlib:inv_test";

const SIDES: [Part; 6] = [Part::Side(0), Part::Side(1), Part::Side(2), Part::Side(3), Part::Side(4), Part::Side(5)];

/// The machine's handlers, over the block entity's twelve slots.
pub static LAYOUT: Layout = Layout {
    slots: 12,
    handlers: &[
        HandlerSpec { name: "in", first: 0, slots: 3, access: Access::Insert, parts: &SIDES, limit: 16, filter: None },
        HandlerSpec { name: "out", first: 3, slots: 3, access: Access::Extract, parts: &SIDES, limit: u32::MAX, filter: None },
        HandlerSpec { name: "fuel", first: 6, slots: 1, access: Access::Both, parts: &[], limit: u32::MAX, filter: None },
        HandlerSpec { name: "ghost", first: 7, slots: 1, access: Access::Phantom, parts: &[Part::Center], limit: u32::MAX, filter: None },
        HandlerSpec {
            name: "filtered",
            first: 8,
            slots: 2,
            access: Access::Both,
            parts: &SIDES,
            limit: u32::MAX,
            filter: Some(Filter { slot: 10, empty_is_anything: false }),
        },
        HandlerSpec { name: "filter", first: 10, slots: 2, access: Access::Phantom, parts: &[Part::Center], limit: u32::MAX, filter: None },
    ],
};

/// Registers the debug block, its block entity and its `ITEMS` capability. From `Hooks::register`.
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(BLOCK);
    let kind = r.block_entity_type("inv_test").blocks(&[BLOCK]).build();
    r.block_entity_part(&kind, InvTest).map_err(|error| format!("{error:?}"))?;
    r.block_container(&block, LAYOUT.container());
    host::expose(r, &kind, &LAYOUT);
    Ok(())
}

/// The test block's block entity: it ticks, so that a short item list is padded again after a
/// reload (`gui::menu`).
pub struct InvTest;

#[mod_api::horizon_part]
impl BlockPart for InvTest {}

#[mod_api::horizon_part]
impl BlockEntityPart for InvTest {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_on_load(&self, side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        crate::gui::menu::on_load(side, event);
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        *event.reply = BlockEntityTickReply::Unchanged;
        crate::gui::menu::grown(host, event);
    }
}

fn block_pos(value: Option<&CommandArgumentValue>) -> Result<Pos, String> {
    match value {
        Some(CommandArgumentValue::BlockPos(pos)) => Ok(*pos),
        _ => Err("a block position is wanted".into()),
    }
}

fn integer(value: Option<&CommandArgumentValue>) -> Result<i32, String> {
    match value {
        Some(CommandArgumentValue::Integer(value)) => Ok(*value),
        _ => Err("an integer is wanted".into()),
    }
}

fn word<'a>(value: Option<&'a CommandArgumentValue>) -> Result<&'a str, String> {
    match value {
        Some(CommandArgumentValue::String(value)) => Ok(value),
        _ => Err("a word is wanted".into()),
    }
}

fn item(value: Option<&CommandArgumentValue>) -> Result<ItemStack, String> {
    match value {
        Some(CommandArgumentValue::Item(stack)) => Ok(stack.clone()),
        _ => Err("an item is wanted".into()),
    }
}

/// The face of a block a command names: `center` for the block's centre, or one of the six
/// sides by name.
fn side_of(name: &str) -> Result<Option<u8>, String> {
    if name.eq_ignore_ascii_case("center") {
        return Ok(None);
    }
    util::direction(name).map(|side| Some(side as u8)).ok_or_else(|| format!("side must be center or one of {}", util::SIDES.join(", ")))
}

fn route_of(name: &str) -> Result<Route, String> {
    match name {
        "auto" => Ok(Route::Auto),
        "items" => Ok(Route::Items),
        "storage" => Ok(Route::Storage),
        _ => Err("mode must be auto, items or storage".into()),
    }
}

fn level_of(host: &dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<LevelRef, String> {
    let name = event.command.dimension.id(host).ok_or("no level")?;
    host.level(&name).ok_or_else(|| "no level".to_owned())
}

/// The end a command names: our own block as that side reaches it, or any block's items.
fn end_of(host: &dyn ServerHost, level: LevelRef, pos: Pos, side: Option<u8>) -> End {
    let ours = level.block(host, pos) == host.block_key(BLOCK);
    match (ours, side) {
        (true, Some(side)) => End::own(level, pos, &LAYOUT, Part::Side(side)),
        (true, None) => End::own(level, pos, &LAYOUT, Part::Center),
        (false, side) => End::any(level, pos, side),
    }
}

/// A stack as the NBT the game would save it as, in SNBT: the item, the count and every
/// component it carries. Two stacks are the same item with the same components when these are
/// the same, the count apart.
fn stack_line(host: &dyn Host, stack: &ItemStack) -> String {
    match stack.to_nbt(host) {
        Some(nbt) => snbt(&Tag::Compound(nbt), 0),
        None => format!("unreadablex{}", stack.count()),
    }
}

fn snbt(tag: &Tag, depth: usize) -> String {
    let mut out = String::new();
    write_snbt(tag, depth, &mut out);
    out
}

fn write_snbt(tag: &Tag, depth: usize, out: &mut String) {
    if depth > 6 {
        out.push_str("...");
        return;
    }
    match tag {
        Tag::End => out.push_str("end"),
        Tag::Byte(value) => { let _ = write!(out, "{value}b"); }
        Tag::Short(value) => { let _ = write!(out, "{value}s"); }
        Tag::Int(value) => { let _ = write!(out, "{value}"); }
        Tag::Long(value) => { let _ = write!(out, "{value}L"); }
        Tag::Float(bits) => { let _ = write!(out, "{}f", f32::from_bits(*bits)); }
        Tag::Double(bits) => { let _ = write!(out, "{}d", f64::from_bits(*bits)); }
        Tag::String(value) => { let _ = write!(out, "{:?}", value.to_string_lossy()); }
        Tag::ByteArray(values) => {
            let _ = write!(out, "[B;");
            for (at, value) in values.iter().take(32).enumerate() {
                if at > 0 {
                    out.push(',');
                }
                let _ = write!(out, "{value}");
            }
            if values.len() > 32 {
                let _ = write!(out, ",..{}", values.len());
            }
            out.push(']');
        }
        Tag::IntArray(values) => {
            let _ = write!(out, "[I;");
            for (at, value) in values.iter().take(32).enumerate() {
                if at > 0 {
                    out.push(',');
                }
                let _ = write!(out, "{value}");
            }
            if values.len() > 32 {
                let _ = write!(out, ",..{}", values.len());
            }
            out.push(']');
        }
        Tag::LongArray(values) => {
            let _ = write!(out, "[L;");
            for (at, value) in values.iter().take(32).enumerate() {
                if at > 0 {
                    out.push(',');
                }
                let _ = write!(out, "{value}");
            }
            if values.len() > 32 {
                let _ = write!(out, ",..{}", values.len());
            }
            out.push(']');
        }
        Tag::List(values) => {
            out.push('[');
            for (at, value) in values.iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                write_snbt(value, depth + 1, out);
            }
            out.push(']');
        }
        Tag::Compound(values) => {
            out.push('{');
            for (at, (key, value)) in values.iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                let _ = write!(out, "{}:", key.to_string_lossy());
                write_snbt(value, depth + 1, out);
            }
            out.push('}');
        }
    }
}

/// `bc inv ...`: every usage registered by `usages`.
pub fn run(host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
    let Some(what) = event.command.literals.get(2).map(String::as_str) else {
        return Flow::Continue;
    };
    let answer = match what {
        "put" => put(host, event),
        "fill" => fill(host, event),
        "dump" => dump(host, event),
        "empty" => empty(host, event),
        "move" => transfer(host, event, false),
        "abort" => transfer(host, event, true),
        "storage" => storage(host, event),
        _ => return Flow::Continue,
    };
    let line = answer.unwrap_or_else(|error| format!("bc inv {what}: {error}"));
    let _ = host.commands().feedback(Text::literal(&line));
    Flow::Cancel
}

/// Every usage of `bc inv`: operators only, they are a test's tools.
pub fn usages() -> [&'static str; 7] {
    [
        "bc inv put <pos:block_pos> <slot:integer> <item:item> <count:integer>",
        "bc inv fill <pos:block_pos> <side:word> <item:item> <count:integer>",
        "bc inv dump <pos:block_pos>",
        "bc inv empty <pos:block_pos>",
        "bc inv move <from:block_pos> <fromside:word> <to:block_pos> <toside:word> <max:integer> <mode:word> [filter:item]",
        "bc inv abort <from:block_pos> <fromside:word> <to:block_pos> <toside:word> <max:integer> <mode:word> [filter:item]",
        "bc inv storage <pos:block_pos> <side:word> <item:item>",
    ]
}

/// Writes a stack into one slot of the test block (`setStackInSlot`): the slot must be one the
/// block entity's item list holds, and the count within what the game allows.
fn put(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let pos = block_pos(event.command.argument("pos"))?;
    let slot = integer(event.command.argument("slot"))?.max(0) as usize;
    let count = integer(event.command.argument("count"))?.max(1) as u32;
    let stack = item(event.command.argument("item"))?.with_count(count).ok_or("count must be above zero")?;
    let level = level_of(host, event)?;
    let mut answer = Err("nothing was written".to_owned());
    let _ = host.transaction(|host, tx| {
        let Some(mut view) = BeView::new(host, Some(tx), level, pos, &LAYOUT, LAYOUT.whole()) else {
            return Err(());
        };
        let Some(be) = view.block_entity_slot(slot) else { return Err(()) };
        set_stack(&mut view, slot, Some(stack.clone()));
        view.flush();
        if view.failed() {
            return Err(());
        }
        answer = Ok(format!("put slot={be} {}", stack_line(&*host, &stack)));
        Ok(())
    });
    answer
}

/// Puts a stack into any container through `ITEMS`, as its face `side` reaches it.
fn fill(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let pos = block_pos(event.command.argument("pos"))?;
    let side = side_of(word(event.command.argument("side"))?)?;
    let count = integer(event.command.argument("count"))?.max(1) as u32;
    let stack = item(event.command.argument("item"))?.with_count(count).ok_or("count must be above zero")?;
    let level = level_of(host, event)?;
    let mut answer = Err("nothing was put in".to_owned());
    let _ = host.transaction(|host, tx| {
        let Some(cap) = level.capability(host, &ITEMS, pos, side.map(|side| Direction::ALL[usize::from(side)])) else {
            return Err(());
        };
        let went = cap.insert_any(host, tx, &ItemResource::of(&stack), count).min(count);
        answer = Ok(format!("fill went={went} left={}", count - went));
        Ok(())
    });
    answer
}

/// Every slot of the block at `pos`: the test block's own slots, or what `ITEMS` reaches of any
/// other block. A stack is printed as its NBT, so that components and unknown data show.
fn dump(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let pos = block_pos(event.command.argument("pos"))?;
    let level = level_of(host, event)?;
    let mut out = String::new();
    if level.block(host, pos) == host.block_key(BLOCK) {
        // Read through a view, which holds the host; print once it is gone.
        let (slots, present, map, stacks) = {
            let view = BeView::new(host, None, level, pos, &LAYOUT, LAYOUT.whole()).ok_or("no block entity there")?;
            let map: Vec<(usize, &'static str)> = (0..view.slots())
                .map(|slot| (view.block_entity_slot(slot).unwrap_or(usize::MAX), view.spec(slot).map_or("?", |spec| spec.name)))
                .collect();
            (view.slots(), view.present(), map, (0..view.slots()).map(|slot| view.get(slot)).collect::<Vec<_>>())
        };
        let _ = write!(out, "own slots={slots} present={present} [");
        for (slot, stack) in stacks.iter().enumerate() {
            let line = stack.as_ref().map_or_else(|| "-".to_owned(), |stack| stack_line(&*host, stack));
            let _ = write!(out, " {slot}@{}/{}:{line}", map[slot].0, map[slot].1);
        }
        out.push(']');
        return Ok(out);
    }
    let Some(cap) = level.capability(host, &ITEMS, pos, None) else {
        return Err("no items there".into());
    };
    let size = cap.size(host);
    let _ = write!(out, "items size={size} owner={} [", cap.owner());
    for index in 0..size {
        let amount = cap.amount(host, index);
        let line = cap
            .resource(host, index)
            .and_then(|resource| resource.to_stack(amount))
            .map_or_else(|| "-".to_owned(), |stack| stack_line(&*host, &stack));
        let _ = write!(out, " {index}:{line}");
    }
    out.push(']');
    Ok(out)
}

/// Takes everything out of the block at `pos`.
fn empty(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let pos = block_pos(event.command.argument("pos"))?;
    let level = level_of(host, event)?;
    let mut answer = Err("nothing was taken".to_owned());
    let _ = host.transaction(|host, tx| {
        if level.block(host, pos) == host.block_key(BLOCK) {
            let Some(mut view) = BeView::new(host, Some(tx), level, pos, &LAYOUT, LAYOUT.whole()) else {
                return Err(());
            };
            for slot in 0..view.slots() {
                set_stack(&mut view, slot, None);
            }
            view.flush();
            if view.failed() {
                return Err(());
            }
            answer = Ok(format!("emptied slots={}", view.slots()));
            return Ok(());
        }
        let Some(cap) = level.capability(host, &ITEMS, pos, None) else { return Err(()) };
        let mut taken = 0u32;
        for index in 0..cap.size(host) {
            let Some(resource) = cap.resource(host, index) else { continue };
            let amount = cap.amount(host, index);
            taken += cap.extract(host, tx, index, &resource, amount).min(amount);
        }
        answer = Ok(format!("emptied took={taken}"));
        Ok(())
    });
    answer
}

/// A move between two blocks, committed (`move`) or undone again (`abort`): both report what
/// the move would have moved, so that an undone move can be checked against the contents before
/// and after.
fn transfer(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>, undo: bool) -> Result<String, String> {
    let from = block_pos(event.command.argument("from"))?;
    let from_side = side_of(word(event.command.argument("fromside"))?)?;
    let to = block_pos(event.command.argument("to"))?;
    let to_side = side_of(word(event.command.argument("toside"))?)?;
    let max = integer(event.command.argument("max"))?.max(0) as u32;
    let route = route_of(word(event.command.argument("mode"))?)?;
    let filter = match event.command.argument("filter") {
        Some(value) => Some(SameItem(item(Some(value))?)),
        None => None,
    };
    let level = level_of(host, event)?;
    let src = end_of(host, level, from, from_side);
    let dst = end_of(host, level, to, to_side);
    let mut answer = Err("the move was not made".to_owned());
    let _ = host.transaction(|host, tx| {
        let wanted: Option<&dyn StackFilter<ItemStack>> = filter.as_ref().map(|filter| filter as &dyn StackFilter<ItemStack>);
        match host::move_between(host, tx, src, dst, wanted, max, route) {
            Ok(moved) => {
                answer = Ok(format!(
                    "moved={} route={:?} fell_back={} committed={}",
                    moved.items,
                    moved.route,
                    moved.fell_back,
                    !undo
                ));
                if undo { Err(()) } else { Ok(()) }
            }
            Err(error) => {
                answer = Err(error);
                Err(())
            }
        }
    });
    answer
}

/// What `ITEMS` and `STORAGE` answer for the block at `pos` through its face `side`, asked
/// about `item`: the experiment behind `ARCHITECTURE.md`'s note on which one to reach for.
fn storage(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Result<String, String> {
    let pos = block_pos(event.command.argument("pos"))?;
    let side = side_of(word(event.command.argument("side"))?)?;
    let probe = item(event.command.argument("item"))?;
    let level = level_of(host, event)?;
    let side = side.map(|side| Direction::ALL[usize::from(side)]);
    let resource = ItemResource::of(&probe);
    let mut out = String::new();
    match level.capability(host, &ITEMS, pos, side) {
        None => out.push_str("items=none"),
        Some(cap) => {
            let _ = write!(out, "items=some size={} owner={}", cap.size(host), cap.owner());
        }
    }
    out.push(' ');
    match level.capability(host, &STORAGE, pos, side) {
        None => out.push_str("storage=none"),
        Some(cap) => {
            let amount = cap.amount(host, &resource);
            let space = cap.space_for(host, &resource);
            let listing = match StoragePage::new(8) {
                Err(error) => format!("page={error:?}"),
                Ok(mut page) => match cap.page(host, 0, &mut page) {
                    Ok(next) => format!("page={} entries={} next={next:?}", page.limit(), page.entries().len()),
                    Err(error) => format!("page={error:?}"),
                },
            };
            let _ = write!(out, "storage=some owner={} amount={amount:?} space={space:?} {listing}", cap.owner());
        }
    }
    Ok(out)
}