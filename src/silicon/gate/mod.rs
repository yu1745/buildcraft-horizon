//! 管道门。由管道统一调度，规则交给 WP04 求值。
mod copier;
mod inspect;
pub use inspect::command;
mod menu;
mod program;
mod recipe;
mod signals;
mod transport;
use crate::{
    statement::{core as st, host},
    transport::plug::{self, Pipe, Pluggable},
    util::{self, Pos},
};
pub use menu::{closed, edit, register, reset, screen};
use mod_api::*;
use program::{Program, Variant};
use std::sync::{Arc, OnceLock};

pub struct Gate {
    item: OnceLock<ItemKey>,
    pub(crate) id: String,
    model: String,
    variant: Variant,
}
const ITEM: &str = "buildcraftsilicon:plug/gate";
const ID: &str = "buildcraftsilicon:gate";
const LED: [&str; 2] = [
    "buildcraftsilicon:block/gate_off",
    "buildcraftsilicon:block/gate_on",
];
// 定义在注册时固定。每种门一个定义，拆除、拾取和放置沿用插件框架。
pub static GATES: std::sync::LazyLock<Vec<Gate>> = std::sync::LazyLock::new(|| {
    (0..Variant::COUNT)
        .filter_map(Variant::from_index)
        .map(|v| Gate {
            item: OnceLock::new(),
            id: if v.0 == 0 {
                ID.to_owned()
            } else {
                format!("{ID}/{}", v.name())
            },
            model: format!("buildcraftsilicon:block/gate/{}_west", v.name()),
            variant: v,
        })
        .collect()
});
// 烘焙器还有 15 种无对应物品的模型，仅供管理员检查美术资源。
static EXTRA: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| {
    let mut extra = vec![];
    for m in ["clay_brick", "iron", "nether_brick", "gold"] {
        for l in ["and", "or"] {
            for r in ["no_modifier", "lapis", "quartz", "diamond", "prismarine"] {
                let name = format!("buildcraftsilicon:block/gate/{m}_{l}_{r}_west");
                if !GATES.iter().any(|g| g.model == name) {
                    extra.push(name)
                }
            }
        }
    }
    extra
});
static MODELS: std::sync::LazyLock<Vec<&'static str>> = std::sync::LazyLock::new(|| {
    GATES
        .iter()
        .map(|g| g.model.as_str())
        .chain(EXTRA.iter().map(String::as_str))
        .chain(LED)
        .collect()
});

struct Context {
    level: LevelRef,
    pos: Pos,
    side: u8,
    inputs: [Option<i32>; 6],
    out: [u8; 6],
    powered: u16,
    broadcast: u16,
}
impl Context {
    fn new(pipe: &Pipe<'_>) -> Self {
        Self {
            level: pipe.level(),
            pos: pipe.pos(),
            side: pipe.side() as u8,
            inputs: [None; 6],
            out: [0; 6],
            powered: pipe
                .fittings()
                .wires
                .iter()
                .enumerate()
                .fold(0, |mask, (i, &c)| {
                    if pipe.wire_powered(i) {
                        mask | 1 << (c - 1)
                    } else {
                        mask
                    }
                }),
            broadcast: 0,
        }
    }
}
impl host::Container for Context {
    fn pipe_signals(&self) -> u16 {
        self.powered
    }
    fn emit_signals(&mut self, mask: u16) {
        self.broadcast |= mask
    }
    fn pos(&self) -> Pos {
        self.pos
    }
    fn side(&self) -> Option<u8> {
        Some(self.side)
    }
    fn is_redstone(&self) -> bool {
        true
    }
    fn redstone_input(&mut self, h: &mut dyn ServerHost, side: Option<u8>) -> i32 {
        let mut read = |s: usize| {
            *self.inputs[s].get_or_insert_with(|| plug::gate_input(h, self.level, self.pos, s))
        };
        match side {
            Some(s) => read(s as usize),
            None => (0..6).map(read).max().unwrap_or(0),
        }
    }
    fn set_redstone_output(
        &mut self,
        _: &mut dyn ServerHost,
        side: Option<u8>,
        value: i32,
    ) -> bool {
        let v = value.clamp(0, 15) as u8;
        if let Some(s) = side {
            self.out[s as usize] = v
        } else {
            self.out.fill(v)
        }
        true
    }
}
fn read(v: Variant, data: &Compound) -> Program {
    signals::register();
    transport::register();
    Program::read(v, &host::from_compound(data))
}
// WP08 的 Arc 在插件编辑、卸载或事务回滚时替换。弱引用让旧地址在
// 淘汰前不能被复用，快照相同才可复用解码结果。调用宿主时不持有缓存借用。
type Programs = std::collections::HashMap<usize, (std::sync::Weak<Compound>, Program)>;
thread_local! {
    static MISSES: std::cell::Cell<u8> = const {std::cell::Cell::new(0)};
    static DECODED: std::cell::RefCell<Programs> = std::cell::RefCell::new(Programs::new());
}
fn take_program(v: Variant, data: &Arc<Compound>) -> Program {
    let key = Arc::as_ptr(data) as usize;
    DECODED
        .with(|cache| cache.borrow_mut().remove(&key))
        .map(|(_, program)| program)
        .unwrap_or_else(|| {
            // 仅按新快照的次数清理，避免活跃门数量恰为 257 时每次都扫表。
            MISSES.set(MISSES.get().wrapping_add(1));
            if MISSES.get() == 0 {
                DECODED.with(|cache| {
                    cache
                        .borrow_mut()
                        .retain(|_, (weak, _)| weak.strong_count() != 0)
                });
            }
            read(v, data)
        })
}
fn remember(data: &Arc<Compound>, program: Program) {
    DECODED.with(|cache| {
        let mut cache = cache.borrow_mut();
        cache.insert(Arc::as_ptr(data) as usize, (Arc::downgrade(data), program));
    });
}
fn item_gate(data: &Compound) -> Option<&Compound> {
    match data.get(&"gate".into()) {
        Some(Tag::Compound(n)) => Some(n),
        _ => None,
    }
}
fn keep_variant(data: &Compound, mut next: Compound) -> Compound {
    if let Some(n) = item_gate(data) {
        next.insert("gate".into(), Tag::Compound(n.clone()));
    }
    next
}
impl Gate {
    fn variant_for(&self, data: &Compound) -> Variant {
        if self.variant.0 == 0
            && let Some(n) = item_gate(data)
        {
            return Variant::from_item(
                util::byte(n, "material"),
                util::byte(n, "logic"),
                util::byte(n, "modifier"),
            );
        }
        self.variant
    }
}
pub fn matches_variant(id: &str, data: &Compound, index: u8) -> bool {
    GATES
        .iter()
        .any(|g| g.id == id && g.variant_for(data).0 == index)
}
impl Pluggable for Gate {
    fn create_from(&self, stack: &ItemStack) -> Compound {
        if self.variant.0 != 0 {
            return Compound::new();
        }
        let custom = crate::core::data::custom_data(stack);
        keep_variant(&custom, Compound::new())
    }
    fn pick(&self, data: &Compound) -> Option<ItemStack> {
        let mut stack = ItemStack::of(self.item()?);
        if item_gate(data).is_some() {
            let mut patch = Compound::new();
            patch.insert(
                "minecraft:custom_data".into(),
                Tag::Compound(keep_variant(data, Compound::new())),
            );
            stack.set_components(patch).ok()?;
        }
        Some(stack)
    }

    fn id(&self) -> &'static str {
        &GATES[self.variant.0 as usize].id
    }
    fn item(&self) -> Option<ItemKey> {
        self.item.get().copied()
    }
    fn register(&self, r: &mut dyn Registrar) {
        let _ = self.item.set(r.item_key(&self.id.replacen(ID, ITEM, 1)));
    }
    fn bounding_box(&self, s: usize) -> plug::geom::Box16 {
        plug::geom::side_box(s, [5; 3], [11; 3], 2, 4)
    }
    fn blocking(&self) -> bool {
        true
    }
    fn ticking(&self) -> bool {
        true
    }
    fn needs_tick(&self, data: &Compound) -> bool {
        !data.is_empty()
            && !(data.len() == 1
                && (data.contains_key(&"preview".into()) || item_gate(data).is_some()))
    }
    fn connects_redstone(&self, _: Option<usize>) -> bool {
        true
    }
    fn models(&self) -> &'static [&'static str] {
        if self.variant.0 == 0 { &MODELS } else { &[] }
    }
    fn oriented_model(&self, model: &str, side: usize) -> Option<String> {
        Some(format!(
            "{}_{}",
            model.strip_suffix("_west")?,
            plug::SIDES[side]
        ))
    }
    fn draw(
        &self,
        d: &mut dyn BlockEntityDrawContext,
        h: &dyn ClientHost,
        s: usize,
        data: &Compound,
    ) {
        let model = util::byte(data, "preview")
            .checked_sub(1)
            .and_then(|i| EXTRA.get(i as usize))
            .unwrap_or(&GATES[self.variant_for(data).0 as usize].model);
        plug::render::draw_model(d, h, model, s);
        plug::render::draw_model(d, h, LED[usize::from(util::byte(data, "lit") != 0)], s);
    }
    fn placed(&self, h: &mut dyn ServerHost, player: PlayerRef, _: bool, data: &Compound) {
        crate::energy::advance::grant_player(h, player, "buildcrafttransport:pipe_logic");
        if self.variant_for(data).args().1 > 0 {
            crate::energy::advance::grant_player(h, player, "buildcrafttransport:extended_logic");
        }
    }
    fn activate(&self, p: &mut Pipe<'_>, data: &mut Compound, player: PlayerRef) -> bool {
        let v = self.variant_for(data);
        copier::interact(p.host(), player, v, data) || menu::open(p, player, v)
    }
    fn removed(&self, p: &mut Pipe<'_>, _: &Compound) {
        publish(p, 0)
    }
    fn tick_snapshot(&self, p: &mut Pipe<'_>, data: &mut Arc<Compound>) {
        if !self.needs_tick(data) {
            publish(p, 0);
            return;
        }
        let mut ctx = Context::new(p);
        let v = self.variant_for(data);
        let mut program = take_program(v, data);
        let result = st::resolve(
            &mut host::ServerWorld {
                level: p.level(),
                host: p.host(),
                container: &mut ctx,
                cache: &mut host::Cache::default(),
            },
            &mut program.rules,
            &program.links,
            v.and(),
        );
        publish(p, ctx.broadcast);
        for (s, v) in ctx.out.into_iter().enumerate() {
            if v > p.redstone_output(s) {
                p.set_redstone_output(Some(s), v)
            }
        }
        for (key, b) in ["lit", "triggers", "actions"]
            .into_iter()
            .zip(program.lights(&result))
        {
            if util::byte(data, key) != b as i8 {
                util::put(Arc::make_mut(data), key, Tag::Byte(b as i8));
            }
        }
        remember(data, program);
    }
}
pub fn claim(h: &dyn ClientHost, event: &mut RightClickBlockEvent<'_>) -> bool {
    let c = *event.click;
    if c.stack.is_some()
        && h.player(c.player)
            .and_then(|p| p.is_secondary_use_active(h))
            == Some(true)
    {
        return false;
    }
    let Some(level) = h.level(c.dimension.key().id()) else {
        return false;
    };
    if !level
        .block_state(h, c.pos)
        .is_some_and(|s| s.block() == crate::transport::block_key())
    {
        return false;
    }
    if !c
        .stack
        .is_some_and(|s| GATES.iter().any(|g| Some(s.item()) == g.item()))
        && !matches!(plug::render::aimed(h),Some((pos,plug::geom::Target::Plug(side),_)) if pos==c.pos && plug::render::gate_at(pos,side))
    {
        return false;
    }
    *event.use_block = TriState::False;
    *event.use_item = TriState::False;
    *event.cancellation_result = InteractionResult::Success;
    true
}

fn publish(p: &mut Pipe<'_>, mask: u16) {
    let side = p.side();
    let previous = (p.fittings().outputs >> (side * 16)) as u16;
    let mut changed = previous ^ mask;
    while changed != 0 {
        let bit = changed.trailing_zeros() as u8;
        changed &= changed - 1;
        p.set_wire_output(side, bit + 1, mask & (1 << bit) != 0);
    }
}
