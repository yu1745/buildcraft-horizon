//! 服务端在同一管的插件回调之间传递门动作。只暂存当前回调产生的请求。
use crate::transport::plug::Pipe;
#[path = "logic.rs"]
pub mod logic;
use super::*;
use crate::{statement::core::*, transport::plug::Fittings, util};
use logic::Pulse;
use std::sync::Arc;

pub struct Pulsar;
pub static PULSE: Pulsar = Pulsar;
pub fn accepts(kind: &str) -> bool {
    matches!(
        kind,
        "wood_item"
            | "diamond_wood_item"
            | "emzuli_item"
            | "wood_fluid"
            | "diamond_wood_fluid"
            | "obsidian_item"
            | "stripes_item"
    )
}
fn read(d: &Compound) -> Pulse {
    Pulse::decode([
        i32::from(util::byte(d, "manuallyEnabled")),
        util::int(d, "gateEnabledTicks"),
        util::int(d, "gateSinglePulses"),
        util::int(d, "pulseStage"),
    ])
}
/// 只在控制状态变化时写回相位基准。
pub fn stage(d: &Compound, now: i64) -> i32 {
    logic::phase_at(util::int(d, "pulseStage"), util::long(d, "pulseEpoch"), now)
}
fn save(d: &mut Compound, p: Pulse) {
    let [manual, ticks, singles, phase] = p.encode();
    util::put(d, "manuallyEnabled", Tag::Byte(manual as i8));
    for (k, v) in [
        ("gateEnabledTicks", ticks),
        ("gateSinglePulses", singles),
        ("pulseStage", phase),
    ] {
        util::put(d, k, Tag::Int(v))
    }
}
impl Pluggable for Pulsar {
    fn id(&self) -> &'static str {
        PULSAR.id
    }
    fn item(&self) -> Option<ItemKey> {
        PULSAR.item()
    }
    fn register(&self, r: &mut dyn Registrar) {
        PULSAR.register(r);
        for s in ALL {
            register_statement(s)
        }
    }
    fn bounding_box(&self, s: usize) -> geom::Box16 {
        PULSAR.bounding_box(s)
    }
    fn models(&self) -> &'static [&'static str] {
        &[
            "buildcraftsilicon:plugs/pulsar_static",
            "buildcraftsilicon:plugs/pulsing_false",
            "buildcraftsilicon:plugs/pulsing_true",
            "buildcraftsilicon:plugs/led_auto",
            "buildcraftsilicon:plugs/led_manual",
        ]
    }
    fn draw_at(
        &self,
        draw: &mut dyn BlockEntityDrawContext,
        h: &dyn ClientHost,
        _: util::Pos,
        side: usize,
        d: &Compound,
    ) {
        use crate::transport::plug::render::draw_model;
        draw_model(draw, h, self.models()[0], side);
        let control = read(d);
        let on = control.active();
        let now = draw.game_time();
        let t = if on {
            (stage(d, now) as f32 + draw.partial()) / 20.
        } else {
            0.
        };
        let distance = (2. * (1. - 2. * t.min(1. - t)) - 0.001) / 16.;
        let light = draw.light();
        if on {
            draw.set_light(light | 0xf000)
        }
        draw.push();
        draw.translate(util::NORMAL[side].map(|n| -(n as f32) * distance));
        draw_model(draw, h, self.models()[1 + usize::from(on)], side);
        draw.pop();
        for (index, lit, colour) in [
            (3, control.ticks > 0 || control.singles > 0, 0xff9999),
            (4, control.manual, 0x99ff99),
        ] {
            draw.set_light(if lit { light | 0xf000 } else { light });
            crate::transport::plug::render::tinted(
                draw,
                self.models()[index],
                side,
                if lit { colour } else { 0x222222 },
            );
        }
        draw.set_light(light);
    }
    fn blocking(&self) -> bool {
        true
    }
    fn can_place(&self, p: &Pipe<'_>, _: usize) -> bool {
        accepts(p.kind())
    }
    fn activate(&self, _: &mut Pipe<'_>, d: &mut Compound, _: PlayerRef) -> bool {
        let mut p = read(d);
        p.manual = !p.manual;
        if !p.active() {
            p.stage = 0;
            util::put(d, "pulseEpoch", Tag::Long(0));
        }
        save(d, p);
        true
    }
    fn needs_tick(&self, d: &Compound) -> bool {
        let p = read(d);
        p.active() || p.stage != 0
    }
    fn tick_snapshot(&self, pipe: &mut Pipe<'_>, d: &mut Arc<Compound>) {
        let mut p = read(d);
        if !p.active() && p.stage == 0 {
            return;
        }
        let now = pipe.level().game_time(pipe.host()).unwrap_or(0);
        let before = p;
        let base = util::long(d, "pulseEpoch");
        p.stage = stage(d, now.saturating_sub(1));
        p.step(|single| crate::transport::pulse(pipe, single));
        if !p.active() {
            let d = Arc::make_mut(d);
            save(d, p);
            util::put(d, "pulseEpoch", Tag::Long(0));
        } else if base == 0 || p.ticks != before.ticks || p.singles != before.singles {
            let d = Arc::make_mut(d);
            if base != 0 {
                p.stage = before.stage
            } else {
                util::put(d, "pulseEpoch", Tag::Long(now))
            }
            save(d, p)
        }
    }
}
thread_local! {static ACTIONS:std::cell::RefCell<Vec<(LevelRef,util::Pos,u8,bool)>>=const{std::cell::RefCell::new(Vec::new())};}
pub fn action(level: LevelRef, pos: util::Pos, side: u8, single: bool) {
    ACTIONS.with_borrow_mut(|a| a.push((level, pos, side, single)))
}
pub fn apply(pipe: &mut Pipe<'_>) {
    ACTIONS.with_borrow_mut(|a| {
        for (level, pos, side, single) in a.drain(..) {
            if level != pipe.level() || pos != pipe.pos() {
                continue;
            }
            let Some(plug) = pipe
                .fittings_mut()
                .plugs
                .get_mut(side as usize)
                .and_then(Option::as_mut)
            else {
                continue;
            };
            if plug.def.id() != PULSAR.id {
                continue;
            }
            let mut p = read(&plug.data);
            if !single && p.ticks == 10 {
                continue;
            }
            p.signal(single);
            save(Arc::make_mut(&mut plug.data), p)
        }
    })
}
struct Device(usize);
static ALL: [&dyn Statement; 7] = [
    &Device(0),
    &Device(1),
    &Device(2),
    &Device(3),
    &Device(4),
    &Device(5),
    &Device(6),
];
pub fn choices(f: &Fittings, class: StatementClass, out: &mut Vec<Wrapper>) {
    for (i, p) in f.plugs.iter().enumerate() {
        let Some(p) = p else { continue };
        let entries = match p.def.id() {
            id if id == TIMER.id => &ALL[..3],
            id if id == LIGHT_SENSOR.id => &ALL[3..5],
            id if id == PULSAR.id => &ALL[5..],
            _ => continue,
        };
        for &s in entries {
            if s.class() == class {
                out.extend(Wrapper::wrap(s, Some(i as u8)))
            }
        }
    }
}
impl Statement for Device {
    fn id(&self) -> &'static str {
        [
            "buildcraft:timer_short",
            "buildcraft:timer_medium",
            "buildcraft:timer_long",
            "buildcraft:light_dark",
            "buildcraft:light_bright",
            "buildcraft:pulsar.constant",
            "buildcraft:pulsar.single",
        ][self.0]
    }
    fn class(&self) -> StatementClass {
        if self.0 >= 5 {
            StatementClass::Action
        } else {
            StatementClass::Trigger
        }
    }
    fn scope(&self) -> Scope {
        if self.0 < 3 {
            Scope::Internal
        } else {
            Scope::InternalSided
        }
    }
    fn description_key(&self) -> &'static str {
        [
            "gate.trigger.timer.short",
            "gate.trigger.timer.medium",
            "gate.trigger.timer.long",
            "gate.trigger.light.dark",
            "gate.trigger.light.bright",
            "gate.action.pulsar.constant",
            "gate.action.pulsar.single",
        ][self.0]
    }
    fn icon(&self) -> &'static str {
        [
            "buildcraftsilicon:triggers/trigger_timer_short",
            "buildcraftsilicon:triggers/trigger_timer_medium",
            "buildcraftsilicon:triggers/trigger_timer_long",
            "buildcraftsilicon:triggers/trigger_light_dark",
            "buildcraftsilicon:triggers/trigger_light_bright",
            "buildcraftsilicon:triggers/action_pulsar_on",
            "buildcraftsilicon:triggers/action_pulsar_single",
        ][self.0]
    }
    fn possible(&self) -> &'static [&'static dyn Statement] {
        match self.0 {
            0..=2 => &ALL[..3],
            3..=4 => &ALL[3..5],
            _ => &ALL[5..],
        }
    }
    fn create_parameter(&self, _: usize) -> Option<Parameter> {
        None
    }
    fn single_action_tick(&self) -> bool {
        self.0 == 6
    }
    fn activate(&self, w: &mut dyn World, c: StmtCtx, _: &[Option<Parameter>]) {
        if let Some(s) = c.side {
            w.pulsar(s, self.0 == 6)
        }
    }
    fn is_active(&self, w: &mut dyn World, c: StmtCtx, _: &[Option<Parameter>]) -> bool {
        if self.0 < 3 {
            w.pipe_timer((self.0 as i64 + 1) * 100)
        } else {
            c.side.and_then(|s| w.pipe_light(s)) == Some(self.0 == 4)
        }
    }
}

pub fn between_pulses(d: &Compound, now: i64) -> bool {
    let epoch = util::long(d, "pulseEpoch");
    epoch != 0
        && util::byte(d, "manuallyEnabled") != 0
        && util::int(d, "gateEnabledTicks") == 0
        && logic::phase_at(util::int(d, "pulseStage"), epoch, now) != 0
}
