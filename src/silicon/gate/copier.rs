//! 复制时只更新手中物品，粘贴时只更新被点击的面。
use super::*;
use crate::core::data::{custom_data, stack_with_data};
const KEY: &str = "gate_data";
static ITEM_KEY: OnceLock<ItemKey> = OnceLock::new();
struct Copier;
pub fn register(r: &mut dyn Registrar) {
    let item = r.item_key("buildcraftsilicon:gate_copier");
    let _ = ITEM_KEY.set(item);
    r.item_part(item, Copier);
}
#[mod_api::horizon_part]
impl ItemPart for Copier {
    fn tooltip(&self, _: &dyn ClientHost, e: &mut TooltipEvent<'_>) {
        if custom_data(e.stack).contains_key(&KEY.into()) {
            e.lines.push((
                Text::translate("buildcraft.item.nonclean.usage", vec![]),
                u32::MAX,
            ));
        }
    }
    fn use_item(&self, host: HostSide<'_>, e: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(h) = host else {
            return Some(InteractionResult::Pass);
        };
        let player = h.player(e.player)?;
        let mut data = custom_data(e.stack);
        if player.is_secondary_use_active(h) != Some(true) || data.remove(&KEY.into()).is_none() {
            return Some(InteractionResult::Pass);
        }
        let next = stack_with_data(h, e.stack, data, None)?;
        h.living(player.entity())?
            .set_hand_item(h, e.hand, Some(next))
            .ok()?;
        Some(InteractionResult::Success)
    }
}
pub fn interact(
    h: &mut dyn ServerHost,
    player: PlayerRef,
    v: Variant,
    data: &mut Compound,
) -> bool {
    let Some(living) = h.living(player.entity()) else {
        return false;
    };
    for hand in [Hand::Main, Hand::Off] {
        let Some(stack) = living
            .hand_item(h, hand)
            .filter(|s| Some(s.item()) == ITEM_KEY.get().copied())
        else {
            continue;
        };
        let mut custom = custom_data(&stack);
        if let Some(Tag::Compound(stored)) = custom.get(&KEY.into()) {
            signals::register();
            transport::register();
            if let Some(candidate) = Program::paste(v, &host::from_compound(stored))
                && let Tag::Compound(next) = host::to_tag(&candidate.write())
            {
                *data = keep_variant(data, next);
                let _ = player.tell(h, Text::translate("chat.gateCopier.gatePasted", vec![]));
            } else {
                let _ = player.tell(h, Text::translate("chat.gateCopier.warning.load", vec![]));
            }
            return true;
        }
        let config = read(v, data).write();
        if config.as_compound().is_none_or(|m| m.is_empty()) {
            let _ = player.tell(h, Text::translate("chat.gateCopier.noInformation", vec![]));
            continue;
        }
        custom.insert(KEY.into(), host::to_tag(&config));
        if let Some(next) = stack_with_data(h, &stack, custom, None) {
            if living.set_hand_item(h, hand, Some(next)).is_ok() {
                let _ = player.tell(h, Text::translate("chat.gateCopier.gateCopied", vec![]));
            }
        }
        return true;
    }
    false
}
