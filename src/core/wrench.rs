//! The wrench (`buildcraftcore:wrench`): BCCE's `ItemWrench`.
//!
//! Right-clicking a block turns it through `rotate` — the engine, and the vanilla blocks BCCE
//! registers a rotation handler for. Whether a click reaches the wrench at all is the engine's
//! order: a block's own use is asked first, so a plain click on a furnace or a hopper opens its
//! menu and turns nothing; a sneaking click skips the block's use, so the wrench turns those blocks
//! too. A block with no use of its own — stairs, an observer — turns on a plain click. That is what
//! a real client measured (`evidence/wp01/probe-wrench-rotate.log`: eight blocks, plain and
//! sneaking). BCCE's `doesSneakBypassUse` returns true with the comment "older targets use the
//! historical Forge/NeoForge sneak-bypass contract", whose reading is that a sneak does not skip
//! the item; this port does not implement that method — Horizon's own sneak gate produces the same
//! clicks, which is what the log shows.
//! The sound is BCCE's `SoundUtil.playSlideSound`: the piston's contract when the block turned and
//! its extend when a handler refused, at the block's own sound type's volume and pitch; a block
//! with no handler is silent, swings nothing and leaves the click to the other hand.
//!
//! Not here yet: BCCE's `ItemWrench.useOn` also unlocks `buildcraftenergy:to_much_power` when the
//! block is an overheated engine. The advancement and the overheating are package 07's.
//!
//! The wrench is **not** how BCCE takes an engine or a pipe apart: that is a left-click break
//! (`BlockPipeHolder.onDestroyedByPlayer` for a pipe's parts, the ordinary block break for an
//! engine, which drops its item through the loot table). This package follows that; see
//! docs/wp01.md for the WORKPACKAGES.md line that says otherwise.

use mod_api::*;

use super::items;
use super::rotate::{self, Outcome};

thread_local! {
    static TAGGED: std::cell::RefCell<Vec<ItemKey>> = const { std::cell::RefCell::new(Vec::new()) };
}

// 客户端点击上下文不提供 Tags 服务。与配方一样，在服务端数据更新时重建成员表。
pub fn tags_updated(host: &dyn ServerHost) {
    let members = Identifier::parse("c:tools/wrench").ok()
        .and_then(|id| host.tags().key(&id))
        .and_then(|tag| host.tags().items(tag))
        .unwrap_or_default();
    TAGGED.set(members);
}

/// Whether `stack` is BCCE's wrench.
pub fn is_wrench(host: &dyn Host, stack: &ItemStack) -> bool {
    let Some(key) = items::WRENCH_KEY.get() else { return false };
    stack.item() == *key || stack.item().id(host) == items::WRENCH
        || (crate::config::get().wrench && TAGGED.with_borrow(|items| items.contains(&stack.item())))
}

/// The wrench's part: one right click, one turn.
pub struct Wrench;

#[mod_api::horizon_part]
impl ItemPart for Wrench {
    fn use_on(&self, host: HostSide<'_>, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        match host {
            // The server commits the turn; the client swings for a block that has a handler. One
            // that has none answers nothing, so the other hand gets its turn (BCCE's `PASS`).
            HostSide::Client(host) => {
                let state = host
                    .player(event.player)
                    .and_then(|player| player.level(&*host))
                    .and_then(|level| level.block_state(&*host, event.pos));
                match state {
                    Some(state) if !rotate::has_handler(&*host, state) => None,
                    _ => Some(InteractionResult::Success),
                }
            }
            HostSide::Server(host) => {
                let player = host.player(event.player)?;
                let level = player.level(host)?;
                let name = level.dimension().id(&*host);
                if let Some(name) = name
                    && crate::energy::view(host, level, &name, event.pos)
                        .is_some_and(|view| view.engine.stage == crate::energy::engine::Stage::Overheat)
                {
                    let _ = crate::energy::advance::grant_player(host, player, "buildcraftenergy:to_much_power");
                }
                let outcome = rotate::rotate(host, level, event.pos);
                if outcome != Outcome::Pass {
                    play_slide_sound(host, level, event.pos, outcome);
                }
                match outcome {
                    Outcome::Pass => None,
                    Outcome::Rotated => Some(InteractionResult::SuccessServer),
                    Outcome::Failed => Some(InteractionResult::Fail),
                }
            }
        }
    }
}

/// BCCE's `SoundUtil.playSlideSound`: contract when it turned, extend when it refused, at the
/// block's sound type's volume and pitch (pitch times 0.8, volume (v + 1) / 2).
fn play_slide_sound(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], outcome: Outcome) {
    let (volume, pitch) = level
        .block_state(host, pos)
        .and_then(|state| host.block_states().sound(state))
        .map_or((1.0, 1.0), |sound| ((sound.volume + 1.0) / 2.0, sound.pitch * 0.8));
    let sound = match outcome {
        Outcome::Rotated => "minecraft:block.piston.contract",
        _ => "minecraft:block.piston.extend",
    };
    let at = [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5];
    level.play_sound(host, sound, at, SoundSource::Blocks, volume, pitch);
}
