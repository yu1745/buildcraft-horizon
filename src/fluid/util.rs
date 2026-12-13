//! `buildcraft.lib.misc.FluidUtilBC`: moving fluid between two handlers, pushing a machine's fluid
//! into its neighbours and drawing from them, and a fluid container in a player's hand against a
//! machine's tanks.
#![allow(dead_code)]

use std::sync::Mutex;

use mod_api::*;

use crate::fluid::{items, store};
use crate::util::{Pos, NORMAL};

/// The server tick (counted from `level_tick_post`) and the last machine a fluid container was
/// used on, by player.
static TICK: Mutex<i64> = Mutex::new(0);
static LAST_CLICK: Mutex<Option<(u128, i64)>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// One server tick: the window `suppress_duplicate_use` judges by.
pub fn level_tick() {
    *lock(&TICK) += 1;
}

/// A fluid container was used on a machine: remember it (and the tick) so the item use that the
/// engine sends after a cancelled window click can be told apart and dropped.
fn note_click(player: u128) {
    *lock(&LAST_CLICK) = Some((player, *lock(&TICK)));
}

/// Whether `use_item` for `player` is the engine's second half of a click on a machine that
/// `right_click_block` already answered. Measured: the interaction packet is followed by an item
/// use even when the right-click hook consumes the click, and a full bucket would pour its fluid
/// into the world beside the machine and be used up. One such use per click, within three ticks.
pub fn suppress_duplicate_use(player: u128, stack: &ItemStack) -> bool {
    if !items::is_container_stack(stack) {
        return false;
    }
    let mut last = lock(&LAST_CLICK);
    match *last {
        Some((who, tick)) if who == player && *lock(&TICK) - tick <= 3 => {
            *last = None;
            true
        }
        _ => false,
    }
}

/// A fluid handler as the level hands it out.
pub type Handler = Capability<dyn ResourceHandler<FluidResource>>;

/// `Direction` by its number.
pub fn direction(side: usize) -> Direction {
    Direction::ALL[side]
}

/// The number of the direction opposite `side`.
pub fn opposite(side: usize) -> usize {
    side ^ 1
}

/// The position one block along `side` from `pos`.
pub fn beside(pos: Pos, side: usize) -> Pos {
    std::array::from_fn(|axis| pos[axis] + NORMAL[side][axis])
}

/// What `from` would give for `drain(max, SIMULATE)` (`moveStorage`): the first slot that holds
/// anything decides the fluid, and the slots after it add to that only when they hold the same.
pub fn potential(host: &mut dyn ServerHost, from: &Handler, max: u32) -> Option<(FluidResource, u32)> {
    let mut found: Option<(FluidResource, u32)> = None;
    for index in 0..from.size(host) {
        let Some(resource) = from.resource(host, index) else {
            continue;
        };
        let amount = from.amount(host, index);
        if amount == 0 {
            continue;
        }
        match &mut found {
            None => found = Some((resource, amount.min(max))),
            Some((held, total)) => {
                if *held == resource && *total < max {
                    *total = total.saturating_add(amount).min(max);
                }
            }
        }
        if found.as_ref().is_some_and(|(_, total)| *total >= max) {
            break;
        }
    }
    found
}

/// What `to` says it would take of `resource` (`fill(fluid, SIMULATE)`): the room its slots report.
pub fn accepted(host: &mut dyn ServerHost, to: &Handler, resource: &FluidResource) -> u32 {
    let mut room = 0u32;
    for index in 0..to.size(host) {
        room = room.saturating_add(to.capacity(host, index, resource));
    }
    room
}

/// `FluidUtilBC.move(from, to, max)`: up to `max` of what `from` holds goes into `to`, and what
/// moved. `None` when nothing moved, with nothing changed.
///
/// What `to` says it would take sets how much is asked for; the move itself is all or nothing, in a
/// transaction: `from` is drained first, then `to` is filled, and when `to` takes less than was
/// drained the whole move is undone and tried again with what `to` took. No millibucket is ever
/// lost or made, whatever the two handlers do. A handler whose `capacity` is its total rather than
/// its free room (NeoForge's meaning) is only a hint: the insert says how much really went in.
pub fn move_between(host: &mut dyn ServerHost, from: &Handler, to: &Handler, max: u32) -> Option<(FluidResource, u32)> {
    if max == 0 {
        return None;
    }
    let (resource, available) = potential(host, from, max)?;
    let mut want = available.min(accepted(host, to, &resource));
    while want > 0 {
        // The host's transaction answers `Err(went)` when it aborted: both writes are undone. The
        // error carries what the destination really took, so the next try asks for exactly that:
        // a destination that takes less than it said (or a total-capacity one) cannot lose the
        // difference. `went` is always less than `want` here, so the loop shrinks and ends.
        match host.transaction(|host, tx| -> Result<u32, u32> {
            if from.extract_any(host, tx, &resource, want) != want {
                return Err(0);
            }
            let went = to.insert_any(host, tx, &resource, want);
            if went != want {
                return Err(went);
            }
            Ok(went)
        }) {
            Ok(went) => return Some((resource, went)),
            Err(0) => return None,
            Err(went) => want = went.min(want - 1),
        }
    }
    None
}

/// `FluidUtilBC.pushFluidAround`: what the machine at `pos` holds goes into the handler of each
/// neighbour in turn, as much as `max` a neighbour. It stops once the machine is empty. Says how
/// much moved.
pub fn push_around(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, max: u32) -> u32 {
    let mut moved = 0u32;
    for side in 0..6 {
        let Some(from) = level.capability(host, &FLUIDS, pos, Some(direction(side))) else {
            continue;
        };
        if potential(host, &from, 1).is_none() {
            break;
        }
        let Some(to) = level.capability(host, &FLUIDS, beside(pos, side), Some(direction(opposite(side)))) else {
            continue;
        };
        if let Some((_, amount)) = move_between(host, &from, &to, max) {
            moved = moved.saturating_add(amount);
        }
    }
    moved
}

/// The other way about: each neighbour in turn gives the machine at `pos` up to `max` of what it
/// holds. Says how much moved.
pub fn pull_around(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, max: u32) -> u32 {
    let mut moved = 0u32;
    for side in 0..6 {
        let Some(to) = level.capability(host, &FLUIDS, pos, Some(direction(side))) else {
            continue;
        };
        let Some(from) = level.capability(host, &FLUIDS, beside(pos, side), Some(direction(opposite(side)))) else {
            continue;
        };
        if let Some((_, amount)) = move_between(host, &from, &to, max) {
            moved = moved.saturating_add(amount);
        }
    }
    moved
}

/// `FluidUtilBC.onTankActivated` as a hook: a fluid container in the hand against the tanks of a
/// machine that declared them (`fluid::store::declare`). The click ends there, on the server and on
/// the client, whether or not anything moved, so that a bucket the machine refused does not go on
/// to place its fluid in the world beside it.
pub fn right_click_block(host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
    let click = event.click;
    let name = click.dimension.key().id();
    let machine = |level: LevelRef, host: &dyn Host| store::here(host, level, click.pos).is_some();
    match host {
        HostSide::Server(server) => {
            let Some(level) = server.level(&name) else {
                return Flow::Continue;
            };
            if !machine(level, server) {
                return Flow::Continue;
            }
            let place = ItemPlace::PlayerHand { player: click.player, hand: click.hand };
            if place.capability(server, &ITEM_FLUIDS).is_none() {
                return Flow::Continue;
            }
            let side = Direction::ALL.into_iter().find(|direction| direction.normal() == click.hit.face);
            let moved = server.player(click.player).is_some_and(|player| fluid_util::interact_with_fluid_handler(server, player, click.hand, level, click.pos, side));
            // BCCE claims the click whether or not anything moved (`onTankActivated` answers true
            // for a fluid container even when the tanks refuse it): a rejected bucket must not go
            // on to pour itself into the world beside the machine. `Fail` was measured to let the
            // item's own use run here; `Success` ends the click.
            let _ = moved;
            note_click(click.player);
            *event.cancellation_result = InteractionResult::Success;
        }
        HostSide::Client(client) => {
            // The client only predicts: a container on a machine is never the container's own use.
            let Some(stack) = click.stack else {
                return Flow::Continue;
            };
            let Some(level) = client.level(&name) else {
                return Flow::Continue;
            };
            if !(machine(level, client) && items::is_container(client, stack)) {
                return Flow::Continue;
            }
            *event.cancellation_result = InteractionResult::Success;
        }
    }
    Flow::Cancel
}
