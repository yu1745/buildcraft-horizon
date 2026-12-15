//! 填充器。材料始终留在宿主的 27 个真实槽里。
use super::builder;
use crate::{
    core::marker,
    gui::{
        frame::{Menu, Ui},
        pos::Rect,
        widget::{Click, Id},
    },
    util::Pos,
};
use mod_api::*;
pub const BLOCK: &str = "buildcraftbuilders:filler";
fn int(n: &Compound, k: &str) -> i32 {
    match n.get(&k.into()) {
        Some(Tag::Int(x)) => *x,
        Some(Tag::Byte(x)) => *x as i32,
        _ => 0,
    }
}
fn pos(n: &Compound, k: &str) -> Option<Pos> {
    if let Some(Tag::IntArray(a)) = n.get(&k.into()) {
        a.as_slice().try_into().ok()
    } else {
        None
    }
}
fn attach(host: &mut dyn ServerHost, level: LevelRef, at: Pos, n: &mut Compound) {
    use marker::volume::{Lock, LockTarget};
    let mut boxes = marker::saved::boxes(host);
    let state = level.block_state(host, at);
    let prefer = state
        .and_then(|s| host.block_state_string(s))
        .map(|s| {
            match super::rules::split_state(&s)
                .1
                .get("facing")
                .map(String::as_str)
            {
                Some("west") => [1, 0, 0],
                Some("east") => [-1, 0, 0],
                Some("north") => [0, 0, 1],
                _ => [0, 0, -1],
            }
        })
        .unwrap_or([0, 0, -1]);
    for d in [
        prefer,
        [0, 0, -1],
        [0, 0, 1],
        [-1, 0, 0],
        [1, 0, 0],
        [0, 1, 0],
        [0, -1, 0],
    ] {
        let p = std::array::from_fn(|i| at[i] + d[i]);
        let area = if let Some(v) = boxes.at_mut(p) {
            if v.is_editing() || v.area().contains(at) {
                continue;
            }
            let area = v.area();
            v.locks.push(Lock {
                cause: at,
                block: BLOCK.into(),
                targets: vec![
                    LockTarget::Remove,
                    LockTarget::Resize,
                    LockTarget::UsedByMachine(0),
                ],
            });
            marker::saved::store_boxes(host, &boxes);
            area
        } else if let Some(a) = marker::take_area(host, level, p) {
            a
        } else {
            continue;
        };
        n.insert("Low".into(), Tag::IntArray(area.min.to_vec()));
        n.insert("High".into(), Tag::IntArray(area.max.to_vec()));
        break;
    }
    n.insert("Checked".into(), Tag::Int(1));
}

struct Panel;
impl Menu for Panel {
    fn name(&self) -> &'static str {
        BLOCK
    }
    fn size(&self) -> [f32; 2] {
        [176., 241.]
    }
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        (0..27)
            .map(|i| Some([8. + 18. * (i % 9) as f32, 85. + 18. * (i / 9) as f32]))
            .collect()
    }
    fn inventory_y(&self) -> f32 {
        153.
    }
    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(
            Rect::new(0., 0., 176., 241.),
            "buildcraftbuilders:gui/filler",
            [0., 0., 176., 241.],
        );
    }
    fn controls(&self, ui: &mut Ui<'_>) {
        let r = Rect::new(12., 32., 32., 32.);
        ui.hotspot(Id(1), r);
        ui.label(
            r,
            if ui.data().first() == Some(&1) {
                "Fill"
            } else {
                "-"
            },
            0xff404040,
            false,
        );
    }
    fn press(&self, _: &mut dyn ServerHost, e: &mut MenuButtonEvent<'_>, id: Id, _: Click) -> bool {
        if id != Id(1) {
            return false;
        }
        e.entity.nbt.insert("Pattern".into(), Tag::Int(1));
        true
    }
}
struct Block;
#[mod_api::horizon_part]
impl BlockPart for Block {
    fn state_for_placement(
        &self,
        level: &dyn LevelHost,
        event: &mut StateForPlacementEvent<'_>,
    ) -> Option<Option<BlockState>> {
        builder::BuilderBlock.state_for_placement(level, event)
    }
    fn use_item_on(
        &self,
        _: &mut dyn ServerHost,
        _: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        Some(InteractionResult::TryWithEmptyHand)
    }
    fn use_without_item(
        &self,
        host: &mut dyn ServerHost,
        event: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        let level = host.player(event.click.player)?.level(&*host)?;
        crate::gui::menu::open(host, &event.click, level)
    }
    fn remove_block(&self, l: &dyn LevelHost, e: &mut RemoveBlockEvent) -> Option<BlockState> {
        builder::BuilderBlock.remove_block(l, e)
    }
}
struct Entity;
#[mod_api::horizon_part]
impl BlockPart for Entity {}
#[mod_api::horizon_part]
impl BlockEntityPart for Entity {
    fn block_entity_ticks(&self, _: &dyn Host, e: &mut BlockEntityTicksEvent<'_>) {
        e.ticks = true;
    }
    fn block_entity_on_load(&self, s: HostSide<'_>, e: &mut BlockEntityOnLoadEvent) {
        builder::BuilderEntity.block_entity_on_load(s, e);
    }
    fn block_entity_tick(&self, h: &mut dyn ServerHost, e: &mut BlockEntityTickEvent<'_>) {
        *e.reply = BlockEntityTickReply::Unchanged;
        crate::gui::menu::grown_if_pending(&*h, e);
        let entity = &mut *e.entity;
        let n = &mut entity.nbt;
        let pat = int(n, "Pattern");
        if int(n, "Checked") == 0 {
            let Some(l) = h.level(h.dimension()) else {
                return;
            };
            attach(h, l, e.pos, n);
            *e.reply = BlockEntityTickReply::Changed;
        }
        if pat == 1 && int(n, "Done") == 0 && builder::filler_stored(n) >= 1_000_000 {
            if let (Some(lo), Some(hi), Some(l)) =
                (pos(n, "Low"), pos(n, "High"), h.level(h.dimension()))
            {
                let size = std::array::from_fn(|i| hi[i] - lo[i] + 1);
                if super::snapshot::snap::cells_of(size).is_some() {
                    builder::filler_step(h, l, e.pos, n, &mut entity.items, lo, hi, |_| true);
                    *e.reply = BlockEntityTickReply::Changed;
                }
            }
        }
        if e.entity.data.first() != Some(&pat) {
            e.entity.data = vec![pat; 16];
            *e.reply = BlockEntityTickReply::Changed;
        }
    }
    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        (event.block == BLOCK).then(|| crate::gui::screen(&Panel))
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        crate::gui::frame::draw(host, event.draw, event.origin, event.data, &Panel);
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        crate::gui::frame::click(host, event.at, event.right, &Panel)
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        crate::gui::frame::tooltip(host, event.at, event.lines, &Panel);
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        crate::gui::frame::press(host, event, &Panel);
    }
}
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let b = r.block_key(BLOCK);
    let k = r.block_entity_type("filler").blocks(&[BLOCK]).build();
    r.block_entity_part(&k, Entity)
        .map_err(|e| format!("{e:?}"))?;
    r.block_part(b, Block);
    let rules = crate::gui::menu::Rules::default();
    crate::gui::menu::declare(BLOCK, BLOCK, rules);
    r.block_container(&b, rules.container(27, BLOCK));
    builder::register_filler_power(r, b);
    Ok(())
}
