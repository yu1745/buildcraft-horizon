use super::*;
use crate::gui::{
    frame::{Fill, Menu, TABLE_POWER_KEY, Ui},
    ghost,
    help::Help,
    items,
    ledger::{ICONS, Ledger},
    pos::Rect,
    widget::{Click, Id},
};
use crate::robotics::{core::BOARDS, item::board_named};
const TEXTURES: [&str; 4] = [
    "",
    "buildcraftsilicon:gui/integration_table",
    "buildcraftsilicon:gui/advanced_crafting_table",
    "buildcraftsilicon:gui/programming_table",
];
const TITLE: [&str; 4] = [
    "block.buildcraftsilicon.charging_table",
    "block.buildcraftsilicon.integration_table",
    "block.buildcraftsilicon.advanced_crafting_table",
    "block.buildcraftsilicon.programming_table",
];
const INK: u32 = 0xff404040;
pub(super) struct Panel(usize);
pub(super) static PANELS: [Panel; 4] = [Panel(0), Panel(1), Panel(2), Panel(3)];

pub(super) fn data(host: &mut dyn ServerHost, r: &TableRuntime) -> Vec<i32> {
    let mut out = Vec::with_capacity(64);
    util::words(r.base.power, &mut out);
    util::words(r.base.target, &mut out);
    util::words(r.base.ledger_average_micro(), &mut out);
    let m = r.other.as_ref().unwrap();
    items::publish(host, m.preview.as_ref(), &mut out);
    if m.kind == 2 {
        for sample in &m.pattern {
            items::publish(host, sample.as_ref(), &mut out)
        }
    } else if m.kind == 3 && r.items[0].as_ref().is_some_and(is_board) {
        let c = recipes::catalog(host);
        out.extend([m.selected + 1, m.page, c.programs.len().div_ceil(24) as i32]);
        for (_, key) in c.programs.iter().skip(m.page as usize * 24).take(24) {
            out.push(board_named(key).model_index.into())
        }
    }
    out.resize(40, 0);
    crate::gui::data::pack_text(&m.owner, 16, &mut out);
    out.resize(64, 0);
    out
}
fn grid(x: usize, y: usize, n: usize, w: usize) -> [f32; 2] {
    [(x + n % w * 18) as f32, (y + n / w * 18) as f32]
}
fn at(x: usize, y: usize, n: usize, w: usize) -> Rect {
    let [x, y] = grid(x, y, n, w);
    Rect::at(x, y)
}
impl Menu for Panel {
    fn name(&self) -> &'static str {
        IDS[self.0]
    }
    fn size(&self) -> [f32; 2] {
        [176., [132., 191., 241., 207.][self.0]]
    }
    fn inventory_y(&self) -> f32 {
        [50., 109., 153., 123.][self.0]
    }
    fn slots(&self) -> Vec<Option<[f32; 2]>> {
        let v = match self.0 {
            0 => vec![[80., 18.]],
            1 => vec![
                [44., 49.],
                [44., 24.],
                [69., 24.],
                [69., 49.],
                [69., 74.],
                [44., 74.],
                [19., 74.],
                [19., 49.],
                [19., 24.],
                [138., 49.],
            ],
            2 => (0..15)
                .map(|i| grid(15, 85, i, 5))
                .chain((0..9).map(|i| grid(109, 85, i, 3)))
                .collect(),
            _ => vec![[8., 36.], [8., 90.]],
        };
        v.into_iter().map(Some).collect()
    }
    fn background(&self, ui: &mut Ui<'_>) {
        let [w, h] = self.size();
        if self.0 == 0 {
            ui.machine_panel(w, h, self.inventory_y());
            ui.slot(Rect::at(79.0, 17.0), 0xff_8b_8b_8b);
            for (start, width, end, direction) in [(14.0, 60.0, 74.0, -1.0), (102.0, 60.0, 102.0, 1.0)] {
                ui.fill(Rect::new(start, 25.0, width, 3.0), 0xff_a9_4a_3a);
                ui.fill(Rect::new(start, 25.0, width, 1.0), 0xff_fb_9d_70);
                for step in 1..5 {
                    let step = step as f32;
                    for y in [26.0 - step * 2.0, 26.0 + step * 2.0] {
                        ui.fill(Rect::new(end + step * direction, y, 2.0, 1.0), 0xff_c6_61_4b);
                    }
                }
            }
            return;
        }
        let texture = TEXTURES[self.0];
        ui.sprite(Rect::new(0., 0., w, h), texture, [0., 0., w, h]);
        let d = ui.data();
        if d.len() >= 9 && util::long_of(d, 3) > 0 {
            let amount = (util::long_of(d, 0) as f32 / util::long_of(d, 3) as f32).clamp(0., 1.);
            ui.gauge(
                Rect::new(164., [0., 22., 7., 36.][self.0], 4., 70.),
                texture,
                [176., if self.0 == 3 { 18. } else { 0. }, 4., 70.],
                amount,
                Fill::Up,
            );
        }
    }
    fn controls(&self, ui: &mut Ui<'_>) {
        let title = TITLE[self.0];
        let t = ui.translations(&[
            title,
            "container.inventory",
            "gui.ledger.ownership",
            "gui.ledger.ownership.none",
            "gui.power",
            "gui.assemblyCurrentRequired",
            "gui.stored",
            "gui.assemblyRate",
            "buildcraft.mj.flow.short",
            "buildcraft.mj.static.long",
        ]);
        if self.0 != 2 {
            let label = t.get(title);
            ui.text(
                [
                    ((176. - ui.text_width(&label)) / 2.).floor(),
                    if self.0 == 3 { 15. } else { 6. },
                ],
                &label,
                INK,
                false,
            );
        }
        if self.0 == 0 || self.0 == 3 {
            ui.text(
                [8., self.size()[1] - 97.],
                &t.get("container.inventory"),
                INK,
                false,
            )
        }
        let d = ui.data();
        match self.0 {
            0 => ui.help(Help::new(
                Rect::at(80., 18.),
                0x66aaff,
                "buildcraft.help.charging_table.slot.title",
                "buildcraft.help.charging_table.slot.desc",
            )),
            1 => ui.preview_at(Rect::at(101., 36.), 9),
            2 => {
                ui.preview_at(Rect::at(127., 33.), 9);
                for i in 0..9 {
                    ui.ghost_at(Id(1 + i as u16), at(33, 16, i, 3), 11 + 2 * i)
                }
            }
            _ => {
                let word = |i: usize| d.get(i).copied().unwrap_or(0);
                let page = word(12);
                if word(13) > 1 {
                    ui.text([47., 26.], "<", INK, false);
                    ui.text(
                        [91., 26.],
                        &format!("{}/{}", page + 1, word(13)),
                        INK,
                        false,
                    );
                    ui.text([147., 26.], ">", INK, false);
                    ui.hotspot(Id(30), Rect::new(43., 23., 17., 12.));
                    ui.hotspot(Id(31), Rect::new(142., 23., 17., 12.));
                }
                for i in 0..24 {
                    let index = word(14 + i) as usize;
                    if index == 0 {
                        continue;
                    }
                    let rect = at(43, 36, i, 6);
                    if word(11) == i as i32 + 1 {
                        ui.sprite(rect, TEXTURES[3], [196., 1., 16., 16.])
                    }
                    static ICONS_BOARD: OnceLock<Vec<Option<ItemStack>>> = OnceLock::new();
                    let icons = ICONS_BOARD.get_or_init(|| {
                        BOARDS
                            .iter()
                            .map(|b| recipes::board_stack(ui.host(), b))
                            .collect()
                    });
                    if let Some(stack) = icons.get(index).cloned() {
                        ui.clickable_preview(Id(1 + i as u16), rect, stack);
                    }
                }
            }
        }
        let mut help = |rect: Rect, colour: u32, key: &str| {
            ui.help(Help::new(
                rect,
                colour,
                &format!("buildcraft.help.{key}.title"),
                &format!("buildcraft.help.{key}.desc"),
            ));
        };
        match self.0 {
            1 => {
                for (i, p) in self.slots().into_iter().flatten().enumerate() {
                    let (colour, key) = match i {
                        0 => (0x66aaff, "integration.target"),
                        9 => (0xccaaff, "integration.result"),
                        _ => (0x88cc88, "integration.ingredients"),
                    };
                    help(Rect::at(p[0], p[1]), colour, key);
                }
                help(Rect::at(101., 36.), 0xddcc55, "integration.preview");
                help(Rect::new(164., 22., 4., 70.), 0xddcc55, "silicon.progress");
            }
            2 => {
                help(
                    Rect::new(32., 15., 54., 54.),
                    0x66aaff,
                    "advanced_crafting.recipe",
                );
                help(
                    Rect::new(14., 84., 90., 54.),
                    0x88cc88,
                    "advanced_crafting.materials",
                );
                help(
                    Rect::new(108., 84., 54., 54.),
                    0xddcc55,
                    "advanced_crafting.outputs",
                );
                help(
                    Rect::new(162., 6., 8., 72.),
                    0xd46c1f,
                    "advanced_crafting.power",
                );
                ui.help(Help::new(
                    Rect::at(127., 33.),
                    0xccaaff,
                    "buildcraft.help.advanced_crafting.preview.title",
                    "buildcraft.help.autoworkbench.preview.desc",
                ));
            }
            3 => {
                help(Rect::at(8., 36.), 0x66aaff, "programming.input");
                help(Rect::at(8., 90.), 0x88cc88, "programming.output");
                help(
                    Rect::new(42., 35., 108., 72.),
                    0xccaaff,
                    "programming.options",
                );
                help(Rect::new(164., 36., 4., 70.), 0xddcc55, "silicon.progress");
            }
            _ => {}
        }
        let owner = crate::gui::data::unpack_text(d, 40, 16);
        ui.ledger(Ledger::ownership(&owner, &|k| t.get(k)));
        let long_at = |d: &[i32], i| if d.len() >= 9 { util::long_of(d, i) } else { 0 };
        let power = long_at(d, D_POWER);
        let target = long_at(d, D_TARGET);
        let average = long_at(d, D_AVG);
        let rows = [
            (
                "gui.assemblyCurrentRequired",
                util::filled(
                    Some(t.get("buildcraft.mj.static.long")),
                    "buildcraft.mj.static.long",
                    &util::mj_number(target),
                ),
            ),
            (
                "gui.stored",
                util::filled(
                    Some(t.get("buildcraft.mj.static.long")),
                    "buildcraft.mj.static.long",
                    &util::mj_number(power),
                ),
            ),
            (
                "gui.assemblyRate",
                util::filled(
                    Some(t.get("buildcraft.mj.flow.short")),
                    "buildcraft.mj.flow.short",
                    &util::mj_number(average),
                ),
            ),
        ];
        let icon = format!(
            "{ICONS}{}",
            if average > 0 {
                "engine_active"
            } else {
                "engine_inactive"
            }
        );
        ui.ledger(Ledger::power(
            TABLE_POWER_KEY,
            &icon,
            &|key| t.get(key),
            &rows,
        ));
        ui.help_ledger();
    }
    fn press(
        &self,
        host: &mut dyn ServerHost,
        event: &mut MenuButtonEvent<'_>,
        id: Id,
        click: Click,
    ) -> bool {
        let name = host.dimension().to_owned();
        let pos = event.context.pos;
        let mut pattern = None;
        let mut count = 0;
        if self.0 == 2 {
            if ghost::press(
                host,
                event,
                id,
                click,
                Id(1),
                9,
                "blueprint",
                ghost::Count::One,
            ) != Some(true)
            {
                return false;
            }
            pattern = Some(
                (0..9)
                    .map(|i| ghost::load(host, &event.entity.nbt, "blueprint", i))
                    .collect(),
            );
        } else if self.0 == 3 && !click.right && !click.middle {
            count = recipes::catalog(host).programs.len();
        } else {
            return false;
        }
        let mut all = TABLES.lock().unwrap();
        let Some(level) = all.get_mut(&name) else {
            return false;
        };
        let Some(r) = level.tables.get_mut(&pos) else {
            return false;
        };
        let Some(m) = r.other.as_mut().filter(|m| m.kind == self.0) else {
            return false;
        };
        if let Some(pattern) = pattern {
            m.pattern = pattern
        } else {
            if !r.items[0].as_ref().is_some_and(is_board) {
                return false;
            }
            match id.0 {
                1..=24 => {
                    let slot = i32::from(id.0) - 1;
                    if logic::selection(m.page, slot, count).is_none() {
                        return false;
                    }
                    m.selected = if m.selected == slot { -1 } else { slot };
                }
                30 if m.page > 0 => {
                    m.page -= 1;
                    m.selected = -1;
                }
                31 if (m.page + 1) * 24 < count as i32 => {
                    m.page += 1;
                    m.selected = -1;
                }
                _ => return false,
            }
        }
        r.states_dirty = true;
        r.nbt_states_dirty = true;
        r.nbt_force = true;
        r.menu_force = true;
        level.active.insert(pos);
        true
    }
}
