//! `bc ...`: the typed server commands the acceptance script (`tests/slice1.py`) drives the slice
//! through and reads it by. Nothing here is needed for play: a player never has to type them.

use std::fmt::Write as _;
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::energy;
use crate::core::{data, map_location};
use crate::gui;
use crate::transport;
use crate::util::{self, Pos};

type Answer = Result<String, String>;

fn side(word: &str) -> Result<u8, String> {
    util::direction(word).map(|side| side as u8).ok_or_else(|| format!("side must be one of {}", util::SIDES.join(", ")))
}

fn block_pos(value: Option<&CommandArgumentValue>) -> Result<Pos, String> {
    match value {
        Some(CommandArgumentValue::BlockPos(pos)) => Ok(*pos),
        _ => Err("a block position is wanted".into()),
    }
}

fn integer(value: Option<&CommandArgumentValue>) -> Result<i32, String> {
    match value {
        Some(CommandArgumentValue::Integer(value)) => Ok(*value),
        _ => Err("an integer is wanted".into()),
    }
}

fn word<'a>(value: Option<&'a CommandArgumentValue>) -> Result<&'a str, String> {
    match value {
        Some(CommandArgumentValue::String(value)) => Ok(value),
        _ => Err("a word is wanted".into()),
    }
}

fn item(value: Option<&CommandArgumentValue>) -> Result<ItemStack, String> {
    match value {
        Some(CommandArgumentValue::Item(stack)) => Ok(stack.clone()),
        _ => Err("an item is wanted".into()),
    }
}

/// The host's own clock: the average and the worst of the last 100 server ticks.
fn tick_clock(host: &dyn ServerHost) -> String {
    let (rate, mean) = host.tick_stats();
    let mut times = host.tick_times();
    times.sort_unstable();
    let at = |share: usize| times.get(times.len() * share / 100).map_or(0.0, |nanos| *nanos as f64 / 1e6);
    format!("tps={rate:.1} mspt={mean:.2} tick_p95_ms={:.2} tick_max_ms={:.2}", at(95), at(99))
}

/// What the server holds for the pipe at `pos`: its kind, its connections and its items.
fn probe(host: &mut dyn ServerHost, pos: Pos) -> Answer {
    let name = host.dimension();
    let level = host.level(name).ok_or("no level")?;
    let state = level.block_state(host, pos).ok_or("no block there")?;
    let states = host.block_states();
    let kind = state.property(&states, "kind").ok().flatten().unwrap_or_default();
    let mask = transport::mask_of(|key| state.property(&states, key).ok().flatten().map(str::to_owned));
    let name = name.to_owned();
    let mut sides = String::new();
    for side in 0..6 {
        // Each side: joined or not, the neighbour, and whether the container tag holds it.
        let around = std::array::from_fn::<i32, 3, _>(|axis| pos[axis] + util::NORMAL[side][axis]);
        let neighbour = level.block_state(host, around).map_or_else(|| "?[tag?]".to_owned(), |state| {
            let tagged = match host.block_in_tag(state.block(), transport::INVENTORIES) {
                Some(true) => 'Y',
                Some(false) => 'N',
                None => '?',
            };
            let name = states.name(state.block()).unwrap_or("?");
            format!("{name}[tag{tagged}]")
        });
        let _ = write!(
            sides,
            "{}{}:{neighbour} ",
            util::SIDES[side],
            if mask >> side & 1 != 0 { '+' } else { '-' }
        );
    }
    let items = transport::pipe_items(&name, pos).unwrap_or_default();
    let mut listed = String::new();
    for (count, item) in &items {
        let _ = write!(
            listed,
            "[{count} side={} {} colour={} speed={:.3} t={}..{}] ",
            util::SIDES[item.side as usize],
            if item.to_center { "to-centre" } else { "to-side" },
            item.colour.map_or(-1_i16, i16::from),
            item.speed,
            item.started,
            item.finishes
        );
    }
    Ok(format!("kind={kind} conn=[{sides}]items={} {listed}", items.len()))
}

/// What the server holds for the engine at `pos` in `level`.
fn engine_line(host: &mut dyn ServerHost, level: LevelRef, name: &str, pos: Pos) -> Answer {
    let (kind, _) = energy::placed(&*host, level, pos).ok_or("no engine there")?;
    let entity = host.block_entity(level, pos).ok_or("no engine there")?;
    let view = energy::view(host, level, name, pos).ok_or("no engine there")?;
    let mut line = format!(
        "type={kind} facing={} heat={:.4} power={} output={} progress={:.3} part={} pumping={} stage={} burn={}/{} paid={:.4} active={}/{} ticks={} gen={} pushed={} signal={} manual={} penalty={} pending={:.4} blocked={} owner={:?} frozen={} biome={:.3}",
        util::SIDES[view.facing],
        view.engine.heat,
        view.engine.power,
        view.engine.output,
        view.engine.progress,
        view.engine.part,
        u8::from(view.engine.pumping),
        view.engine.stage as i32,
        view.engine.burn_time,
        view.engine.total_burn_time,
        view.engine.paid_ticks,
        view.engine.active_power,
        view.engine.active_heat,
        view.engine.stats.ticks,
        view.engine.stats.generated,
        view.engine.stats.pushed,
        u8::from(level.has_neighbor_signal(host, pos)),
        u8::from(view.manual),
        view.engine.penalty_cooling,
        view.engine.residue_mb,
        u8::from(view.engine.residue_blocked),
        Some(view.owner.clone()),
        u8::from(energy::is_frozen(name, pos)),
        view.biome,
    );
    if kind == "stone" {
        let fuel = entity.item_slot(host, 0).ok().flatten().map_or("none".to_owned(), |stack| format!("{:?}x{}", stack.item(), stack.count()));
        let _ = write!(line, " fuel={fuel}");
    }
    if kind == "iron" {
        let [fuel, coolant, residue] = energy::tank_levels(host, pos);
        let _ = write!(line, " fuel={}:{} coolant={}:{} residue={}:{}", fuel.0, fuel.1, coolant.0, coolant.1, residue.0, residue.1);
    }
    if kind == "fe" {
        let _ = write!(line, " fe={} index={}", view.engine.current_fe, view.engine.output_index);
    }
    if kind == "creative" {
        let _ = write!(line, " index={}", view.engine.output_index);
    }
    Ok(line)
}

/// The first face of `pos` that answers `ENERGY` with a buffer, or the centre's.
fn energy_face(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<Capability<dyn EnergyHandler>> {
    level.capability(host, &ENERGY, pos, None).or_else(|| {
        (0..6).find_map(|side| level.capability(host, &ENERGY, pos, Some(Direction::ALL[side])))
    })
}

/// `bc mj <pos>`: both views of a block's energy, and the dynamo's own numbers when it is one.
fn mj_line(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Answer {
    let states = host.block_states();
    let state = level.block_state(&*host, pos).ok_or("no block there")?;
    let name = states.name(state.block()).map_err(|error| format!("{error:?}"))?.to_owned();
    let mj = level.capability(host, &energy::MJ, pos, None);
    let fe = energy_face(host, level, pos);
    let mut line = format!("block={name} pos={pos:?}");
    match &mj {
        Some(handler) => line.push_str(&format!(" mj={}/{}", handler.amount(host), handler.capacity(host))),
        None => line.push_str(" mj=none"),
    }
    match &fe {
        Some(handler) => line.push_str(&format!(" fe={}/{}", handler.amount(host), handler.capacity(host))),
        None => line.push_str(" fe=none"),
    }
    if name == energy::dynamo_block::BLOCK {
        line.push_str(&format!(
            " facing={} mj_nbt={} fe_nbt={} rate={} heat={:.2} stage={:?} output={}",
            energy::dynamo_block::facing_of(&*host, level, pos).map_or("?".to_owned(), |side| util::SIDES[side].to_owned()),
            energy::dynamo_block::mj_stored(host, level, pos).unwrap_or(-1),
            energy::dynamo_block::fe_stored(host, level, pos).unwrap_or(-1),
            energy::dynamo_block::rate_at(host, level, pos).unwrap_or(-1),
            energy::dynamo_block::heat_at(host, level, pos).unwrap_or(0.0),
            energy::dynamo_block::stage_at(host, level, pos),
            energy::dynamo_block::output_at(host, level, pos).unwrap_or(-1),
        ));
    }
    Ok(line)
}

/// `bc dynamo <pos>`: one line of the dynamo's simulation.
fn dynamo_line(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Answer {
    if !energy::dynamo_block::is_dynamo(&*host, level, pos) {
        return Err("no dynamo there".into());
    }
    let entity = host.block_entity(level, pos).ok_or("no dynamo there")?;
    let nbt = entity.data(&*host).ok_or("no dynamo data")?;
    Ok(format!(
        "facing={} mj={} fe={} rate={} fe_rate={} heat={:.2} stage={:?} output={} progress={:.3} part={} pumping={} powered={} ticks={}",
        energy::dynamo_block::facing_of(&*host, level, pos).map_or("?".to_owned(), |side| util::SIDES[side].to_owned()),
        energy::dynamo_block::mj_stored(host, level, pos).unwrap_or(0),
        util::int(&nbt, "currentFE"),
        util::long(&nbt, "Rate"),
        util::long(&nbt, "Rate") / crate::mj::MICRO_PER_FE,
        util::double(&nbt, "heat").unwrap_or(0.0),
        energy::dynamo_block::stage_at(host, level, pos),
        util::long(&nbt, "Output"),
        util::float(&nbt, "progress"),
        util::int(&nbt, "progressPart"),
        util::byte(&nbt, "Pumping") != 0,
        util::byte(&nbt, "Redstone") != 0,
        util::long(&nbt, "Ticks"),
    ))
}

/// Writes a dynamo's or converter's stored energy, for the acceptance script.
fn mj_store(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, what: &str, amount: i64) -> Answer {
    let entity = host.block_entity(level, pos).ok_or("no block entity there")?;
    let name = host
        .block_states()
        .name(level.block_state(&*host, pos).ok_or("no block there")?.block())
        .map_err(|error| format!("{error:?}"))?
        .to_owned();
    let data = match (name.as_str(), what) {
        (energy::dynamo_block::BLOCK, "mj") => Compound::from([(
            "mj".into(),
            Tag::Compound(Compound::from([("stored".into(), Tag::Long(amount.clamp(0, energy::dynamo::MAX_MJ)))])),
        )]),
        (energy::dynamo_block::BLOCK, "fe") => {
            Compound::from([("currentFE".into(), Tag::Int(amount.clamp(0, i64::from(energy::dynamo::MAX_FE)) as i32))])
        }
        (crate::compat::BLOCK, "mj") => {
            let fe = amount.max(0).div_euclid(crate::mj::MICRO_PER_FE);
            Compound::from([("energy".into(), Tag::Int(fe.clamp(0, i64::from(crate::compat::CAPACITY_FE)) as i32))])
        }
        (crate::compat::BLOCK, "fe") => {
            Compound::from([("energy".into(), Tag::Int(amount.clamp(0, i64::from(crate::compat::CAPACITY_FE)) as i32))])
        }
        _ => return Err(format!("{name} has no {what} store for this command")),
    };
    entity.merge_data(host, data).map_err(|error| format!("{error:?}"))?;
    gui::menu::reloaded(host, level, pos);
    Ok(format!("stored {what} at {pos:?}"))
}

/// The acting player's held map location, as BCCE's item saved it.
fn map_line(host: &mut dyn ServerHost) -> Answer {
    let player = host.players().acting_player().ok_or("no acting player")?;
    let living = host.living(player.entity()).ok_or("the player is not a living entity")?;
    let stack = living.hand_item(&*host, Hand::Main).ok_or("nothing in the main hand")?;
    let kind = map_location::kind(&stack);
    let tag = data::custom_data(&stack);
    let name = match kind {
        map_location::Kind::Clean => "clean",
        map_location::Kind::Spot => "spot",
        map_location::Kind::Area => "area",
        map_location::Kind::Path => "path",
        map_location::Kind::Zone => "zone",
        map_location::Kind::PathRepeating => "path_repeating",
    };
    let line = match kind {
        map_location::Kind::Area => format!(
            "kind={name} min=[{},{},{}] max=[{},{},{}]",
            data::int(&tag, "xMin"),
            data::int(&tag, "yMin"),
            data::int(&tag, "zMin"),
            data::int(&tag, "xMax"),
            data::int(&tag, "yMax"),
            data::int(&tag, "zMax"),
        ),
        map_location::Kind::Path | map_location::Kind::PathRepeating => {
            let count = match tag.get(&"path".into()) {
                Some(Tag::List(path)) => path.len(),
                _ => 0,
            };
            format!("kind={name} path_len={count}")
        }
        _ => format!("kind={name}"),
    };
    Ok(line)
}

/// The last profile asked for, to read its report.
static PROFILING: LazyLock<Mutex<Option<ProfileHandle>>> = LazyLock::new(|| Mutex::new(None));

/// `bc ...`: every usage registered below.
pub fn run(host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
    if event.command.literals.first().map(String::as_str) != Some("bc") {
        return Flow::Continue;
    }
    let Some(what) = event.command.literals.get(1).map(String::as_str) else {
        return Flow::Continue;
    };
    let argument = |name: &str| event.command.argument(name);
    let level = |host: &mut dyn ServerHost| -> Result<LevelRef, String> {
        let name = event.command.dimension.id(host).ok_or("no level")?;
        host.level(&name).ok_or_else(|| "no level".to_owned())
    };
    let answer: Answer = match what {
        "stats" => Ok(format!("{} | {}", transport::stats(), tick_clock(host))),
        "perf" => match argument("ticks") {
            // A profile of the mod's own hooks over `ticks` server ticks.
            Some(ticks) => integer(Some(ticks)).and_then(|ticks| {
                let ticks = ticks.clamp(1, 72000) as u32;
                host.profiler_start(ProfileScope::new(ProfileLevel::Basic, ticks, Some("buildcraft".to_owned())))
                    .map(|handle| {
                        *PROFILING.lock().unwrap() = Some(handle);
                        format!("profiling {ticks} ticks")
                    })
                    .map_err(|error| format!("{error:?}"))
            }),
            // Asked with none: the report of the last one.
            None => {
                let report = PROFILING.lock().unwrap().and_then(|handle| host.profiler_report(handle));
                let Some(report) = report else {
                    return command_answer(host, what, Err("no profile: bc perf <ticks> first".into()));
                };
                let mut lines = Vec::new();
                for cost in &report.mods {
                    lines.push(format!(
                        "{} calls={} total_ms={:.2} mean_us={:.1}",
                        cost.hook,
                        cost.calls,
                        cost.nanos as f64 / 1e6,
                        if cost.calls > 0 { cost.nanos as f64 / 1e3 / cost.calls as f64 } else { 0.0 }
                    ));
                }
                Ok(format!("ticks={} running={} mods=[{}]", report.ticks, report.running, lines.join("; ")))
            }
        },
        "inject" => (|| -> Answer {
            let pos = block_pos(argument("pos"))?;
            let side = side(word(argument("side"))?)?;
            let count = integer(argument("count"))?;
            let stack = transport::sim::Stack::with_count(&item(argument("item"))?, count.max(1) as u32)
                .ok_or("count must be above zero")?;
            let speed = match argument("speed") {
                Some(CommandArgumentValue::Integer(permille)) => *permille as f32 / 1000.0,
                _ => return Err("a speed in thousandths is wanted".into()),
            };
            let level = level(host)?;
            transport::inject(host, level, pos, side, stack, speed)
                .map(|items| format!("injected {items} into {pos:?} from {}", util::SIDES[side as usize]))
        })(),
        "probe" => block_pos(argument("pos")).and_then(|pos| probe(host, pos)),
        "pipe" => match event.command.literals.get(2).map(String::as_str) {
            Some("filter") => (|| -> Answer {
                let pos = block_pos(argument("pos"))?;
                let slot = integer(argument("slot"))?;
                let stack = item(argument("item"))?;
                let level = level(host)?;
                let mut state = transport::debug_state(host, level, pos).ok_or("no pipe there")?;
                let slot = slot.clamp(0, state.filters.len().saturating_sub(1) as i32) as usize;
                state.filters[slot] = transport::sim::Stack::with_count(&stack, 1);
                state.valid = state.filters.iter().any(Option::is_some);
                transport::debug_store(host, level, pos, &state).then(|| format!("filter {slot} set")).ok_or_else(|| "the pipe refused the write".into())
            })(),
            Some("mode") => (|| -> Answer {
                let pos = block_pos(argument("pos"))?;
                let mode = word(argument("mode"))?;
                let mode = match mode {
                    "whitelist" => transport::sim::FilterMode::WhiteList,
                    "blacklist" => transport::sim::FilterMode::BlackList,
                    "roundrobin" => transport::sim::FilterMode::RoundRobin,
                    "blocking" => transport::sim::FilterMode::RoundRobinBlocking,
                    _ => return Err("mode must be whitelist, blacklist, roundrobin or blocking".into()),
                };
                let level = level(host)?;
                let mut state = transport::debug_state(host, level, pos).ok_or("no pipe there")?;
                state.mode = mode;
                transport::debug_store(host, level, pos, &state).then(|| format!("mode {}", mode.index())).ok_or_else(|| "the pipe refused the write".into())
            })(),
            Some("preset") => (|| -> Answer {
                let pos = block_pos(argument("pos"))?;
                let slot = integer(argument("slot"))?.clamp(0, 3) as usize;
                let level = level(host)?;
                let name = level.dimension().id(&*host).ok_or("no level")?.to_owned();
                let activated = transport::activate_preset(&name, pos, slot);
                activated.then(|| format!("preset {slot} active")).ok_or_else(|| "no pipe there".into())
            })(),
            Some("paint") => (|| -> Answer {
                let pos = block_pos(argument("pos"))?;
                let colour = word(argument("colour"))?;
                let level = level(host)?;
                let mut state = transport::debug_state(host, level, pos).ok_or("no pipe there")?;
                state.paint = if colour == "none" {
                    None
                } else {
                    Some(crate::core::items::DYES.iter().position(|dye| *dye == colour).ok_or("not a dye")? as u8)
                };
                transport::debug_store(host, level, pos, &state).then(|| format!("paint {colour}")).ok_or_else(|| "the pipe refused the write".into())
            })(),
            Some("colour") => (|| -> Answer {
                let pos = block_pos(argument("pos"))?;
                let colour = word(argument("colour"))?;
                let level = level(host)?;
                let mut state = transport::debug_state(host, level, pos).ok_or("no pipe there")?;
                state.colour = if colour == "none" {
                    0
                } else {
                    crate::core::items::DYES.iter().position(|dye| *dye == colour).ok_or("not a dye")? as u8
                };
                transport::debug_store(host, level, pos, &state).then(|| format!("colour {colour}")).ok_or_else(|| "the pipe refused the write".into())
            })(),
            Some("presetcolour") => (|| -> Answer {
                let pos = block_pos(argument("pos"))?;
                let slot = integer(argument("slot"))?.clamp(0, 3) as usize;
                let colour = word(argument("colour"))?;
                let level = level(host)?;
                let mut state = transport::debug_state(host, level, pos).ok_or("no pipe there")?;
                state.slot_colours[slot] = if colour == "none" {
                    None
                } else {
                    Some(crate::core::items::DYES.iter().position(|dye| *dye == colour).ok_or("not a dye")? as u8)
                };
                transport::debug_store(host, level, pos, &state).then(|| format!("preset {slot} colour {colour}")).ok_or_else(|| "the pipe refused the write".into())
            })(),
            Some("power") => (|| -> Answer {
                let pos = block_pos(argument("pos"))?;
                let micro = integer(argument("micro"))?;
                let level = level(host)?;
                let left = transport::power_any(host, level, pos, i64::from(micro));
                Ok(format!("power {} left {left}", i64::from(micro) - left))
            })(),
            Some("dir") => (|| -> Answer {
                let pos = block_pos(argument("pos"))?;
                let side = side(word(argument("side"))?)?;
                let level = level(host)?;
                let mut state = transport::debug_state(host, level, pos).ok_or("no pipe there")?;
                state.dir = side as i8;
                transport::debug_store(host, level, pos, &state).then(|| format!("dir {side}")).ok_or_else(|| "the pipe refused the write".into())
            })(),
            _ => block_pos(argument("pos")).and_then(|pos| {
                let level = level(host)?;
                let state = transport::debug_state(host, level, pos).ok_or("no pipe there")?;
                let filters: Vec<String> = state.filters.iter().enumerate().filter_map(|(slot, filter)| filter.as_ref().map(|stack| format!("{slot}:{:?}x{}", stack.item(), stack.count()))).collect();
                Ok(format!(
                    "kind={} dir={} colour={} paint={:?} mode={} current={} valid={} active={} filters=[{}] presets={:?}",
                    state.kind,
                    state.dir,
                    state.colour,
                    state.paint,
                    state.mode.index(),
                    state.current,
                    state.valid,
                    state.active,
                    filters.join(","),
                    state.slot_colours
                ))
            }),
        },
        "trace" => Ok(format!("{}{}", transport::trace().join(" | "), transport::plug::drop_trace())),
        "engine" => (|| {
            let name = event.command.dimension.id(&*host).ok_or("no level")?;
            let level = host.level(&name).ok_or("no level")?;
            let pos = block_pos(argument("pos"))?;
            engine_line(host, level, &name, pos)
        })(),
        "engine_tank" => (|| -> Answer {
            let pos = block_pos(argument("pos"))?;
            let index = integer(argument("index"))?.max(0) as usize;
            let fluid = word(argument("fluid"))?.to_owned();
            let fluid = match fluid.as_str() {
                "empty" | "-" => "minecraft:empty".to_owned(),
                "water" => "minecraft:water".to_owned(),
                name if name.contains(':') => name.to_owned(),
                name if crate::fluid::table::FLUIDS.iter().any(|known| known.name() == name) => {
                    format!("buildcraftenergy:{name}")
                }
                name => name.to_owned(),
            };
            let amount = integer(argument("amount"))?;
            energy::set_tank(host, pos, index, &fluid, amount).then_some("tank set".to_owned()).ok_or_else(|| "no such tank".to_owned())
        })(),
        "distiller" => match event.command.literals.get(2).map(String::as_str) {
            Some("tank") => (|| -> Answer {
                let pos = block_pos(argument("pos"))?;
                let tank = word(argument("name"))?;
                let fluid = word(argument("fluid"))?;
                let amount = integer(argument("amount"))?.max(0) as u64;
                crate::factory::distiller::debug_set_tank(host, pos, tank, fluid, amount)
                    .map(|()| "tank set".to_owned())
                    .ok_or_else(|| "no distiller or tank there".to_owned())
            })(),
            Some("energy") => (|| -> Answer {
                let pos = block_pos(argument("pos"))?;
                let micro = i64::from(integer(argument("micro"))?);
                crate::factory::distiller::debug_set_energy(host, pos, micro)
                    .map(|()| "energy set".to_owned())
                    .ok_or_else(|| "no distiller there".to_owned())
            })(),
            Some("unloads") => (|| -> Answer {
                let pos = block_pos(argument("pos"))?;
                Ok(format!("unloads={}", crate::factory::distiller::debug_unloads(host, pos)))
            })(),
            Some("click") => Ok(crate::factory::distiller::debug_last_click()),
            _ => (|| -> Answer {
                let pos = block_pos(argument("pos"))?;
                crate::factory::distiller::debug_line(host, pos).ok_or_else(|| "no distiller there".to_owned())
            })(),
        },
        "boom" => (|| -> Answer {
            let pos = block_pos(argument("pos"))?;
            let radius = integer(argument("radius"))? as f32;
            let level = level(host)?;
            let [x, y, z] = pos.map(|value| f64::from(value) + 0.5);
            level
                .explode(
                    host,
                    None,
                    [x, y, z],
                    radius,
                    false,
                    ExplosionInteraction::Block,
                    ExplosionSettings {
                        calculator: Some(ExplosionCalculator { explodes_blocks: true, damages_entities: true, knockback_multiplier: None, immune_blocks: None }),
                        ..ExplosionSettings::default()
                    },
                )
                .map_err(|error| format!("{error:?}"))?;
            Ok("boomed".to_owned())
        })(),
        "freeze" => block_pos(argument("pos")).map(|pos| {
            let name = host.dimension();
            energy::set_frozen(name, pos, !energy::is_frozen(name, pos));
            format!("{pos:?} {}", if energy::is_frozen(name, pos) { "frozen" } else { "running" })
        }),
        "marker" => match event.command.literals.get(2).map(String::as_str) {
            Some("line") => (|| -> Answer {
                let pos = block_pos(argument("pos"))?;
                let step = [
                    integer(argument("dx"))?,
                    integer(argument("dy"))?,
                    integer(argument("dz"))?,
                ];
                let count = integer(argument("count"))?;
                let level = level(host)?;
                Ok(format!("{} markers", crate::core::marker::debug_path_line(host, level, pos, step, count)))
            })(),
            Some("possible") => block_pos(argument("pos")).map(|pos| {
                format!("{:?}", crate::core::marker::possible(&*host, pos))
            }),
            _ => block_pos(argument("pos")).map(|pos| crate::core::marker::describe_marker(&*host, pos)),
        },
        "volume" => match event.command.literals.get(2).map(String::as_str) {
            Some("addon") => block_pos(argument("pos")).and_then(|pos| {
                crate::core::marker::attach_test_addon(host, pos).map(|slot| format!("attached test addon at slot {slot}"))
            }),
            Some("lock") => (|| -> Answer {
                let pos = block_pos(argument("pos"))?;
                let cause = block_pos(argument("cause"))?;
                let level = level(host)?;
                crate::core::marker::add_resize_lock(host, level, pos, cause).map(|()| "locked".into())
            })(),
            Some("click") => block_pos(argument("pos")).and_then(|pos| {
                crate::core::marker::click_addon(host, pos).map(|()| "clicked".into())
            }),
            Some("connector") => {
                (|| -> Answer {
                    let player = host.players().acting_player().ok_or("no acting player")?;
                    Ok(format!("used={}", crate::core::marker::connector_use(host, player)))
                })()
            }
            Some("probe") => {
                (|| -> Answer {
                    let player = host.players().acting_player().ok_or("no acting player")?;
                    crate::core::marker::probe_boxes(&*host, player).ok_or_else(|| "no look".to_owned())
                })()
            }
            Some("uses") => Ok(format!("connector uses={}", crate::core::marker::connector_uses())),
            Some("last") => Ok(crate::core::marker::last_use()),
            _ => Ok(crate::core::marker::describe_boxes(&*host)),
        },
        "map" => map_line(host),
        // The advancement criteria the game told the mod about, and the acting player's saved
        // progress: a code trigger is written through `player.set_advancements`, which replaces
        // the whole progress map without firing a criterion-progress event.
        "advancement" => {
            let events = crate::core::marker::advancements();
            let saved = host
                .players()
                .acting_player()
                .and_then(|player| player.advancements(&*host))
                .unwrap_or_default();
            Ok(format!("{events} saved={saved}"))
        }
        "chunk" => match event.command.literals.get(2).map(String::as_str) {
            Some("list") => Ok(crate::chunkload::describe(host.dimension())),
            Some("orphan") => (|| -> Answer {
                let x = integer(argument("x"))?;
                let z = integer(argument("z"))?;
                let level = level(host)?;
                let dimension = host.dimension().to_owned();
                Ok(format!("orphan [{};{}] forced={}", x, z, crate::chunkload::debug_orphan(host, level, &dimension, [x, z])))
            })(),
            _ => block_pos(argument("pos")).and_then(|pos| {
                let level = level(host)?;
                crate::chunkload::probe_ticks(&*host, level, pos)
                    .map(|ticks| format!("ticks={ticks} chunk=[{},{}]", pos[0] >> 4, pos[2] >> 4))
                    .ok_or_else(|| "no chunk probe there".into())
            }),
        },
        // A pipe's parts: what it holds, and the tools that change it as a click would.
        what @ ("plug" | "wire" | "emit" | "signal" | "input" | "aim" | "wrench") => {
            transport::plug::command(host, what, &argument)
        }
        "mj" => match event.command.literals.get(2).map(String::as_str) {
            None => (|| -> Answer {
                let pos = block_pos(argument("pos"))?;
                let level = level(host)?;
                mj_line(host, level, pos)
            })(),
            Some("set") => (|| -> Answer {
                let pos = block_pos(argument("pos"))?;
                let amount = i64::from(integer(argument("amount"))?);
                let level = level(host)?;
                mj_store(host, level, pos, "mj", amount)
            })(),
            Some("fe") => (|| -> Answer {
                let pos = block_pos(argument("pos"))?;
                let amount = i64::from(integer(argument("amount"))?);
                let level = level(host)?;
                mj_store(host, level, pos, "fe", amount)
            })(),
            Some("push") | Some("pull") | Some("offer") | Some("txn") => (|| -> Answer {
                let what = event.command.literals.get(2).map(String::as_str).unwrap_or("push");
                let pos = block_pos(argument("pos"))?;
                let side = side(word(argument("side"))?)?;
                let amount = i64::from(integer(argument("amount"))?);
                let level = level(host)?;
                let handler = level
                    .capability(host, &energy::MJ, pos, Some(Direction::ALL[side as usize]))
                    .ok_or("no MJ handler on that face")?;
                if what == "pull" {
                    let moved = host.transaction(|host, tx| Ok::<i64, ()>(handler.extract(host, tx, amount))).unwrap_or(0);
                    return Ok(format!("pull offered={amount} moved={moved}"));
                }
                let before = handler.amount(host);
                let mut accepted = 0;
                if what == "txn" || what == "offer" {
                    let _ = host.transaction(|host, tx| {
                        accepted = handler.insert(host, tx, amount);
                        Err::<(), ()>(())
                    });
                    let after = handler.amount(host);
                    return Ok(format!("{what} offered={amount} accepted={accepted} before={before} after={after}"));
                }
                let moved = host.transaction(|host, tx| Ok::<i64, ()>(handler.insert(host, tx, amount))).unwrap_or(0);
                Ok(format!("push offered={amount} accepted={moved} before={before} after={}", handler.amount(host)))
            })(),
            Some("push-fe") | Some("pull-fe") => (|| -> Answer {
                let what = event.command.literals.get(2).map(String::as_str).unwrap_or("push-fe");
                let pos = block_pos(argument("pos"))?;
                let side = side(word(argument("side"))?)?;
                let amount = u32::try_from(integer(argument("amount"))?.max(0)).unwrap_or(0);
                let level = level(host)?;
                let handler = level
                    .capability(host, &ENERGY, pos, Some(Direction::ALL[side as usize]))
                    .ok_or("no ENERGY handler on that face")?;
                let moved = if what == "pull-fe" {
                    host.transaction(|host, tx| Ok::<u32, ()>(handler.extract(host, tx, amount))).unwrap_or(0)
                } else {
                    host.transaction(|host, tx| Ok::<u32, ()>(handler.insert(host, tx, amount))).unwrap_or(0)
                };
                Ok(format!("{what} offered={amount} moved={moved}"))
            })(),
            Some(other) => Err(format!("bc mj: unknown subcommand {other}")),
        },
        "dynamo" => (|| -> Answer {
            let pos = block_pos(argument("pos"))?;
            let level = level(host)?;
            dynamo_line(host, level, pos)
        })(),
        "inv" => return crate::inventory::debug::run(host, event),
        "fluid" => return crate::fluid::commands::run(host, event),
        "tank" => return crate::factory::tank::commands::run(host, event),
        "statement" => return crate::statement::commands::run(host, event),
        _ => return Flow::Continue,
    };
    command_answer(host, what, answer)
}

/// Answers whoever ran the command, and says the command was handled.
fn command_answer(host: &mut dyn ServerHost, what: &str, answer: Answer) -> Flow {
    let line = answer.unwrap_or_else(|error| format!("bc {what}: {error}"));
    let _ = host.commands().feedback(Text::literal(&line));
    Flow::Cancel
}

/// Registers every usage (`Hooks::register_commands`). Operators only: they are a test's tools.
pub fn register(event: &mut RegisterCommandsEvent<'_>) {
    for usage in [
        "bc stats",
        "bc perf <ticks:integer>",
        "bc perf",
        "bc inject <pos:block_pos> <side:word> <count:integer> <item:item> <speed:integer>",
        "bc probe <pos:block_pos>",
        "bc pipe <pos:block_pos>",
        "bc pipe filter <pos:block_pos> <slot:integer> <item:item>",
        "bc pipe mode <pos:block_pos> <mode:word>",
        "bc pipe preset <pos:block_pos> <slot:integer>",
        "bc pipe paint <pos:block_pos> <colour:word>",
        "bc pipe colour <pos:block_pos> <colour:word>",
        "bc pipe presetcolour <pos:block_pos> <slot:integer> <colour:word>",
        "bc pipe power <pos:block_pos> <micro:integer>",
        "bc pipe dir <pos:block_pos> <side:word>",
        "bc trace",
        "bc engine <pos:block_pos>",
        "bc engine_tank <pos:block_pos> <index:integer> <fluid:word> <amount:integer>",
        "bc distiller <pos:block_pos>",
        "bc distiller tank <pos:block_pos> <name:word> <fluid:word> <amount:integer>",
        "bc distiller energy <pos:block_pos> <micro:integer>",
        "bc distiller unloads <pos:block_pos>",
        "bc distiller click",
        "bc boom <pos:block_pos> <radius:integer>",
        "bc mj <pos:block_pos>",
        "bc mj set <pos:block_pos> <amount:integer>",
        "bc mj fe <pos:block_pos> <amount:integer>",
        "bc mj push <pos:block_pos> <side:word> <amount:integer>",
        "bc mj pull <pos:block_pos> <side:word> <amount:integer>",
        "bc mj offer <pos:block_pos> <side:word> <amount:integer>",
        "bc mj txn <pos:block_pos> <side:word> <amount:integer>",
        "bc mj push-fe <pos:block_pos> <side:word> <amount:integer>",
        "bc mj pull-fe <pos:block_pos> <side:word> <amount:integer>",
        "bc dynamo <pos:block_pos>",
        "bc freeze <pos:block_pos>",
        "bc plug <pos:block_pos>",
        "bc plug <pos:block_pos> <side:word> <id:text>",
        "bc wire <pos:block_pos> <corner:integer> <colour:word>",
        "bc emit <pos:block_pos> <side:word> <colour:word> <on:word>",
        "bc signal <pos:block_pos> <side:word> <level:integer>",
        "bc input <pos:block_pos> <side:word>",
        "bc aim <pos:block_pos>",
        "bc wrench <pos:block_pos>",
        "bc marker <pos:block_pos>",
        "bc marker possible <pos:block_pos>",
        "bc marker line <pos:block_pos> <dx:integer> <dy:integer> <dz:integer> <count:integer>",
        "bc volume",
        "bc volume addon <pos:block_pos>",
        "bc volume lock <pos:block_pos> <cause:block_pos>",
        "bc volume click <pos:block_pos>",
        "bc volume connector",
        "bc volume probe",
        "bc volume uses",
        "bc volume last",
        "bc advancement",
        "bc map",
        "bc chunk <pos:block_pos>",
        "bc chunk list",
        "bc chunk orphan <x:integer> <z:integer>",
    ] {
        event.commands.push(Command::op(usage, 2));
    }
    for usage in crate::inventory::debug::usages() {
        event.commands.push(Command::op(usage, 2));
    }
    for usage in crate::fluid::commands::usages() {
        event.commands.push(Command::op(usage, 2));
    }
    for usage in crate::fluid::commands::alpha_usages() {
        event.commands.push(Command::op(usage, 2));
    }
    for usage in crate::factory::tank::commands::usages() {
        event.commands.push(Command::op(usage, 2));
    }
    for usage in crate::statement::commands::usages() {
        event.commands.push(Command::op(usage, 2));
    }
}
