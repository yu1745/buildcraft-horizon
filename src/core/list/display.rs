//! Horizon 扩展。实物列表是唯一来源，正下方请求器的末槽无显式模板时才读取它。
use super::*;
use crate::{
    gui::{items, menu},
    util::Pos,
};
pub const BLOCK: &str = "buildcraftcore:list_display";
struct Display;
static KEY: OnceLock<ItemKey> = OnceLock::new();
fn accepts(s: &ItemStack) -> bool {
    KEY.get() == Some(&s.item())
}
pub fn above(h: &dyn Host, l: LevelRef, [x, y, z]: Pos) -> Option<ItemStack> {
    let pos = [x, y + 1, z];
    if l.block(h, pos) != h.block_key(BLOCK) {
        return None;
    }
    h.block_entity(l, pos)?
        .item_slot(h, 0)
        .ok()
        .flatten()
        .filter(accepts)
}
impl Menu for Display {
    fn name(&self) -> &'static str {
        BLOCK
    }
    fn size(&self) -> [f32; 2] {
        [176., 191.]
    }
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![Some([8., 8.])]
    }
    fn inventory_y(&self) -> f32 {
        103.
    }
    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(Rect::new(0., 0., 176., 191.), SHEET, [0., 0., 176., 191.]);
        ui.fill(Rect::new(6., 6., 164., 20.), 0xffc6c6c6);
        ui.fill(Rect::new(7., 7., 18., 18.), 0xff555555);
        ui.fill(Rect::at(8., 8.), 0xff8b8b8b);
        let connected = ui.data().first() == Some(&1);
        let label = ui.tr(if connected {
            "gui.list.connected"
        } else {
            "gui.list.detached"
        });
        ui.text(
            [30., 12.],
            &label,
            if connected { 0xff17512c } else { 0xff5d3b2b },
            false,
        );
        for i in 0..18 {
            if let Some(stack) = items::read(ui.host(), ui.data().get(1 + i * 2..3 + i * 2)) {
                ui.item(
                    Rect::at(8. + 18. * (i % 9) as f32, 32. + 34. * (i / 9) as f32),
                    &stack,
                );
            }
        }
    }
}
#[mod_api::horizon_part]
impl BlockPart for Display {}
#[mod_api::horizon_part]
impl BlockEntityPart for Display {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true
    }
    fn block_entity_on_load(&self, side: HostSide<'_>, e: &mut BlockEntityOnLoadEvent) {
        menu::on_load(side, e)
    }
    fn can_place_item(&self, e: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        Some(accepts(e.stack))
    }
    fn block_entity_tick(&self, h: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        menu::grown_if_pending(h, e);
        let [x, y, z] = e.pos;
        let Some(l) = h.level(&h.dimension()) else {
            return;
        };
        let mut data = vec![i32::from(
            l.block(h, [x, y - 1, z]) == h.block_key(crate::robotics::requester::ID),
        )];
        if let Some(Some(s)) = e.entity.items.first() {
            for sample in &List::read(h, s).items {
                items::publish(h, sample.as_ref(), &mut data);
            }
        }
        data.resize(37, 0);
        if e.entity.data != data {
            e.entity.data = data;
            *e.reply = BlockEntityTickReply::Changed
        }
    }
    fn screen(&self, _: &dyn Host, _: &mut ScreenEvent<'_>) -> Option<Screen> {
        Some(crate::gui::screen(&Display))
    }
    fn screen_draw(&self, h: &dyn ClientHost, e: &mut ScreenDrawEvent<'_>) {
        frame::draw(h, e.draw, e.origin, e.data, &Display)
    }
}
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let _ = KEY.set(r.item_key(ID));
    let block = r.block_key(BLOCK);
    let kind = r.block_entity_type("list_display").blocks(&[BLOCK]).build();
    r.block_entity_part(&kind, Display)
        .map_err(|e| format!("{e:?}"))?;
    let rules = menu::Rules {
        filters: &[(0, accepts)],
        ..Default::default()
    };
    menu::declare(BLOCK, BLOCK, rules);
    r.block_container(&block, rules.container(1, BLOCK));
    Ok(())
}
