use super::*;
pub fn click(side: HostSide<'_>, e: &mut RightClickBlockEvent<'_>) -> Flow {
    let c = e.click;
    let Some(stack) = c.stack else {
        return Flow::Continue;
    };
    let h: &dyn Host = match &side {
        HostSide::Client(h) => &**h,
        HostSide::Server(h) => &**h,
    };
    if h.player(c.player)
        .and_then(|v| v.is_secondary_use_active(h))
        == Some(true)
    {
        return Flow::Continue;
    }
    let Some(l) = h.level(c.dimension.key().id()) else {
        return Flow::Continue;
    };
    let Some(st) = l.block_state(h, c.pos) else {
        return Flow::Continue;
    };
    let k = KEYS.get().unwrap();
    if st.block() == k[4] && crate::core::wrench::is_wrench(h, stack) {
        if let HostSide::Server(h) = side
            && let Some(i) = crate::util::NORMAL.iter().position(|v| *v == c.hit.face)
            && i != 1
        {
            let mut s = (*MINERS.read(h, c.pos)).clone();
            s.closed = fill::toggle(s.closed, i);
            MINERS.put(h.dimension(), c.pos, s);
            hot::miner_save(h, true);
        }
        *e.use_block = TriState::False;
        *e.use_item = TriState::False;
        *e.cancellation_result = InteractionResult::Success;
        return Flow::Cancel;
    }
    if ![k[0], k[3]].contains(&st.block()) {
        return Flow::Continue;
    }
    let installed = st
        .property(&h.block_states(), "redstone_module")
        .ok()
        .flatten()
        == Some("true");
    let module = crate::core::items::REDSTONE_CONTROL_MODULE;
    if !(installed && crate::core::wrench::is_wrench(h, stack)
        || !installed && stack.item().id(h) == module)
    {
        return Flow::Continue;
    }
    if let HostSide::Server(h) = side
        && let Some(player) = h.player(c.player)
    {
        if installed {
            if h.set_block_property(c.pos, "redstone_module", "false") {
                return_module_item(h, l, player, c.pos);
            }
        } else if h.set_block_property(c.pos, "redstone_module", "true") {
            consume_one_held(h, player, c.hand);
        }
    }
    *e.use_block = TriState::False;
    *e.use_item = TriState::False;
    *e.cancellation_result = InteractionResult::Success;
    Flow::Cancel
}
fn consume_one_held(host: &mut dyn ServerHost, player: PlayerRef, hand: Hand) {
    if player.is_creative(&*host) == Some(true) {
        return;
    }
    let Some(slot) = crate::core::hand_slot(&*host, &player, hand) else {
        return;
    };
    let Some(slots) = player.inventory_slots(&*host) else {
        return;
    };
    let Some((_, stack)) = slots.iter().find(|(index, _)| *index == slot) else {
        return;
    };
    let rest = stack.clone().shrink(1).filter(|rest| rest.count() > 0);
    let _ = player.set_inventory_slot(host, slot, rest);
}

fn return_module_item(host: &mut dyn ServerHost, level: LevelRef, player: PlayerRef, at: Pos) {
    let Some(key) = Identifier::parse(crate::core::items::REDSTONE_CONTROL_MODULE)
        .ok()
        .and_then(|id| host.item_key(&id))
    else {
        return;
    };
    let stack = ItemStack::of(key);
    if player.give_stack(&mut *host, stack.clone()).is_err() {
        let _ = level.spawn_item(
            host,
            f64::from(at[0]) + 0.5,
            f64::from(at[1]) + 0.5,
            f64::from(at[2]) + 0.5,
            stack,
            10,
        );
    }
}
