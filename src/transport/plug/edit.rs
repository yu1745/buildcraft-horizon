//! Server side: the clicks, the breaks and the commands that change a pipe's parts, what a pipe
//! drops, and the part a ray meets. BCCE's `BlockPipeHolder.activatePipe`, its
//! `onDestroyededByPlayer` and `getPickStack`, on a pipe whose host gives a coarse outline: the
//! ray of the player's eye goes on from where the outline is hit to the part itself.

use mod_api::*;

use std::sync::{LazyLock, Mutex};

use super::{self as plug, geom, Fittings, Pipe, Pluggable, Plug, Snapshot};
use crate::transport;
use crate::util::Pos;

/// How far the server's own ray reaches: past the longest a player's may.
const REACH: f64 = 6.0;

/// The pipe block's part that takes the clicks on its parts and answers for its redstone.
pub struct PlugBlock;

#[mod_api::horizon_part]
impl BlockPart for PlugBlock {
    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let before = event.click.pos;
        let eye = host.player(event.click.player).and_then(|player| look(&*host, player)).map(|(eye, _)| eye);
        let reported = event.click.hit.point;
        let face = plug::face_of(event.click.hit.face);
        let (result, outcome) = use_item_on(host, event);
        note_click(before, eye, reported, face, event.click.hand, &outcome);
        result
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        use_without_item(host, event)
    }

    fn on_destroyed_by_player(&self, host: &mut dyn ServerHost, event: &mut OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
        on_destroyed(host, event)
    }

    fn clone_item_stack(&self, host: &dyn Host, event: &mut CloneItemStackEvent<'_>) -> Option<ItemStack> {
        pick(host, event)
    }

    /// `getDirectSignal`: what a pluggable set the pipe to give beyond that face.
    fn block_signal(&self, _level: &dyn LevelHost, event: &mut BlockSignalEvent) {
        if event.state.block() == transport::block_key() {
            event.signal = i32::from(plug::signal(event.dimension.key().id(), at(event.pos), event.face as usize));
        }
    }

    fn neighbor_changed(&self, _level: &mut dyn LevelTicksHost, event: &mut NeighborChangedEvent) {
        if event.state.block() == transport::block_key() {
            plug::neighbour_changed(event.dimension.key().id(), at(event.pos));
        }
    }

    fn on_neighbor_change(&self, _level: &dyn LevelHost, event: &mut OnNeighborChangeEvent) {
        if event.state.block() == transport::block_key() {
            plug::neighbour_changed(event.dimension.key().id(), at(event.pos));
        }
    }
}

/// A `BlockPos` as the mod numbers positions.
fn at(pos: BlockPos) -> Pos {
    [pos.x, pos.y, pos.z]
}

/// What a pipe broken whole drops besides itself: its pluggables and its wires, as BCCE's
/// `getDrops` lists them. `Hooks::block_drops`.
///
/// Each event on a pipe is noted for [`drop_trace`]: what it was given and what it left.
pub fn drops(level: &dyn LevelHost, event: &mut BlockDropsEvent<'_>) -> Flow {
    if event.state.block() != transport::block_key() {
        return Flow::Continue;
    }
    let at = [f64::from(event.pos.x) + 0.5, f64::from(event.pos.y) + 0.5, f64::from(event.pos.z) + 0.5];
    let mut note = format!("drops {:?} before={} entity={}", event.pos, event.drops.len(), event.block_entity.is_some());
    let Some(fittings) = event.block_entity.and_then(|entity| level.block_entity_data(entity)).map(|nbt| plug::read(&nbt)) else {
        note.push_str(" read=none");
        note_drops(note);
        return Flow::Continue;
    };
    let mut drops = Vec::new();
    for plug in fittings.plugs.iter().flatten() {
        drops.extend(plug.def.drops(&plug.data));
    }
    let plug_drops = drops.len();
    for colour in fittings.wires.into_iter().filter(|colour| *colour != 0) {
        drops.extend(plug::wire_item(colour).and_then(|item| ItemStack::new(item, 1)));
    }
    let wire_drops = drops.len() - plug_drops;
    event.drops.extend(drops.into_iter().map(|stack| ItemDrop::new(stack, at, [0.0; 3], 10)));
    note.push_str(&format!(" added={plug_drops}plugs+{wire_drops}wires after={}", event.drops.len()));
    note_drops(note);
    Flow::Continue
}

/// The last `block_drops` events on a pipe, oldest first: for a test to read (`bc trace`).
static DROP_TRACE: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));

const DROPS_KEPT: usize = 8;

fn note_drops(line: String) {
    let mut trace = DROP_TRACE.lock().unwrap();
    if trace.len() == DROPS_KEPT {
        trace.remove(0);
    }
    trace.push(line);
}

/// The last `block_drops` events on a pipe, oldest first, each after " | ".
pub fn drop_trace() -> String {
    DROP_TRACE.lock().unwrap().iter().map(|line| format!(" | {line}")).collect()
}

/// The player's eye and where they look (`Entity.getLookAngle`).
fn look(host: &dyn Host, player: PlayerRef) -> Option<([f64; 3], [f64; 3])> {
    let entity = player.entity();
    let eye = entity.eye_position(host)?;
    let [yaw, pitch] = entity.rotation(host)?;
    let (yaw, pitch) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
    Some((eye, [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()]))
}

/// The player's own ray from their eye to where they look, clipped by the host's outline.
fn ray(host: &dyn Host, player: PlayerRef, level: LevelRef) -> Option<([f64; 3], [f64; 3], Option<ClipHit>)> {
    let (eye, direction) = look(host, player)?;
    let reach = std::array::from_fn(|axis| eye[axis] + direction[axis] * REACH);
    let hit = level.clip(host, eye, reach, ClipBlock::Outline, ClipFluid::None);
    Some((eye, direction, hit))
}

/// The unit vector from `from` to `to`; `None` when they are the same point.
fn toward(from: [f64; 3], to: [f64; 3]) -> Option<[f64; 3]> {
    let span: [f64; 3] = std::array::from_fn(|axis| to[axis] - from[axis]);
    let length = span.iter().map(|value| value * value).sum::<f64>().sqrt();
    (length > 1e-9).then(|| span.map(|value| value / length))
}

/// What the player looks at in the pipe at `pos` (`BlockPipeHolder.rayTrace`): the host's outline
/// gives the point, then the ray goes on from it to the first real part. A click tells where the
/// client's crosshair met the outline (`reported`): the ray is the one from the eye through it,
/// which is what the player saw. A break tells no point: the ray is the server's own.
struct Aimed {
    snapshot: Snapshot,
    target: geom::Target,
    eye: [f64; 3],
    direction: [f64; 3],
    /// Where the ray meets the part, on the part itself.
    point: [f64; 3],
    /// The side the ray entered the part by where the part has a box of its own (the core's),
    /// else the side of the host's outline: the face a pluggable held against the pipe goes on.
    face: usize,
    /// The side of the host's outline the ray entered by, 0 to 5.
    outline_face: usize,
}

fn aimed(host: &dyn Host, player: PlayerRef, level: LevelRef, pos: Pos, reported: Option<([f64; 3], usize)>) -> Option<Aimed> {
    let name = level.dimension().id(host)?;
    let snapshot = plug::snapshot(&name, pos)?;
    let (eye, direction, hit) = ray(host, player, level)?;
    // The server's own look can still be the one of the tick before: a click that follows a turn
    // is handled before the turn is. The client's point is taken only where it is where it says:
    // on this pipe, within the arm's reach.
    let seen = reported.filter(|(point, _)| {
        (0..3).all(|axis| {
            let local = point[axis] - f64::from(pos[axis]);
            (-0.05..=1.05).contains(&local)
        }) && eye.iter().zip(point).map(|(a, b)| (a - b) * (a - b)).sum::<f64>() <= REACH * REACH
    });
    let (outline, face, direction) = match seen {
        Some((point, face)) => (point, face, toward(eye, point)?),
        None => match &hit {
            Some(hit) if !hit.miss && hit.block == pos => (hit.location, hit.face as usize, direction),
            _ => return None,
        },
    };
    let target = snapshot.select(eye, outline);
    // The point on the part itself: where the ray enters its box, else the outline's point. The
    // core and the arms are boxes too: BCCE's hit lands on the pipe's own shape, not on the
    // host's coarser outline, and a wire goes on the corner of that point (`activatePipe`).
    let bounds = match target {
        geom::Target::Plug(side) => Some(snapshot.plug_box(side)),
        geom::Target::Wire(part) => Some(geom::wire_box(part)),
        geom::Target::Between(index) => Some(geom::between_box(&geom::BETWEENS[index])),
        geom::Target::Core => Some(geom::CENTER),
        geom::Target::Arm(side) => Some(geom::arm(side)),
    };
    let origin: [f64; 3] = std::array::from_fn(|axis| eye[axis] - f64::from(pos[axis]));
    let point = bounds
        .and_then(|bounds| geom::entry_distance(origin, direction, &bounds))
        .map_or(outline, |distance| std::array::from_fn(|axis| eye[axis] + direction[axis] * distance));
    // The core takes a pluggable on the side of its own box the ray came in by, which is what
    // BCCE's hit on the core tells (`re.getDirection()`), not on the side of the host's coarser
    // outline: from above the pipe, the ray crosses the panel on the pipe's south face and lands
    // on the core's top.
    let own = matches!(target, geom::Target::Core)
        .then(|| geom::entry_face(origin, direction, &geom::CENTER))
        .flatten();
    Some(Aimed { snapshot, target, eye, direction, point, face: own.unwrap_or(face), outline_face: face })
}

/// The wire item's place (`activatePipe`): on a wire, the corner past the face the ray entered
/// it by, in this pipe or the next; anywhere else, the corner of the point the ray reached.
/// `reported_face` is the host's, for a wire the ray was inside of already.
fn wire_place(aimed: &Aimed, reported_face: usize) -> (Pos, usize) {
    match aimed.target {
        geom::Target::Wire(part) => {
            let origin: [f64; 3] = std::array::from_fn(|axis| aimed.eye[axis] - f64::from(aimed.snapshot.pos[axis]));
            let face = geom::entry_face(origin, aimed.direction, &geom::wire_box(part)).unwrap_or(reported_face);
            let (step, next) = geom::wire_offset(part, face);
            (std::array::from_fn(|axis| aimed.snapshot.pos[axis] + step[axis]), next)
        }
        _ => {
            let local = std::array::from_fn::<f64, 3, _>(|axis| (aimed.point[axis] - f64::from(aimed.snapshot.pos[axis])).rem_euclid(1.0));
            (aimed.snapshot.pos, corner(local[0] > 0.5, local[1] > 0.5, local[2] > 0.5))
        }
    }
}

fn corner(x: bool, y: bool, z: bool) -> usize {
    (usize::from(x) << 2) | (usize::from(y) << 1) | usize::from(z)
}

/// One edit of one pipe: the parts it has after it, in one transaction with what it costs.
struct Edit {
    pos: Pos,
    next: Fittings,
    /// A join of the pipe's own to write with it: the face, and whether it is joined.
    join: Option<(usize, bool)>,
    /// One of the stack in a player's hand, which a creative player is not asked for.
    cost: Option<(u128, Hand)>,
}

/// Writes `edit` into the pipe's block entity and its block's state, in one transaction with
/// what it costs; the server's table says so from the first write to the host, and is put back
/// if the transaction fails. Whether it held.
fn commit(host: &mut dyn ServerHost, level: LevelRef, name: &str, edit: &Edit) -> bool {
    let pos = edit.pos;
    let Some(entity) = host.block_entity(level, pos) else { return false };
    let mut patch = Compound::new();
    plug::write(&edit.next, &mut patch);
    let before = plug::fittings(name, pos);
    plug::store(name, pos, &edit.next);
    let done = host.transaction(|host, tx| -> Result<(), ()> {
        if let Some((player, hand)) = edit.cost
            && host.player(player).ok_or(())?.game_mode(&*host) != Some(GameMode::Creative)
        {
            let hand = ItemPlace::PlayerHand { player, hand };
            let resource = hand.resource(host).ok_or(())?;
            if hand.extract(host, tx, &resource, 1) != 1 {
                return Err(());
            }
        }
        // A property is written only when its value changes: written with the value the block
        // held, it costs the host a round of shape updates and neighbour notices all the same,
        // which is most of what an edit costs.
        let (held_plug, held_wire) = {
            let states = host.block_states();
            let state = level.block_state(&*host, pos);
            let holds = |key: &str| state.is_some_and(|state| state.property(&states, key).ok().flatten() == Some("true"));
            (holds("plug"), holds("wire"))
        };
        if held_plug != edit.next.any_plug() {
            host.set_block_property(pos, "plug", if edit.next.any_plug() { "true" } else { "false" });
        }
        if held_wire != edit.next.any_wire() {
            host.set_block_property(pos, "wire", if edit.next.any_wire() { "true" } else { "false" });
        }
        if let Some((side, joined)) = edit.join {
            host.set_block_property(pos, plug::SIDES[side], if joined { "true" } else { "false" });
        }
        entity.merge_data(host, patch).map(|_| ()).map_err(|_| ())
    });
    if done.is_err() {
        if let Some(before) = before {
            plug::store(name, pos, &before);
        }
        return false;
    }
    host.block_entity_sync(pos);
    true
}

/// What follows an edit of the pipe at `pos`: its connections and its neighbours' are checked at
/// the level's next tick, and a pluggable that was taken off is told so, once, with the pipe as
/// it is without it.
fn after(host: &mut dyn ServerHost, level: LevelRef, name: &str, pos: Pos, removed: Option<(usize, Plug)>) {
    transport::recheck(name, pos);
    for face in 0..6 {
        transport::recheck(name, plug::offset(pos, face));
    }
    let Some(mut fittings) = plug::fittings(name, pos) else { return };
    let before = fittings.clone();
    if let Some((side, plug)) = removed {
        let mut pipe = Pipe { host: &mut *host, level, pos, side, fittings: &mut fittings };
        plug.def.removed(&mut pipe, &plug.data);
    }
    let _ = plug::ask(host, level, pos, &mut fittings, |definition, _, pipe, data| definition.connection_changed(pipe, data));
    // What they changed is kept, be it their data or what they set the pipe to give.
    if fittings != before {
        plug::store(name, pos, &fittings);
        plug::write_one(host, level, name, pos);
    }
}

/// A pluggable is placed on the free face `side` of the pipe: `activatePipe`'s `onPlace`.
fn place(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    level: LevelRef,
    name: &str,
    snapshot: &Snapshot,
    side: usize,
    definition: &'static dyn Pluggable,
    stack: &ItemStack,
    hand: Option<Hand>,
) -> bool {
    if snapshot.here.plugs[side].is_some() || snapshot.here.unknown[side] {
        return false;
    }
    let mut next = snapshot.here.clone();
    let allowed = {
        let pipe = Pipe { host: &mut *host, level, pos: snapshot.pos, side, fittings: &mut next };
        definition.can_place(&pipe, side)
    };
    if !allowed || !definition.valid_stack(host, stack) {
        return false;
    }
    next.plugs[side] = Some(Plug { def: definition, data: definition.create_from(stack).into() });
    // A blocking pluggable on a joined face: the pipe lets go of it at once.
    let join = (next.blocking() >> side & 1 != 0 && snapshot.here.joined >> side & 1 != 0).then_some((side, false));
    let edit = Edit { pos: snapshot.pos, next, join, cost: hand.map(|hand| (player.uuid(), hand)) };
    commit(host, level, name, &edit) && {
        after(host, level, name, snapshot.pos, None);
        if hand.is_some() && let Some(plug) = &edit.next.plugs[side] {
            definition.placed(host, player, snapshot.here.joined >> side & 1 != 0, &plug.data);
        }
        true
    }
}

/// What taking the part aimed at off the pipe changes: the pipe after it, what it drops and the
/// face and pluggable that left, if one did. `None` for the pipe's core and arms: those are the pipe.
fn removal(snapshot: &Snapshot, target: geom::Target) -> Option<(Pos, Fittings, Vec<ItemStack>, Option<(usize, Plug)>)> {
    let mut next = snapshot.here.clone();
    let (mut drops, mut left) = (Vec::new(), None);
    let wire = |colour: u8, count: u32| plug::wire_item(colour).and_then(|item| ItemStack::new(item, count));
    match target {
        geom::Target::Plug(side) => {
            let plug = next.plugs[side].take()?;
            drops.extend(plug.def.drops(&plug.data));
            left = Some((side, plug));
        }
        geom::Target::Wire(part) => {
            let colour = next.wires[part];
            if colour == 0 {
                return None;
            }
            next.wires[part] = 0;
            drops.extend(wire(colour, 1));
        }
        geom::Target::Between(index) => {
            let segment = &geom::BETWEENS[index];
            let [near, far] = segment.parts;
            let colour = next.wires[near];
            if colour == 0 {
                return None;
            }
            // A segment inside one block is two wires; one to a neighbour is the one this pipe owns.
            let inside = segment.to.is_none();
            next.wires[near] = 0;
            if inside {
                next.wires[far] = 0;
            }
            drops.extend(wire(colour, if inside { 2 } else { 1 }));
        }
        geom::Target::Core | geom::Target::Arm(_) => return None,
    }
    for part in 0..8 {
        if next.wires[part] == 0 {
            next.powered &= !(1 << part);
        }
    }
    Some((snapshot.pos, next, drops, left))
}

/// The last right clicks on a pipe holder as the server had them, for `bc aim`: which hand, the
/// server's eye at the time, the point the client said it hit, and what came of the click. A
/// click the client never sent is told apart from one the mod saw and left alone.
static CLICKS: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));

const CLICKS_KEPT: usize = 4;

/// `value` to a hundredth of a block, for the note.
fn hundredths(values: [f64; 3]) -> [f64; 3] {
    values.map(|value| (value * 100.0).round() / 100.0)
}

fn note_click(pos: Pos, eye: Option<[f64; 3]>, reported: [f64; 3], face: Option<usize>, hand: Hand, outcome: &str) {
    let Ok(mut clicks) = CLICKS.lock() else { return };
    if clicks.len() == CLICKS_KEPT {
        clicks.remove(0);
    }
    clicks.push(format!(
        "{hand:?} hand on {pos:?}, the server's eye {}, the hit it was told {:?} on face {:?}: {}",
        eye.map_or("unknown".to_owned(), |eye| format!("{:?}", hundredths(eye))),
        hundredths(reported),
        face,
        outcome
    ));
}

/// The last clicks, oldest first, each after " | ".
pub fn click_trace() -> String {
    CLICKS.lock().unwrap().iter().map(|line| format!(" | {line}")).collect()
}

/// A player right-clicks the pipe with something in hand (`activatePipe`). What it led to, and
/// for [`note_click`], why nothing when nothing did.
fn use_item_on(host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> (Option<InteractionResult>, String) {
    let click = event.click;
    let Some(stack) = click.stack else { return (None, "left alone, nothing in hand".into()) };
    let Some(player) = host.player(click.player) else { return (None, "left alone, no such player".into()) };
    let Some(level) = player.level(&*host) else { return (None, "left alone, the player is in no level".into()) };
    let Some(name) = level.dimension().id(&*host) else { return (None, "left alone, the level has no name".into()) };
    let item = stack.item();
    // The client goes on to its off hand after every click whose main hand it could not see
    // succeed: the block's answer is the server's. So one click of a player arrives as the main
    // hand's use and then the off hand's; the second is the player's own only when the main hand
    // holds nothing a pipe takes.
    if click.hand == Hand::Off
        && (ItemPlace::PlayerHand { player: click.player, hand: Hand::Main }).stack(host).is_some_and(|main| pipe_item(&*host, main.item()))
    {
        return (None, "left alone, the off hand after the main hand's click".into());
    }
    let face = plug::face_of(click.hit.face).unwrap_or(0);
    let Some(aimed) = aimed(&*host, player, level, click.pos, Some((click.hit.point, face))) else {
        return (None, "left alone, the look meets no part of that pipe, or the click told a point off it".into());
    };
    // A pluggable that is clicked uses the click first.
    if let geom::Target::Plug(side) = aimed.target {
        let mut fittings = aimed.snapshot.here.clone();
        let dye=crate::core::brush::dye(host,stack);
        if (dye.is_some() || crate::core::items::is_clean_brush(host,item))
            && let Some(part)=fittings.plugs[side].as_mut()
            && part.def.id()=="buildcraftsilicon:facade"
            && crate::silicon::plug::mounted::paint(host,std::sync::Arc::make_mut(&mut part.data),dye).is_some()
        {
            plug::store(&name,click.pos,&fittings);
            plug::write_one(host,level,&name,click.pos);
            crate::core::paint::play_change_colour(host,level,click.pos,dye);
            if let Some(next)=crate::core::brush::worn(host,stack)
                && let Some(slot)=crate::core::hand_slot(host,&player,click.hand) {
                let _=player.set_inventory_slot(host,slot,Some(next));
            }
            return (Some(InteractionResult::Success),String::new());
        }
        let mut used = false;
        let saved = plug::ask(host, level, click.pos, &mut fittings, |definition, at, pipe, data| {
            if at == side {
                used |= definition.activate(pipe, data, player);
            }
        });
        if used {
            if saved {
                plug::store(&name, click.pos, &fittings);
                plug::write_one(host, level, &name, click.pos);
            }
            return (Some(InteractionResult::Success), String::new());
        }
    }
    let side = geom::Piece::side_of(aimed.target, aimed.face);
    // A wrench right click is not how BCCE takes a part off: `CustomRotationHelper` has no handler
    // for a pipe, so the click passes through and the part stays. A left-click break aimed at the
    // part takes it (`on_destroyed`, below); `bc wrench` remains the acceptance script's shortcut
    // for that break, and no longer stands for the item (docs/wp01.md).
    // A pluggable's item goes on the face aimed at, where none stands.
    if let Some(definition) = plug::pluggable_of(item) {
        let placed = place(
            host,
            player,
            level,
            &name,
            &aimed.snapshot,
            side,
            definition,
            stack,
            Some(click.hand),
        );
        return (placed.then_some(InteractionResult::Success), if placed { format!("a {} on the {} face of {:?}", definition.id(), plug::SIDES[side], aimed.snapshot.pos) } else { format!("its {} face takes no pluggable", plug::SIDES[side]) });
    }
    // A wire item lays a wire.
    if let Some(colour) = plug::wire_colour_of(item) {
        let (at, part) = wire_place(&aimed, aimed.outline_face);
        let Some(mut next) = plug::fittings(&name, at) else {
            return (None, format!("left alone, the wire would go on {at:?}, where the server holds no pipe"));
        };
        if next.wires[part] != 0 {
            return (None, format!("left alone, corner {part} of {at:?} holds a wire already"));
        }
        next.wires[part] = colour;
        // BlockPipeHolder.activatePipe 检查角点的六个邻接位置，包括本管的三条边。
        let connected = (0..6).any(|face| {
            let (step, neighbour) = geom::wire_offset(part, face);
            if step == [0; 3] {
                next.wires[neighbour] == colour
            } else {
                let pos = std::array::from_fn(|i| at[i] + step[i]);
                plug::fittings(&name, pos).is_some_and(|f| f.wires[neighbour] == colour)
            }
        });
        let edit = Edit { pos: at, next, join: None, cost: Some((click.player, click.hand)) };
        let held = commit(host, level, &name, &edit);
        if held && connected {
            crate::energy::advance::grant_player(host, player, "buildcrafttransport:logic_transportation");
        }
        return (held.then_some(InteractionResult::Success), if held { format!("a wire on corner {part} of {at:?}: {:?} entered by side {}", aimed.target, aimed.face) } else { format!("the pipe at {at:?} could not be written") });
    }
    // The pipe's own behaviour: a wrench turns a directional pipe or cycles a colour; the three
    // filtered pipes open their menus (`BlockPipeHolder.activatePipe` → `onPipeActivate`).
    if let Some(state) = level.block_state(&*host, click.pos) {
        let kind = transport::sim::material(transport::kind_of_state(&*host, state));
        let router = transport::sim::MATERIALS[kind as usize].router;
        let part = match aimed.target {
            geom::Target::Core => None,
            _ => Some(side),
        };
        let wrench = crate::core::wrench::is_wrench(&*host, stack);
        if wrench && transport::power::wrench(host, level, click.pos, part, Some(player)) {
            return (Some(InteractionResult::Success), format!("a wrench on the power pipe at {:?}", click.pos));
        }
        if router == transport::sim::Router::Propolis {
            return (transport::menu::open(host, &click, level, crate::compat::screen::MENU, kind), "蜂胶管".into());
        }
        if router == transport::sim::Router::Diamond {
            return (transport::menu::open(host, &click, level, transport::menu::DIAMOND, kind), format!("the diamond pipe's filters"));
        }
        if wrench && transport::behaviour::wrench(host, level, click.pos, part) {
            return (Some(InteractionResult::Success), format!("a wrench on the pipe at {:?}", click.pos));
        }
        if matches!(router, transport::sim::Router::WoodDiamond) && plug::pluggable_of(item).is_none() {
            return (transport::menu::open(host, &click, level, transport::menu::DIAMOND_WOOD, kind), format!("the diamond wooden pipe's filters"));
        }
        if router == transport::sim::Router::Emzuli {
            return (transport::menu::open(host, &click, level, transport::menu::EMZULI, kind), format!("the emzuli pipe's presets"));
        }
    }
    (None, "left alone, nothing in hand for a pipe".into())
}

/// An empty hand on the pipe: a pluggable that is clicked may use it.
fn use_without_item(host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
    let click = event.click;
    let player = host.player(click.player)?;
    let level = player.level(&*host)?;
    let name = level.dimension().id(&*host)?;
    let face = plug::face_of(click.hit.face).unwrap_or(0);
    let aimed = aimed(&*host, player, level, click.pos, Some((click.hit.point, face)))?;
    if aimed.target == geom::Target::Core || matches!(aimed.target, geom::Target::Arm(_)) {
        if let Some(state) = level.block_state(&*host, click.pos) {
            let kind = transport::sim::material(transport::kind_of_state(&*host, state));
            let router = transport::sim::MATERIALS[kind as usize].router;
            let id = match router {
                transport::sim::Router::Propolis => Some(crate::compat::screen::MENU),
                transport::sim::Router::Diamond => Some(transport::menu::DIAMOND),
                transport::sim::Router::WoodDiamond => Some(transport::menu::DIAMOND_WOOD),
                transport::sim::Router::Emzuli => Some(transport::menu::EMZULI),
                _ => None,
            };
            if let Some(id) = id {
                return transport::menu::open(host, &click, level, id, kind);
            }
        }
    }
    let geom::Target::Plug(side) = aimed.target else { return None };
    let mut fittings = aimed.snapshot.here.clone();
    let mut used = false;
    let saved = plug::ask(host, level, click.pos, &mut fittings, |definition, at, pipe, data| {
        if at == side {
            used |= definition.activate(pipe, data, player);
        }
    });
    if !used {
        return None;
    }
    if saved {
        plug::store(&name, click.pos, &fittings);
        plug::write_one(host, level, &name, click.pos);
    }
    Some(InteractionResult::Success)
}

/// A break takes the part the player aims at off and leaves the pipe; what it drops lies where
/// the pipe is, unless the player is creative. Aiming at the pipe's core, the break is the
/// game's own and the pipe goes whole through `block_drops`.
fn on_destroyed(host: &mut dyn ServerHost, event: &mut OnDestroyedByPlayerEvent<'_>) -> Option<bool> {
    let player = host.player(event.player)?;
    let level = player.level(&*host)?;
    let name = level.dimension().id(&*host)?;
    let aimed = aimed(&*host, player, level, event.pos, None)?;
    let Some((pos, next, drops, left)) = removal(&aimed.snapshot, aimed.target) else {
        return None;
    };
    let edit = Edit { pos, next, join: None, cost: None };
    if !commit(host, level, &name, &edit) {
        return Some(false);
    }
    after(host, level, &name, pos, left);
    if player.is_creative(&*host) != Some(true) {
        let at = pos.map(|value| f64::from(value) + 0.5);
        for stack in drops {
            let _ = level.spawn_item(host, at[0], at[1], at[2], stack, 20);
        }
    }
    Some(false)
}

/// `getCloneItemStack`: what a pick gives for the part the player aims at: a pluggable its pick,
/// a wire its item. The pipe's core and arms are left to the game, which gives the pipe's item.
fn pick(host: &dyn Host, event: &mut CloneItemStackEvent<'_>) -> Option<ItemStack> {
    if event.state.block() != transport::block_key() {
        return None;
    }
    // Told no player: of the level the block is in, the one whose own ray ends on the pipe.
    let aimed = online_players(host, event.dimension.key().id())?.into_iter().find_map(|player| {
        let level = player.level(host)?;
        aimed(host, player, level, at(event.pos), None)
    })?;
    let wire = |colour: u8| plug::wire_item(colour).and_then(|item| ItemStack::new(item, 1));
    match aimed.target {
        geom::Target::Plug(side) => aimed.snapshot.here.plugs[side].as_ref().and_then(|plug| plug.def.pick(&plug.data)),
        geom::Target::Wire(part) => wire(aimed.snapshot.here.wires[part]),
        geom::Target::Between(index) => wire(aimed.snapshot.here.wires[geom::BETWEENS[index].parts[0]]),
        geom::Target::Core | geom::Target::Arm(_) => None,
    }
}

/// The players of the level `dimension`, as a hook told no player finds them.
fn online_players(host: &dyn Host, dimension: &str) -> Option<Vec<PlayerRef>> {
    let level = host.level(dimension)?;
    level.online_players(host)
}

/// Whether `item` is one the pipe's parts answer to: a pluggable's item or a wire. The wrench is
/// not one of them: BCCE does not let it take a part off a right click, and the off-hand click
/// after a main-hand wrench belongs to the wrench.
fn pipe_item(_host: &dyn Host, item: ItemKey) -> bool {
    plug::pluggable_of(item).is_some() || plug::wire_colour_of(item).is_some()
}

/// `bc wrench <pos>`: takes the part aimed at off the pipe and gives it to the player, the debug
/// shortcut the acceptance script uses for a break aimed at one part. BCCE's real wrench does not
/// do this; its left-click break does (`on_destroyed`). The pipe's core and arms are not taken.
fn unwrench(host: &mut dyn ServerHost, player: PlayerRef, level: LevelRef, name: &str, aimed: &Aimed) -> bool {
    let Some((pos, next, drops, left)) = removal(&aimed.snapshot, aimed.target) else {
        return false;
    };
    let edit = Edit { pos, next, join: None, cost: None };
    if !commit(host, level, name, &edit) {
        return false;
    }
    after(host, level, name, pos, left);
    for stack in drops {
        let _ = player.give_stack(host, stack);
    }
    true
}

// ---------------------------------------------------------------------------------------
// The commands
// ---------------------------------------------------------------------------------------

pub type Argument<'a> = &'a dyn Fn(&str) -> Option<&'a CommandArgumentValue>;

fn position(argument: Argument<'_>) -> Result<Pos, String> {
    match argument("pos") {
        Some(CommandArgumentValue::BlockPos(pos)) => Ok(*pos),
        _ => Err("a block position is wanted".into()),
    }
}

fn side_of(argument: Argument<'_>) -> Result<usize, String> {
    match argument("side") {
        Some(CommandArgumentValue::String(word)) => {
            crate::util::direction(word).ok_or_else(|| format!("side must be one of {}", plug::SIDES.join(", ")))
        }
        _ => Err("a side is wanted".into()),
    }
}

fn word<'a>(argument: Argument<'a>, name: &str) -> Result<&'a str, String> {
    match argument(name) {
        Some(CommandArgumentValue::String(word)) => Ok(word),
        _ => Err(format!("a word is wanted for {name}")),
    }
}

/// What the server holds for the pipe at `pos`: the `bc plug` answer.
fn describe(name: &str, pos: Pos) -> Result<String, String> {
    let fittings = plug::fittings(name, pos).ok_or("no pipe there")?;
    let joined = (0..6).filter(|side| fittings.joined >> side & 1 != 0).map(|side| plug::SIDES[side]).collect::<Vec<_>>();
    let dye = |colour: u8| if colour == 0 { "-" } else { plug::DYES[usize::from(colour - 1)] };
    let mut plugs = String::new();
    for side in 0..6 {
        match (&fittings.plugs[side], fittings.unknown[side]) {
            (Some(plug), _) => plugs.push_str(&format!("{}={}:{} ", plug::SIDES[side], plug.def.id(), plug.data.len())),
            (None, true) => plugs.push_str(&format!("{}=? ", plug::SIDES[side])),
            (None, false) => {}
        }
    }
    let colours: Vec<&str> = fittings.wires.iter().map(|colour| dye(*colour)).collect();
    let mut outputs = String::new();
    for side in 0..6 {
        for colour in 1..=16 {
            if fittings.wire_output(side, colour) {
                outputs.push_str(&format!("{}:{} ", plug::SIDES[side], dye(colour)));
            }
        }
    }
    Ok(format!(
        "{pos:?} kind={} joined=[{}] plugs=[{}] wires=[{}] powered=0b{:08b} outputs=[{}] signal={:?} epoch={}",
        fittings.kind,
        joined.join(","),
        plugs,
        colours.join(","),
        fittings.powered,
        outputs,
        fittings.redstone,
        fittings.epoch
    ))
}

/// `bc plug <pos>` tells what the pipe holds. `bc plug <pos> <side> <id|none>` places a
/// pluggable or takes it off; `bc wire <pos> <corner 0-7> <colour|none>` lays a wire or takes it
/// off: both as a click would, without a player. `bc emit <pos> <side> <colour> <on|off>` feeds a
/// wire as a pluggable's action would; `bc signal <pos> <side> <0-15>` sets what the pipe gives
/// beyond a face; `bc input <pos> <side>` tells what the pipe reads from the block beyond a face;
/// `bc aim <pos>` names the part the player's look meets in the pipe there;
/// `bc wrench <pos>` takes the part the player looks at off and gives it to them.
pub fn command(host: &mut dyn ServerHost, what: &str, argument: Argument<'_>) -> Result<String, String> {
    let name = host.dimension();
    let level = host.level(&name).ok_or("no level")?;
    let pos = position(argument)?;
    let pipe = || plug::fittings(&name, pos).ok_or_else(|| "no pipe there".to_owned());
    let saved = |host: &mut dyn ServerHost, next: Fittings, join, left: Option<(usize, Plug)>| -> Result<String, String> {
        let edit = Edit { pos, next, join, cost: None };
        if !commit(host, level, &name, &edit) {
            return Err("the pipe's block entity is not there".into());
        }
        after(host, level, &name, pos, left);
        describe(&name, pos)
    };
    match what {
        "plug" if argument("side").is_none() => describe(&name, pos),
        "plug" => {
            let side = side_of(argument)?;
            let mut next = pipe()?;
            let mut left = None;
            match word(argument, "id")?.trim() {
                "none" | "-" => left = next.plugs[side].take().map(|plug| (side, plug)),
                id => {
                    // 仅供批量布置测试场景，不参与物品放置、门求值和供能。
                    let (id, data) = match id {
                        "buildcraftsilicon:facade/stone" => {
                            let state = Compound::from([("Name".into(), Tag::String("minecraft:stone".into()))]);
                            let phase = Compound::from([("state".into(), Tag::Compound(state))]);
                            let board = Compound::from([("states".into(), Tag::List(vec![Tag::Compound(phase)]))]);
                            ("buildcraftsilicon:facade", Some(Compound::from([("facade".into(), Tag::Compound(board))])))
                        }
                        "buildcraftsilicon:pulsar/manual" => ("buildcraftsilicon:pulsar",
                            Some(Compound::from([("manuallyEnabled".into(), Tag::Byte(1))]))),
                        _ => (id, None),
                    };
                    let definition = plug::lookup(id).ok_or_else(|| format!("no pluggable {id}"))?;
                    if next.plugs[side].is_some() {
                        return Err("a pluggable already stands there".into());
                    }
                    next.plugs[side] = Some(Plug { def: definition, data: data.unwrap_or_else(|| definition.create()).into() });
                }
            }
            next.unknown[side] = false;
            // A blocking pluggable on a joined face: the pipe lets go of it at once.
            let join = (next.plugs[side].as_ref().is_some_and(|plug| plug.def.blocks(&plug.data)) && next.joined >> side & 1 != 0)
                .then_some((side, false));
            saved(host, next, join, left)
        }
        "wire" => {
            let part = match argument("corner") {
                Some(CommandArgumentValue::Integer(value)) if (0..8).contains(value) => *value as usize,
                _ => return Err("a corner from 0 to 7 is wanted".into()),
            };
            let mut next = pipe()?;
            next.wires[part] = match word(argument, "colour")? {
                "none" | "-" => 0,
                word => plug::colour_named(word).ok_or_else(|| format!("no dye {word}"))?,
            };
            if next.wires[part] == 0 {
                next.powered &= !(1 << part);
            }
            saved(host, next, None, None)
        }
        "emit" => {
            let side = side_of(argument)?;
            let colour = plug::colour_named(word(argument, "colour")?).ok_or("no dye")?;
            let active = matches!(word(argument, "on")?, "on" | "true" | "1");
            plug::emit(&name, pos, side, colour, active);
            describe(&name, pos)
        }
        "signal" => {
            let side = side_of(argument)?;
            let value = match argument("level") {
                Some(CommandArgumentValue::Integer(value)) => (*value).clamp(0, 15) as u8,
                _ => return Err("a level from 0 to 15 is wanted".into()),
            };
            plug::output(host, level, &name, pos, Some(side), value);
            describe(&name, pos)
        }
        "input" => {
            // `IPipeHolder.getRedstoneInput`, read as a ticking pluggable reads it.
            let side = side_of(argument)?;
            let mut next = pipe()?;
            let value = {
                let mut pipe = Pipe { host, level, pos, side, fittings: &mut next };
                pipe.redstone_input(Some(side))
            };
            describe(&name, pos).map(|line| format!("input {value} | {line}"))
        }
        "aim" => {
            // The part a click or a break here acts on, as the server works it out: for a test.
            let player = host.players().acting_player().ok_or("a player must run this")?;
            let clicks = plug::click_trace();
            match aimed(&*host, player, level, pos, None) {
                Some(aimed) => Ok(format!("{:?}, entered by side {} at {:?}", aimed.target, aimed.face, aimed.point) + &clicks),
                // Not this pipe: the server's own view of the player is told, to tell a stale
                // one from a shape the ray meets first.
                None => Ok(format!(
                    "nothing: {}",
                    ray(&*host, player, level).map_or("no eye".to_owned(), |(eye, direction, hit)| format!(
                        "eye {eye:?} looking {direction:?}; the host's outline gives {}",
                        hit.map_or("nothing".to_owned(), |hit| format!(
                            "{} {:?} at {:?}{}",
                            if hit.miss { "a miss near" } else { "the block" },
                            hit.block,
                            hit.location,
                            if hit.inside { " (from inside)" } else { "" }
                        ))
                    ))
                )),
            }
        }
        "wrench" => {
            let player = host.players().acting_player().ok_or("a player must run this")?;
            let aimed = aimed(&*host, player, level, pos, None).ok_or("look at the pipe")?;
            unwrench(host, player, level, &name, &aimed).then_some(String::from("taken")).ok_or_else(|| "nothing to take".into())
        }
        _ => Err("unknown".into()),
    }
}
