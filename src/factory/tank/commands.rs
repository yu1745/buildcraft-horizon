//! `bc tank ...`: what the acceptance script reads the tanks by, and the 100-tank load it runs
//! through the same column handler a pipe or a bucket reaches.
//!
//! | command | what it does |
//! | --- | --- |
//! | `bc tank info <pos>` | the local tank, the column it is in, its comparator level and owner |
//! | `bc tank stress <pos> <columns> <ticks>` | ten-tank columns at `pos + 2i`, each filling and draining 2 000 mB a tick through the fluid capability |
//! | `bc tank stress` | the last stress run's numbers |

use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::factory::tank;
use crate::fluid::store;
use crate::util::{self, Pos};

type Answer = Result<String, String>;

struct Stress {
    dimension: String,
    columns: Vec<(Pos, Pos)>,
    ticks: u32,
    elapsed: u32,
    moved_in: u64,
    moved_out: u64,
}

static STRESS: LazyLock<Mutex<Option<Stress>>> = LazyLock::new(|| Mutex::new(None));
static REPORT: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn stress_reset() {
    *lock(&STRESS) = None;
    lock(&REPORT).clear();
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

fn info(host: &mut dyn ServerHost, pos: Pos) -> Answer {
    let dimension = host.dimension().to_owned();
    let level = host.level(&dimension).ok_or("no level")?;
    if level.block(&*host, pos) != Some(tank::block()) {
        return Err(format!("no tank at {pos:?}"));
    }
    let (fluid, amount, capacity) = tank::local(host, pos).ok_or("no tank there")?;
    let (members, slots, _) = tank::column(host, pos).ok_or("no tank there")?;
    let total: u64 = slots.iter().map(|slot| slot.amount).sum();
    let total_capacity: u64 = slots.iter().map(|slot| slot.capacity).sum();
    let column_fluid = slots.iter().find_map(|slot| slot.fluid.as_ref());
    let joined = util::property(host, level, pos, "joined_below").unwrap_or_else(|| "?".to_owned());
    let light = util::property(host, level, pos, "light").unwrap_or_else(|| "?".to_owned());
    let owner = host
        .block_entity(level, pos)
        .and_then(|entity| entity.data(&*host))
        .and_then(|data| match data.get(&"Owner".into()) {
            Some(Tag::String(name)) => name.to_string().ok(),
            _ => None,
        })
        .unwrap_or_default();
    Ok(format!(
        "local={}:{amount}/{capacity} column={}:{total}/{total_capacity} members={} joined_below={joined} signal={} light={light} owner={owner:?}",
        fluid.as_ref().map_or("empty".to_owned(), |fluid| fluid.fluid.0.clone()),
        column_fluid.map_or("empty".to_owned(), |fluid| fluid.fluid.0.clone()),
        members.len(),
        tank::signal(&dimension, pos),
    ))
}

fn start(host: &mut dyn ServerHost, pos: Pos, columns: i32, ticks: i32) -> Answer {
    let dimension = host.dimension().to_owned();
    let level = host.level(&dimension).ok_or("no level")?;
    let columns = columns.clamp(1, 64);
    let ticks = ticks.clamp(1, 72_000);
    let mut found = Vec::new();
    for index in 0..columns {
        let bottom = [pos[0] + index * 2, pos[1], pos[2]];
        if level.block(&*host, bottom) != Some(tank::block()) {
            return Err(format!("no tank at {bottom:?}"));
        }
        let mut top = bottom;
        let mut steps = 0;
        while steps < 512 && level.block(&*host, [top[0], top[1] + 1, top[2]]) == Some(tank::block()) {
            top[1] += 1;
            steps += 1;
        }
        found.push((bottom, top));
    }
    *lock(&STRESS) = Some(Stress {
        dimension,
        columns: found,
        ticks: ticks as u32,
        elapsed: 0,
        moved_in: 0,
        moved_out: 0,
    });
    Ok(format!("stress started columns={columns} ticks={ticks}"))
}

fn water(host: &mut dyn ServerHost) -> Option<FluidResource> {
    let fluid = store::FluidId::new("minecraft:water");
    store::resource_of(host, &store::GameStack { fluid, components: None, amount: 1 })
}

/// One tick of the stress run, through `LevelRef::capability` (the same handler a pipe or a bucket
/// reaches). The lock is not held while the host runs.
pub fn stress_tick(host: &mut dyn ServerHost, level: LevelRef, dimension: &str) {
    let Some(mut state) = lock(&STRESS).take() else { return };
    if state.dimension != dimension {
        *lock(&STRESS) = Some(state);
        return;
    }
    for (bottom, top) in &state.columns {
        let Some(bottom_handler) = level.capability(host, &FLUIDS, *bottom, None) else { continue };
        let held = bottom_handler.resource(host, 0);
        let amount = u64::from(bottom_handler.amount(host, 0));
        let resource = held.clone().or_else(|| water(host));
        let Some(resource) = resource else { continue };
        let capacity = u64::from(bottom_handler.capacity(host, 0, &resource));
        let fill = amount.saturating_mul(4) < capacity.saturating_mul(3);
        if fill {
            let went = host
                .transaction(|host, tx| Ok::<u32, ()>(bottom_handler.insert_any(host, tx, &resource, 2_000)))
                .unwrap_or(0);
            state.moved_in += u64::from(went);
        } else {
            let Some(top_handler) = level.capability(host, &FLUIDS, *top, None) else { continue };
            let Some(held) = top_handler.resource(host, 0) else { continue };
            let came = host
                .transaction(|host, tx| Ok::<u32, ()>(top_handler.extract_any(host, tx, &held, 2_000)))
                .unwrap_or(0);
            state.moved_out += u64::from(came);
        }
    }
    state.elapsed += 1;
    if state.elapsed >= state.ticks {
        *lock(&REPORT) = format!(
            "done ticks={} columns={} moved_in={} moved_out={}",
            state.elapsed,
            state.columns.len(),
            state.moved_in,
            state.moved_out
        );
    } else {
        *lock(&STRESS) = Some(state);
    }
}

fn stress_report() -> String {
    let status = match &*lock(&STRESS) {
        Some(state) => format!(
            "running ticks={}/{} columns={} moved_in={} moved_out={}",
            state.elapsed,
            state.ticks,
            state.columns.len(),
            state.moved_in,
            state.moved_out
        ),
        None => "running=none".to_owned(),
    };
    let done = lock(&REPORT).clone();
    if done.is_empty() { status } else { format!("{done} ({status})") }
}

pub fn usages() -> [&'static str; 3] {
    [
        "bc tank info <pos:block_pos>",
        "bc tank stress <pos:block_pos> <columns:integer> <ticks:integer>",
        "bc tank stress",
    ]
}

pub fn run(host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
    let Some(what) = event.command.literals.get(2).map(String::as_str) else { return Flow::Continue };
    let answer: Answer = match what {
        "info" => block_pos(event.command.argument("pos")).and_then(|pos| info(host, pos)),
        "stress" => match event.command.argument("pos") {
            Some(_) => (|| -> Answer {
                let pos = block_pos(event.command.argument("pos"))?;
                let columns = integer(event.command.argument("columns"))?;
                let ticks = integer(event.command.argument("ticks"))?;
                start(host, pos, columns, ticks)
            })(),
            None => Ok(stress_report()),
        },
        _ => return Flow::Continue,
    };
    let line = match answer {
        Ok(line) => format!("bc tank {what}: {line}"),
        Err(error) => format!("bc tank {what}: {error}"),
    };
    let _ = host.commands().feedback(Text::literal(&line));
    Flow::Cancel
}

