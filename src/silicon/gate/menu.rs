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
struct Panel(&'static str, usize);
static PANELS: [Panel; 3] = [
    Panel("buildcraftsilicon:gate", 1),
    Panel("buildcraftsilicon:gate_2", 2),
    Panel("buildcraftsilicon:gate_4", 4),
];
pub fn screen(id: &str) -> Option<&'static dyn Menu> {
    PANELS.iter().find(|p| p.0 == id).map(|p| p as &dyn Menu)
}
pub fn register(r: &mut dyn Registrar) {
    copier::register(r);
    r.register_crafting_recipe_serializer("buildcraftsilicon:gate_logic_change", recipe::Change);
    for p in &PANELS {
        r.menu_part(p.0, crate::transport::menu::ScreenPart::new(p));
    }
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
    v: Variant,
}
static OPEN: LazyLock<Mutex<(i32, Vec<Open>)>> = LazyLock::new(|| Mutex::new((0, vec![])));
pub fn closed(e: &MenuClosedEvent) {
    OPEN.lock()
        .unwrap()
        .1
        .retain(|o| o.player != e.uuid || o.window != e.window)
}
pub fn reset() {
    DECODED.with(|cache| cache.borrow_mut().clear());
    OPEN.lock().unwrap().1.clear()
}
pub fn open(p: &mut Pipe<'_>, player: PlayerRef, v: Variant) -> bool {
    let (level, pos, side) = (p.level(), p.pos(), p.side());
    let mut ctx = Context::new(p);
    signals::register();
    transport::register();
    let kind = p.kind();
    let wires = p.fittings().wires;
    let h = p.host();
    let Some(name) = level.dimension().id(h) else {
        return false;
    };
    let Some(key) = h
        .menu_keys()
        .into_iter()
        .find(|k| k.id(h) == PANELS[v.rows().trailing_zeros() as usize].0)
    else {
        return false;
    };
    let mut world = host::ServerWorld {
        host: h,
        level,
        container: &mut ctx,
        cache: &mut host::Cache::default(),
    };
    let mut choices = st::available_triggers(&mut world, v.args().0);
    choices.extend(st::available_actions(&mut world, v.args().1));
    transport::choices(kind, &mut choices);
    signals::choices(&wires, &mut choices);
    choices.sort_by(st::compare_wrappers);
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
    extra.push(v.0);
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
        v,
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
    let Some(g) = f.plugs[o.side]
        .as_mut()
        .filter(|g| matches_variant(g.def.id(), &g.data, o.v.0))
    else {
        return;
    };
    let mut program = read(o.v, &g.data);
    if let Some(i) = m.target.checked_sub(100) {
        let Some(link) = program.links.get_mut(i as usize) else {
            return;
        };
        if m.kind != wire::TOGGLE_LINK || (i as usize + 1) % o.v.rows() == 0 {
            return;
        }
        *link = !*link;
    } else {
        let Some(i) = m.target.checked_sub(1) else {
            return;
        };
        let Some(rule) = program.rules.get_mut(i as usize / 8) else {
            return;
        };
        let full = if i % 8 < 4 {
            &mut rule.trigger
        } else {
            &mut rule.action
        };
        match (m.kind, i % 4) {
            (wire::SET_STATEMENT, 0) => {
                let Some(w) = st::read_wrapper(n, full.class) else {
                    return;
                };
                if !o.choices.contains(&w) || !full.can_set(Some(w)) || full.get() == Some(w) {
                    return;
                }
                full.set(Some(w));
            }
            (wire::CLEAR_STATEMENT, 0) => full.set(None),
            (wire::SET_PARAM | wire::CLEAR_PARAM, 1..=3) => {
                let index = (i % 4 - 1) as usize;
                if index >= full.params.len()
                    || !full
                        .get()
                        .is_some_and(|w| index < w.statement.max_parameters())
                {
                    return;
                }
                let value = if m.kind == wire::CLEAR_PARAM {
                    None
                } else {
                    let Some(value) = n.get("param").and_then(st::read_parameter) else {
                        return;
                    };
                    Some(value)
                };
                full.set_param(index, value);
            }
            _ => return,
        }
    }
    let Tag::Compound(next) = host::to_tag(&program.write()) else {
        return;
    };
    let next = keep_variant(&g.data, next);
    if next == *g.data {
        return;
    }
    g.data = next.into();
    plug::store(&o.name, o.pos, &f);
    plug::write_one(h, level, &o.name, o.pos);
}
impl Menu for Panel {
    fn name(&self) -> &'static str {
        self.0
    }
    fn size(&self) -> [f32; 2] {
        [176., 117. + 18. * self.1 as f32]
    }
    fn inventory_y(&self) -> f32 {
        33. + 18. * self.1 as f32
    }
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        vec![Some([-10000.; 2])]
    }
    fn background(&self, ui: &mut Ui<'_>) {
        for i in 0..self.1 {
            ui.sprite(
                Rect::new(0., 16. + 18. * i as f32, 176., 18.),
                PANEL,
                [0., 23., 176., 18.],
            );
        }
        for (y, h, v) in [(0., 16., 0.), (16. + 18. * self.1 as f32, 101., 48.)] {
            ui.sprite(Rect::new(0., y, 176., h), PANEL, [0., v, 176., h])
        }
    }
    fn controls(&self, ui: &mut Ui<'_>) {
        signals::register();
        transport::register();
        let bytes = ui.session();
        if bytes.len() < 18 {
            return;
        }
        let pos = std::array::from_fn(|i| {
            i32::from_le_bytes(bytes[4 + 4 * i..8 + 4 * i].try_into().unwrap())
        });
        let Some(v) = Variant::from_index(bytes[17] as usize) else {
            return;
        };
        let data = plug::render::gate_data(pos, bytes[16] as usize, v.0).unwrap_or_default();
        let choices: Vec<_> = bytes[18..]
            .chunks_exact(3)
            .filter_map(|b| {
                st::Wrapper::wrap(
                    st::statement_at(u16::from_le_bytes([b[0], b[1]]) as usize)?,
                    (b[2] < 6).then_some(b[2]),
                )
            })
            .collect();
        let program = read(v, &data);
        let title_key = if v.0 == 0 {
            "gate.name.basic".to_owned()
        } else {
            format!("item.buildcraftsilicon.gate.{}", v.name())
        };
        let t = ui.translations(&["gui.inventory"]);
        let title = ui.host().translate(&title_key).unwrap_or(title_key);
        ui.text(
            [88. - ui.text_width(&title) / 2., 6.],
            &title,
            0xff404040,
            false,
        );
        ui.text(
            [5., 20. + 18. * self.1 as f32],
            &t.get("gui.inventory"),
            0xff404040,
            false,
        );
        let flags = |k: &str, i: usize| (util::byte(&data, k) as u8 >> i) & 1;
        use crate::gui::help::Help;
        for i in (0..v.slots()).step_by(v.rows()) {
            let (x, y) = v.origin(i);
            let (t, a) = v.args();
            let area = |column: usize, width: usize| {
                Rect::new(
                    (x + 18 * column) as f32,
                    y as f32,
                    (18 * width) as f32,
                    (18 * v.rows()) as f32,
                )
            };
            ui.help(Help::many(
                area(0, 1),
                0xff8888,
                "buildcraft.help.gate.trigger.title",
                &[
                    "buildcraft.help.gate.trigger.desc1",
                    "buildcraft.help.gate.trigger.desc2",
                ],
            ));
            ui.help(Help::new(
                area(1 + t, 1),
                0x88ffaa,
                "buildcraft.help.gate.connection.title",
                "buildcraft.help.gate.connection.desc",
            ));
            ui.help(Help::many(
                area(2 + t, 1),
                0x88ccff,
                "buildcraft.help.gate.action.title",
                &[
                    "buildcraft.help.gate.action.desc1",
                    "buildcraft.help.gate.action.desc2",
                ],
            ));
            for (start, n) in [(1, t), (3 + t, a)] {
                if n > 0 {
                    ui.help(Help::new(
                        area(start, n),
                        0xddaaff,
                        "buildcraft.help.gate.params.title",
                        "buildcraft.help.gate.params.desc",
                    ));
                }
            }
        }
        ui.help_ledger();
        for (index, rule) in program.rules.iter().enumerate() {
            let (x, y) = v.origin(index);
            let (x, y) = (x as f32, y as f32);
            let connect = x + 18. * (1 + v.args().0) as f32;
            for (off, x, full, left) in [
                (0, x, &rule.trigger, true),
                (4, connect + 18., &rule.action, false),
            ] {
                let id = 1 + index as u16 * 8 + off;
                let list: Vec<_> = choices
                    .iter()
                    .copied()
                    .filter(|w| w.statement.class() == full.class)
                    .collect();
                ui.statement_slot(Id(id), Rect::at(x, y), full.get(), full.class, &list, true);
                for (j, p) in full.params.iter().enumerate() {
                    ui.statement_param(
                        Id(id + 1 + j as u16),
                        Rect::at(x + 18. * (j + 1) as f32, y),
                        p.clone(),
                        full.get(),
                        j,
                        true,
                    );
                }
                if index == 0 {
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
                        Id(if left { 300 } else { 600 }),
                        left,
                        Rect::new(if left { -72. } else { 176. }, 34., 72., 18.),
                        &groups,
                    );
                }
            }
            let on = flags("actions", index);
            for (dx, w, u, bit) in [
                (0., 7., 176., flags("triggers", index)),
                (7., 4., 180., on),
                (11., 7., 187., on * u8::from(rule.action.get().is_some())),
            ] {
                ui.sprite(
                    Rect::new(connect + dx, y, w, 18.),
                    PANEL,
                    [u + 18. * bit as f32, 18., w, 18.],
                );
            }
        }
        for (i, &link) in program.links.iter().enumerate() {
            if (i + 1) % self.1 == 0 {
                continue;
            }
            let (x, y) = v.origin(i);
            let x = x as f32 + 18. * (1 + v.args().0) as f32;
            let y = y as f32 + 9.;
            for j in 0..2 {
                let dy = j as f32 * 9.;
                ui.sprite(
                    Rect::new(x, y + dy, 18., 9.),
                    PANEL,
                    [
                        176. + 18. * flags("actions", i + j) as f32,
                        36. + 18. * u8::from(link) as f32 + dy,
                        18.,
                        9.,
                    ],
                );
            }
            let r = Rect::at(x, y);
            let u = if r.contains(ui.mouse()) { 194. } else { 176. };
            ui.button(
                Id(100 + i as u16),
                r,
                crate::gui::widget::Look::Sprite {
                    sheet: PANEL,
                    normal: [u, 72., 18., 18.],
                    active: None,
                },
                crate::gui::frame::Button::new(""),
            );
        }
    }
    fn press_client(&self, id: Id) -> bool {
        if !(100..107).contains(&id.0) {
            return false;
        }
        wire::toggle_link(id.0);
        true
    }
}
