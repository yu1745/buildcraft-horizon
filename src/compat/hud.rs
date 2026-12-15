//! 只在准星目标（含详情模式）改变时订阅。服务器按位置读取，不扫描世界。
use super::{physics, text};
use crate::{
    energy, fluid, transport as t,
    util::{self, Pos},
};
use mod_api::*;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, OnceLock};

#[derive(Clone, Copy, PartialEq, PayloadCodec)]
struct Aim {
    x: i32,
    y: i32,
    z: i32,
    details: bool,
    zh: bool,
    active: bool,
}
impl Aim {
    fn pos(self) -> Pos {
        [self.x, self.y, self.z]
    }
}
#[derive(Clone, PayloadCodec)]
struct Reply {
    aim: Aim,
    lines: Vec<String>,
}
struct Watch {
    aim: Aim,
    level: String,
    lines: Vec<String>,
    step: Option<u8>,
    cooldown: u8,
}
static WATCH: LazyLock<Mutex<BTreeMap<u128, Watch>>> = LazyLock::new(Default::default);
// 没有面板时让每帧回调直接返回。行内容仍只保存在 CLIENT。
static VISIBLE: AtomicBool = AtomicBool::new(false);
static CLIENT: Mutex<(Option<Aim>, Option<Arc<Vec<String>>>)> = Mutex::new((None, None));
static UP: OnceLock<ToServer<Aim>> = OnceLock::new();
static DOWN: OnceLock<ToClient<Reply>> = OnceLock::new();

pub fn register(r: &mut dyn Registrar) {
    let mut handlers = r.payload_handlers();
    let mut p = handlers.registrar("1");
    let _ = UP.set(p.play_to_server_typed(
        PayloadId("buildcraftcompat:aim".into()),
        |a: Aim, c| {
            c.enqueue_work(Arc::new(a))
                .map(|_| ())
                .map_err(|e| format!("{e:?}"))
        },
    ));
    let _ = DOWN.set(p.play_to_client_typed(
        PayloadId("buildcraftcompat:details".into()),
        |msg: Reply, _| {
            let mut client = CLIENT.lock().unwrap();
            if client.0 == Some(msg.aim) {
                let visible = !msg.lines.is_empty();
                client.1 = Some(Arc::new(msg.lines));
                VISIBLE.store(visible, Ordering::Release);
            }
            Ok(())
        },
    ));
}
impl PayloadWork for Aim {
    fn run(&self, c: &mut dyn IPayloadContext) -> Result<(), String> {
        let player = c.player().map_err(|e| format!("{e:?}"))?;
        let host = c.server_host().map_err(|e| format!("{e:?}"))?;
        let level = player.level(&*host).and_then(|l| l.dimension().id(&*host));
        let mut table = WATCH.lock().unwrap();
        table.remove(&player.uuid());
        if self.active
            && let Some(level) = level
        {
            table.insert(
                player.uuid(),
                Watch {
                    aim: *self,
                    level,
                    lines: vec![],
                    step: None,
                    cooldown: 0,
                },
            );
        }
        Ok(())
    }
}
pub fn reset() {
    let mut client = CLIENT.lock().unwrap();
    *client = (None, None);
    VISIBLE.store(false, Ordering::Release);
}
pub fn stopped() {
    WATCH.lock().unwrap().clear();
}
fn target(host: &dyn ClientHost) -> Option<Aim> {
    if !host.playing() {
        return None;
    }
    let CrosshairTarget::Block { pos, .. } = host.crosshair_target()? else {
        return None;
    };
    let p = host.local_player()?;
    let block = p
        .level(host)?
        .block_state(host, [pos.x, pos.y, pos.z])?
        .block();
    if !host
        .block_states()
        .name(block)
        .ok()?
        .starts_with("buildcraft")
    {
        return None;
    }
    Some(Aim {
        x: pos.x,
        y: pos.y,
        z: pos.z,
        details: p.entity().is_shift_key_down(host).unwrap_or(false),
        zh: host.client_session().client_language().as_deref() == Some("zh_cn"),
        active: true,
    })
}
pub fn client_tick(host: &mut dyn ClientHost) {
    let next = target(host);
    let send = {
        let mut c = CLIENT.lock().unwrap();
        if c.0 == next {
            return;
        }
        let old = c.0;
        *c = (next, None);
        VISIBLE.store(false, Ordering::Release);
        next.or_else(|| old.map(|a| Aim { active: false, ..a }))
    };
    if let (Some(up), Some(a)) = (UP.get(), send) {
        let _ = up.send(host, &a);
    }
}
pub fn draw(host: &dyn ClientHost, event: &mut GuiRenderPostEvent<'_>) {
    if !VISIBLE.load(Ordering::Acquire) || event.gui_hidden {
        return;
    }
    let Some(lines) = CLIENT.lock().unwrap().1.clone() else {
        return;
    };
    if lines.is_empty() || !host.playing() {
        return;
    }
    let batch = &mut event.batch;
    let [width, height] = batch.size();
    let count = lines.len().min(((height - 20.) / 11.) as usize);
    let w = lines
        .iter()
        .take(count)
        .map(|s| batch.text_width(s))
        .fold(0f32, f32::max)
        + 12.;
    let left = (width - w) * 0.5;
    batch.fill([left, 5., w, 7. + count as f32 * 11.], 0xd5101020);
    batch.fill([left, 5., w, 1.], 0xffac83dc);
    for (i, s) in lines.iter().take(count).enumerate() {
        batch.text(
            s,
            [left + 6., 10. + 11. * i as f32],
            if i == 0 { 0xffffffff } else { 0xffd0d0da },
            true,
        );
    }
}
pub fn report(host: &mut dyn ServerHost) -> Result<String, String> {
    let p = host.players().acting_player().ok_or("no player")?;
    Ok(WATCH.lock().unwrap().get(&p.uuid()).map_or_else(
        || "none".into(),
        |w| format!("{:?} {}", w.aim.pos(), w.lines.join(" | ")),
    ))
}
pub fn tick(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    let due = {
        let mut table = WATCH.lock().unwrap();
        if table.is_empty() {
            return;
        }
        table
            .iter_mut()
            .filter_map(|(&id, w)| {
                if w.level != name {
                    return None;
                }
                if w.cooldown > 0 {
                    w.cooldown -= 1;
                    return None;
                }
                w.cooldown = 4;
                Some((id, w.aim, w.step))
            })
            .collect::<Vec<_>>()
    };
    for (id, aim, mut step) in due {
        let pos = aim.pos();
        let Some(p) = host.player(id).filter(|p| {
            p.level(&*host)
                .and_then(|l| l.dimension().id(&*host))
                .as_deref()
                == Some(name)
                && p.entity().eye_position(&*host).is_some_and(|eye| {
                    eye.into_iter()
                        .zip(pos)
                        .map(|(a, b)| (a - b as f64 - 0.5).powi(2))
                        .sum::<f64>()
                        <= 64.
                })
        }) else {
            WATCH.lock().unwrap().remove(&id);
            continue;
        };
        let lines = inspect(host, level, name, aim, &mut step).unwrap_or_default();
        {
            let mut table = WATCH.lock().unwrap();
            let Some(w) = table.get_mut(&id) else {
                continue;
            };
            w.step = step;
            if w.lines == lines {
                continue;
            }
            w.lines.clone_from(&lines);
        }
        if let Some(down) = DOWN.get() {
            let _ = down.send(host, p, &Reply { aim, lines });
        }
    }
}
fn density(id: &str) -> i32 {
    fluid::table::by_id(id).map_or(if id == "minecraft:lava" { 3000 } else { 1000 }, |f| {
        f.density()
    })
}
fn inspect(
    host: &mut dyn ServerHost,
    level: LevelRef,
    name: &str,
    aim: Aim,
    previous: &mut Option<u8>,
) -> Option<Vec<String>> {
    let pos = aim.pos();
    let state = level.block_state(&*host, pos)?;
    let id = host.block_states().name(state.block()).ok()?.to_owned();
    if !id.starts_with("buildcraft") {
        return None;
    }
    let mut lines = vec![];
    let mut selector = String::new();
    if id == t::BLOCK {
        let kind = t::kind_of_state(&*host, state);
        let mask = t::mask_of(|key| {
            state
                .property(&host.block_states(), key)
                .ok()
                .flatten()
                .map(str::to_owned)
        });
        let arms = mask.count_ones();
        let (paint, count) = t::transit_summary(name, pos);
        let paint = paint.and_then(|i| t::plug::DYES.get(i as usize).copied());

        lines = text::pipe(kind, paint, arms, count, aim.zh);
        let mut plugs = 0;
        let mut covers = 0;
        let mut wires = 0;
        if aim.details {
            for (i, side) in util::SIDES.iter().enumerate() {
                if mask & (1 << i) != 0 {
                    let neighbor = t::sim::offset(pos, i as u8);
                    let ty = match level.block_state(&*host, neighbor) {
                        Some(s) if s.block() == t::block_key() => "pipe",
                        Some(_) => "tile",
                        None => "unknown",
                    };
                    lines.push(format!("{side}: {ty}"));
                }
            }
        }
        if let Some(f) = t::plug::fittings(name, pos) {
            for (i, side) in util::SIDES.iter().enumerate() {
                if let Some(plug) = &f.plugs[i] {
                    plugs += 1;
                    let id = plug.def.id();
                    if id.contains("facade") {
                        covers += 1;
                    }
                    if aim.details {
                        lines.push(format!(
                            "{side}: {id}{}",
                            if plug.def.blocking() { ":blocking" } else { "" }
                        ));
                    }
                }
            }
            for (part, &c) in f.wires.iter().enumerate() {
                if c > 0 {
                    wires += 1;
                    if aim.details {
                        lines.push(format!(
                            "Wire {part}: {}{}",
                            t::plug::DYES[(c - 1).min(15) as usize],
                            if f.powered & (1 << part) != 0 {
                                " powered"
                            } else {
                                ""
                            }
                        ));
                    }
                }
            }
        }
        if let Some(params) = t::fluid::sim::params_named(kind) {
            let rate =
                t::fluid::throughput(name, pos, level.game_time(host).unwrap_or(0)).unwrap_or(0);
            lines.push(format!("{rate} / {} mB/t", params.transfer));
        } else if let Some((mj, rate, cap)) = t::power::throughput(name, pos) {
            lines.push(if mj {
                format!("{} / {} MJ/t", util::mj_number(rate), util::mj_number(cap))
            } else {
                format!("{rate} / {cap} FE/t")
            });
        }
        let mut load = 0.;
        if let Some(params) = t::fluid::sim::params_named(kind)
            && let Some(entry) = t::fluid::snapshot_of(name, pos)
            && let Some(fluid) = entry.fluid
        {
            let amount = entry.amounts.iter().map(|&v| u64::from(v)).sum();
            let cap = u64::from(params.capacity) * (1 + u64::from(arms));
            load = physics::contents(amount, cap, density(&fluid), 0.05 + 0.025 * arms as f64);
            lines.push(format!("{fluid} {amount} / {cap} mB"));
        }
        *previous = Some(physics::pipe(
            kind, arms, plugs, covers, wires, load, *previous,
        ));
    } else {
        if id == "buildcraftcore:engine"
            && let Some(v) = energy::view(host, level, name, pos)
        {
            let e = v.engine;
            let ty = util::property(host, level, pos, "type")?;
            selector = format!("type={ty}");
            let stage = if ty == "creative" {
                "Blue".into()
            } else {
                format!("{:?}", e.stage)
            };
            lines = text::engine(
                &format!("{:?}", e.kind),
                &stage,
                &util::heat_number(e.heat),
                (e.output > 0).then(|| util::mj_number(e.output)),
                v.powered,
                aim.zh,
            );
            lines.push(format!(
                "{} / {} MJ",
                util::mj_number(e.power),
                util::mj_number(e.max_power())
            ));
        } else {
            lines.push(id.clone());
            if let Some((stored, target)) =
                crate::silicon::table_progress(name, pos).filter(|(_, goal)| *goal > 0)
            {
                lines.push(format!(
                    "{} / {} MJ ({}%)",
                    util::mj_number(stored),
                    util::mj_number(target),
                    (stored as f64 * 100. / target as f64).clamp(0., 100.) as u32
                ));
                lines.push(format!(
                    "Required: {} MJ",
                    util::mj_number(target.saturating_sub(stored))
                ));
            }
        }
        if id != "buildcraftcore:engine" {
            let mj = energy::mj::mj_at(host, level, pos, None);
            if let Some(ref h) = mj {
                lines.push(format!(
                    "{} / {} MJ",
                    util::mj_number(h.amount(host)),
                    util::mj_number(h.capacity(host))
                ));
            }
            let dynamo = id == energy::dynamo_block::BLOCK;
            if (mj.is_none() || dynamo)
                && let Some(h) = energy::mj::energy_at(host, level, pos, None)
            {
                lines.push(format!("{} / {} FE", h.amount(host), h.capacity(host)));
            }
            if dynamo
                && let Some(entity) = host.block_entity(level, pos)
                && let Some(nbt) = entity.data(&*host)
            {
                let heat = util::double(&nbt, "heat").unwrap_or(energy::engine::MIN_HEAT);
                lines.push(format!(
                    "Stage: {:?}  Heat: {}",
                    energy::dynamo::Dynamo::stage_of(heat),
                    util::heat_number(heat)
                ));
                let out = util::long(&nbt, "Output");
                if out > 0 {
                    lines.push(format!("{out} FE/t"));
                }
                lines.push(format!(
                    "Redstone: {}",
                    if level.has_neighbor_signal(host, pos) {
                        "Yes"
                    } else {
                        "No"
                    }
                ));
            }
        }
        if let Some(entity) = host.block_entity(level, pos) {
            let mut stacks: Vec<(ItemStack, u64)> = Vec::new();
            for slot in 0..54 {
                let Ok(stack) = entity.item_slot(&*host, slot) else {
                    break;
                };
                let Some(item) = stack else { continue };
                let n = u64::from(item.count());
                if let Some((_, count)) =
                    stacks.iter_mut().find(|(s, _)| s.is_stackable_with(&item))
                {
                    *count += n;
                } else {
                    stacks.push((item, n));
                }
            }
            let size = if aim.details { 54 } else { 9 };
            let pages = stacks.len().div_ceil(size);
            let page = if pages > 1 {
                (level.game_time(host).unwrap_or(0) as usize / 80) % pages
            } else {
                0
            };
            for (s, n) in stacks.iter().skip(page * size).take(size) {
                lines.push(format!("{} × {n}", s.item().id(&*host)));
            }
        }
        if let Some(spec) = fluid::store::here(&*host, level, pos) {
            for ((fluid, amount), tank) in fluid::store::contents(host, pos, spec)
                .into_iter()
                .zip(&spec.tanks)
            {
                let fluid = fluid.map_or_else(|| "empty".into(), |f| f.0);
                lines.push(format!("{fluid} {amount} / {} mB", tank.capacity));
                if id == "buildcraftfactory:tank" {
                    *previous = Some(physics::tank(
                        amount,
                        tank.capacity.into(),
                        density(&fluid),
                        *previous,
                    ));
                }
            }
        }
    }
    if let Some(step) = previous {
        selector = format!("bc_physics_mass={step}");
    }
    if let Some(p) = physics::lookup(&id, &selector) {
        lines.push(format!(
            "{}: {:.2} kpg",
            if aim.zh { "质量" } else { "Mass" },
            p.mass
        ));
        if aim.details {
            lines.push(format!(
                "V={} μ={} e={} fragile={}",
                p.volume, p.friction, p.restitution, p.fragile
            ));
            if let Some(i) = p.inertia {
                lines.push(format!("I={i:?}"));
            }
        }
    }
    Some(lines)
}
