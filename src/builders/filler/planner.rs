//! 体积框附件。图案真值在 WP19 的维度附件里，菜单只保存打开时的身份。
use super::*;
use crate::core::data::{custom_data, stack_with_data};
use marker::volume::{
    self,
    addon::{self, Addon},
};
use std::sync::{Arc, Mutex, OnceLock};
pub const ID: &str = "buildcraftbuilders:filler_planner";
#[derive(Default, Clone)]
struct Plan(Pattern);
impl Addon for Plan {
    fn kind(&self) -> &'static str {
        ID
    }
    fn single(&self) -> bool {
        true
    }
    fn clone_box(&self) -> Box<dyn Addon> {
        Box::new(self.clone())
    }
    fn save(&self) -> Vec<u8> {
        self.0.encode().to_vec()
    }
    fn load(&mut self, bytes: &[u8]) -> bool {
        let Some(p) = Pattern::decode(bytes) else {
            return false;
        };
        self.0 = p;
        true
    }
}
struct Item;
#[mod_api::horizon_part]
impl ItemPart for Item {
    fn tooltip(&self, _: &dyn ClientHost, e: &mut TooltipEvent<'_>) {
        for i in 0..3 {
            e.lines.push((
                Text::translate(format!("buildcraft.tooltip.filler_planner.{i}"), vec![]),
                0xffaaaaaa,
            ));
        }
        let p = pattern(&custom_data(e.stack));
        if p.kind != 0 {
            e.lines.push((
                Text::translate(
                    format!("fillerpattern.{}", pattern::NAMES[p.kind as usize]),
                    vec![],
                ),
                0xff88ccff,
            ));
        }
    }
    fn use_on(&self, side: HostSide<'_>, e: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        install(side, e.player, e.hand)
    }
    fn use_item(&self, side: HostSide<'_>, e: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        install(side, e.player, e.hand)
    }
}
fn install(side: HostSide<'_>, uuid: u128, hand: Hand) -> Option<InteractionResult> {
    let HostSide::Server(h) = side else {
        return Some(InteractionResult::Success);
    };
    let player = h.player(uuid)?;
    let mut boxes = marker::saved::boxes(h);
    let (id, slot) = marker::addon_hit(h, player, &boxes)?;
    let v = boxes.by_id_mut(id)?;
    let index = crate::core::hand_slot(h, &player, hand)?;
    let (_, stack) = player
        .inventory_slots(h)?
        .into_iter()
        .find(|(i, _)| *i == index)?;
    let plan = Plan(pattern(&custom_data(&stack)));
    if stack.item().id(h) != ID
        || !v.can_place_addon(&plan)
        || v.addons.contains_key(&slot)
        || v.machine_use().is_some()
    {
        return Some(InteractionResult::Fail);
    }
    if player.is_creative(h) != Some(true) {
        let rest = stack.shrink(1).filter(|s| s.count() > 0);
        player.set_inventory_slot(h, index, rest).ok()?;
    }
    v.addons.insert(slot, Box::new(plan));
    marker::saved::store_boxes(h, &boxes);
    Some(InteractionResult::Success)
}
struct Open {
    player: u128,
    window: i32,
    dimension: String,
    id: u128,
    slot: u8,
}
static OPEN: Mutex<Vec<Open>> = Mutex::new(Vec::new());
pub fn close(e: &MenuClosedEvent) {
    OPEN.lock()
        .unwrap()
        .retain(|o| o.player != e.uuid || o.window != e.window);
}
pub fn reset() {
    OPEN.lock().unwrap().clear();
}
pub fn connector(side: HostSide<'_>, e: &mut RightClickItemEvent<'_>) -> Flow {
    let HostSide::Server(h) = side else {
        return Flow::Continue;
    };
    if e.click.stack.item() != marker::connector_key() {
        return Flow::Continue;
    }
    let Some(player) = h.player(e.click.player) else {
        return Flow::Continue;
    };
    let mut boxes = marker::saved::boxes(h);
    if boxes.editing_by(e.click.player).is_some() {
        return Flow::Continue;
    }
    let Some((id, slot)) = marker::addon_hit(h, player, &boxes) else {
        return Flow::Continue;
    };
    let Some(v) = boxes.by_id_mut(id) else {
        return Flow::Continue;
    };
    let Some(plan) = v.addons.get(&slot).filter(|a| a.kind() == ID) else {
        return Flow::Continue;
    };
    *e.cancellation_result = InteractionResult::Success;
    if v.has_addon_lock(slot) {
        return Flow::Cancel;
    }
    let at = volume::slot_corner(slot, v.area());
    if player.is_secondary_use_active(h) == Some(true) {
        let Some(p) = Pattern::decode(&plan.save()) else {
            return Flow::Cancel;
        };
        let mut tag = Compound::new();
        save(&mut tag, p);
        let Some(item) = Identifier::parse(ID).ok().and_then(|i| h.item_key(&i)) else {
            return Flow::Cancel;
        };
        let Some(stack) = stack_with_data(h, &ItemStack::of(item), tag, Some(1)) else {
            return Flow::Cancel;
        };
        let Some(level) = player.level(h) else {
            return Flow::Cancel;
        };
        if player.give_stack(h, stack.clone()).is_err() {
            let _ = level.spawn_item(
                h,
                at[0] as f64 + 0.5,
                at[1] as f64 + 0.5,
                at[2] as f64 + 0.5,
                stack,
                10,
            );
        }
        v.addons.remove(&slot);
        marker::saved::store_boxes(h, &boxes);
    } else if let Some(key) = h.menu_keys().into_iter().find(|k| k.id(h) == ID) {
        let mut extra = id.to_le_bytes().to_vec();
        extra.push(slot);
        let dimension = h.dimension().to_owned();
        if let Ok(Some(window)) =
            player.open_mod_menu(h, key, Text::literal(""), extra, None, MenuReplace::InPlace)
        {
            let mut list = OPEN.lock().unwrap();
            list.retain(|o| o.player != player.uuid());
            list.push(Open {
                player: player.uuid(),
                window,
                dimension,
                id,
                slot,
            });
        }
    }
    Flow::Cancel
}
struct ScreenPart;
#[mod_api::horizon_part]
impl MenuPart for ScreenPart {
    fn menu_screen(&self, _: &dyn ClientHost, e: &mut MenuScreenEvent<'_>) -> Option<Screen> {
        (e.menu == ID).then(|| crate::gui::screen(&Planner))
    }
}
struct Planner;
impl Menu for Planner {
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![Some([-1000., -1000.])]
    }
    fn name(&self) -> &'static str {
        ID
    }
    fn size(&self) -> [f32; 2] {
        [176., 81.]
    }
    fn inventory_y(&self) -> f32 {
        -1000.
    }
    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(
            Rect::new(0., 0., 176., 81.),
            "buildcraftbuilders:gui/filler_planner",
            [0., 0., 176., 81.],
        );
        let text = ui.tr("item.buildcraftbuilders.filler_planner");
        ui.text(
            [88. - ui.text_width(&text) / 2., 10.],
            &text,
            0xff404040,
            false,
        );
    }
    fn controls(&self, ui: &mut Ui<'_>) {
        let Some((id, slot)) = session(ui.host()) else {
            return;
        };
        let boxes = marker::client::volume_snapshot();
        let Some(plan) = boxes.by_id(id).and_then(|v| v.addons.get(&slot)) else {
            return;
        };
        if let Some(p) = Pattern::decode(&plan.save()) {
            editor::draw(ui, p)
        }
    }
}
fn session(h: &dyn ClientHost) -> Option<(u128, u8)> {
    let b = h.screen_extra_data()?;
    Some((
        u128::from_le_bytes(b.get(..16)?.try_into().ok()?),
        *b.get(16)?,
    ))
}
pub fn draw(h: &dyn ClientHost, d: &mut dyn DrawContext, s: &ScreenView<'_>) {
    if s.menu == Some(ID) {
        crate::gui::frame::draw(h, d, [s.rect[0], s.rect[1]], &[], &Planner)
    }
}
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
struct Press {
    key: Vec<u8>,
    button: i32,
}
static PENDING: Mutex<Vec<Press>> = Mutex::new(Vec::new());
static SEND: OnceLock<ToServer<Press>> = OnceLock::new();
pub fn click(h: &dyn ClientHost, s: &ScreenView<'_>, button: i32) -> bool {
    if s.menu != Some(ID) {
        return false;
    }
    let at = [s.mouse[0] - s.rect[0], s.mouse[1] - s.rect[1]];
    if let Some(button) = crate::gui::frame::click(h, at, button == 1, &Planner)
        && let Some(key) = h.screen_extra_data()
    {
        PENDING.lock().unwrap().push(Press { key, button });
    }
    true
}
pub fn tick(h: &mut dyn ClientHost) {
    let presses = std::mem::take(&mut *PENDING.lock().unwrap());
    if let Some(send) = SEND.get() {
        for p in presses {
            let _ = send.send(h, &p);
        }
    }
}
fn receive(p: Press, c: &mut dyn IPayloadContext) -> Result<(), String> {
    c.enqueue_work(Arc::new(p))
        .map(|_| ())
        .map_err(|e| format!("{e:?}"))
}
impl PayloadWork for Press {
    fn run(&self, c: &mut dyn IPayloadContext) -> Result<(), String> {
        let player = c.player().map_err(|e| format!("{e:?}"))?;
        let h = c.server_host().map_err(|e| format!("{e:?}"))?;
        let dimension = h.dimension();
        let Some((id, slot)) = OPEN
            .lock()
            .unwrap()
            .iter()
            .find(|o| o.player == player.uuid() && o.dimension == dimension)
            .map(|o| (o.id, o.slot))
        else {
            return Ok(());
        };
        if self.key.get(..16) != Some(id.to_le_bytes().as_slice())
            || self.key.get(16) != Some(&slot)
        {
            return Ok(());
        }
        let mut boxes = marker::saved::boxes(h);
        let Some(v) = boxes.by_id_mut(id) else {
            return Ok(());
        };
        let Some(eye) = player.entity().eye_position(h) else {
            return Ok(());
        };
        let at = volume::slot_corner(slot, v.area());
        if v.has_addon_lock(slot)
            || (0..3)
                .map(|i| (eye[i] - at[i] as f64 - 0.5).powi(2))
                .sum::<f64>()
                > 81.
        {
            return Ok(());
        }
        if let Some(plan) = v.addons.get_mut(&slot).filter(|a| a.kind() == ID)
            && let Some(p) = Pattern::decode(&plan.save())
            && let Some((control, click)) = crate::gui::widget::decode(self.button)
            && let Some(next) = editor::edit(p, control, click)
            && next != p
            && plan.load(&next.encode())
        {
            marker::saved::store_boxes(h, &boxes);
        }
        Ok(())
    }
}
pub fn register(r: &mut dyn Registrar) {
    addon::register(ID, || Box::new(Plan::default()));
    let item = r.item_key(ID);
    r.item_part(item, Item);
    r.menu_part(ID, ScreenPart);
    let mut handlers = r.payload_handlers();
    let mut payloads = handlers.registrar("1");
    let _ = SEND.set(payloads.play_to_server_typed(
        PayloadId("buildcraftbuilders:filler_edit".to_owned()),
        receive,
    ));
}
