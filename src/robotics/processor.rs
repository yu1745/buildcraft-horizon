use crate::gui::{
    frame::{Menu, Ui},
    menu,
    pos::Rect,
};
use mod_api::*;
use std::sync::OnceLock;
pub const BLOCK: &str = "buildcraftrobotics:robot_processor";
const DISK: &str = "buildcraftrobotics:hard_disk";
const BOARD: &str = "buildcraftrobotics:redstone_board";
const CONTROL: &str = "buildcraftrobotics:controller";
static HDD: OnceLock<ItemKey> = OnceLock::new();
fn disk(stack: &ItemStack) -> bool {
    HDD.get() == Some(&stack.item()) && stack.count() == 1
}
struct Panel;
static SCREEN: Panel = Panel;
impl Menu for Panel {
    fn name(&self) -> &'static str {
        BLOCK
    }
    fn size(&self) -> [f32; 2] {
        [331., 272.]
    }
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![Some([229., 22.])]
    }
    fn inventory_y(&self) -> f32 {
        191.
    }
    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(
            Rect::new(0., 0., 331., 272.),
            "buildcraftrobotics:gui/robot_processor",
            [0., 0., 331., 272.],
        );
        let title = ui.tr("block.buildcraftrobotics.robot_processor");
        let hint = ui.tr(if ui.data().first().copied().unwrap_or(0) == 0 {
            "gui.buildcraftrobotics.robot_processor.disk.required"
        } else {
            "gui.buildcraftrobotics.robot_processor.disk.power"
        });
        ui.text(
            [157. - (ui.text_width(&title) / 2.).floor(), 6.],
            &title,
            0xff404040,
            false,
        );
        ui.text([215., 44.], &hint, 0xffa02424, false);
    }
}
struct Machine;
#[mod_api::horizon_part]
impl BlockPart for Machine {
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
        let level = host.player(event.click.player)?.level(host)?;
        menu::open(host, event.click, level)
    }
}
struct Contents;
#[mod_api::horizon_part]
impl BlockPart for Contents {}
#[mod_api::horizon_part]
impl BlockEntityPart for Contents {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true
    }
    fn block_entity_on_load(&self, side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        menu::on_load(side, event)
    }
    fn can_place_item(&self, event: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        Some(event.slot == 0 && disk(event.stack))
    }
    fn block_entity_tick(&self, h: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        let present = i32::from(
            event
                .entity
                .items
                .first()
                .and_then(Option::as_ref)
                .is_some_and(disk),
        );
        *event.reply = BlockEntityTickReply::Unchanged;
        if event.entity.data.as_slice() != [present] {
            event.entity.data = vec![present];
            *event.reply = BlockEntityTickReply::Changed;
        }
        menu::grown(h, event);
    }
    fn block_entity_update_tag(&self, _: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        (event.block == BLOCK).then(|| crate::gui::screen(&SCREEN))
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        crate::gui::frame::draw(host, event.draw, event.origin, event.data, &SCREEN);
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        crate::gui::frame::click(host, event.at, event.right, &SCREEN)
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        crate::gui::frame::tooltip(host, event.at, event.lines, &SCREEN);
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        crate::gui::frame::press(host, event, &SCREEN);
    }
}
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let _ = HDD.set(r.item_key(DISK));
    let block = r.block_key(BLOCK);
    let kind = r
        .block_entity_type("robot_processor")
        .blocks(&[BLOCK])
        .build();
    r.block_entity_part(&kind, Contents)
        .map_err(|e| format!("{e:?}"))?;
    r.block_part(block, Machine);
    let rules = menu::Rules {
        filters: &[(0, disk)],
        ..Default::default()
    };
    menu::declare(BLOCK, BLOCK, rules);
    r.block_container(&block, rules.container(1, BLOCK));
    Ok(())
}
pub fn creative(h: &dyn ClientHost, event: &mut BuildCreativeModeTabContentsEvent<'_>) {
    if event.tab != "buildcraftrobotics:boards" {
        return;
    }
    let stack = |name: &str| Some(ItemStack::of(h.item_key(&Identifier::parse(name).ok()?)?));
    if let Some(item) = stack(BOARD) {
        for board in super::core::BOARDS {
            let mut custom = Compound::new();
            for (key, value) in [
                ("id", board.id),
                ("board_key", board.key),
                ("board_color", board.color),
            ] {
                custom.insert(key.into(), Tag::String(value.into()));
            }
            if let Some(s) = crate::core::data::stack_with_data(
                h,
                &item,
                custom,
                Some(if board.key == "empty" { 16 } else { 1 }),
            ) {
                event.items.push(s)
            }
        }
    }
    for id in [BLOCK, CONTROL, DISK] {
        if let Some(s) = stack(id) {
            event.items.push(s)
        }
    }
}
