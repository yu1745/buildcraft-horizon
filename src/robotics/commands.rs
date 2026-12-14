//! `bc robot ...`: operator tools for the robot entity. Setup and inspection only; every state
//! change goes through the same entity state functions the rest of the mod uses.

use std::fmt::Write as _;

use mod_api::*;

use super::core::{board_by_id, board_by_key, BOARDS, DEFAULT_CAPACITY, MOVE_SPEED, ROBOT_HALF_SIZE};
use super::entity;
use crate::util::{self, Pos};

type Answer = Result<String, String>;

pub fn usages() -> Vec<&'static str> {
    vec![
        "bc robot list",
        "bc robot info <id:integer>",
        "bc robot spawn <pos:block_pos>",
        "bc robot spawn <pos:block_pos> <board:word>",
        "bc robot spawn <pos:block_pos> <board:word> <energy:integer>",
        "bc robot move <id:integer> <x:number> <y:number> <z:number>",
        "bc robot move <id:integer> <x:number> <y:number> <z:number> <speed:number>",
        "bc robot stop <id:integer>",
        "bc robot battery <id:integer> <units:integer>",
        "bc robot sleep <id:integer> <value:integer>",
        "bc robot setboard <id:integer> <board:word>",
        "bc robot clear",
    ]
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

fn number(value: Option<&CommandArgumentValue>) -> Result<f64, String> {
    match value {
        Some(CommandArgumentValue::Number(value)) => Ok(*value),
        Some(CommandArgumentValue::Integer(value)) => Ok(f64::from(*value)),
        _ => Err("a number is wanted".into()),
    }
}

fn word<'a>(value: Option<&'a CommandArgumentValue>) -> Result<&'a str, String> {
    match value {
        Some(CommandArgumentValue::String(value)) => Ok(value),
        _ => Err("a word is wanted".into()),
    }
}

fn board(value: Option<&CommandArgumentValue>) -> Result<&'static str, String> {
    match value {
        None => Ok("empty"),
        Some(CommandArgumentValue::String(key)) => {
            let board = BOARDS.iter().find(|board| board.key == key).ok_or_else(|| format!("no board '{key}'"))?;
            Ok(board.key)
        }
        _ => Err("a board name is wanted".into()),
    }
}

fn center(host: &dyn ServerHost, entity: EntityRef) -> [f64; 3] {
    entity
        .position(host)
        .map(|pos| [pos[0], pos[1] + ROBOT_HALF_SIZE, pos[2]])
        .unwrap_or([0.0; 3])
}

fn describe(host: &mut dyn ServerHost, entity: EntityRef) -> Answer {
    let state = entity::state_of(host, entity).ok_or("no such robot")?;
    let at = center(&*host, entity);
    let board = board_by_id(&state.board_id);
    let target = state
        .target
        .map(|target| format!("{:.3},{:.3},{:.3}", target[0], target[1], target[2]))
        .unwrap_or_else(|| "none".to_owned());
    let dock = state
        .current_station
        .map(|key| format!("{}:{}:{}:{}", key.pos[0], key.pos[1], key.pos[2], key.side))
        .unwrap_or_else(|| "none".to_owned());
    Ok(format!(
        "robot id={} entity={} board={} energy={}/{} asleep={} itemActive={} target={} speed={:.3} dock={} pos={:.3},{:.3},{:.3} aim={:.1},{:.1}",
        state.robot_id,
        entity.id(),
        board.key,
        state.battery.stored,
        state.battery.capacity,
        u8::from(state.asleep),
        u8::from(state.item_active),
        target,
        state.speed,
        dock,
        at[0],
        at[1],
        at[2],
        state.aim_yaw,
        state.aim_pitch,
    ))
}

fn entity_for(host: &mut dyn ServerHost, id: i64) -> Result<EntityRef, String> {
    entity::find_entity(host, id).ok_or_else(|| format!("no robot {id}"))
}

pub fn run(host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
    let Some(what) = event.command.literals.get(2).map(String::as_str) else {
        return Flow::Continue;
    };
    let argument = |name: &str| event.command.argument(name);
    let answer: Answer = match what {
        "list" => {
            let all = entity::robots_snapshot(host);
            if all.is_empty() {
                Ok("robots=0".into())
            } else {
                let mut out = format!("robots={}", all.len());
                for (_, entity, _, _) in all {
                    let _ = write!(out, " | {}", describe(host, entity).unwrap_or_else(|error| error.to_string()));
                }
                Ok(out)
            }
        }
        "info" => integer(argument("id")).and_then(|id| {
            let entity = entity_for(host, id)?;
            describe(host, entity)
        }),
        "spawn" => (|| {
            let pos = block_pos(argument("pos"))?;
            let board = board(argument("board"))?;
            let energy = match argument("energy") {
                Some(value) => integer(Some(value))?,
                None => DEFAULT_CAPACITY,
            };
            let id = entity::spawn(host, pos, board, energy, true)
                .ok_or_else(|| "the server made no robot".to_owned())?;
            let entity = host.entity(id).ok_or("the new robot is not in the level")?;
            Ok(format!("spawned {}", describe(host, entity)?))
        })(),
        "move" => (|| {
            let id = integer(argument("id"))?;
            let target = [
                number(argument("x"))?,
                number(argument("y"))?,
                number(argument("z"))?,
            ];
            let speed = match argument("speed") {
                Some(value) => number(Some(value))?,
                None => MOVE_SPEED,
            };
            let entity = entity_for(host, id)?;
            if !entity::set_target(host, entity, target, speed) {
                return Err("target and speed must be finite and speed above zero".into());
            }
            Ok(format!(
                "move entity={} target={:.3},{:.3},{:.3} speed={speed:.3}",
                entity.id(),
                target[0],
                target[1],
                target[2]
            ))
        })(),
        "stop" => (|| {
            let entity = entity_for(host, integer(argument("id"))?)?;
            entity::clear_target(host, entity);
            Ok(format!("stopped entity={}", entity.id()))
        })(),
        "battery" => (|| {
            let entity = entity_for(host, integer(argument("id"))?)?;
            let units = integer(argument("units"))?;
            entity::set_battery(host, entity, units);
            let state = entity::state_of(host, entity).ok_or("no such robot")?;
            Ok(format!("battery entity={} energy={}/{}", entity.id(), state.battery.stored, state.battery.capacity))
        })(),
        "sleep" => (|| {
            let entity = entity_for(host, integer(argument("id"))?)?;
            let asleep = integer(argument("value"))? != 0;
            entity::set_asleep(host, entity, asleep);
            Ok(format!("sleep entity={} asleep={}", entity.id(), u8::from(asleep)))
        })(),
        "setboard" => (|| {
            let entity = entity_for(host, integer(argument("id"))?)?;
            let key = word(argument("board"))?;
            let chosen = board_by_key(key);
            if chosen.key != key {
                return Err(format!("no board '{key}'"));
            }
            entity::with_state(host, entity, |state| state.board_id = chosen.id.to_owned());
            Ok(format!("board entity={} board={key}", entity.id()))
        })(),
        "clear" => {
            let count = entity::robots_snapshot(host).len();
            entity::clear_all(host);
            Ok(format!("removed={count}"))
        }
        _ => return Flow::Continue,
    };
    let line = answer.unwrap_or_else(|error| format!("bc robot {what}: {error}"));
    let _ = host.commands().feedback(Text::literal(&line));
    Flow::Cancel
}

#[allow(dead_code)]
fn _util_side() -> Option<usize> {
    util::direction("north")
}
