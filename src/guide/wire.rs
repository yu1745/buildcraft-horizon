//! 只同步变化的书签。空 id 表示目录。服务端重新确认玩家手中的书。
use super::book::Bookmark;
use crate::{
    core::{data, hand_slot},
    util,
};
use mod_api::*;
use std::sync::{Arc, OnceLock};

#[derive(PayloadCodec)]
struct Save {
    off: u8,
    id: String,
    spread: i32,
    flags: u8,
    sort: u8,
}
static UP: OnceLock<ToServer<Save>> = OnceLock::new();
pub fn register(r: &mut dyn Registrar) {
    let mut handlers = r.payload_handlers();
    let mut payloads = handlers.registrar("1");
    let _ =
        UP.set(payloads.play_to_server_typed(PayloadId("buildcraft:guide_state".into()), receive));
}
pub fn read(stack: &ItemStack) -> Bookmark {
    let tag = data::custom_data(stack);
    let Some(tag) = data::compound(&tag, "Guide") else {
        return Bookmark::default();
    };
    Bookmark {
        id: util::text(&tag, "entry").unwrap_or_default(),
        spread: data::int(&tag, "spread").max(0) as usize,
        flags: data::byte(&tag, "flags") as u8 & 7,
        sort: data::byte(&tag, "sort").clamp(0, 2) as u8,
    }
}
pub fn send(host: &mut dyn ClientHost, hand: Hand, mark: Bookmark) {
    if let Some(up) = UP.get() {
        let _ = up.send(
            host,
            &Save {
                off: u8::from(hand == Hand::Off),
                id: mark.id,
                spread: mark.spread as i32,
                flags: mark.flags,
                sort: mark.sort,
            },
        );
    }
}
fn receive(s: Save, context: &mut dyn IPayloadContext) -> Result<(), String> {
    if s.id.len() > 256
        || !s
            .id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b":/_-.".contains(&c))
        || s.off > 1
        || s.flags > 7
        || s.sort > 2
        || !(0..4096).contains(&s.spread)
    {
        return Ok(());
    }
    context
        .enqueue_work(Arc::new(s))
        .map(|_| ())
        .map_err(|e| format!("{e:?}"))
}
impl PayloadWork for Save {
    fn run(&self, ctx: &mut dyn IPayloadContext) -> Result<(), String> {
        let player = ctx.player().map_err(|e| format!("{e:?}"))?;
        let host = ctx.server_host().map_err(|e| format!("{e:?}"))?;
        let hand = if self.off == 1 { Hand::Off } else { Hand::Main };
        let Some(slot) = hand_slot(&*host, &player, hand) else {
            return Ok(());
        };
        let Some((_, stack)) = player
            .inventory_slots(&*host)
            .unwrap_or_default()
            .into_iter()
            .find(|(i, _)| *i == slot)
        else {
            return Ok(());
        };
        if stack.item().id(&*host) != super::ITEM {
            return Ok(());
        }
        let mut tag = data::custom_data(&stack);
        let mut state = Compound::new();
        util::put(&mut state, "entry", Tag::String(self.id.as_str().into()));
        util::put(&mut state, "spread", Tag::Int(self.spread));
        util::put(&mut state, "flags", Tag::Byte(self.flags as i8));
        util::put(&mut state, "sort", Tag::Byte(self.sort as i8));
        util::put(&mut tag, "Guide", Tag::Compound(state));
        if let Some(updated) = data::stack_with_data(&*host, &stack, tag, None) {
            let _ = player.set_inventory_slot(host, slot, Some(updated));
        }
        Ok(())
    }
}
