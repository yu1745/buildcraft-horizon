//! The wrench (`buildcraftcore:wrench`): BCCE's `ItemWrench`.
//!
//! Right-clicking a block turns it through `rotate` — the engine, and the vanilla blocks BCCE
//! registers a rotation handler for. A sneak does not change that: BCCE's `doesSneakBypassUse`
//! returns true, and the engine blocks pass the click to the item even with an item in hand.
//! The sound is BCCE's `SoundUtil.playSlideSound`: the piston's contract when the block turned and
//! its extend when a handler refused, at the block's own sound type's volume and pitch; a block
//! with no handler is silent. The client swings its hand (the hook's Success), the server swings
//! its own (SuccessServer).
//!
//! The wrench is **not** how BCCE takes an engine or a pipe apart: that is a left-click break
//! (`BlockPipeHolder.onDestroyedByPlayer` for a pipe's parts, the ordinary block break for an
//! engine, which drops its item through the loot table). This package follows that; see
//! docs/wp01.md for the WORKPACKAGES.md line that says otherwise.

use mod_api::*;

use super::items;
use super::rotate::{self, Outcome};

/// Whether `stack` is BCCE's wrench.
pub fn is_wrench(host: &dyn Host, stack: &ItemStack) -> bool {
    let Some(key) = items::WRENCH_KEY.get() else { return false };
    stack.item() == *key || stack.item().id(host) == items::WRENCH
}

/// The wrench's part: one right click, one turn.
pub struct Wrench;

#[mod_api::horizon_part]
impl ItemPart for Wrench {
    fn use_on(&self, host: HostSide<'_>, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        match host {
            // BCCE predicts the turn on the client and swings; the server commits it.
            HostSide::Client(_) => Some(InteractionResult::Success),
            HostSide::Server(host) => {
                let player = host.player(event.player)?;
                let level = player.level(host)?;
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
