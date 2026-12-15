//! `bc robot ...`: operator tools for the robot entity. Setup and inspection only; every state
//! change goes through the same entity state functions the rest of the mod uses.

use std::fmt::Write as _;

use mod_api::*;

use super::abilities::ROBOT_MJ;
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
        "bc robot perf",
        "bc robot area <id:integer> <low:block_pos> <high:block_pos>",
        "bc robot ai <id:integer>",
        "bc robot loaded <pos:block_pos>",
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
        "bc robot travel <id:integer> <dimension:word> <x:number> <y:number> <z:number>",
        "bc robot cap items <id:integer>",
        "bc robot cap items put <id:integer> <slot:integer> <item:item> <count:integer>",
        "bc robot cap items take <id:integer> <slot:integer> <item:item> <count:integer>",
        "bc robot cap items putany <id:integer> <item:item> <count:integer>",
        "bc robot cap fluid <id:integer>",
        "bc robot cap fluid put <id:integer> <fluid:word> <amount:integer>",
        "bc robot cap fluid take <id:integer> <fluid:word> <amount:integer>",
        "bc robot cap fe <id:integer>",
        "bc robot cap fe put <id:integer> <amount:integer>",
        "bc robot cap fe take <id:integer> <amount:integer>",
        "bc robot cap mj <id:integer>",
        "bc robot cap mj put <id:integer> <micro:integer>",
        "bc robot cap mj take <id:integer> <micro:integer>",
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
    entity::loaded_in(&host.dimension(), id).or_else(|| entity::find_entity(host, id)).ok_or_else(|| format!("no robot {id}"))
}

fn state_word(state: StationState) -> &'static str {
    match state {
        StationState::None => "none",
        StationState::Available => "available",
        StationState::Reserved => "reserved",
        StationState::Linked => "linked",
    }
}

fn item_from(value: Option<&CommandArgumentValue>) -> Result<ItemStack, String> {
    match value {
        Some(CommandArgumentValue::Item(stack)) => Ok(stack.clone()),
        _ => Err("an item is wanted".into()),
    }
}

fn fluid_word(name: &str) -> String {
    if name == "water" || name == "lava" {
        format!("minecraft:{name}")
    } else {
        format!("{}:{name}", crate::fluid::table::NS)
    }
}

fn dimension_name(word: &str) -> String {
    match word {
        "overworld" => "minecraft:overworld".to_owned(),
        "nether" | "the_nether" => "minecraft:the_nether".to_owned(),
        "end" | "the_end" => "minecraft:the_end".to_owned(),
        other => other.to_owned(),
    }
}

fn fluid_resource(host: &dyn Host, name: &str) -> Result<(FluidResource, String), String> {
    let id = fluid_word(name);
    let key = host.fluid_key(&id).ok_or_else(|| format!("no fluid {id}"))?;
    let stack = FluidStack::new(key, 1);
    Ok((FluidResource::of(&stack), id))
}

fn cap_items(
    host: &mut dyn ServerHost,
    entity: EntityRef,
    action: Option<&str>,
    event: &RunModCommandEvent<'_>,
) -> Answer {
    let argument = |name: &str| event.command.argument(name);
    let cap = entity
        .capability(host, &ENTITY_ITEMS, ())
        .ok_or("no entity items capability")?;
    match action {
        None => {
            let size = cap.size(host);
            let mut out = format!("cap items size={size} slots=");
            for index in 0..size {
                if index > 0 {
                    out.push(',');
                }
                match cap.resource(host, index) {
                    Some(resource) => {
                        let name = resource.as_stack().item().id(&*host);
                        let _ = write!(out, "{index}:{name}:{}", cap.amount(host, index));
                    }
                    None => {
                        let _ = write!(out, "{index}:empty");
                    }
                }
            }
            Ok(out)
        }
        Some("put") => {
            let slot = integer(argument("slot"))?.max(0) as usize;
            let stack = item_from(argument("item"))?;
            let amount = u32::try_from(integer(argument("count"))?.max(0)).unwrap_or(u32::MAX);
            let resource = ItemResource::of(&stack);
            let moved = host
                .transaction(|host, tx| Ok::<u32, ()>(cap.insert(host, tx, slot, &resource, amount)))
                .unwrap_or(0);
            Ok(format!("cap items put slot={slot} offered={amount} inserted={moved}"))
        }
        Some("take") => {
            let slot = integer(argument("slot"))?.max(0) as usize;
            let stack = item_from(argument("item"))?;
            let amount = u32::try_from(integer(argument("count"))?.max(0)).unwrap_or(u32::MAX);
            let resource = ItemResource::of(&stack);
            let moved = host
                .transaction(|host, tx| Ok::<u32, ()>(cap.extract(host, tx, slot, &resource, amount)))
                .unwrap_or(0);
            Ok(format!("cap items take slot={slot} offered={amount} extracted={moved}"))
        }
        Some("putany") => {
            let stack = item_from(argument("item"))?;
            let amount = u32::try_from(integer(argument("count"))?.max(0)).unwrap_or(u32::MAX);
            let resource = ItemResource::of(&stack);
            let moved = host
                .transaction(|host, tx| Ok::<u32, ()>(cap.insert_any(host, tx, &resource, amount)))
                .unwrap_or(0);
            Ok(format!("cap items putany offered={amount} inserted={moved}"))
        }
        Some(other) => Err(format!("unknown items action {other}")),
    }
}

fn cap_fluid(
    host: &mut dyn ServerHost,
    entity: EntityRef,
    action: Option<&str>,
    event: &RunModCommandEvent<'_>,
) -> Answer {
    let argument = |name: &str| event.command.argument(name);
    let cap = entity
        .capability(host, &ENTITY_FLUIDS, None)
        .ok_or("no entity fluid capability")?;
    match action {
        None => {
            let size = cap.size(host);
            let Some(resource) = cap.resource(host, 0) else {
                return Ok(format!("cap fluid size={size} amount=0 held=empty"));
            };
            let held = crate::fluid::store::fluid_of(&*host, &resource)
                .map(|id| id.0)
                .unwrap_or_else(|| "unknown".to_owned());
            let amount = cap.amount(host, 0);
            Ok(format!("cap fluid size={size} amount={amount} held={held}"))
        }
        Some("put") => {
            let (resource, id) = fluid_resource(&*host, word(argument("fluid"))?)?;
            let amount = u32::try_from(integer(argument("amount"))?.max(0)).unwrap_or(u32::MAX);
            let moved = host
                .transaction(|host, tx| Ok::<u32, ()>(cap.insert(host, tx, 0, &resource, amount)))
                .unwrap_or(0);
            Ok(format!("cap fluid put fluid={id} offered={amount} inserted={moved}"))
        }
        Some("take") => {
            let (resource, id) = fluid_resource(&*host, word(argument("fluid"))?)?;
            let amount = u32::try_from(integer(argument("amount"))?.max(0)).unwrap_or(u32::MAX);
            let moved = host
                .transaction(|host, tx| Ok::<u32, ()>(cap.extract(host, tx, 0, &resource, amount)))
                .unwrap_or(0);
            Ok(format!("cap fluid take fluid={id} offered={amount} extracted={moved}"))
        }
        Some(other) => Err(format!("unknown fluid action {other}")),
    }
}

fn cap_fe(
    host: &mut dyn ServerHost,
    entity: EntityRef,
    action: Option<&str>,
    event: &RunModCommandEvent<'_>,
) -> Answer {
    let argument = |name: &str| event.command.argument(name);
    let cap = entity
        .capability(host, &ENTITY_ENERGY, None)
        .ok_or("no entity energy capability")?;
    match action {
        None => Ok(format!("cap fe amount={} capacity={}", cap.amount(host), cap.capacity(host))),
        Some("put") => {
            let amount = u32::try_from(integer(argument("amount"))?.max(0)).unwrap_or(u32::MAX);
            let moved = host
                .transaction(|host, tx| Ok::<u32, ()>(cap.insert(host, tx, amount)))
                .unwrap_or(0);
            Ok(format!("cap fe put offered={amount} inserted={moved}"))
        }
        Some("take") => {
            let amount = u32::try_from(integer(argument("amount"))?.max(0)).unwrap_or(u32::MAX);
            let moved = host
                .transaction(|host, tx| Ok::<u32, ()>(cap.extract(host, tx, amount)))
                .unwrap_or(0);
            Ok(format!("cap fe take offered={amount} extracted={moved}"))
        }
        Some(other) => Err(format!("unknown fe action {other}")),
    }
}

fn cap_mj(
    host: &mut dyn ServerHost,
    entity: EntityRef,
    action: Option<&str>,
    event: &RunModCommandEvent<'_>,
) -> Answer {
    let argument = |name: &str| event.command.argument(name);
    let cap = entity
        .capability(host, &ROBOT_MJ, ())
        .ok_or("no robot MJ capability")?;
    match action {
        None => Ok(format!(
            "cap mj amount={} capacity={} units={}/{}",
            cap.amount(host),
            cap.capacity(host),
            cap.amount(host) / 10_000,
            cap.capacity(host) / 10_000
        )),
        Some("put") => {
            let micro = integer(argument("micro"))?.max(0);
            let moved = host
                .transaction(|host, tx| Ok::<i64, ()>(cap.insert(host, tx, micro)))
                .unwrap_or(0);
            Ok(format!("cap mj put offered={micro} inserted={moved}"))
        }
        Some("take") => {
            let micro = integer(argument("micro"))?.max(0);
            let moved = host
                .transaction(|host, tx| Ok::<i64, ()>(cap.extract(host, tx, micro)))
                .unwrap_or(0);
            Ok(format!("cap mj take offered={micro} extracted={moved}"))
        }
        Some(other) => Err(format!("unknown mj action {other}")),
    }
}

pub fn run(host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
    let Some(what) = event.command.literals.get(2).map(String::as_str) else {
        return Flow::Continue;
    };
    let argument = |name: &str| event.command.argument(name);
    let answer: Answer = match what {
        "perf" => {
            let dimension = host.dimension().to_owned();
            let states: Vec<_> = entity::robots_snapshot_in(host, &dimension).into_iter()
                .map(|(e, _, _)| (e.id(), e.tick_count(&*host), e.is_invisible(&*host)))
                .collect();
            let _ = host.messages().console_log("buildcraft", ConsoleLevel::Info,
                &format!("robot_visibility {states:?}"));
            super::profile::start();
            Ok("robot_trace 12".into())
        },
        "area" => (|| {
            let e = entity_for(host, integer(argument("id"))?)?;
            let area = [block_pos(argument("low"))?,block_pos(argument("high"))?];
            Ok(format!("area={}",super::set_work_area(host,e,Some(area))))
        })(),
        "loaded" => (|| {
            let p = block_pos(argument("pos"))?;
            let level = host.level(&host.dimension()).ok_or("no level")?;
            Ok(format!("loaded={}",level.is_loaded(&*host,p)))
        })(),
        "ai" => (|| {
            let e = entity_for(host, integer(argument("id"))?)?;
            let s = entity::state_of(host,e).ok_or("no robot")?;
            let (failures,visited)=super::driver::stats(&host.dimension(),e.id());
            let work=s.job.work.map(|[x,y,z]|format!("{x},{y},{z}")).unwrap_or_else(||"none".into());
            Ok(format!("work={work} failures={failures} visited={visited} returning={} progress={} area={}",s.job.returning,s.job.progress,s.job.area.map(|[a,b]| format!("{},{},{}:{},{},{}",a[0],a[1],a[2],b[0],b[1],b[2])).unwrap_or_else(||"default".into())))
        })(),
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
            let data = item::read_data(&stack);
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
        "travel" => (|| {
            let entity = entity_for(host, integer(argument("id"))?)?;
            let robot_id = entity::state_of(host, entity).map(|state| state.robot_id).unwrap_or(0);
            let dimension = dimension_name(word(argument("dimension"))?);
            let pos = [
                number(argument("x"))?,
                number(argument("y"))?,
                number(argument("z"))?,
            ];
            if !pos.iter().all(|value| value.is_finite()) {
                return Err("position must be finite".into());
            }
            if !entity.teleport_to_level(host, &dimension, pos, None) {
                return Err(format!("could not teleport robot {robot_id} to {dimension}"));
            }
            Ok(format!(
                "travel robot={robot_id} from={} dimension={dimension} pos={:.3},{:.3},{:.3}",
                entity.id(),
                pos[0],
                pos[1],
                pos[2]
            ))
        })(),
        "cap" => (|| {
            let kind = event.command.literals.get(3).map(String::as_str).unwrap_or("");
            let action = event.command.literals.get(4).map(String::as_str);
            let entity = entity_for(host, integer(argument("id"))?)?;
            match kind {
                "items" => cap_items(host, entity, action, event),
                "fluid" => cap_fluid(host, entity, action, event),
                "fe" => cap_fe(host, entity, action, event),
                "mj" => cap_mj(host, entity, action, event),
                other => Err(format!("unknown capability {other}")),
            }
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

/// 只读本地门编辑所见光标。无方块菜单的服务端库存未必有预测后的手持堆。
pub fn cursor(host: &mut dyn ClientHost, line: &str) -> bool {
    if matches!(line, "bc robot renders start" | "bc robot renders stop") {
        let count = super::render::trace_submits(line.ends_with("start"));
        let _ = host.chat_line(Text::literal(format!("robot_submits {count:?}")));
        return true;
    }
    let Some(seq) = line.strip_prefix("bc robot cursor ").and_then(|v| v.parse::<u32>().ok()) else {
        return false;
    };
    let stack = host.screen_menu().and_then(|m| m.carried(host)).flatten()
        .or_else(|| crate::transport::menu::gate_cursor(host));
    let value = stack.map_or_else(|| "empty".to_owned(), |s| format!("{} {}", s.item().id(host), s.count()));
    let _ = host.chat_line(Text::literal(format!("robot_cursor {seq} {value}")));
    true
}
