//! BCCE's `AdvancementUtil.unlockAdvancement`: award an advancement's `code_trigger`
//! criterion to a player by their owner name, as BCCE awards it to the placer's UUID.
//!
//! Horizon has no direct "award" call: `player.advancements` is the same JSON
//! `PlayerAdvancements.save` writes, and `player.set_advancements` applies it. So the entry is
//! put in that JSON and written back. The date is fixed: no wall clock is available in WASM and
//! the game only needs a parseable instant.

use mod_api::*;

#[path = "../models/json.rs"]
mod json;

use json::Json;

/// The game's own progress JSON writes dates as `YYYY-MM-DD HH:MM:SS +0000`, and
/// `PlayerAdvancements` refuses the whole replacement for a date it cannot parse.
const DATE: &str = "1970-01-01 00:00:00 +0000";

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
    let mut root = match json::parse(&text) {
        Ok(Json::Object(entries)) => entries,
        _ => Vec::new(),
    };
    let entry = Json::Object(vec![
        ("criteria".into(), Json::Object(vec![("code_trigger".into(), Json::String(DATE.into()))])),
        ("done".into(), Json::Bool(true)),
    ]);
    if let Some(existing) = root.iter_mut().find(|(name, _)| name == advancement) {
        existing.1 = entry;
    } else {
        root.push((advancement.to_owned(), entry));
    }
    let mut out = String::new();
    Json::Object(root).write(&mut out);
    player.set_advancements(host, &out)
}
