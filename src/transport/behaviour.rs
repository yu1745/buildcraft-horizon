//! What each item pipe keeps of its own: the side a directional pipe faces, a lapis or daizuli
//! pipe's colour, a diamond pipe's filters, a diamond wooden pipe's mode, an emzuli pipe's paints.
//! The block entity's NBT is the truth (it is saved with the chunk and sent to clients in the
//! update tag); the level's pipe table reads it when the entity loads.
//!
//! The clicks follow BCCE's `PipeBehaviour.onPipeActivate`: a wrench turns a directional pipe or
//! cycles a lapis/daizuli colour, and the three filter menus open from the behaviour that has one.

use std::sync::{Arc, LazyLock, Mutex};

use mod_api::*;

use super::sim::{self, FilterMode, Router, MATERIALS};
use crate::util::Pos;

/// The filter slots a kind keeps: six sides of nine for a diamond pipe, nine for a diamond wooden
/// pipe, four presets for an emzuli pipe.
pub fn filter_count(kind: u8) -> usize {
    match MATERIALS[kind as usize].router {
        Router::Propolis => 54,
        Router::Diamond => 6 * 9,
        Router::WoodDiamond => 9,
        Router::Emzuli => 4,
        _ => 0,
    }
}

/// Whether a kind has a direction at all (`PipeBehaviourDirectional`).
pub fn directional(kind: u8) -> bool {
    kind == sim::STRIPES_ITEM || MATERIALS[kind as usize].extracts || matches!(MATERIALS[kind as usize].router, Router::Iron | Router::Daizuli)
}

/// A pipe's own state, apart from the level's table: what one of its menus shows and what a
/// wrench changes.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub kind: u8,
    pub rules: [u8; 6],
    /// `currentDir`, -1 for the centre.
    pub dir: i8,
    /// A lapis or daizuli pipe's dye, 0 to 15.
    pub colour: u8,
    /// The dye the pipe was painted with (`Pipe.colour`), `None` for unpainted.
    pub paint: Option<u8>,
    pub filters: Vec<Option<ItemStack>>,
    pub mode: FilterMode,
    /// The filter slot a diamond wooden or emzuli pipe is on, -1 for none.
    pub current: i8,
    /// `filterValid`: whether any filter slot holds something.
    pub valid: bool,
    pub slot_colours: [Option<u8>; 4],
    /// An emzuli pipe's active presets, bit `i` for slot `i` (`activeSlots`). Kept out of NBT
    /// for its TTL (BCCE does too), but the set itself is saved and sent to clients.
    pub active: u8,
}

impl State {
    pub fn new(kind: u8) -> Self {
        Self {
            kind,
            rules: [0; 6],
            dir: -1,
            colour: 0,
            paint: None,
            filters: vec![None; filter_count(kind)],
            mode: FilterMode::WhiteList,
            current: if MATERIALS[kind as usize].router == Router::WoodDiamond { 0 } else { -1 },
            valid: false,
            slot_colours: [None; 4],
            active: 0,
        }
    }
}

fn byte(nbt: &Compound, key: &str) -> Option<i8> {
    match nbt.get(&key.into()) {
        Some(Tag::Byte(value)) => Some(*value),
        Some(Tag::Int(value)) => Some(*value as i8),
        _ => None,
    }
}

/// The stack in slot `slot` of the ghost compound `key` (`WidgetPhantomSlot`'s stacks under
/// `filters`), read with the game's own decoder on either side.
fn filter_in(host: &dyn Host, nbt: &Compound, key: &str, slot: usize) -> Option<ItemStack> {
    let Tag::Compound(slots) = nbt.get(&key.into())? else { return None };
    let Tag::Compound(tag) = slots.get(&slot.to_string().as_str().into())? else { return None };
    ItemStack::from_nbt(host, tag)
}

fn store_filter(host: &dyn Host, nbt: &mut Compound, key: &str, slot: usize, stack: Option<&ItemStack>) {
    let entry = nbt.entry(key.into()).or_insert_with(|| Tag::Compound(Compound::new()));
    let Tag::Compound(slots) = entry else { return };
    match stack.and_then(|stack| stack.to_nbt(host)) {
        Some(tag) => {
            slots.insert(slot.to_string().as_str().into(), Tag::Compound(tag));
        }
        None => {
            slots.remove(&slot.to_string().as_str().into());
        }
    }
}

/// What the block entity's NBT says of a pipe of `kind`.
pub fn read(host: &dyn Host, nbt: &Compound, kind: u8) -> State {
    let mut state = State::new(kind);
    if let Some(Tag::ByteArray(rules)) = nbt.get(&"rules".into()) {
        state.rules = rules.as_slice().try_into().unwrap_or_default();
    }
    if directional(kind)
        && let Some(dir) = byte(nbt, "dir").filter(|dir| (-1..=5).contains(dir))
    {
        state.dir = dir;
    }
    if matches!(MATERIALS[kind as usize].router, Router::Lapis | Router::Daizuli) {
        state.colour = byte(nbt, "colour").filter(|colour| (0..=15).contains(colour)).map_or(0, |colour| colour as u8);
    }
    if MATERIALS[kind as usize].router != Router::Structure {
        state.paint = byte(nbt, "col").filter(|colour| (0..=15).contains(colour)).map(|colour| colour as u8);
    }
    for slot in 0..state.filters.len() {
        state.filters[slot] = filter_in(host, nbt, "filters", slot);
    }
    state.valid = state.filters.iter().any(Option::is_some);
    if let Some(mode) = byte(nbt, "mode") {
        state.mode = FilterMode::from_index(mode.max(0) as u8);
    }
    if let Some(current) = byte(nbt, "current") {
        state.current = current;
    } else if MATERIALS[kind as usize].router == Router::WoodDiamond {
        state.current = 0;
    }
    if MATERIALS[kind as usize].router == Router::Emzuli {
        match nbt.get(&"slotColours".into()) {
            Some(Tag::ByteArray(bytes)) if bytes.len() == 4 => {
                state.slot_colours = std::array::from_fn(|index| {
                    let value = bytes[index];
                    (1..=16).contains(&value).then_some(value - 1)
                });
            }
            _ => {}
        }
        state.active = byte(nbt, "active").filter(|active| (0..=15).contains(active)).map_or(0, |active| active as u8);
    }
    state
}

/// The state of a table pipe.
pub fn from_pipe(pipe: &sim::Pipe<ItemStack>) -> State {
    let kind = pipe.kind;
    let mut state = State::new(kind);
    state.rules = pipe.rules;
    state.dir = pipe.dir;
    state.colour = pipe.colour;
    state.paint = pipe.paint;
    for (slot, filter) in state.filters.iter_mut().enumerate() {
        *filter = pipe.filters[slot / 9][slot % 9].clone();
    }
    state.mode = pipe.mode;
    state.current = pipe.current;
    state.valid = pipe.valid;
    state.slot_colours = pipe.slot_colours;
    state.active = pipe.active;
    state
}

/// Writes `state` into a table pipe.
pub fn to_pipe(state: &State, pipe: &mut sim::Pipe<ItemStack>) {
    pipe.rules = state.rules;
    pipe.dir = state.dir;
    pipe.colour = state.colour;
    pipe.paint = state.paint;
    for slot in 0..state.filters.len() {
        pipe.filters[slot / 9][slot % 9] = state.filters[slot].clone();
    }
    pipe.mode = state.mode;
    pipe.current = state.current;
    pipe.valid = state.valid;
    pipe.slot_colours = state.slot_colours;
    pipe.active = state.active;
}

/// Writes only what the kind uses into the block entity's NBT (`PipeBehaviour.writeToNbt`).
pub fn write(host: &dyn Host, nbt: &mut Compound, state: &State) {
    let router = MATERIALS[state.kind as usize].router;
    if router == Router::Propolis {
        crate::util::put(nbt, "rules", Tag::ByteArray(state.rules.to_vec()));
    }
    if directional(state.kind) {
        crate::util::put(nbt, "dir", Tag::Byte(state.dir));
    }
    if matches!(router, Router::Lapis | Router::Daizuli) {
        crate::util::put(nbt, "colour", Tag::Byte(state.colour.min(15) as i8));
    }
    if router != Router::Structure {
        match state.paint {
            Some(colour) => crate::util::put(nbt, "col", Tag::Byte(colour.min(15) as i8)),
            None => {
                nbt.remove(&"col".into());
            }
        }
    }
    let mut any = false;
    for (slot, filter) in state.filters.iter().enumerate() {
        if filter.is_some() {
            any = true;
        }
        store_filter(host, nbt, "filters", slot, filter.as_ref());
    }
    if !any {
        nbt.remove(&"filters".into());
    }
    if matches!(router, Router::WoodDiamond | Router::Emzuli) {
        crate::util::put(nbt, "mode", Tag::Byte(state.mode.index() as i8));
        crate::util::put(nbt, "current", Tag::Byte(state.current));
    }
    if router == Router::Emzuli {
        let bytes = state.slot_colours.iter().map(|colour| colour.map_or(0, |dye| dye + 1)).collect();
        crate::util::put(nbt, "slotColours", Tag::ByteArray(bytes));
        crate::util::put(nbt, "active", Tag::Byte(state.active.min(15) as i8));
    }
    // The kind is saved with the behaviour so a client's update tag names it without guessing a
    // dimension from a bare position.
    crate::util::put(nbt, "kind", Tag::Byte(state.kind as i8));
}

/// What clients are told of a pipe (`block_entity_update_tag`): the kind and only the fields its
/// kind uses, copied from its saved NBT under one-letter keys. `None` for a kind with no state at
/// all, so a plain pipe's tag keeps no key. The block entity's NBT is the server's truth; a
/// client reads the same ghost stacks with `ItemStack::from_nbt`.
pub fn update_tag(nbt: &Compound, kind: u8) -> Option<Compound> {
    let router = MATERIALS[kind as usize].router;
    let interesting = directional(kind)
        || filter_count(kind) > 0
        || matches!(router, Router::Lapis | Router::Daizuli)
        || (router != Router::Structure && nbt.get(&"col".into()).is_some());
    if !interesting {
        return None;
    }
    let mut tag = Compound::new();
    crate::util::put(&mut tag, "k", Tag::Byte(kind as i8));
    for (from, to) in [("rules", "r"), ("dir", "d"), ("colour", "c"), ("col", "pc"), ("mode", "m"), ("current", "cf"), ("slotColours", "sc"), ("active", "a")] {
        if let Some(value) = nbt.get(&from.into()) {
            tag.insert(to.into(), value.clone());
        }
    }
    if let Some(filters) = nbt.get(&"filters".into()) {
        let Tag::Compound(filters) = filters else { return Some(tag) };
        if !filters.is_empty() {
            tag.insert("f".into(), Tag::Compound(filters.clone()));
            crate::util::put(&mut tag, "v", Tag::Byte(1));
        }
    }
    Some(tag)
}

/// The client's copy of a pipe's state from an update tag.
pub fn from_tag(host: &dyn Host, tag: &Compound) -> Option<State> {
    let kind = byte(tag, "k")?.max(0) as u8;
    let mut state = State::new(kind);
    if let Some(Tag::ByteArray(rules)) = tag.get(&"r".into()) {
        state.rules = rules.as_slice().try_into().unwrap_or_default();
    }
    if let Some(dir) = byte(tag, "d") {
        state.dir = dir;
    }
    if let Some(colour) = byte(tag, "c") {
        state.colour = colour.clamp(0, 15) as u8;
    }
    if let Some(colour) = byte(tag, "pc").filter(|colour| (0..=15).contains(colour)) {
        state.paint = Some(colour as u8);
    }
    if matches!(tag.get(&"f".into()), Some(Tag::Compound(_))) {
        for slot in 0..state.filters.len() {
            state.filters[slot] = filter_in(host, tag, "f", slot);
        }
    }
    state.valid = state.filters.iter().any(Option::is_some);
    if let Some(mode) = byte(tag, "m") {
        state.mode = FilterMode::from_index(mode.max(0) as u8);
    }
    if let Some(current) = byte(tag, "cf") {
        state.current = current;
    } else if MATERIALS[kind as usize].router == Router::WoodDiamond {
        state.current = 0;
    }
    if let Some(valid) = byte(tag, "v") {
        state.valid = valid != 0;
    }
    if let Some(Tag::ByteArray(bytes)) = tag.get(&"sc".into())
        && bytes.len() == 4
    {
        state.slot_colours = std::array::from_fn(|index| (1..=16).contains(&bytes[index]).then_some(bytes[index] - 1));
    }
    if let Some(active) = byte(tag, "a") {
        state.active = active.clamp(0, 15) as u8;
    }
    Some(state)
}

/// The client's copy of each pipe's state, by position (`block_entity_data_received`).
static CLIENT: LazyLock<Mutex<std::collections::HashMap<Pos, Arc<State>>>> =
    LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));

pub fn received(host: &dyn ClientHost, pos: Pos, tag: &Compound) {
    let Some(inner) = tag.get(&"i".into()) else { return };
    let Tag::Compound(inner) = inner else { return };
    if let Some(state) = from_tag(host, inner)
        && let Ok(mut client) = CLIENT.lock()
    {
        client.insert(pos, Arc::new(state));
    }
}

/// What the server last sent of the pipe at `pos`.
pub fn client_state(pos: Pos) -> Option<Arc<State>> {
    CLIENT.lock().ok()?.get(&pos).cloned()
}

pub fn forget_chunk(chunk: (i32, i32)) {
    if let Ok(mut client) = CLIENT.lock() {
        client.retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != chunk);
    }
}

pub fn reset_client() {
    if let Ok(mut client) = CLIENT.lock() {
        client.clear();
    }
}

/// The pipe's state, out of its block entity, or `None` when there is none there.
pub fn load(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, kind: u8) -> Option<State> {
    let entity = host.block_entity(level, pos)?;
    let nbt = entity.data(&*host)?;
    Some(read(&*host, &nbt, kind))
}

/// Writes a pipe's state into its block entity, syncs it and tells the level's table.
pub fn store(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, state: &State) -> bool {
    let Some(name) = level.dimension().id(&*host) else { return false };
    let Some(entity) = host.block_entity(level, pos) else { return false };
    // The whole saved compound, changed and put back: `merge_data` cannot remove a key, and a
    // cleared filter (`filters`) or paint (`col`) is a removed key.
    let Some(mut nbt) = entity.data(&*host) else { return false };
    write(&*host, &mut nbt, state);
    if entity.replace_data(host, nbt).is_err() {
        return false;
    }
    super::set_behaviour(&name, pos, state);
    super::fluid::state_changed(host, level, pos, state);
    host.block_entity_sync(pos);
    true
}

/// Queues the pipe's block entity to be synced at the level's next tick: a menu press changes
/// the NBT the host writes after the hook, and the synced tag must be built from that.
pub fn sync_later(name: &str, pos: Pos) {
    super::queue_sync(name, pos);
}

/// A wrench click, or a colour cycle, on the pipe at `pos` (`onPipeActivate`): `side` is the part
/// aimed at, `None` for the core. True when the click was the pipe's.
pub fn wrench(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, side: Option<usize>) -> bool {
    let Some(temp) = level.block_state(host, pos) else { return false };
    let kind = sim::material(super::kind_of_state(host, temp));
    let Some(mut state) = level
        .dimension()
        .id(&*host)
        .and_then(|name| super::state_at(&name, pos))
        .or_else(|| load(host, level, pos, kind))
    else {
        return false;
    };
    let router = MATERIALS[kind as usize].router;
    let states = host.block_states();
    let mask = super::mask_of(|key| temp.property(&states, key).ok().flatten().map(str::to_owned));
    if super::sim::flow(super::kind_of_state(&*host, temp)) == super::sim::Flow::Fluid {
        // A fluid pipe's facing is BCCE's `PipeBehaviourDirectional.onPipeActivate`: the core
        // advances, a joined face turns it there. An iron pipe joins a pipe or a container; a
        // wooden one only a container (its extraction side).
        let kind_name = super::kind_of_state(&*host, temp);
        let Some(params) = super::fluid::sim::params_named(kind_name) else { return false };
        if !params.directional {
            return false;
        }
        let name = level.dimension().id(&*host).unwrap_or_default();
        let valid = if params.router == super::fluid::sim::Router::Iron {
            mask
        } else {
            mask & !super::pipe_sides(&name, pos, mask)
        };
        let mut changed = false;
        match side {
            None => changed = advance(&mut state, valid),
            Some(side) if valid & (1 << side) != 0 => {
                if state.dir != side as i8 {
                    state.dir = side as i8;
                    changed = true;
                }
            }
            _ => {}
        }
        if changed {
            store(host, level, pos, &state);
        }
        return true;
    }
    let mut changed = false;
    match router {
        Router::Iron => {
            // The core turns it; a joined face turns it there; another face does nothing.
            if side.is_none() {
                changed |= advance(&mut state, mask);
            } else if let Some(side) = side.filter(|side| mask & (1 << side) != 0) {
                if state.dir != side as i8 {
                    state.dir = side as i8;
                    changed = true;
                }
            }
        }
        Router::Daizuli => {
            // The centre and the face it already faces change the colour; another joined face
            // turns it; another face does nothing.
            let centre_or_facing = side.is_none() || side == usize::try_from(state.dir).ok();
            if centre_or_facing {
                state.colour = next_colour(host, state.colour);
                changed = true;
            } else if let Some(side) = side.filter(|side| mask & (1 << side) != 0) {
                if state.dir != side as i8 {
                    state.dir = side as i8;
                    changed = true;
                }
            }
        }
        Router::Lapis => {
            state.colour = next_colour(host, state.colour);
            changed = true;
        }
        Router::Plain | Router::WoodDiamond | Router::Emzuli if MATERIALS[kind as usize].extracts => {
            let name = level.dimension().id(host).unwrap_or_default();
            let to_inventory = mask & !super::pipe_sides(&name, pos, mask);
            if side.is_none() {
                changed |= advance(&mut state, to_inventory);
            } else if let Some(side) = side.filter(|side| to_inventory & (1 << side) != 0) {
                if state.dir != side as i8 {
                    state.dir = side as i8;
                    changed = true;
                }
            }
        }
        _ => return false,
    }
    if changed {
        store(host, level, pos, &state);
    }
    true
}

/// The next colour, or the one before it when the player sneaks (`PipeBehaviourLapis.onPipeActivate`).
fn next_colour(host: &mut dyn ServerHost, colour: u8) -> u8 {
    let backwards = host
        .players()
        .acting_player()
        .and_then(|player| player.entity().is_shift_key_down(&*host))
        .unwrap_or(false);
    if backwards { (colour + 15) % 16 } else { (colour + 1) % 16 }
}

/// `advanceFacing` on the sides in `mask`; for a wooden pipe only the sides that join an
/// inventory, which the caller passes.
fn advance(state: &mut State, mask: u8) -> bool {
    let mask = if state.kind == sim::STRIPES_ITEM { !mask & 63 } else { mask };
    let next = sim::next_facing(state.dir, |side| side < 6 && mask & (1 << side) != 0);
    if next < 0 {
        return false;
    }
    state.dir = next;
    true
}
