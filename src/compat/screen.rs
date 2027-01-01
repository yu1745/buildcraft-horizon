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
            let rule = state
                .as_ref()
                .map_or(0, |(_, s)| s.rules[face].min(RULE_COUNT as u8 - 1));
            let rect = Rect::new(44., y, 16., 16.);
            let icon = ICONS[rule as usize];
            if icon == NOCTURNAL {
                ui.sprite(rect, icon, MOON_CROP);
                if RULES[rule as usize] == "bc.filter.pure_nocturnal" {
                    ui.fill(Rect::new(rect.x + 12., rect.y + 9., 1., 5.), 0xffffb452);
                    ui.fill(Rect::new(rect.x + 10., rect.y + 11., 5., 1.), 0xffffb452);
                }
            } else {
                ui.icon(rect, icon);
            }
            ui.tip(rect, Tip::key(RULES[rule as usize]));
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
        player
            .place_block(host, level, pos, state.into(), true)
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

use crate::gui::widget::{self, Click};
use crate::transport::sim::propolis::{Individual, RULE_COUNT};
use std::cell::RefCell;
pub fn individual(stack: &ItemStack) -> Option<Individual> {
    stack.components()?;
    let data = crate::core::data::custom_data(stack);
    let Tag::Compound(g) = data.get(&"buildcraftcompat:individual".into())? else {
        return None;
    };
    let text = |key| crate::util::text(g, key).filter(|s| !s.is_empty());
    let flag = |key| crate::util::byte(g, key) != 0;
    Some(Individual {
        stage: text("stage")?,
        species: [text("active")?, text("inactive")?],
        rain: [flag("rain"), flag("rain2")],
        cave: [flag("cave"), flag("cave2")],
        metaturnal: flag("metaturnal"),
        active_at_15000: flag("active_at_15000"),
    })
}
const NOCTURNAL: &str = "environment/celestial/moon/waxing_crescent";
const MOON_CROP: [f32; 4] = [8., 8., 16., 16.];

fn pure_mark(d: &mut dyn DrawContext, [x, y]: [f32; 2]) {
    d.fill([x + 12., y + 9., 1., 5.], 0xffffb452);
    d.fill([x + 10., y + 11., 5., 1.], 0xffffb452);
}

const ICONS: [&str; RULE_COUNT as usize] = [
    "buildcraftcompat:gui/closed",
    "buildcraftcompat:gui/anything",
    "buildcraftcompat:gui/item",
    "buildcraftcompat:gui/sample",
    "buildcraftcompat:gui/bee",
    "buildcraftcompat:gui/tree",
    "buildcraftcompat:gui/drone",
    "buildcraftcompat:gui/princess",
    "buildcraftcompat:gui/queen",
    "buildcraftcompat:gui/tree_sapling",
    "buildcraftcompat:gui/pollen",
    "buildcraftcompat:gui/pure_breed",
    NOCTURNAL,
    NOCTURNAL,
    "buildcraftcompat:gui/flyer",
    "buildcraftcompat:gui/pure_flyer",
    "buildcraftcompat:gui/cave",
    "buildcraftcompat:gui/pure_cave",
];
const RULES: [&str; RULE_COUNT as usize] = [
    "bc.filter.closed",
    "bc.filter.anything",
    "bc.filter.item",
    "bc.filter.sample",
    "bc.filter.bee",
    "bc.filter.tree",
    "bc.filter.drone",
    "bc.filter.princess",
    "bc.filter.queen",
    "bc.filter.tree_sapling",
    "bc.filter.pollen",
    "bc.filter.pure_breed",
    "bc.filter.nocturnal",
    "bc.filter.pure_nocturnal",
    "bc.filter.flyer",
    "bc.filter.pure_flyer",
    "bc.filter.cave",
    "bc.filter.pure_cave",
];
const SHEET: &str = "buildcraftcompat:gui/filter_selection";
#[derive(Default)]
struct Selector {
    face: Option<u16>,
    query: String,
    focus: bool,
    visible: Vec<u16>,
}
thread_local! { static SELECT:RefCell<Selector>=RefCell::new(Selector::default()); }
pub fn reset() {
    SELECT.set(Selector::default());
}
pub fn key(screen: &ScreenView<'_>, key: &str) -> bool {
    if screen.menu != Some(MENU) {
        return false;
    }
    SELECT.with_borrow_mut(|s| {
        if s.face.is_none() {
            return false;
        }
        if key.eq_ignore_ascii_case("escape") {
            s.face = None;
            return true;
        }
        if !s.focus {
            return false;
        }
        if key.eq_ignore_ascii_case("backspace") {
            s.query.pop();
        }
        true
    })
}
pub fn character(screen: &ScreenView<'_>, c: char) -> bool {
    screen.menu == Some(MENU)
        && SELECT.with_borrow_mut(|s| {
            if s.face.is_none() || !s.focus {
                return false;
            }
            if !c.is_control() && s.query.chars().count() < 50 {
                s.query.push(c);
            }
            true
        })
}
/// Some(0) 表示选择器消费了本地点击，不发包。显式选中或重置才编码。
pub fn click([x, y]: [f32; 2], button: i32) -> Option<i32> {
    SELECT.with_borrow_mut(|s| {
        let send = |face: u16, rule: u16| {
            Some(widget::encode(
                Id(0x540 + face * RULE_COUNT + rule),
                Click::LEFT,
            ))
        };
        if (44.0..60.).contains(&x) && (18.0..126.).contains(&y) && (y - 18.) % 18. < 16. {
            let face = ((y - 18.) / 18.) as u16;
            if button == 1 {
                s.face = None;
                return send(face, 0);
            }
            s.focus = false;
            s.face = if s.face == Some(face) {
                None
            } else {
                Some(face)
            };
            return Some(0);
        }
        let face = s.face?;
        s.focus = (125.0..205.).contains(&x) && (138.0..149.).contains(&y);
        if button == 0 && (12.0..188.).contains(&x) && (150.0..214.).contains(&y) {
            let i = ((y - 150.) / 16.) as usize * 11 + ((x - 12.) / 16.) as usize;
            if let Some(&rule) = s.visible.get(i) {
                s.face = None;
                return send(face, rule);
            }
        }
        if !(0.0..212.).contains(&x) || !(134.0..222.).contains(&y) {
            s.face = None;
        }
        Some(0)
    })
}
pub fn overlay(host: &dyn ClientHost, e: &mut ScreenRenderPostEvent<'_>) {
    if e.screen.menu != Some(MENU) {
        return;
    }
    let Some((face, query, focus)) =
        SELECT.with_borrow(|s| Some((s.face?, s.query.clone(), s.focus)))
    else {
        return;
    };
    let [x, y, ..] = e.screen.rect;
    let d = &mut e.draw;
    let _ = d.sprite(
        SHEET,
        [212., 0., 18., 18.],
        [x + 43., y + 17. + 18. * face as f32, 18., 18.],
        None,
    );
    let _ = d.sprite(SHEET, [0., 0., 212., 88.], [x, y + 134., 212., 88.], None);
    let zh = host.client_session().client_language().as_deref() == Some("zh_cn");
    let names = RULES.map(|key| host.translate(key).unwrap_or_else(|| key.to_owned()));
    let q = query.to_lowercase();
    let mut visible: Vec<u16> = (0..RULE_COUNT)
        .filter(|i| names[*i as usize].to_lowercase().contains(&q))
        .collect();
    visible.sort_by_key(|i| names[*i as usize].to_lowercase());
    let mut label = if zh { "选择规则" } else { "Selection" };
    for (col, &i) in visible.iter().enumerate() {
        let at = [
            x + 12. + 16. * (col % 11) as f32,
            y + 150. + 16. * (col / 11) as f32,
        ];
        let icon = ICONS[i as usize];
        let src = if icon == NOCTURNAL { MOON_CROP } else { [0., 0., 16., 16.] };
        let _ = d.sprite(icon, src, [at[0], at[1], 16., 16.], None);
        if RULES[i as usize] == "bc.filter.pure_nocturnal" {
            pure_mark(&mut **d, at);
        }
        if Rect::new(at[0], at[1], 16., 16.).contains(e.screen.mouse) {
            label = &names[i as usize];
        }
    }
    d.text(label, [x + 12., y + 138.], 0xff404040, false);
    d.text(
        &format!("{}{}", query, if focus { "_" } else { "" }),
        [x + 125., y + 138.],
        0xffffffff,
        false,
    );
    SELECT.with_borrow_mut(|s| s.visible = visible);
}

/// 服务器负责开窗，客户端认领同一次点击，以免手中物品再使用一次。
pub fn claim(host: &dyn ClientHost, event: &mut RightClickBlockEvent<'_>) -> bool {
    let c = *event.click;
    // 空手走管网既有的 use_without_item，只有持物时才需要阻止客户端继续使用物品。
    if c.stack.is_none() {
        return false;
    }
    let Some(state) = host
        .level(c.dimension.key().id())
        .and_then(|l| l.block_state(host, c.pos))
    else {
        return false;
    };
    if state.block() != crate::transport::block_key()
        || crate::transport::kind_of_state(host, state) != "forestry_propolis"
    {
        return false;
    }
    if host
        .player(c.player)
        .and_then(|p| p.is_secondary_use_active(host))
        == Some(true)
    {
        return false;
    }
    *event.use_block = TriState::False;
    *event.use_item = TriState::False;
    *event.cancellation_result = InteractionResult::Success;
    true
}
