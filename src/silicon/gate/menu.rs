use super::*;
use crate::{
    gui::{
        frame::{Menu, Ui},
        pos::Rect,
        statement::Drag,
        widget::Id,
    },
    statement::wire,
};
use std::sync::{LazyLock, Mutex};
const PANEL: &str = "buildcraftsilicon:gui/gate_interface";
const MENU: &str = "buildcraftsilicon:gate";
struct Panel;
static PANEL_MENU: Panel = Panel;
pub fn screen(id: &str) -> Option<&'static dyn Menu> {
    (id == MENU).then_some(&PANEL_MENU)
}
pub fn register(r: &mut dyn Registrar) {
    r.menu_part(MENU, crate::transport::menu::ScreenPart::new(&PANEL_MENU));
}
#[derive(Clone)]
struct Open {
    player: u128,
    window: i32,
    token: i32,
    name: String,
    pos: Pos,
    side: usize,
    choices: Vec<st::Wrapper>,
}
static OPEN: LazyLock<Mutex<(i32, Vec<Open>)>> = LazyLock::new(|| Mutex::new((0, vec![])));
pub fn closed(e: &MenuClosedEvent) {
    OPEN.lock()
        .unwrap()
        .1
        .retain(|o| o.player != e.uuid || o.window != e.window)
}
pub fn reset() {
    OPEN.lock().unwrap().1.clear()
}
pub fn open(p: &mut Pipe<'_>, player: PlayerRef) -> bool {
    let (level, pos, side) = (p.level(), p.pos(), p.side());
    let mut ctx = Context::new(p);
    let h = p.host();
    let Some(name) = level.dimension().id(h) else {
        return false;
    };
    let Some(key) = h.menu_keys().into_iter().find(|k| k.id(h) == MENU) else {
        return false;
    };
    let mut world = host::ServerWorld {
        host: h,
        level,
        container: &mut ctx,
        cache: &mut host::Cache::default(),
    };
    let mut choices = st::available_triggers(&mut world, 0);
    choices.extend(st::available_actions(&mut world, 0));
    let token = {
        let mut o = OPEN.lock().unwrap();
        o.0 = o.0.wrapping_sub(1);
        o.0
    };
    let mut extra = token.to_le_bytes().to_vec();
    for x in pos {
        extra.extend(x.to_le_bytes())
    }
    extra.push(side as u8);
    for w in &choices {
        if let Some(i) = st::statement_index(w.statement) {
            extra.extend((i as u16).to_le_bytes());
            extra.push(w.part)
        }
    }
    let Ok(Some(window)) = player.open_mod_menu(
        h,
        key,
        Text::literal(""),
        extra,
        Some(pos),
        MenuReplace::InPlace,
    ) else {
        return false;
    };
    let mut opens = OPEN.lock().unwrap();
    opens.1.retain(|o| o.player != player.uuid());
    opens.1.push(Open {
        player: player.uuid(),
        window,
        token,
        name,
        pos,
        side,
        choices,
    });
    true
}
pub fn edit(h: &mut dyn ServerHost, player: PlayerRef, m: &wire::Message, n: &st::Nbt) {
    let Some(o) = OPEN
        .lock()
        .unwrap()
        .1
        .iter()
        .find(|o| o.token == m.token && o.player == player.uuid())
        .cloned()
    else {
        return;
    };
    let Some(level) = player.level(h) else { return };
    if level.dimension().id(h).as_deref() != Some(&o.name)
        || !player.entity().eye_position(h).is_some_and(|eye| {
            eye.iter()
                .zip(o.pos)
                .all(|(a, b)| (a - b as f64 - 0.5).abs() < 8.5)
        })
    {
        return;
    }
    let Some(mut f) = plug::fittings(&o.name, o.pos) else {
        return;
    };
    let Some(g) = f.plugs[o.side].as_mut().filter(|g| g.def.id() == ID) else {
        return;
    };
    let mut rule = read(&g.data);
    let (key, full) = match m.target {
        1 => ("trigger[0]", &mut rule.trigger),
        2 => ("action[0]", &mut rule.action),
        _ => return,
    };
    match m.kind {
        wire::SET_STATEMENT => {
            let Some(w) = st::read_wrapper(n, full.class) else {
                return;
            };
            if !o.choices.contains(&w) || !full.can_set(Some(w)) {
                return;
            }
            full.set(Some(w));
            host::write_full(&mut g.data, key, full);
        }
        wire::CLEAR_STATEMENT => {
            g.data.remove(&key.into());
        }
        _ => return,
    }
    plug::store(&o.name, o.pos, &f);
    plug::write_one(h, level, &o.name, o.pos);
}
impl Menu for Panel {
    fn name(&self) -> &'static str {
        MENU
    }
    fn size(&self) -> [f32; 2] {
        [176., 135.]
    }
    fn inventory_y(&self) -> f32 {
        51.
    }
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![Some([-10000.; 2])]
    }
    fn background(&self, ui: &mut Ui<'_>) {
        for (y, h, v) in [(0., 16., 0.), (16., 18., 23.), (34., 101., 48.)] {
            ui.sprite(Rect::new(0., y, 176., h), PANEL, [0., v, 176., h])
        }
    }
    fn controls(&self, ui: &mut Ui<'_>) {
        let bytes = ui.session();
        if bytes.len() < 17 {
            return;
        }
        let pos = std::array::from_fn(|i| {
            i32::from_le_bytes(bytes[4 + 4 * i..8 + 4 * i].try_into().unwrap())
        });
        let data = plug::render::gate_data(pos, bytes[16] as usize, ID).unwrap_or_default();
        let choices: Vec<_> = bytes[17..]
            .chunks_exact(3)
            .filter_map(|b| {
                st::Wrapper::wrap(
                    st::statement_at(u16::from_le_bytes([b[0], b[1]]) as usize)?,
                    (b[2] < 6).then_some(b[2]),
                )
            })
            .collect();
        let rule = read(&data);
        let t = ui.translations(&["gate.name.basic", "gui.inventory"]);
        let title = t.get("gate.name.basic");
        ui.text(
            [88. - ui.text_width(&title) / 2., 6.],
            &title,
            0xff404040,
            false,
        );
        ui.text([5., 38.], &t.get("gui.inventory"), 0xff404040, false);
        for (id, x, full, left) in [(1, 61., rule.trigger, true), (2, 97., rule.action, false)] {
            let list: Vec<_> = choices
                .iter()
                .copied()
                .filter(|w| w.statement.class() == full.class)
                .collect();
            ui.statement_slot(
                Id(id),
                Rect::at(x, 16.),
                full.get(),
                full.class,
                &list,
                true,
            );
            let mut groups = vec![];
            for side in [6, 0, 1, 2, 3, 4, 5] {
                let mut group = vec![];
                if side == 6 {
                    group.push(Drag::Statement(None))
                }
                group.extend(
                    list.iter()
                        .filter(|w| w.part == side)
                        .map(|w| Drag::Statement(Some(*w))),
                );
                if !group.is_empty() {
                    groups.push(group)
                }
            }
            ui.statement_source(
                Id(id * 300),
                left,
                Rect::new(if left { -76. } else { 180. }, 4., 72., 18.),
                &groups,
            );
        }
        for (x, w, u, k) in [
            (79., 7., 176., "triggers"),
            (86., 4., 180., "actions"),
            (90., 7., 187., "lit"),
        ] {
            ui.sprite(
                Rect::new(x, 16., w, 18.),
                PANEL,
                [u + 18. * util::byte(&data, k) as f32, 18., w, 18.],
            )
        }
    }
}
