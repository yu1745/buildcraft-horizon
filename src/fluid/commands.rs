//! `bc fluid ...`: the commands `tests/wp05.py` drives the fluid commons through and reads it by.
//! Nothing here is needed for play; every answer is one chat line. Operators only.
//!
//! | command | what it does |
//! | --- | --- |
//! | `bc fluid contents <pos>` | every tank of the machine there: fluid, amount and capacity, and whether the clients were told |
//! | `bc fluid set <pos> <fluid> <amount>` | writes the first tank directly (setup; not through a handler) |
//! | `bc fluid put <pos> <fluid> <amount>` | fills through the machine's own fluid handler, as a neighbour would |
//! | `bc fluid take <pos> <amount>` | drains through the handler |
//! | `bc fluid move <from> <fromside> <to> <toside> <max>` | `FluidUtilBC.move`: one face's handler into another's |
//! | `bc fluid abort <from> <fromside> <to> <toside> <max>` | the same move inside a transaction that is then thrown away: nothing may have moved |
//! | `bc fluid around <pos> <max>` | `pushFluidAround`: the machine's fluid into its neighbours |
//! | `bc fluid probe <pos> [side]` | what one face answers as a fluid handler: its slots, fluids and amounts |
//!
//! A fluid is named by its path in `buildcraftenergy` (`oil`, `oil_heat_1`) or `water`/`lava`; the
//! command arguments cannot carry a colon, so the namespace is implied.

use std::fmt::Write as _;

use mod_api::*;

use crate::fluid::{store, table, util};
use crate::util::{self as util_mod, Pos};

type Answer = Result<String, String>;

/// Every usage of `bc fluid`.
pub fn usages() -> [&'static str; 10] {
    [
        "bc fluid contents <pos:block_pos>",
        "bc fluid set <pos:block_pos> <fluid:word> <amount:integer>",
        "bc fluid put <pos:block_pos> <fluid:word> <amount:integer>",
        "bc fluid take <pos:block_pos> <amount:integer>",
        "bc fluid move <from:block_pos> <fromside:word> <to:block_pos> <toside:word> <max:integer>",
        "bc fluid abort <from:block_pos> <fromside:word> <to:block_pos> <toside:word> <max:integer>",
        "bc fluid around <pos:block_pos> <max:integer>",
        "bc fluid probe <pos:block_pos>",
        "bc fluid probe <pos:block_pos> <side:word>",
        "bc fluid bucket <fluid:word>",
    ]
}

/// Every usage of `bc fluid alpha`; its own literal, so the client's chat handler and the server's
/// command agree on the words.
pub fn alpha_usages() -> [&'static str; 2] {
    ["bc fluid alpha <mode:word>", "bc fluid alpha half|full"]
}

/// `/bc fluid alpha half|full`: how a client draws a fluid surface, from the sprite as it is or
/// from its half-alpha copy (`render::Alpha`). The client answers it itself (`render::client_chat`);
/// this is the server's half, so the command is accepted (and says what it means) where no client
/// is listening.
pub fn alpha(host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
    let Ok(mode) = word(event.command.argument("mode")) else {
        return Flow::Continue;
    };
    let line = match mode {
        "half" | "full" => format!("bc fluid alpha: {mode} is a client's choice; the client switches on its own"),
        _ => "bc fluid alpha: mode must be half or full".to_owned(),
    };
    let _ = host.commands().feedback(Text::literal(&line));
    Flow::Cancel
}

fn block_pos(value: Option<&CommandArgumentValue>) -> Result<Pos, String> {
    match value {
        Some(CommandArgumentValue::BlockPos(pos)) => Ok(*pos),
        _ => Err("a block position is wanted".into()),
    }
}

fn integer(value: Option<&CommandArgumentValue>) -> Result<i64, String> {
    match value {
        Some(CommandArgumentValue::Integer(value)) => Ok(i64::from(*value)),
        _ => Err("an integer is wanted".into()),
    }
}

fn word<'a>(value: Option<&'a CommandArgumentValue>) -> Result<&'a str, String> {
    match value {
        Some(CommandArgumentValue::String(value)) => Ok(value),
        _ => Err("a word is wanted".into()),
    }
}

fn side(name: &str) -> Result<usize, String> {
    util_mod::direction(name).map(|side| side as usize).ok_or_else(|| format!("side must be one of {}", util_mod::SIDES.join(", ")))
}

/// The fluid a short name stands for, as the game names it.
fn fluid(name: &str) -> String {
    if name == "water" || name == "lava" {
        format!("minecraft:{name}")
    } else {
        format!("{}:{name}", table::NS)
    }
}

fn stack_of(id: &str, amount: i64) -> store::GameStack {
    store::GameStack { fluid: store::FluidId::new(id), components: None, amount: amount.max(0) as u64 }
}

/// The declaration of the machine at `pos`, or why there is none.
fn machine(host: &mut dyn ServerHost, pos: Pos) -> Result<&'static store::MachineSpec, String> {
    let name = host.dimension();
    let level = host.level(name).ok_or("no level")?;
    store::here(host, level, pos).ok_or_else(|| format!("no fluid machine at {pos:?}"))
}

/// Every tank of the machine at `pos`, with what the clients were last told.
fn contents(host: &mut dyn ServerHost, pos: Pos) -> Answer {
    let spec = machine(host, pos)?;
    let held = store::contents(host, pos, spec);
    let mut out = String::new();
    for (index, tank) in spec.tanks.iter().enumerate() {
        let (fluid, amount) = &held[index];
        let _ = write!(
            out,
            "{}tank{}={}:{amount}/{}",
            if index == 0 { "" } else { " " },
            tank.name,
            fluid.as_ref().map_or("empty".to_owned(), |id| id.0.clone()),
            tank.capacity
        );
    }
    match store::told(host, pos) {
        Some(told) => {
            let _ = write!(out, " told={}", told.tanks.len());
        }
        None => out.push_str(" told=none"),
    }
    Ok(out)
}

fn set(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Answer {
    let pos = block_pos(event.command.argument("pos"))?;
    let fluid = fluid(word(event.command.argument("fluid"))?);
    let amount = integer(event.command.argument("amount"))?;
    if host.fluid_key(&fluid).is_none() {
        return Err(format!("no fluid {fluid}"));
    }
    let spec = machine(host, pos)?;
    store::edit(host, pos, spec, |tanks| match tanks.get_mut(0) {
        Some(tank) if amount > 0 => tank.set_fluid(Some(stack_of(&fluid, amount))),
        Some(tank) => tank.set_fluid(None),
        None => (),
    })
    .ok_or("the tanks could not be reached")?;
    contents(host, pos)
}

fn put(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Answer {
    let pos = block_pos(event.command.argument("pos"))?;
    let fluid = fluid(word(event.command.argument("fluid"))?);
    let amount = integer(event.command.argument("amount"))?;
    let name = host.dimension();
    let level = host.level(name).ok_or("no level")?;
    let handler = level.capability(host, &FLUIDS, pos, None).ok_or_else(|| format!("no fluid handler at {pos:?}"))?;
    let resource = store::resource_of(host, &stack_of(&fluid, 1)).ok_or_else(|| format!("no fluid {fluid}"))?;
    // A handler writes only inside a transaction; the command's own is opened here.
    let went = host
        .transaction(|host, tx| Ok::<u32, ()>(handler.insert_any(host, tx, &resource, amount.max(0) as u32)))
        .unwrap_or(0);
    Ok(format!("put={went} {}", contents(host, pos)?))
}

fn take(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Answer {
    let pos = block_pos(event.command.argument("pos"))?;
    let amount = integer(event.command.argument("amount"))?;
    let name = host.dimension();
    let level = host.level(name).ok_or("no level")?;
    let handler = level.capability(host, &FLUIDS, pos, None).ok_or_else(|| format!("no fluid handler at {pos:?}"))?;
    let Some(resource) = (0..handler.size(host)).find_map(|index| handler.resource(host, index)) else {
        return Ok(format!("took=0 {}", contents(host, pos)?));
    };
    let came = host
        .transaction(|host, tx| Ok::<u32, ()>(handler.extract_any(host, tx, &resource, amount.max(0) as u32)))
        .unwrap_or(0);
    Ok(format!("took={came} {}", contents(host, pos)?))
}

/// A face's fluid handler, or why there is none.
fn face(host: &mut dyn ServerHost, pos: Pos, side: usize) -> Result<util::Handler, String> {
    let name = host.dimension();
    let level = host.level(name).ok_or("no level")?;
    level
        .capability(host, &FLUIDS, pos, Some(util::direction(side)))
        .ok_or_else(|| format!("no fluid handler at {pos:?} facing {}", util_mod::SIDES[side]))
}

fn transfer(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>, abort: bool) -> Answer {
    let from = block_pos(event.command.argument("from"))?;
    let from_side = side(word(event.command.argument("fromside"))?)?;
    let to = block_pos(event.command.argument("to"))?;
    let to_side = side(word(event.command.argument("toside"))?)?;
    let max = integer(event.command.argument("max"))?.max(0) as u32;
    let source = face(host, from, from_side)?;
    let target = face(host, to, to_side)?;
    if abort {
        let Some((resource, _)) = util::potential(host, &source, max) else {
            return Err("nothing to move".into());
        };
        let before = (contents(host, from)?, contents(host, to)?);
        let refused = host
            .transaction(|host, tx| -> Result<(), ()> {
                let _ = source.extract_any(host, tx, &resource, max);
                let _ = target.insert_any(host, tx, &resource, max);
                Err(())
            })
            .is_err();
        let after = (contents(host, from)?, contents(host, to)?);
        return Ok(format!(
            "aborted={refused} kept={} before=[{}] | [{}] after=[{}] | [{}]",
            before == after,
            before.0,
            before.1,
            after.0,
            after.1
        ));
    }
    match util::move_between(host, &source, &target, max) {
        Some((_, moved)) => Ok(format!("moved={moved} {} {}", contents(host, from)?, contents(host, to)?)),
        None => Ok(format!("moved=0 {} {}", contents(host, from)?, contents(host, to)?)),
    }
}

fn around(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Answer {
    let pos = block_pos(event.command.argument("pos"))?;
    let max = integer(event.command.argument("max"))?.max(0) as u32;
    let name = host.dimension();
    let level = host.level(name).ok_or("no level")?;
    let moved = util::push_around(host, level, pos, max);
    Ok(format!("pushed={moved} {}", contents(host, pos)?))
}

fn probe(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Answer {
    let pos = block_pos(event.command.argument("pos"))?;
    let direction = match event.command.argument("side") {
        Some(CommandArgumentValue::String(name)) => Some(util::direction(side(name)?)),
        _ => None,
    };
    let name = host.dimension();
    let level = host.level(name).ok_or("no level")?;
    let Some(handler) = level.capability(host, &FLUIDS, pos, direction) else {
        return Ok("handler=none".to_owned());
    };
    let mut out = format!("slots={}", handler.size(host));
    for index in 0..handler.size(host) {
        let id = handler
            .resource(host, index)
            .and_then(|resource| resource.fluid().key())
            .map_or("-".to_owned(), |key| key.id(host));
        let _ = write!(out, " slot{index}={id}:{}", handler.amount(host, index));
    }
    Ok(out)
}

/// The bucket item the engine maps a fluid to (`Fluid.getBucket`): what a bucket in the world
/// picks up, and the item `mod_fluid_of_bucket` maps back for pouring. None for a world fluid
/// declared with `bucket: false`.
fn bucket(host: &mut dyn ServerHost, event: &RunModCommandEvent<'_>) -> Answer {
    let fluid = fluid(word(event.command.argument("fluid"))?);
    if host.fluid_key(&fluid).is_none() {
        return Err(format!("no fluid {fluid}"));
    }
    let item = host.fluid_bucket(&fluid).map(|key| key.id(host)).unwrap_or_else(|| "-".to_owned());
    Ok(format!("fluid={fluid} bucket={item}"))
}

pub fn run(host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
    let Some(what) = event.command.literals.get(2).map(String::as_str) else {
        return Flow::Continue;
    };
    let answer = match what {
        "contents" => block_pos(event.command.argument("pos")).and_then(|pos| contents(host, pos)),
        "set" => set(host, event),
        "put" => put(host, event),
        "take" => take(host, event),
        "move" => transfer(host, event, false),
        "abort" => transfer(host, event, true),
        "around" => around(host, event),
        "probe" => probe(host, event),
        "bucket" => bucket(host, event),
        "alpha" => return alpha(host, event),
        _ => return Flow::Continue,
    };
    let line = match answer {
        Ok(line) => format!("bc fluid {what}: {line}"),
        Err(error) => format!("bc fluid {what}: {error}"),
    };
    let _ = host.commands().feedback(Text::literal(&line));
    Flow::Cancel
}
