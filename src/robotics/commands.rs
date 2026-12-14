//! `bc robot ...`: operator tools for the robot entity. Setup and inspection only; every state
//! change goes through the same entity state functions the rest of the mod uses.

use std::fmt::Write as _;

use mod_api::*;

use super::core::{
    board_by_id, board_by_key, StationKey, StationState, BOARDS, CARGO_STACK_LIMIT,
    DEFAULT_CAPACITY, MOVE_SPEED, NULL_ROBOT_ID, ROBOT_HALF_SIZE,
};
use super::entity;
use super::item;
use crate::util::{self, Pos};

type Answer = Result<String, String>;

pub fn usages() -> Vec<&'static str> {
    vec![
        "bc robot list",
        "bc robot info <id:integer>",
        "bc robot item <board:word> <energy:integer>",
        "bc robot held",
        "bc robot give <id:integer> <item:item> <count:integer>",
        "bc robot cargo <id:integer>",
        "bc robot aim <id:integer> <yaw:number> <pitch:number>",
        "bc robot registry",
        "bc robot station <pos:block_pos> <side:word>",
        "bc robot reserve <id:integer> <pos:block_pos> <side:word>",
        "bc robot dock <id:integer> <pos:block_pos> <side:word>",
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
    let name = item::name_key(board);
    let dimension = host.dimension().to_owned();
    let time = host
        .level(&dimension)
        .and_then(|level| level.game_time(&*host))
        .unwrap_or(0);
    Ok(format!(
        "robot id={} entity={} board={} name={} energy={}/{} asleep={} itemActive={} target={} speed={:.3} dock={} pos={:.3},{:.3},{:.3} aim={:.1},{:.1} time={}",
        state.robot_id,
        entity.id(),
        board.key,
        name,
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
        time,
    ))
}

fn entity_for(host: &mut dyn ServerHost, id: i64) -> Result<EntityRef, String> {
    entity::find_entity(host, id).ok_or_else(|| format!("no robot {id}"))
}

fn state_word(state: StationState) -> &'static str {
    match state {
        StationState::None => "none",
        StationState::Available => "available",
        StationState::Reserved => "reserved",
        StationState::Linked => "linked",
    }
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
        "item" => (|| {
            let board = board(argument("board"))?;
            let energy = integer(argument("energy"))?;
            let player = host.players().acting_player().ok_or("no acting player")?;
            let stack = item::command_stack(host, board, energy).ok_or("could not create the robot item")?;
            player.give_stack(host, stack).map_err(|error| format!("{error:?}"))?;
            Ok(format!(
                "item board={} energy={} name={} count=1",
                board,
                energy.clamp(0, DEFAULT_CAPACITY) as i64,
                item::name_key(board_by_key(board)),
            ))
        })(),
        "held" => (|| {
            let player = host.players().acting_player().ok_or("no acting player")?;
            let living = host.living(player.entity()).ok_or("the player is not a living entity")?;
            let stack = living.hand_item(&*host, Hand::Main).ok_or("nothing in the main hand")?;
            if !item::is_robot_item(&*host, &stack) {
                return Err("the main hand does not hold a robot".into());
            }
            let data = item::read_data(host, &stack);
            let board = data.board();
            let packed = u8::from(data.packed.is_some());
            let name = item::name_key(board);
            let cargo = item::cargo_summary(&*host, &stack);
            Ok(format!(
                "held board={} name={} energy={} capacity={} packed={} cargo={}",
                board.key,
                name,
                data.energy,
                data.energy_capacity,
                packed,
                cargo,
            ))
        })(),
        "give" => (|| {
            let id = integer(argument("id"))?;
            let stack = match argument("item") {
                Some(CommandArgumentValue::Item(stack)) => stack.clone(),
                _ => return Err("an item is wanted".into()),
            };
            let count = integer(argument("count"))?.max(0) as u32;
            let entity = entity_for(host, id)?;
            let limit = host.max_stack_size(stack.item()).unwrap_or(CARGO_STACK_LIMIT).min(CARGO_STACK_LIMIT);
            let mut proto = stack.clone();
            let _ = proto.set_count(1);
            let mut inserted = 0u32;
            let mut remaining = count;
            entity::with_state(host, entity, |state| {
                while remaining > 0 {
                    let mut progressed = false;
                    for slot in state.cargo.iter_mut() {
                        if let Some(existing) = slot
                            && existing.is_stackable_with(&proto)
                            && existing.count() < limit
                        {
                            let put = (limit - existing.count()).min(remaining);
                            let _ = existing.set_count(existing.count() + put);
                            remaining -= put;
                            inserted += put;
                            progressed = true;
                        }
                    }
                    if remaining == 0 {
                        break;
                    }
                    for slot in state.cargo.iter_mut() {
                        if slot.is_none() && remaining > 0 {
                            let put = limit.min(remaining);
                            let mut stack = proto.clone();
                            let _ = stack.set_count(put);
                            *slot = Some(stack);
                            remaining -= put;
                            inserted += put;
                            progressed = true;
                        }
                    }
                    if !progressed {
                        break;
                    }
                }
            });
            Ok(format!("gave entity={} inserted={inserted} remaining={remaining}", entity.id()))
        })(),
        "cargo" => (|| {
            let entity = entity_for(host, integer(argument("id"))?)?;
            let state = entity::state_of(host, entity).ok_or("no such robot")?;
            let mut out = format!("cargo id={}", state.robot_id);
            for stack in state.cargo.iter().flatten() {
                let full = stack.item().id(&*host);
                let name = full.rsplit(':').next().unwrap_or(full.as_str());
                let _ = write!(out, " {name}={}", stack.count());
            }
            Ok(out)
        })(),
        "aim" => (|| {
            let entity = entity_for(host, integer(argument("id"))?)?;
            let yaw = number(argument("yaw"))? as f32;
            let pitch = number(argument("pitch"))? as f32;
            if !yaw.is_finite() || !pitch.is_finite() {
                return Err("yaw and pitch must be finite".into());
            }
            entity::with_state(host, entity, |state| {
                state.aim_yaw = yaw;
                state.aim_pitch = pitch;
            });
            let _ = entity.set_rotation(host, yaw, pitch);
            let _ = entity.set_head_yaw(host, yaw);
            Ok(format!("aim entity={} yaw={yaw:.3} pitch={pitch:.3}", entity.id()))
        })(),
        "registry" => {
            let book = entity::book_snapshot(host);
            Ok(format!(
                "registry stations={} resources={} loaded={} unloaded={} packed={} next={}",
                book.stations.len(),
                book.resources.len(),
                book.loaded.len(),
                book.unloaded.len(),
                book.packed.len(),
                book.next_robot_id,
            ))
        }
        "station" => (|| {
            let pos = block_pos(argument("pos"))?;
            let side = util::direction(word(argument("side"))?)
                .ok_or_else(|| format!("side must be one of {}", util::SIDES.join(", ")))?;
            let key = StationKey::new(pos, Some(side as u8));
            let dimension = host.dimension().to_owned();
            let state = entity::station_state_in(host, &dimension, key);
            let book = entity::book_snapshot_in(host, &dimension);
            let (robot, main) = book
                .station(key)
                .map(|station| (station.robot_id, station.is_main))
                .unwrap_or((NULL_ROBOT_ID, false));
            Ok(format!(
                "station state={} robot={} main={}",
                state_word(state),
                robot,
                u8::from(main),
            ))
        })(),
        "reserve" => (|| {
            let entity = entity_for(host, integer(argument("id"))?)?;
            let pos = block_pos(argument("pos"))?;
            let side = util::direction(word(argument("side"))?)
                .ok_or_else(|| format!("side must be one of {}", util::SIDES.join(", ")))?;
            let key = StationKey::new(pos, Some(side as u8));
            let dimension = host.dimension().to_owned();
            let ok = entity::reserve_station_for(host, &dimension, entity, key);
            let state = entity::station_state_in(host, &dimension, key);
            if !ok {
                return Err("station is occupied by another robot".into());
            }
            Ok(format!("reserve entity={} state={}", entity.id(), state_word(state)))
        })(),
        "dock" => (|| {
            let entity = entity_for(host, integer(argument("id"))?)?;
            let pos = block_pos(argument("pos"))?;
            let side = util::direction(word(argument("side"))?)
                .ok_or_else(|| format!("side must be one of {}", util::SIDES.join(", ")))?;
            let key = StationKey::new(pos, Some(side as u8));
            let dimension = host.dimension().to_owned();
            let ok = entity::take_station_as_main(host, &dimension, entity, key);
            let state = entity::station_state_in(host, &dimension, key);
            if !ok {
                return Err("cannot make that station the robot's main dock".into());
            }
            Ok(format!("dock entity={} state={}", entity.id(), state_word(state)))
        })(),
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
