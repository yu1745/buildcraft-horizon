//! BCCE's `AdvancementUtil.unlockAdvancement`: award an advancement's `code_trigger`
//! criterion to a player by their owner name, as BCCE awards it to the placer's UUID.
//!
//! Horizon has no direct "award" call: `player.advancements` is the same JSON
//! `PlayerAdvancements.save` writes, and `player.set_advancements` applies it. So the entry is
//! put in that JSON and written back. The date is fixed: no wall clock is available in WASM and
//! the game only needs a parseable instant.

use mod_api::*;

#[path = "advance_json.rs"]
mod award;

/// Grants `advancement`'s `code_trigger` criterion to the online player called `owner`.
/// False when that player is not online (BCCE retries in that case).
pub fn grant(host: &mut dyn ServerHost, owner: &str, advancement: &str) -> bool {
    if owner.is_empty() {
        return false;
    }
    let Some(player) = host.players().player_by_name(owner) else { return false };
    grant_player(host, player, advancement)
}

/// The same for a known online player.
pub fn grant_player(host: &mut dyn ServerHost, player: PlayerRef, advancement: &str) -> bool {
    let text = player.advancements(host).unwrap_or_else(|| "{}".to_owned());
    let Some(out) = award::award(&text, advancement) else {
        // A trigger already awarded writes nothing (the award runs on every tick it holds); a
        // text that does not parse is left alone rather than replaced by an empty progress file.
        if award::done(&text, advancement).is_none() {
            crate::util::log(host, format_args!("advancement {advancement}: the player's progress JSON did not parse; not written"));
        }
        return award::done(&text, advancement) == Some(true);
    };
    player.set_advancements(host, &out)
}

pub fn earned(host: &dyn ServerHost, player: PlayerRef, advancement: &str) -> bool {
    player.advancements(host).is_some_and(|text| award::done(&text, advancement) == Some(true))
}
