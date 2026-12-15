pub mod display;
mod rules;
use crate::{
    core::data::{custom_data, stack_with_data},
    gui::{
        frame::{self, Button, Menu, Ui},
        pos::Rect,
        widget::{Id, Look},
    },
    inventory::nbt,
};
use mod_api::*;
use std::sync::{Arc, Mutex, OnceLock};
pub const ID: &str = "buildcraftcore:list";
const SHEET: &str = "buildcraftcore:gui/list_new";

#[derive(Default, Clone)]
struct List {
    items: [Option<ItemStack>; 18],
    flags: [u8; 2],
    label: String,
}
impl List {
    fn read(h: &dyn Host, s: &ItemStack) -> Self {
        let n = custom_data(s);
        let mut list = Self::default();
        if let Some(Tag::String(v)) = n.get(&"label".into()) {
            list.label = v.to_string_lossy()
        }
        if let Some(Tag::List(lines)) = n.get(&"lines".into()) {
            for (row, line) in lines.iter().take(2).enumerate() {
                let Tag::Compound(v) = line else { continue };
                for (i, key) in ["Fp", "Ft", "Fm"].into_iter().enumerate() {
                    if crate::core::data::byte(v, key) != 0 {
                        list.flags[row] |= 1 << i
                    }
                }
                if let Some(Tag::List(st)) = v.get(&"st".into()) {
                    for (i, t) in st.iter().take(9).enumerate() {
                        list.items[row * 9 + i] = nbt::read_stack(h, Some(t))
                    }
                }
            }
        }
        list
    }
    fn write(&self, h: &dyn Host, s: &ItemStack) -> Option<ItemStack> {
        let mut n = custom_data(s);
        if self.label.is_empty() {
            n.remove(&"label".into());
        } else {
            n.insert("label".into(), Tag::String(self.label.as_str().into()));
        }
        if self.items.iter().all(Option::is_none) && self.flags == [0; 2] {
            n.remove(&"written".into());
            n.remove(&"lines".into());
        } else {
            let lines = (0..2)
                .map(|row| {
                    let mut v = Compound::new();
                    for (i, key) in ["Fp", "Ft", "Fm"].into_iter().enumerate() {
                        v.insert(key.into(), Tag::Byte(((self.flags[row] >> i) & 1) as i8));
                    }
                    let st = self.items[row * 9..row * 9 + 9]
                        .iter()
                        .map(|s| {
                            s.as_ref()
                                .map(|s| nbt::stack_tag(h, s))
                                .unwrap_or_else(|| Tag::Compound(Compound::new()))
                        })
                        .collect();
                    v.insert("st".into(), Tag::List(st));
                    Tag::Compound(v)
                })
                .collect();
            n.insert("written".into(), Tag::Byte(1));
            n.insert("lines".into(), Tag::List(lines));
        }
        stack_with_data(h, s, n, None)
    }
}
type Index = std::collections::HashMap<ItemKey, Vec<String>>;
static TAGS: std::sync::LazyLock<Mutex<Index>> = std::sync::LazyLock::new(Default::default);
// 库存能力的嵌套回调不提供 Tags 服务，重载时从合并标签反建成员索引。
pub fn reload(h: &dyn Host) {
    let mut index = Index::new();
    for tag in include_str!("tags.txt").lines() {
        if let Ok(Some(ingredient)) = h.recipe_ingredient(&format!("\"#{tag}\""))
            && let Ok(items) = ingredient.item_keys(h)
        {
            for &item in items.iter() {
                index.entry(item).or_default().push(tag.to_owned());
            }
        }
    }
    *TAGS.lock().unwrap() = index;
}
fn tags(h: &dyn Host, s: &ItemStack) -> Vec<String> {
    let mut tags = TAGS
        .lock()
        .unwrap()
        .get(&s.item())
        .cloned()
        .unwrap_or_default();
    let id = s.item().id(h);
    if id == "minecraft:shears" {
        tags.push("bc:shears".into())
    }
    if matches!(
        id.as_str(),
        "minecraft:bucket"
            | "minecraft:water_bucket"
            | "minecraft:lava_bucket"
            | "minecraft:powder_snow_bucket"
    ) {
        tags.push("bc:bucket".into())
    }
    if crate::core::data::component(s, "minecraft:food").is_some() {
        tags.push("bc:food".into())
    }
    tags
}
pub fn matches(h: &dyn Host, s: &ItemStack, target: &ItemStack) -> bool {
    let list = List::read(h, s);
    list.items.iter().enumerate().any(|(i, s)| {
        let flags = list.flags[i / 9];
        let Some(s) = s else { return false };
        if flags & 6 != 0 && i % 9 != 0 {
            return false;
        }
        let meta = |s| if flags & 6 == 0 { vec![] } else { tags(h, s) };
        rules::matches(
            flags,
            s.item() == target.item(),
            ItemResource::of(s).matches(target),
            &meta(s),
            &meta(target),
        )
    })
}
pub fn first(h: &dyn Host, s: &ItemStack) -> Option<ItemStack> {
    List::read(h, s).items.into_iter().flatten().next()
}
struct Sheet;
struct Open {
    player: u128,
    window: i32,
    slot: u32,
    stack: ItemStack,
    token: i32,
}
static OPEN: Mutex<Vec<Open>> = Mutex::new(Vec::new());
static SERIAL: Mutex<i32> = Mutex::new(0);
fn held(h: &dyn Host, p: PlayerRef, slot: u32) -> Option<ItemStack> {
    p.inventory_slots(h)?
        .into_iter()
        .find(|(i, _)| *i == slot)
        .map(|(_, s)| s)
        .filter(|s| s.item().id(h) == ID)
}
#[mod_api::horizon_part]
impl ItemPart for Sheet {
    fn use_item(&self, side: HostSide<'_>, e: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(h) = side else {
            return Some(InteractionResult::Success);
        };
        let p = h.player(e.player)?;
        crate::energy::advance::grant_player(h, p, "buildcraftcore:list");
        let slot = crate::core::hand_slot(h, &p, e.hand)?;
        let stack = held(h, p, slot)?;
        let key = h.menu_keys().into_iter().find(|k| k.id(&*h) == ID)?;
        let token = {
            let mut n = SERIAL.lock().unwrap();
            *n = n.wrapping_add(1);
            *n
        };
        let mut extra = token.to_le_bytes().to_vec();
        extra.extend(slot.to_le_bytes());
        extra.extend(nbt::stack_bytes(h, &stack)?);
        let window = p
            .open_mod_menu(h, key, Text::literal(""), extra, None, MenuReplace::InPlace)
            .ok()??;
        let mut open = OPEN.lock().unwrap();
        open.retain(|v| v.player != e.player);
        open.push(Open {
            player: e.player,
            window,
            slot,
            stack,
            token,
        });
        Some(InteractionResult::Success)
    }
    fn tooltip(&self, _: &dyn ClientHost, e: &mut TooltipEvent<'_>) {
        if let Some(Tag::String(v)) = custom_data(e.stack).get(&"label".into()) {
            e.lines
                .push((Text::literal(v.to_string_lossy()), 0xffaaaaaa));
        }
    }
}
pub fn close(e: &MenuClosedEvent) {
    OPEN.lock()
        .unwrap()
        .retain(|v| v.player != e.uuid || v.window != e.window)
}
pub fn reset() {
    OPEN.lock().unwrap().clear();
    PENDING.lock().unwrap().clear();
    *VIEW.lock().unwrap() = None
}
#[mod_api::horizon_part]
impl MenuPart for Sheet {
    fn menu_screen(&self, _: &dyn ClientHost, e: &mut MenuScreenEvent<'_>) -> Option<Screen> {
        (e.menu == ID).then(|| crate::gui::screen(&Sheet))
    }
}
static LABEL_TOKEN: Mutex<Option<i32>> = Mutex::new(None);
static VIEW: Mutex<Option<(i32, Arc<List>)>> = Mutex::new(None);
fn view(h: &dyn ClientHost) -> Option<(i32, Arc<List>)> {
    let b = h.screen_extra_data()?;
    let token = i32::from_le_bytes(b.get(..4)?.try_into().ok()?);
    if let Some(v) = VIEW.lock().unwrap().as_ref().filter(|v| v.0 == token) {
        return Some(v.clone());
    }
    let v = (
        token,
        Arc::new(List::read(h, &nbt::stack_of_bytes(h, b.get(8..)?)?)),
    );
    *VIEW.lock().unwrap() = Some(v.clone());
    Some(v)
}
impl Menu for Sheet {
    fn name(&self) -> &'static str {
        ID
    }
    fn size(&self) -> [f32; 2] {
        [176., 191.]
    }
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![Some([-1000., -1000.])]
    }
    fn inventory_y(&self) -> f32 {
        103.
    }
    fn background(&self, ui: &mut Ui<'_>) {
        ui.sprite(Rect::new(0., 0., 176., 191.), SHEET, [0., 0., 176., 191.]);
    }
    fn controls(&self, ui: &mut Ui<'_>) {
        let Some((token, list)) = view(ui.host()) else {
            return;
        };
        let active = *LABEL_TOKEN.lock().unwrap() == Some(token);
        ui.fill(
            Rect::new(10., 10., 156., 12.),
            if active { 0xffffffff } else { 0xff777777 },
        );
        ui.fill(Rect::new(11., 11., 154., 10.), 0xff000000);
        ui.text([13., 12.], &list.label, 0xffffffff, false);
        for row in 0..2 {
            let y = 32. + 34. * row as f32;
            let flags = list.flags[row];
            if flags & 6 != 0 {
                ui.sprite(Rect::new(6., y - 2., 20., 20.), SHEET, [0., 191., 20., 20.]);
            }
            for col in 0..9 {
                let i = row * 9 + col;
                let rect = Rect::at(8. + col as f32 * 18., y);
                if col > 0 && flags & 6 != 0 {
                    ui.sprite(rect, SHEET, [176., 0., 16., 16.]);
                } else {
                    ui.ghost(Id(i as u16 + 1), rect, list.items[i].clone())
                }
            }
            for j in 0..3 {
                let rect = Rect::new(137. + 11. * j as f32, y + 18., 11., 11.);
                ui.button(
                    Id(19 + (3 * row + j) as u16),
                    rect,
                    Look::Image {
                        sheet: SHEET,
                        frame: [176., 16.],
                        icon: [176. + 9. * j as f32, 28.],
                        size: 11.,
                    },
                    Button::default().active(flags & (1 << j) != 0),
                );
                let tip = ui.tr(["gui.list.nbt", "gui.list.metadata", "gui.list.oredict"][j]);
                ui.tip(rect, tip.as_str());
            }
        }
    }
}
pub fn draw(h: &dyn ClientHost, d: &mut dyn DrawContext, s: &ScreenView<'_>) {
    if s.menu == Some(ID) {
        frame::draw(h, d, [s.rect[0], s.rect[1]], &[], &Sheet)
    }
}
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
struct Edit {
    token: i32,
    id: u16,
    stack: Vec<u8>,
    label: String,
}
static SEND: OnceLock<ToServer<Edit>> = OnceLock::new();
static PENDING: Mutex<Vec<Edit>> = Mutex::new(Vec::new());
impl Edit {
    fn apply(&self, h: &dyn Host, list: &mut List) -> bool {
        match self.id {
            1..=18 => {
                let i = self.id as usize - 1;
                if i % 9 != 0 && list.flags[i / 9] & 6 != 0 {
                    return false;
                }
                let s = if self.stack.is_empty() {
                    None
                } else {
                    let Some(mut s) = nbt::stack_of_bytes(h, &self.stack) else {
                        return false;
                    };
                    if s.item().id(h) == ID {
                        return false;
                    }
                    let _ = s.set_count(1);
                    Some(s)
                };
                if list.items[i] == s {
                    return false;
                }
                list.items[i] = s;
            }
            19..=24 => {
                let j = self.id as usize - 19;
                let row = j / 3;
                list.flags[row] ^= 1 << (j % 3);
                if list.flags[row] & 6 != 0 {
                    list.items[row * 9 + 1..row * 9 + 9].fill(None)
                }
            }
            30 => {
                if list.label == self.label {
                    return false;
                }
                list.label = self.label.chars().take(32).collect()
            }
            _ => return false,
        }
        true
    }
}
pub fn click(h: &dyn ClientHost, s: &ScreenView<'_>, button: i32) -> bool {
    if s.menu != Some(ID) {
        return false;
    }
    let at = [s.mouse[0] - s.rect[0], s.mouse[1] - s.rect[1]];
    let field = (10.0..166.).contains(&at[0]) && (10.0..22.).contains(&at[1]);
    *LABEL_TOKEN.lock().unwrap() = if field { view(h).map(|v| v.0) } else { None };
    if field {
        return true;
    }
    let Some(code) = frame::click(h, at, button == 1, &Sheet) else {
        return false;
    };
    let Some((id, click)) = crate::gui::widget::decode(code) else {
        return true;
    };
    let Some((token, mut list)) = view(h) else {
        return true;
    };
    let carried = h
        .screen_menu()
        .and_then(|m| m.carried(h))
        .flatten()
        .or_else(|| crate::transport::menu::gate_cursor(h));
    let stack = carried
        .filter(|_| id.0 <= 18 && !click.shift)
        .and_then(|s| nbt::stack_bytes(h, &s))
        .unwrap_or_default();
    let edit = Edit {
        token,
        id: id.0,
        stack,
        label: String::new(),
    };
    if edit.stack.len() <= 8192 && edit.apply(h, Arc::make_mut(&mut list)) {
        *VIEW.lock().unwrap() = Some((token, list));
        PENDING.lock().unwrap().push(edit);
    }
    true
}
pub fn tick(h: &mut dyn ClientHost) {
    let edits = std::mem::take(&mut *PENDING.lock().unwrap());
    if let Some(tx) = SEND.get() {
        for edit in edits {
            let _ = tx.send(h, &edit);
        }
    }
}
impl PayloadWork for Edit {
    fn run(&self, c: &mut dyn IPayloadContext) -> Result<(), String> {
        let Ok(p) = c.player() else { return Ok(()) };
        let Ok(h) = c.server_host() else {
            return Ok(());
        };
        let Some((slot, old)) = OPEN
            .lock()
            .unwrap()
            .iter()
            .find(|v| v.player == p.uuid() && v.token == self.token)
            .map(|o| (o.slot, o.stack.clone()))
        else {
            return Ok(());
        };
        if self.stack.len() > 8192 || held(h, p, slot).as_ref() != Some(&old) {
            return Ok(());
        }
        let mut list = List::read(h, &old);
        if self.apply(h, &mut list)
            && let Some(new) = list.write(h, &old)
            && p.set_inventory_slot(h, slot, Some(new.clone())).is_ok()
            && let Some(entry) = OPEN
                .lock()
                .unwrap()
                .iter_mut()
                .find(|v| v.token == self.token)
        {
            entry.stack = new;
        }
        Ok(())
    }
}
pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    display::register(r)?;
    let key = r.item_key(ID);
    r.item_part(key, Sheet);
    r.menu_part(ID, Sheet);
    let mut handlers = r.payload_handlers();
    let mut reg = handlers.registrar("1");
    let _ = SEND.set(reg.play_to_server_typed(
        PayloadId("buildcraftcore:list_edit".into()),
        |e: Edit, c| {
            c.enqueue_work(Arc::new(e))
                .map(|_| ())
                .map_err(|e| format!("{e:?}"))
        },
    ));
    Ok(())
}

pub fn input(h: &dyn ClientHost, s: &ScreenView<'_>, key: &str, c: Option<char>) -> bool {
    if s.menu != Some(ID) {
        return false;
    }
    let Some((token, mut list)) = view(h) else {
        return false;
    };
    if *LABEL_TOKEN.lock().unwrap() != Some(token) {
        return false;
    }
    if matches!(key, "key.keyboard.escape" | "key.keyboard.enter") {
        *LABEL_TOKEN.lock().unwrap() = None;
        return true;
    }
    let mut label = list.label.clone();
    if let Some(ch) = c.filter(|ch| !ch.is_control()) {
        if label.chars().count() < 32 {
            label.push(ch)
        }
    } else if key == "key.keyboard.backspace" {
        label.pop();
    }
    if label != list.label {
        Arc::make_mut(&mut list).label = label.clone();
        *VIEW.lock().unwrap() = Some((token, list));
        let mut queue = PENDING.lock().unwrap();
        queue.retain(|v| v.token != token || v.id != 30);
        queue.push(Edit {
            token,
            id: 30,
            stack: vec![],
            label,
        });
    }
    true
}
