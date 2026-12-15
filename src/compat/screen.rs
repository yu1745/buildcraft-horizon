use crate::gui::{
    frame::{Menu, Tip, Ui},
    pos::Rect,
    widget::Id,
};
use crate::transport::menu::client_pipe;
pub const MENU: &str = "buildcraftcompat:propolis_pipe";
pub static PANEL: Propolis = Propolis;
pub struct Propolis;
impl Menu for Propolis {
    fn name(&self) -> &'static str {
        MENU
    }
    fn size(&self) -> [f32; 2] {
        [212., 222.]
    }
    fn inventory_y(&self) -> f32 {
        140.
    }
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![Some([-10000., -10000.])]
    }
    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(
            Rect::new(0., 0., 212., 222.),
            "buildcraftcompat:gui/filter",
            [0., 0., 212., 222.],
        );
    }
    fn controls(&self, ui: &mut Ui<'_>) {
        let key = "pipe.buildcraftcompat.forestry_propolis";
        let title = ui.translations(&[key]).get(key);
        ui.text(
            [(212. - ui.text_width(&title)) / 2., 6.],
            &title,
            0xff404040,
            false,
        );
        let state = client_pipe(ui);
        for face in 0..6 {
            let y = 18. + 18. * face as f32;
            let rule = state.as_ref().map_or(0, |(_, s)| s.rules[face].min(3));
            let rect = Rect::at(44., y);
            ui.icon(
                rect,
                [
                    "buildcraftcompat:gui/closed",
                    "buildcraftcompat:gui/anything",
                    "buildcraftcompat:gui/item",
                    "buildcraftcompat:gui/sample",
                ][rule as usize],
            );
            ui.hotspot(Id(0x540 + face as u16), rect);
            ui.tip(
                rect,
                Tip::key(
                    [
                        "bc.filter.closed",
                        "bc.filter.anything",
                        "bc.filter.item",
                        "bc.filter.sample",
                    ][rule as usize],
                ),
            );
            for col in 0..6 {
                let i = face * 9 + col;
                let x = 80. + 45. * (col / 2) as f32 + 18. * (col % 2) as f32;
                ui.ghost(
                    Id(0x500 + i as u16),
                    Rect::at(x, y),
                    state
                        .as_ref()
                        .and_then(|(_, s)| s.filters.get(i).cloned().flatten()),
                );
            }
        }
    }
}

// Horizon 的物品声明不能跨命名空间引用方块，手动走玩家放置路径。
use mod_api::*;
pub fn place(side: HostSide<'_>, event: &mut UseOnEvent<'_>) -> InteractionResult {
    let HostSide::Server(host) = side else {
        return InteractionResult::Success;
    };
    let placed = (|| {
        let player = host.player(event.player)?;
        if !player.may_build(&*host)? {
            return None;
        }
        let level = player.level(&*host)?;
        let slot = crate::core::hand_slot(&*host, &player, event.hand)?;
        let replaceable = |pos| {
            host.block_states()
                .replaceable(level.block_state(&*host, pos)?)
        };
        let pos = if replaceable(event.pos)? {
            event.pos
        } else {
            std::array::from_fn(|i| event.pos[i] + event.face[i])
        };
        if !replaceable(pos)? {
            return None;
        }
        let min = pos.map(|n| n as f64 + 0.25);
        let max = pos.map(|n| n as f64 + 0.75);
        if level
            .entities_in(&*host, min, max)
            .is_some_and(|entities| !entities.is_empty())
        {
            return None;
        }
        let state = host
            .block_states()
            .of(
                crate::transport::block_key(),
                &[StateConstraint::new("kind", "forestry_propolis")],
            )
            .ok()?;
        player.place_block(host, level, pos, state.into(), true)
            .ok()?;
        if player.is_creative(&*host) != Some(true) {
            let _ = player.set_inventory_slot(host, slot, event.stack.clone().shrink(1));
        }
        Some(())
    })();
    if placed.is_some() {
        InteractionResult::SuccessServer
    } else {
        InteractionResult::Fail
    }
}
