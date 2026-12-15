//! The pipe's own body when its texture depends on its block entity: a wooden pipe's filled arm
//! towards the inventory it pulls from, an iron pipe's clear arm in the direction it faces, and
//! a lapis or daizuli pipe's colour. The block state cannot say any of this (one block state per
//! kind), so the static model is BCCE's default look and this draws the difference over it,
//! a hair larger to stand in front.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::core::items::DYES;
use crate::transport::behaviour;
use crate::transport::sim::{self, MATERIALS};
use crate::util::Pos;

const PREFIX: &str = "buildcrafttransport:block/pipe";
const FORM: &str = "buildcrafttransport:pipe_body";
const DIRS: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
const SIDES: [&str; 6] = DIRS;

static MODELS: LazyLock<Mutex<HashMap<String, Option<ModelRef>>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn form(name: &str) -> String {
    format!("{FORM}/{name}")
}

fn model(name: &str) -> String {
    format!("{PREFIX}/{name}")
}

/// Every arm and coloured body this draws: a combined form of one model, baked unturned.
pub fn standalone_models(forms: &mut Vec<StandaloneModelForm>) {
    let mut names: Vec<String> = Vec::new();
    for kind in ["wood_item", "diamond_wood_item", "emzuli_item"] {
        for dir in DIRS {
            names.push(format!("{kind}_{dir}_filled"));
        }
    }
    for dir in DIRS {
        names.push(format!("iron_item_{dir}_clear"));
    }
    for dye in DYES {
        names.push(format!("lapis_item_{dye}_core"));
        names.push(format!("daizuli_item_{dye}_core"));
        for dir in DIRS {
            names.push(format!("lapis_item_{dye}_{dir}"));
            names.push(format!("daizuli_item_{dye}_{dir}"));
            names.push(format!("daizuli_item_{dye}_{dir}_filled"));
        }
    }
    // Power pipes: the limiter shifts' core and arms, and the wooden filled arms.
    for kind in ["iron_power", "diamond_power", "iron_fe", "diamond_fe"] {
        for value in [128u32, 64, 32, 16, 8, 4, 0] {
            names.push(format!("{kind}_m{value}_core"));
            for dir in DIRS {
                names.push(format!("{kind}_m{value}_{dir}"));
            }
        }
    }
    for kind in ["wood_power", "wood_fe", "diamond_wood_power", "diamond_wood_fe"] {
        for dir in DIRS {
            names.push(format!("{kind}_{dir}_filled"));
        }
    }
    for name in names {
        forms.push(StandaloneModelForm::Combined { id: form(&name), parts: vec![model(&name)] });
    }
}

/// `Hooks::model_baking_completed`: every form above, by its id.
pub fn baked(host: &mut dyn ClientHost) {
    let mut known = MODELS.lock().unwrap();
    known.clear();
    let names: Vec<String> = {
        // The forms are rebuilt exactly as `standalone_models` makes them: the list is cheap and
        // keeps one source of names.
        let mut forms = Vec::new();
        standalone_models(&mut forms);
        forms.iter().map(|form| form.id().to_owned()).collect()
    };
    for id in names {
        let resolved = Identifier::parse(&id).ok().and_then(|id| host.render_assets().model(&id).ok());
        known.insert(id, resolved);
    }
}

fn with_model(draw: &mut dyn BlockEntityDrawContext, name: &str) -> bool {
    let known = MODELS.lock().unwrap();
    let Some(Some(model)) = known.get(&form(name)) else { return false };
    draw.terrain_model(*model, TerrainModelOptions::default()).is_ok()
}

/// Draws `names` twice about the block's centre: a thousandth larger, covering the static
/// model's outer faces, and a thousandth smaller, covering its inner faces (the white pipe wall
/// seen through an opening). Both layers are the same complete model, so each face has a
/// coloured copy just outside and just inside the static one.
fn over(draw: &mut dyn BlockEntityDrawContext, names: &[String]) {
    for scale in [1.002, 0.998] {
        draw.push();
        draw.translate([0.5, 0.5, 0.5]);
        draw.scale([scale, scale, scale]);
        draw.translate([-0.5, -0.5, -0.5]);
        for name in names {
            let _ = with_model(draw, name);
        }
        draw.pop();
    }
}

/// The joined sides of the pipe's block state, read from its string form.
fn joined(host: &dyn ClientHost, state: BlockState) -> u8 {
    let Some(name) = host.block_state_string(state) else { return 0 };
    let Some((_, rest)) = name.split_once('[') else { return 0 };
    rest.trim_end_matches(']').split(',').filter_map(|property| property.strip_suffix("=true")).fold(0, |mask, key| {
        SIDES.iter().position(|side| *side == key).map_or(mask, |side| mask | (1 << side))
    })
}

/// The block entity's own body, by the state the server sent (`block_entity_submit`).
pub fn submit(host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, pos: Pos, state: BlockState, _nbt: &Compound) -> &'static str {
    // 同一种方块状态的材质和六面永远相同，动画帧无需重复解析属性串。
    thread_local! {
        static STATES: std::cell::RefCell<HashMap<BlockState, (&'static str, u8)>> = std::cell::RefCell::new(HashMap::new());
    }
    let (name, mask) = STATES.with_borrow_mut(|map| *map.entry(state).or_insert_with(||
        (crate::transport::kind_of_state(host, state), joined(host, state))));
    draw_body(host, draw, pos, name, mask);
    name
}

fn draw_body(host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, pos: Pos, name: &'static str, mask: u8) {
    if let Some(params) = crate::transport::power::params_named(name) {
        if params.limiter {
            let shift = crate::transport::power::client::limit_of(pos);
            if shift != 0 {
                let value = crate::transport::power::sim::limiter_texture_value(shift);
                let mut names = vec![format!("{}_m{value}_core", params.name)];
                for side in 0..6u8 {
                    if mask & (1 << side) != 0 {
                        names.push(format!("{}_m{value}_{}", params.name, DIRS[side as usize]));
                    }
                }
                over(draw, &names);
            }
        } else if params.extracts {
            let filled = crate::transport::power::client::filled_of(pos) & mask;
            if filled != 0 {
                let mut names = Vec::new();
                for side in 0..6u8 {
                    if filled & (1 << side) != 0 {
                        names.push(format!("{}_{}_filled", params.name, DIRS[side as usize]));
                    }
                }
                over(draw, &names);
            }
        }
        return;
    }
    let Some(client) = behaviour::client_state(pos) else { return };
    let kind = client.kind;
    let router = MATERIALS[kind as usize].router;
    let dir = usize::try_from(client.dir).ok().filter(|dir| *dir < 6);
    if kind == sim::STRIPES_ITEM && let Some(side) = dir {
        super::plug::render::draw_model(draw, host, "buildcrafttransport:plugs/stripes", side);
    }
    match router {
        sim::Router::Lapis => {
            if client.colour != 0 {
                let dye = DYES[client.colour as usize];
                let mut names = vec![format!("lapis_item_{dye}_core")];
                names.extend((0..6u8).filter(|side| mask & (1 << side) != 0).map(|side| format!("lapis_item_{dye}_{}", DIRS[side as usize])));
                over(draw, &names);
            }
        }
        sim::Router::Daizuli => {
            let mut names = Vec::new();
            if client.colour != 0 {
                let dye = DYES[client.colour as usize];
                names.push(format!("daizuli_item_{dye}_core"));
                names.extend((0..6u8).filter(|side| mask & (1 << side) != 0).map(|side| format!("daizuli_item_{dye}_{}", DIRS[side as usize])));
            }
            if let Some(dir) = dir.filter(|dir| mask & (1 << dir) != 0) {
                names.push(format!("daizuli_item_{}_{}_filled", DYES[client.colour as usize], DIRS[dir]));
            }
            if !names.is_empty() {
                over(draw, &names);
            }
        }
        sim::Router::Iron => {
            if let Some(dir) = dir.filter(|dir| mask & (1 << dir) != 0) {
                over(draw, &[format!("iron_item_{}_clear", DIRS[dir])]);
            }
        }
        sim::Router::Plain | sim::Router::WoodDiamond | sim::Router::Emzuli if MATERIALS[kind as usize].extracts => {
            if let Some(dir) = dir.filter(|dir| mask & (1 << dir) != 0) {
                let kind = MATERIALS[kind as usize].id;
                over(draw, &[format!("{kind}_{}_filled", DIRS[dir])]);
            }
        }
        _ => {}
    }
}
