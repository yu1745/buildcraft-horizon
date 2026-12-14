//! `/bc statement …`: the operator tools the acceptance script drives the statement system with.
//! They are setup and inspection only: a trigger is always flipped by a real change in the world,
//! and a parameter click goes through the menu's own wire.

use mod_api::*;

use crate::energy;
use crate::statement::core::{self, FullStatement, Parameter, Rule, StackParam, StatementClass, Wrapper};
use crate::statement::host;
use crate::statement::manager::{self, Gate};
use crate::util::{self, Pos};

type Answer = Result<String, String>;

pub fn usages() -> Vec<&'static str> {
    vec![
        "bc statement list",
        "bc statement show <pos:block_pos>",
        "bc statement set <pos:block_pos> <which:word> <slot:integer> <side:word> <id:text>",
        "bc statement clear <pos:block_pos> <which:word> <slot:integer>",
        "bc statement param <pos:block_pos> <which:word> <slot:integer> <index:integer> <item:item>",
        "bc statement paramnone <pos:block_pos> <which:word> <slot:integer> <index:integer>",
        "bc statement paramside <pos:block_pos> <which:word> <slot:integer> <index:integer> <on:word>",
        "bc statement menu <player:player> <pos:block_pos>",
        "bc statement sources <pos:block_pos>",
        "bc statement stress <pos:block_pos> <count:integer>",
        "bc statement stress clear",
    ]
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

fn block_pos(value: Option<&CommandArgumentValue>) -> Result<Pos, String> {
    match value {
        Some(CommandArgumentValue::BlockPos(pos)) => Ok(*pos),
        _ => Err("a block position is wanted".into()),
    }
}

fn side(word: &str) -> Result<Option<u8>, String> {
    if word.eq_ignore_ascii_case("none") || word.eq_ignore_ascii_case("center") {
        return Ok(None);
    }
    util::direction(word).map(|side| Some(side as u8)).ok_or_else(|| format!("side must be one of {} or none", util::SIDES.join(", ")))
}

fn class(which: &str) -> Result<StatementClass, String> {
    match which {
        "trigger" => Ok(StatementClass::Trigger),
        "action" => Ok(StatementClass::Action),
        other => Err(format!("'{other}' is neither trigger nor action")),
    }
}

fn key(which: &str) -> &'static str {
    if which == "trigger" {
        "T"
    } else {
        "A"
    }
}

fn stack_of(host: &dyn Host, stack: &ItemStack) -> StackParam {
    host::stack_param(host, stack)
}

fn rule(statement: &str, side: Option<u8>, param: Option<StackParam>) -> Rule {
    let mut rule = Rule::new(1, 1);
    if let Some(wrapper) = core::find_statement(statement).and_then(|statement| Wrapper::wrap(statement, side)) {
        rule.trigger.set(Some(wrapper));
        if let Some(param) = param {
            rule.trigger.set_param(0, Some(Parameter::Stack(param)));
        }
    }
    rule
}

pub fn run(host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
    let Some(what) = event.command.literals.get(2).map(String::as_str) else {
        return Flow::Continue;
    };
    let argument = |name: &str| event.command.argument(name);
    let answer: Answer = match what {
        "list" => {
            let all = core::statements();
            let mut line = format!("{} statements:", all.len());
            for statement in all {
                line.push_str(&format!(" {}[{};{}-{}]", statement.id(), match statement.class() {
                    StatementClass::Trigger => "T",
                    StatementClass::Action => "A",
                }, statement.min_parameters(), statement.max_parameters()));
            }
            Ok(line)
        }
        "show" => block_pos(argument("pos")).and_then(|pos| show(host, pos)),
        "set" => (|| {
            let pos = block_pos(argument("pos"))?;
            let which = word(argument("which"))?;
            let slot = integer(argument("slot"))?;
            let side = side(word(argument("side"))?)?;
            let id = word(argument("id"))?;
            set(host, pos, which, slot, id, side)
        })(),
        "clear" => (|| {
            let pos = block_pos(argument("pos"))?;
            let which = word(argument("which"))?;
            let slot = integer(argument("slot"))?;
            clear(host, pos, which, slot)
        })(),
        "param" | "paramnone" | "paramside" => (|| -> Answer {
            let pos = block_pos(argument("pos"))?;
            let which = word(argument("which"))?;
            let slot = integer(argument("slot"))?;
            let index = integer(argument("index"))?;
            let param = match what {
                "param" => {
                    let Some(CommandArgumentValue::Item(stack)) = argument("item") else { return Err("an item is wanted".into()) };
                    Some(Parameter::Stack(stack_of(host, stack)))
                }
                "paramside" => Some(Parameter::GateSideOnly(word(argument("on"))?.eq_ignore_ascii_case("on"))),
                _ => None,
            };
            param_set(host, pos, which, slot, index, param)
        })(),
        "menu" => (|| {
            let Some(CommandArgumentValue::Player(player)) = argument("player") else { return Err("a player is wanted".into()) };
            let pos = block_pos(argument("pos"))?;
            crate::statement::menu::open_for(host, *player, pos)
                .map(|()| "statement menu opened".to_owned())
        })(),
        "sources" => (|| {
            let pos = block_pos(argument("pos"))?;
            let name = host.dimension().to_owned();
            let level = host.level(&name).ok_or("no level")?;
            let (triggers, actions) = crate::statement::menu::sources(host, level, pos);
            let list = |wrappers: &[Wrapper]| {
                wrappers
                    .iter()
                    .map(|wrapper| {
                        let side = if wrapper.part < core::CENTER { util::SIDES[usize::from(wrapper.part)] } else { "center" };
                        format!("{}@{}", wrapper.id(), side)
                    })
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            Ok(format!("triggers=[{}] actions=[{}]", list(&triggers), list(&actions)))
        })(),
        "stress" => match event.command.literals.get(3).map(String::as_str) {
            Some("clear") if argument("pos").is_none() => {
                manager::reset();
                Ok("statement stress cleared".into())
            }
            _ => (|| {
                let pos = block_pos(argument("pos"))?;
                let count = integer(argument("count"))?.clamp(1, 256) as usize;
                stress(host, pos, count)
            })(),
        },
        _ => return Flow::Continue,
    };
    let line = answer.unwrap_or_else(|error| format!("bc statement: {error}"));
    let _ = host.commands().feedback(Text::literal(&line));
    Flow::Cancel
}

fn show(host: &mut dyn ServerHost, pos: Pos) -> Answer {
    let name = host.dimension().to_owned();
    let level = host.level(&name).ok_or("no level")?;
    let entity = host.block_entity(level, pos).ok_or("no statement block there")?;
    let nbt = entity.data(host).ok_or("no statement block there")?;
    let trigger = host::read_full(&nbt, "T", StatementClass::Trigger, 1);
    let action = host::read_full(&nbt, "A", StatementClass::Action, 1);
    let describe = |full: &FullStatement| match full.statement {
        Some(wrapper) => format!(
            "{} side={} params={}",
            wrapper.id(),
            if wrapper.part == core::CENTER { "center".to_owned() } else { util::SIDES[usize::from(wrapper.part)].to_owned() },
            full.params.iter().map(|param| match param {
                None => "none".to_owned(),
                Some(Parameter::Stack(stack)) => format!("stack:{:?}x{}", stack.id(), stack.count()),
                Some(Parameter::StackExact(stack)) => format!("exact:{:?}x{}", stack.id(), stack.count()),
                Some(Parameter::GateSideOnly(specific)) => format!("side:{specific}"),
                Some(Parameter::Custom { kind, .. }) => format!("custom:{kind}"),
            }).collect::<Vec<_>>().join(",")
        ),
        None => "none".to_owned(),
    };
    Ok(format!(
        "trigger={} action={} control={} work={} on={}",
        describe(&trigger),
        describe(&action),
        util::byte(&nbt, "Control"),
        util::byte(&nbt, "Work"),
        util::byte(&nbt, "On"),
    ))
}

fn set(host: &mut dyn ServerHost, pos: Pos, which: &str, slot: i32, id: &str, side: Option<u8>) -> Answer {
    if slot != 0 {
        return Err("the debug block has one rule".into());
    }
    let class = class(which)?;
    let statement = core::find_statement(id).or_else(|| core::alias(id).and_then(core::find_statement)).ok_or_else(|| format!("no statement '{id}'"))?;
    let wrapper = Wrapper::wrap(statement, side).ok_or_else(|| format!("'{id}' needs a side"))?;
    let name = host.dimension().to_owned();
    let level = host.level(&name).ok_or("no level")?;
    let entity = host.block_entity(level, pos).ok_or("no statement block there")?;
    let mut nbt = entity.data(host).ok_or("no statement block there")?;
    let mut full = host::read_full(&nbt, key(which), class, 1);
    if !full.can_set(Some(wrapper)) {
        return Err(format!("'{id}' does not fit this slot"));
    }
    full.set(Some(wrapper));
    host::write_full(&mut nbt, key(which), &full);
    entity.replace_data(host, nbt).map_err(|error| format!("{error:?}"))?;
    Ok(format!("{which} slot {slot} = {id}"))
}

fn clear(host: &mut dyn ServerHost, pos: Pos, which: &str, slot: i32) -> Answer {
    if slot != 0 {
        return Err("the debug block has one rule".into());
    }
    let class = class(which)?;
    let name = host.dimension().to_owned();
    let level = host.level(&name).ok_or("no level")?;
    let entity = host.block_entity(level, pos).ok_or("no statement block there")?;
    let mut nbt = entity.data(host).ok_or("no statement block there")?;
    let mut full = host::read_full(&nbt, key(which), class, 1);
    full.set(None);
    host::write_full(&mut nbt, key(which), &full);
    entity.replace_data(host, nbt).map_err(|error| format!("{error:?}"))?;
    Ok(format!("{which} slot {slot} cleared"))
}

fn param_set(host: &mut dyn ServerHost, pos: Pos, which: &str, slot: i32, index: i32, param: Option<Parameter>) -> Answer {
    if slot != 0 {
        return Err("the debug block has one rule".into());
    }
    let class = class(which)?;
    let name = host.dimension().to_owned();
    let level = host.level(&name).ok_or("no level")?;
    let entity = host.block_entity(level, pos).ok_or("no statement block there")?;
    let mut nbt = entity.data(host).ok_or("no statement block there")?;
    let mut full = host::read_full(&nbt, key(which), class, 1);
    let index = usize::try_from(index).map_err(|_| "a parameter index of 0 or more is wanted")?;
    full.set_param(index, param.clone());
    host::write_full(&mut nbt, key(which), &full);
    entity.replace_data(host, nbt).map_err(|error| format!("{error:?}"))?;
    Ok(format!("{which} slot {slot} param {index} = {:?}", param.map(|param| param.kind().to_owned())))
}

fn stress(host: &mut dyn ServerHost, pos: Pos, count: usize) -> Answer {
    let name = host.dimension().to_owned();
    let level = host.level(&name).ok_or("no level")?;
    let stone = host.item_key(&Identifier::parse_namespaced("minecraft:stone").unwrap());
    let stone = stone.and_then(|key| ItemStack::new(key, 1)).map(|stack| stack_of(host, &stack));
    let oil = host.item_key(&Identifier::parse_namespaced("buildcraftenergy:oil_bucket").unwrap());
    let oil = oil.and_then(|key| ItemStack::new(key, 1)).map(|stack| stack_of(host, &stack));
    for index in 0..count {
        // A compact 8×8 field: every gate reaches a different block, so the tick's read cache
        // cannot hide all but the first evaluation.
        let target = [pos[0] + (index as i32 % 8) * 2, pos[1], pos[2] + (index as i32 / 8) * 2];
        if level.block_state(host, target).is_none() {
            return Err(format!("no block at stress target {target:?}"));
        }
        let kind = index % 4;
        let has = match kind {
            0 | 3 => level.capability(host, &ITEMS, target, None).is_some(),
            1 => level.capability(host, &FLUIDS, target, None).is_some(),
            _ => level.capability(host, &energy::MJ, target, None).is_some(),
        };
        if !has {
            return Err(format!("stress target {target:?} has no capability for gate {index}"));
        }
        let key = [target[0], target[1] + 100, target[2]];
        let mut gate = Gate::new(&name, key, Some(0), true);
        gate.target = Some([target[0], target[1] + 1, target[2]]);
        gate.rules = match kind {
            0 => vec![
                rule("buildcraftcore:trigger.true", None, None),
                rule("buildcraft:inventory.empty", Some(0), None),
                rule("buildcraft:inventory.contains", Some(0), None),
                rule("buildcraft:inventory.space", Some(0), None),
                rule("buildcraft:inventory.full", Some(0), None),
                rule("buildcraft:inventorylevel.below25", Some(0), None),
                rule("buildcraft:inventorylevel.below50", Some(0), None),
                rule("buildcraft:inventorylevel.below75", Some(0), None),
            ],
            1 => vec![
                rule("buildcraftcore:trigger.true", None, None),
                rule("buildcraft:fluid.empty", Some(0), None),
                rule("buildcraft:fluid.contains", Some(0), oil.clone()),
                rule("buildcraft:fluid.space", Some(0), None),
                rule("buildcraft:fluid.full", Some(0), None),
                rule("buildcraft:fluid.below25", Some(0), None),
                rule("buildcraft:fluid.below50", Some(0), None),
                rule("buildcraft:fluid.below75", Some(0), None),
            ],
            2 => vec![
                rule("buildcraftcore:trigger.true", None, None),
                rule("buildcraft:energyStoredlow", Some(0), None),
                rule("buildcraft:energyStoredhigh", Some(0), None),
                rule("buildcraft:redstone.input.active", None, None),
                rule("buildcraft:redstone.input.inactive", None, None),
                rule("buildcraft:engine.stage.blue", Some(0), None),
                rule("buildcraft:engine.stage.yellow", Some(0), None),
                rule("buildcraft:engine.stage.red", Some(0), None),
            ],
            _ => {
                // Exactly one gate carries a filtered SPACE: the insert probe runs in a
                // transaction, and 64 of them would measure 64 transactions, not 64 gates.
                let filter = if index == 3 { stone.clone() } else { None };
                vec![
                    rule("buildcraftcore:trigger.true", None, None),
                    rule("buildcraft:inventory.space", Some(0), filter.clone()),
                    rule("buildcraft:inventory.empty", Some(0), None),
                    rule("buildcraft:inventory.full", Some(0), None),
                    rule("buildcraft:inventory.contains", Some(0), filter.clone()),
                    rule("buildcraft:inventorylevel.below25", Some(0), filter.clone()),
                    rule("buildcraft:inventorylevel.below50", Some(0), filter.clone()),
                    rule("buildcraft:inventorylevel.below75", Some(0), filter),
                ]
            }
        };
        manager::register_gate(gate);
    }
    Ok(format!("{count} statement gates registered over the field at {pos:?}"))
}
