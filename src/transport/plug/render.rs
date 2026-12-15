//! The client side: what a pipe's parts draw, which part the crosshair is on, and the models they
//! are drawn with. The parts come from what the server sends with the pipe's block entity
//! (`block_entity_data_received`), not from the client's merged copy of it. The whole draw is kept
//! by R0's `client::submit` after it: nothing here depends on the frame.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use super::{self as plug, geom, Around, Fittings, Snapshot};
use crate::transport;
use crate::util::Pos;

/// The turned model of every pluggable's model, by the id it was registered under.
static MODELS: Mutex<Option<HashMap<String, Option<ModelRef>>>> = Mutex::new(None);
/// What the server last sent of each pipe's parts.
static CLIENT: LazyLock<Mutex<HashMap<Pos, Fittings>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// The id a model written for the west face is registered under once turned to `side`:
/// `buildcrafttransport:plug_form/<namespace>/<path>/<face>`.
pub fn form_id(model: &str, side: usize) -> String {
    let (namespace, path) = model.split_once(':').unwrap_or(("minecraft", model));
    format!("buildcrafttransport:plug_form/{namespace}/{}/{}", path.replace('/', "_"), geom::SIDES[side])
}

/// The quarter-turns (x, y, z), as a blockstate gives them, that turn a model written for the
/// west face to face `side`: BCCE's `PlugBakerSimple.rotate(WEST, side)` about the block's centre.
pub fn turns(side: usize) -> [u8; 3] {
    match side {
        0 => [0, 0, 3],
        1 => [0, 0, 1],
        2 => [0, 1, 0],
        3 => [0, 3, 0],
        5 => [0, 2, 0],
        _ => [0, 0, 0],
    }
}

/// The standalone models the parts are drawn with: for `Hooks::standalone_models`. Each
/// pluggable's models, turned to every face at baking.
pub fn standalone_models(forms: &mut Vec<StandaloneModelForm>) {
    transport::client::batch::forms(forms);
    for side in 0..6 {
        let model="buildcrafttransport:plugs/stripes";
        forms.push(StandaloneModelForm::Rotated {id:form_id(model,side),model:model.to_owned(),turns:turns(side),uvlock:false});
    }
    for definition in plug::all() {
        for model in definition.models() {
            for side in 0..6 {
                let (asset, rotation) = match definition.oriented_model(model, side) {
                    Some(asset) => (asset, [0; 3]),
                    None => ((*model).to_owned(), turns(side)),
                };
                forms.push(StandaloneModelForm::Rotated { id: form_id(model, side), model: asset, turns: rotation, uvlock: false });
            }
        }
    }
}

/// Every model of [`standalone_models`] is baked: their handles are kept until the next load.
/// `Hooks::model_baking_completed`.
pub fn baked(host: &mut dyn ClientHost) {
    transport::client::batch::baked(host);
    let mut models = HashMap::new();
    for side in 0..6 {
        let id=form_id("buildcrafttransport:plugs/stripes",side);
        let resolved=Identifier::parse(&id).ok().and_then(|id|host.render_assets().model(&id).ok());
        models.insert(id,resolved);
    }
    for definition in plug::all() {
        for model in definition.models() {
            for side in 0..6 {
                let id = form_id(model, side);
                let resolved = Identifier::parse(&id).ok().and_then(|id| host.render_assets().model(&id).ok());
                models.insert(id, resolved);
            }
        }
    }
    let _ = MODELS.try_lock().map(|mut kept| *kept = Some(models));
}

/// A pluggable with models and no draw of its own: its model, turned to its face, shaded as terrain.
pub fn draw_models<P: plug::Pluggable + ?Sized>(definition: &P, draw: &mut dyn BlockEntityDrawContext, host: &dyn ClientHost, side: usize) {
    let models = MODELS.try_lock().ok().and_then(|kept| kept.as_ref().map(|models| definition.models().iter().filter_map(|model| models.get(&form_id(model, side)).copied().flatten()).collect::<Vec<_>>()));
    let _ = host;
    for model in models.unwrap_or_default() {
        let _ = draw.terrain_model(model, TerrainModelOptions::default());
    }
}

/// Draws one named pluggable model turned to `side`, for a pluggable whose look depends on its
/// data (the robot station chooses one of three models).
pub fn draw_model(draw: &mut dyn BlockEntityDrawContext, host: &dyn ClientHost, model: &str, side: usize) {
    let resolved = MODELS.try_lock().ok().and_then(|kept| {
        kept.as_ref().and_then(|models| models.get(&form_id(model, side)).copied().flatten())
    });
    let _ = host;
    if let Some(resolved) = resolved {
        let _ = draw.terrain_model(resolved, TerrainModelOptions::default());
    }
}

/// A new level came up: nothing of the old one is drawn.
pub fn reset() {
    let _ = CLIENT.try_lock().map(|mut client| client.clear());
}

/// Pipes of a chunk the client no longer has: forgotten.
pub fn forget_chunk(chunk: (i32, i32)) {
    let _ = CLIENT.try_lock().map(|mut client| client.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != chunk));
}

/// The joined faces of a pipe's state, read from the state's name (the host's string form).
fn joined_of(host: &dyn Host, state: BlockState) -> u8 {
    let Some(name) = host.block_state_string(state) else { return 0 };
    transport::mask_of(|key| {
        name.split_once('[')
            .and_then(|(_, rest)| rest.trim_end_matches(']').split(',').find(|property| property.starts_with(key) && property.ends_with("=true")))
            .map(|_| "true".to_owned())
    })
}

fn kind_of(host: &dyn Host, state: BlockState) -> &'static str {
    transport::kind_named(
        &host.block_state_string(state).and_then(|name| name.split_once('[').and_then(|(_, rest)| rest.trim_end_matches(']').split(',').find_map(|property| property.strip_prefix("kind="))).map(str::to_owned)).unwrap_or_default(),
    )
}

/// What the server sent of the pipe at `pos`: its parts, with its joins and kind from its state.
fn sent(host: &dyn ClientHost, level: LevelRef, pos: Pos) -> Option<(Fittings, BlockState)> {
    let mut fittings = CLIENT.try_lock().ok()?.get(&pos).cloned()?;
    let state = level.block_state(host, pos).filter(|state| state.block() == transport::block_key())?;
    fittings.joined = joined_of(host, state);
    fittings.kind = kind_of(host, state);
    Some((fittings, state))
}

/// The server's tag for a pipe's block entity arrived: it is what the pipe draws by.
pub fn received(host: &dyn ClientHost, entity: BlockEntityRef, tag: &Compound) {
    let Some(pos) = entity.position(host) else { return };
    let _ = CLIENT.try_lock().map(|mut client| {
        client.insert(pos, plug::read(tag));
    });
}

/// The pipe and its neighbours as a client sees them.
fn client_snapshot(host: &dyn ClientHost, level: LevelRef, pos: Pos, here: Fittings) -> Snapshot {
    Snapshot {
        pos,
        around: std::array::from_fn(|face| {
            let other: Pos = std::array::from_fn(|axis| pos[axis] + geom::NORMALS[face][axis]);
            sent(host, level, other).map(|(fittings, _)| Around::from(fittings))
        }),
        here,
    }
}

impl From<Fittings> for Around {
    fn from(fittings: Fittings) -> Self {
        Around { parts: fittings.parts(), structure: fittings.kind == "structure", colour: fittings.colour() }
    }
}

/// Draws the parts of the pipe at `pos` into its block entity. A pipe that holds none draws
/// nothing; what is drawn is kept by the caller.
pub fn submit(host: &dyn ClientHost, draw: &mut dyn BlockEntityDrawContext, pos: Pos, state: BlockState, nbt: &Compound) -> bool {
    transport::client::invalidate(pos);
    // Asked of every frame while items travel in the pipe: the saved tag is read once, and
    // `received` takes its place when the server sends another.
    let held = CLIENT.try_lock().ok().map(|mut client| {
        let held = client.entry(pos).or_insert_with(|| plug::read(nbt));
        (!held.is_empty()).then(|| held.clone())
    });
    let Some(mut fittings) = held.unwrap_or_else(|| Some(plug::read(nbt)).filter(|read| !read.is_empty())) else { return false };
    let animated = fittings.plugs.iter().flatten().any(|p| p.def.id()=="buildcraftsilicon:pulsar" && p.def.needs_tick(&p.data));
    if animated && !fittings.any_wire() && fittings.plugs.iter().flatten().count() == 1
        && let Some((side, plug)) = fittings.plugs.iter().enumerate().find_map(|(i, p)| Some((i, p.as_ref()?)))
        && let Some(slot) = crate::silicon::plug::devices::slot(&plug.data)
        && transport::behaviour::client_state(pos).is_some_and(|s| s.kind == transport::sim::WOOD_ITEM)
        && let Some(model) = MODELS.lock().ok().and_then(|m| m.as_ref()?.get(&form_id(plug.def.models()[2],side)).copied().flatten())
    {
        transport::client::batch::begin(pos, side, slot, model, draw.light());
    }
    for (side, plug) in fittings.plugs.iter().enumerate() {
        if let Some(plug) = plug {
            plug.def.draw_at(draw, host, pos, side, &plug.data);
        }
    }
    if !fittings.any_wire() {
        return animated;
    }
    fittings.joined = joined_of(host, state);
    fittings.kind = kind_of(host, state);
    let Some(level) = host.local_player().and_then(|player| player.level(host)) else { return animated };
    let snapshot = client_snapshot(host, level, pos, fittings);
    let light = draw.light();
    let segments = snapshot.betweens();
    let here = &snapshot.here;
    // Each segment as the box it is drawn in, with the axis it runs along.
    let bars: Vec<(usize, geom::Box16)> =
        segments.iter().map(|(index, _)| (geom::BETWEENS[*index].main, geom::between_box(&geom::BETWEENS[*index]))).collect();
    // The corners, then the segments: a segment is lit with its corner.
    let corners = (0..8).filter(|part| here.wires[*part] != 0).map(|part| {
        (geom::wire_box(part), here.wires[part], here.powered >> part & 1 != 0, Some(part), geom::corner_faces(part, &bars))
    });
    let spans = segments.iter().map(|(index, colour)| {
        let segment = &geom::BETWEENS[*index];
        let bounds = geom::between_box(segment);
        (bounds, *colour, here.powered >> segment.parts[0] & 1 != 0, None, geom::segment_faces(&bounds, segment.main))
    });
    for (bounds, colour, lit, corner, seen) in corners.chain(spans) {
        let sprite = format!("buildcrafttransport:wires/{}", plug::DYES[usize::from(colour.min(16).saturating_sub(1))]);
        if lit {
            draw.set_light(light | 0xf000);
        }
        draw_wire(draw, &sprite, &bounds, lit, corner, &seen);
        if lit {
            draw.set_light(light);
        }
    }
    animated
}

/// One wire box as BCCE's `PipeWireRenderer` draws it: a corner is a cube whose six faces show the
/// sprite's texel for its direction (column `x * 4 + y * 2 + z`) in the row of its power; a
/// segment shows the strip of its length along the main axis, in that row. Only the faces in
/// `seen` are drawn: the host keeps a block entity's draw as vertices it handles every frame.
fn draw_wire(draw: &mut dyn BlockEntityDrawContext, sprite: &str, bounds: &geom::Box16, lit: bool, corner: Option<usize>, seen: &[bool; 6]) {
    let row = if lit { 15.0 } else { 0.0 };
    // `cube` takes its box in texels, as a model's element does.
    let low: [f32; 3] = bounds[0].map(f32::from);
    let high: [f32; 3] = bounds[1].map(f32::from);
    if let Some(part) = corner {
        let column = f32::from(u8::from(geom::positive(part, 0)) * 4 + u8::from(geom::positive(part, 1)) * 2 + u8::from(geom::positive(part, 2)));
        let face = CubeFace::new(sprite).with_uv([column, row, column + 1.0, row + 1.0]);
        let _ = draw.cube(low, high, std::array::from_fn(|side| seen[side].then_some(face)), 0xffffff);
        return;
    }
    // The main axis is the one the box is longest along.
    let main = (0..3).max_by(|a, b| (high[*a] - low[*a]).total_cmp(&(high[*b] - low[*b]))).unwrap_or(0);
    let (along, across) = (f32::from(bounds[0][main]), f32::from(bounds[1][main]));
    let faces = std::array::from_fn(|face| {
        seen[face].then(|| {
            // On the top and bottom faces of a wire running north to south the length is the
            // texture's other way round, as a turned rectangle.
            if main == 2 && face < 2 {
                CubeFace::new(sprite).with_uv([15.0 - row, along, 16.0 - row, across])
            } else {
                CubeFace::new(sprite).with_uv([along, row, across, row + 1.0])
            }
        })
    });
    let _ = draw.cube(low, high, faces, 0xffffff);
}

/// The part the crosshair is on in the pipe at `pos`, which the host's outline was hit at
/// `point`, and the boxes to outline.
fn selection(host: &dyn ClientHost, level: LevelRef, pos: Pos, point: [f64; 3]) -> Option<(geom::Target, Vec<geom::Box16>)> {
    let here = sent(host, level, pos)?.0;
    let snapshot = client_snapshot(host, level, pos, here);
    let target = snapshot.select(eye(host)?, point);
    let boxes = geom::outline(&snapshot.here.parts(), |side| snapshot.plug_box(side), target);
    Some((target, boxes))
}

/// The local player's eye.
fn eye(host: &dyn ClientHost) -> Option<[f64; 3]> {
    host.local_player()?.entity().eye_position(host)
}

/// The part of a pipe the crosshair is on, and the boxes to outline. Asked of every frame by
/// [`outline`], since the host asks `block_highlight` only while the crosshair is on a block: one
/// remembered would stay drawn once the crosshair leaves for the sky.
pub fn aimed(host: &dyn ClientHost) -> Option<(Pos, geom::Target, Vec<geom::Box16>)> {
    if !host.playing() {
        return None;
    }
    let CrosshairTarget::Block { pos: aimed, hit, .. } = host.crosshair_target()? else { return None };
    let pos = [aimed.x, aimed.y, aimed.z];
    let level = host.local_player()?.level(host)?;
    if level.block_state(host, pos)?.block() != transport::block_key() {
        return None;
    }
    let (target, boxes) = selection(host, level, pos, hit.point)?;
    Some((pos, target, boxes))
}

/// Draws the outline of the part the crosshair is on, in place of the block's: for
/// `Hooks::submit_custom_geometry`. Only lines, a little outside the part so a wire's 1 px box
/// still shows around it.
pub fn outline(host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
    let Some((pos, _, boxes)) = aimed(host) else { return };
    let mut lines = Vec::with_capacity(boxes.len() * 12);
    for [low, high] in boxes {
        let point = |vertex: usize| {
            std::array::from_fn(|axis| {
                let texel = if vertex & (1 << axis) == 0 { f64::from(low[axis]) - 0.03 } else { f64::from(high[axis]) + 0.03 };
                f64::from(pos[axis]) + texel / 16.0
            })
        };
        for start in 0..8 {
            for axis in 0..3 {
                if start & (1 << axis) == 0 {
                    lines.push(WorldLine::new(point(start), point(start | (1 << axis)), 0x66000000, 2.0, WorldDepth::Tested));
                }
            }
        }
    }
    let _ = event.draw.lines(&lines);
}

pub fn gate_data(pos: Pos, side: usize, variant: u8) -> Option<std::sync::Arc<Compound>> {
    let table = CLIENT.try_lock().ok()?;
    let gate = table.get(&pos)?.plugs.get(side)?.as_ref()?;
    crate::silicon::gate::matches_variant(gate.def.id(), &gate.data, variant).then(|| gate.data.clone())
}

pub fn gate_at(pos: Pos, side: usize) -> bool {
    CLIENT.try_lock().is_ok_and(|table| table.get(&pos).and_then(|f| f.plugs.get(side))
        .and_then(Option::as_ref).is_some_and(|p| crate::silicon::gate::GATES.iter().any(|g| p.def.id() == g.id)))
}

/// 让客户端和服务端对插件物品与脉冲器开关使用同一次点击。
pub fn claim(h: &dyn ClientHost, event: &mut RightClickBlockEvent<'_>) -> bool {
    let c = *event.click;
    if c.stack.is_some() && h.player(c.player).and_then(|p| p.is_secondary_use_active(h)) == Some(true) {
        return false;
    }
    let Some(level) = h.level(c.dimension.key().id()) else { return false };
    if level.block(h, c.pos) != Some(crate::transport::block_key()) { return false; }
    if !c.stack.is_some_and(|s| super::pluggable_of(s.item()).is_some()) {
        let Some((pos, geom::Target::Plug(side), _)) = aimed(h) else { return false };
        if pos != c.pos || !CLIENT.try_lock().is_ok_and(|table| table.get(&pos)
            .and_then(|f| f.plugs.get(side)).and_then(Option::as_ref)
            .is_some_and(|p| p.def.id() == "buildcraftsilicon:pulsar")) { return false; }
    }
    *event.use_block = TriState::False;
    *event.use_item = TriState::False;
    *event.cancellation_result = InteractionResult::Success;
    true
}

pub fn tinted(draw:&mut dyn BlockEntityDrawContext,model:&str,side:usize,tint:u32) {
    if let Some(key) = MODELS.try_lock().ok().and_then(|m| m.as_ref()?.get(&form_id(model,side)).copied().flatten()) {
        let _ = draw.model(key, tint);
    }
}
