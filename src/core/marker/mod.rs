//! Work package 19's markers: land marks (`marker_volume`), path marks (`marker_path`), the
//! marker connector, volume boxes, add-ons and locks.
//!
//! BCCE's `TileMarkerVolume`/`TileMarkerPath` keep their connection in a per-dimension marker
//! cache. Here that cache is [`graph::Graph`], persisted in a synchronized level attachment
//! (`saved.rs`). The block entity only supplies the per-block bits BCCE kept in the block:
//! `facing`, its support and the volume marker's redstone signal.
//!
//! **Machine interface.** [`area_at`] and [`path_at`] are BCCE's `IAreaProvider` and
//! `IPathProvider`; [`take_area`] and [`take_path`] are their `removeFromWorld`, which also drops
//! every claimed marker item. `provider_at` chooses by the block that stands there.

pub mod client;
pub mod graph;
pub mod saved;
pub mod volume;

use mod_api::*;
use std::sync::Arc;
use std::collections::BTreeSet;
use std::sync::{LazyLock, Mutex, OnceLock};

use graph::{Area, Kind, Pos};
use volume::{addon, Lock, LockTarget};

const VOLUME_BLOCK: &str = "buildcraftcore:marker_volume";
const PATH_BLOCK: &str = "buildcraftcore:marker_path";
const CONNECTOR_ITEM: &str = "buildcraftcore:marker_connector";
const VOLUME_BOX_ITEM: &str = "buildcraftcore:volume_box";
const VOLUME_ITEM: &str = "buildcraftcore:marker_volume";
const PATH_ITEM: &str = "buildcraftcore:marker_path";

static VOLUME_KEY: OnceLock<BlockKey> = OnceLock::new();
static PATH_KEY: OnceLock<BlockKey> = OnceLock::new();
static CONNECTOR_KEY: OnceLock<ItemKey> = OnceLock::new();
static VOLUME_BOX_KEY: OnceLock<ItemKey> = OnceLock::new();
static VOLUME_ITEM_KEY: OnceLock<ItemKey> = OnceLock::new();
static PATH_ITEM_KEY: OnceLock<ItemKey> = OnceLock::new();

/// Markers whose block has gone or whose support failed; the level tick removes them from the
/// graph and, for a failed support, breaks the block with its loot.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pending {
    Gone(String, Pos, Kind),
    /// A neighbour changed: re-read the marker's support and redstone input (BCCE's
    /// `BlockMarkerBase.updateShape` / `TileMarkerVolume.refreshSignalStateFromWorld`).
    Check(String, Pos, Kind),
}

static PENDING: LazyLock<Mutex<Vec<Pending>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static NEXT_ID: LazyLock<Mutex<u128>> = LazyLock::new(|| Mutex::new(1));
static CONNECTOR_USES: LazyLock<Mutex<u32>> = LazyLock::new(|| Mutex::new(0));
static LAST_USE: LazyLock<Mutex<String>> = LazyLock::new(|| Mutex::new(String::new()));
/// Advancement criteria granted since the world opened (``Hooks::player_advancement_progress``).
static GRANTED: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// Removals handled by one level tick; a large `/fill` cannot spend one callback on all of them.
const REMOVALS_A_TICK: usize = 64;
/// Neighbour re-checks handled by one level tick.
const CHECKS_A_TICK: usize = 64;

/// A marker's neighbour changed. This is BCCE's `neighborChanged`: nothing is scanned while the
/// world stands still.
pub fn enqueue_check(dimension: &str, pos: Pos, kind: Kind) {
    if let Ok(mut pending) = PENDING.lock()
        && pending.len() < 4096
        && !pending.contains(&Pending::Check(dimension.to_owned(), pos, kind))
    {
        pending.push(Pending::Check(dimension.to_owned(), pos, kind));
    }
}

/// `neighborChanged` on a marker block: its support or its redstone input may have changed.
pub fn neighbor_changed(level: &dyn LevelHost, dimension: &str, pos: Pos, state: BlockState) {
    let Some(name) = level.state_block(state) else { return };
    let kind = if name == VOLUME_BLOCK {
        Kind::Volume
    } else if name == PATH_BLOCK {
        Kind::Path
    } else {
        return;
    };
    enqueue_check(dimension, pos, kind);
}

pub fn volume_block() -> BlockKey {
    *VOLUME_KEY.get().expect("the marker block is registered before any hook asks")
}

pub fn path_block() -> BlockKey {
    *PATH_KEY.get().expect("the marker block is registered before any hook asks")
}

pub fn connector_key() -> ItemKey {
    *CONNECTOR_KEY.get().expect("the marker connector is registered before any hook asks")
}

pub fn volume_box_key() -> ItemKey {
    *VOLUME_BOX_KEY.get().expect("the volume box is registered before any hook asks")
}

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let volume = r.block_key(VOLUME_BLOCK);
    let path = r.block_key(PATH_BLOCK);
    let _ = VOLUME_KEY.set(volume);
    let _ = PATH_KEY.set(path);
    let _ = CONNECTOR_KEY.set(r.item_key(CONNECTOR_ITEM));
    let _ = VOLUME_BOX_KEY.set(r.item_key(VOLUME_BOX_ITEM));
    let _ = VOLUME_ITEM_KEY.set(r.item_key(VOLUME_ITEM));
    let _ = PATH_ITEM_KEY.set(r.item_key(PATH_ITEM));

    let volume_type = r.block_entity_type("marker_volume").blocks(&[VOLUME_BLOCK]).build();
    r.block_entity_part(&volume_type, MarkerVolume).map_err(|error| format!("{error:?}"))?;
    let path_type = r.block_entity_type("marker_path").blocks(&[PATH_BLOCK]).build();
    r.block_entity_part(&path_type, MarkerPath).map_err(|error| format!("{error:?}"))?;
    r.block_part(volume, MarkerNeighbour);
    r.block_part(path, MarkerNeighbour);

    r.item_part(connector_key(), Connector);
    r.item_part(volume_box_key(), VolumeBoxItem);
    r.item_part(*VOLUME_ITEM_KEY.get().unwrap(), MarkerBlockItem(Kind::Volume));
    r.item_part(*PATH_ITEM_KEY.get().unwrap(), MarkerBlockItem(Kind::Path));

    crate::core::map_location::register_reader(map_reader);
    addon::register_test_addon();
    Ok(())
}

pub fn client_reset() {
    client::reset();
}

pub fn reset() {
    if let Ok(mut pending) = PENDING.lock() {
        pending.clear();
    }
    saved::reset();
    client::reset();
}

pub fn level_loaded(host: &mut dyn ServerHost, dimension: &str) {
    saved::load(host, dimension);
}

pub fn unloaded(dimension: &str) {
    if let Ok(mut pending) = PENDING.lock() {
        pending.retain(|entry| match entry {
            Pending::Gone(dim, _, _) => dim != dimension,
            Pending::Check(dim, _, _) => dim != dimension,
        });
    }
    client::reset();
}

/// The block entity notice: the marker joins its graph. The level's saved graph may already
/// contain it after a reload, in which case nothing is written.
pub fn loaded(host: &mut dyn ServerHost, pos: Pos, kind: Kind) {
    saved::ensure(host);
    let mut markers = saved::markers(host);
    if markers.graph_mut(kind).add_marker(pos) {
        saved::store_markers(host, &markers);
    }
    enqueue_check(host.dimension(), pos, kind);
}

/// A placement item's `on_block_placed_by`: the clicked face becomes the marker's facing, and a
/// volume mark placed on an existing box's corner joins it (`TileMarkerVolume.onPlacedBy`).
pub fn placed(host: &mut dyn ServerHost, pos: Pos, face: BlockFace, kind: Kind) {
    let _ = host.set_block_property(pos, "facing", face_name(face));
    let mut markers = saved::markers(host);
    let mut changed = markers.graph_mut(kind).add_marker(pos);
    if kind == Kind::Volume {
        changed |= markers.volume.join_if_corner(pos);
    }
    if changed {
        saved::store_markers(host, &markers);
    }
    enqueue_check(host.dimension(), pos, kind);
}

/// `block_changed`: a marker block is gone. The graph is changed in the next level tick, where a
/// host write is allowed.
pub fn block_changed(dimension: &str, pos: Pos, old: BlockState, new: BlockState) {
    let old_kind = if old.block() == volume_block() {
        Some(Kind::Volume)
    } else if old.block() == path_block() {
        Some(Kind::Path)
    } else {
        None
    };
    let Some(kind) = old_kind else { return };
    let still = match kind {
        Kind::Volume => new.block() == volume_block(),
        Kind::Path => new.block() == path_block(),
    };
    if !still
        && let Ok(mut pending) = PENDING.lock()
        && pending.len() < 4096
    {
        pending.push(Pending::Gone(dimension.to_owned(), pos, kind));
    }
}

/// One level tick: marker removals, volume box editing and lock validity.
pub fn tick(host: &mut dyn ServerHost, level: LevelRef, dimension: &str) {
    process_removals(host, level, dimension);
    check_markers(host, level, dimension);
    volume_tick(host, level);
}

/// Support and the volume marker's redstone signal for the markers whose neighbour changed since
/// the last tick (BCCE's `updateShape` / `TileMarkerVolume.neighborChanged`). Nothing is scanned
/// when the world stands still: with no markers the queue is empty and no graph is cloned.
fn check_markers(host: &mut dyn ServerHost, level: LevelRef, dimension: &str) {
    let batch: Vec<Pending> = {
        let Ok(mut pending) = PENDING.lock() else { return };
        if pending.is_empty() {
            return;
        }
        let mut batch = Vec::new();
        let mut rest = Vec::new();
        for entry in pending.drain(..) {
            let same = match &entry {
                Pending::Gone(dim, _, _) => dim == dimension,
                Pending::Check(dim, _, _) => dim == dimension,
            };
            let check = matches!(entry, Pending::Check(_, _, _));
            if same && check && batch.len() < CHECKS_A_TICK {
                batch.push(entry);
            } else {
                rest.push(entry);
            }
        }
        *pending = rest;
        batch
    };
    if batch.is_empty() {
        return;
    }
    let mut markers = saved::markers(host);
    let mut changed = false;
    for entry in batch {
        let Pending::Check(_, pos, kind) = entry else { continue };
        let Some(state) = level.block_state(host, pos) else { continue };
        let matches = match kind {
            Kind::Volume => state.block() == volume_block(),
            Kind::Path => state.block() == path_block(),
        };
        if !matches {
            changed |= markers.graph_mut(kind).remove_marker(pos);
            continue;
        }
        if !supported(&*host, level, pos, facing(&*host, state)) {
            changed |= markers.graph_mut(kind).remove_marker(pos);
            let _ = level.destroy_block(host, pos, true, None, true);
            continue;
        }
        if kind == Kind::Volume
            && let Some(entity) = host.block_entity(level, pos)
        {
            let powered = level.has_neighbor_signal(host, pos);
            let showing = entity
                .data(&*host)
                .and_then(|data| match data.get(&"Signals".into()) {
                    Some(Tag::Byte(value)) => Some(*value != 0),
                    _ => None,
                })
                .unwrap_or(false);
            if powered != showing {
                let data = Compound::from([("Signals".into(), Tag::Byte(i8::from(powered)))]);
                let _ = entity.merge_data(host, data);
                host.block_entity_sync(pos);
            }
        }
    }
    if changed {
        saved::store_markers(host, &markers);
    }
}

fn process_removals(host: &mut dyn ServerHost, _level: LevelRef, dimension: &str) {
    let batch: Vec<Pending> = {
        let Ok(mut pending) = PENDING.lock() else { return };
        let mut batch = Vec::new();
        let mut rest = Vec::new();
        for entry in pending.drain(..) {
            let same = match &entry {
                Pending::Gone(dim, _, _) => dim == dimension,
                Pending::Check(dim, _, _) => dim == dimension,
            };
            if same && matches!(entry, Pending::Gone(_, _, _)) && batch.len() < REMOVALS_A_TICK {
                batch.push(entry);
            } else {
                rest.push(entry);
            }
        }
        *pending = rest;
        batch
    };
    if batch.is_empty() {
        return;
    }
    let mut markers = saved::markers(host);
    let mut changed = false;
    for entry in batch {
        match entry {
            Pending::Gone(_, pos, kind) => {
                changed |= markers.graph_mut(kind).remove_marker(pos);
            }
            Pending::Check(_, _, _) => {}
        }
    }
    if changed {
        saved::store_markers(host, &markers);
    }
}

/// `IAreaProvider.min()`/`max()`: the full box when the marker is connected, else its own cell.
pub fn area_at(host: &dyn Host, pos: Pos) -> Option<Area> {
    saved::markers(host).volume.area_at(pos)
}

/// `IPathProvider.getPath()`: the ordered markers, with a loop's first repeated at the end.
pub fn path_at(host: &dyn Host, pos: Pos) -> Option<Vec<Pos>> {
    saved::markers(host).path.path_at(pos)
}

/// `IAreaProvider.removeFromWorld`: take the box and return every marker item. BCCE always drops
/// claimed markers, even for a creative player, because the machine is converting them into its
/// own saved area.
pub fn take_area(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<Area> {
    let mut markers = saved::markers(host);
    let area = markers.volume.area_at(pos)?;
    // `TileMarkerVolume.removeFromWorld` does nothing without a connection: a lone marker is
    // not an area a machine can claim, and BCCE leaves it standing. `min`/`max` still answer
    // the marker's own cell.
    let Some(connection) = markers.volume.connection_for(pos) else {
        return Some(area);
    };
    let claimed: Vec<Pos> = connection.markers();
    for marker in &claimed {
        markers.volume.remove_marker(*marker);
    }
    saved::store_markers(host, &markers);
    for marker in claimed {
        drop_marker_block(host, level, marker);
    }
    Some(area)
}

/// `IPathProvider.removeFromWorld`.
pub fn take_path(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) -> Option<Vec<Pos>> {
    let mut markers = saved::markers(host);
    let path = markers.path.path_at(pos)?;
    if path.is_empty() {
        // `TileMarkerPath.removeFromWorld` walks `getPath()`, which is empty without a connection.
        return Some(path);
    }
    let claimed: BTreeSet<Pos> = path.iter().copied().collect();
    for marker in &claimed {
        markers.path.remove_marker(*marker);
    }
    saved::store_markers(host, &markers);
    for marker in claimed {
        drop_marker_block(host, level, marker);
    }
    Some(path)
}

fn drop_marker_block(host: &mut dyn ServerHost, level: LevelRef, pos: Pos) {
    if level.block_state(host, pos).is_some_and(|state| {
        state.block() == volume_block() || state.block() == path_block()
    }) {
        let _ = level.destroy_block(host, pos, true, None, true);
    }
}

/// What a marker block at `pos` offers, for package 20/22/23's machines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Provider {
    Area(Area),
    Path(Vec<Pos>),
}

pub fn provider_at(host: &dyn Host, pos: Pos) -> Option<Provider> {
    let markers = saved::markers(host);
    if let Some(area) = markers.volume.area_at(pos) {
        return Some(Provider::Area(area));
    }
    markers.path.path_at(pos).map(Provider::Path)
}

/// `TileMarkerVolume.isValidFromLocation`: outside the box and horizontally next to a corner.
pub fn area_valid_from(area: &Area, origin: Pos) -> bool {
    if area.contains(origin) {
        return false;
    }
    area.corners().into_iter().any(|corner| next_to(corner, origin))
}

fn next_to(one: Pos, two: Pos) -> bool {
    let diff = [one[0] - two[0], one[1] - two[1], one[2] - two[2]];
    let x = diff[0] == 1 || diff[0] == -1;
    let y = diff[1] == 1 || diff[1] == -1;
    if x && y {
        return false;
    }
    let z = diff[2] == 1 || diff[2] == -1;
    if y && z {
        return false;
    }
    x != z
}

fn map_reader(host: &dyn Host, entity: BlockEntityRef) -> Option<crate::core::map_location::Located> {
    let pos = entity.position(host)?;
    let markers = saved::markers(host);
    if let Some(area) = markers.volume.area_at(pos) {
        return Some(crate::core::map_location::Located::Area { min: area.min, max: area.max });
    }
    markers.path.path_at(pos).map(crate::core::map_location::Located::Path)
}

fn face_name(face: BlockFace) -> &'static str {
    match face {
        BlockFace::Down => "down",
        BlockFace::Up => "up",
        BlockFace::North => "north",
        BlockFace::South => "south",
        BlockFace::West => "west",
        BlockFace::East => "east",
        _ => "up",
    }
}

fn block_face(name: &str) -> BlockFace {
    match name {
        "down" => BlockFace::Down,
        "north" => BlockFace::North,
        "south" => BlockFace::South,
        "west" => BlockFace::West,
        "east" => BlockFace::East,
        _ => BlockFace::Up,
    }
}

fn normal(face: &str) -> [i32; 3] {
    match face {
        "down" => [0, -1, 0],
        "north" => [0, 0, -1],
        "south" => [0, 0, 1],
        "west" => [-1, 0, 0],
        "east" => [1, 0, 0],
        _ => [0, 1, 0],
    }
}

fn facing(host: &dyn Host, state: BlockState) -> &'static str {
    let states = host.block_states();
    match state.property(&states, "facing").ok().flatten() {
        Some("down") => "down",
        Some("north") => "north",
        Some("south") => "south",
        Some("west") => "west",
        Some("east") => "east",
        _ => "up",
    }
}

/// `BlockMarkerBase.canSurvive`: the block behind the clicked face supports a centre torch.
fn supported(host: &dyn Host, level: LevelRef, pos: Pos, face: &str) -> bool {
    let offset = normal(face);
    let behind = [pos[0] - offset[0], pos[1] - offset[1], pos[2] - offset[2]];
    level.block_face_sturdy(host, behind, block_face(face), SupportType::Center).unwrap_or(true)
}

fn is_map_location(stack: &ItemStack) -> bool {
    crate::core::items::MAP_KEY
        .get()
        .is_some_and(|key| stack.item() == *key)
}

pub struct MarkerVolume;

#[mod_api::horizon_part]
impl BlockPart for MarkerVolume {
    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let click = event.click;
        if let Some(stack) = click.stack
            && is_map_location(stack)
        {
            return Some(InteractionResult::Pass);
        }
        let player = host.player(click.player)?;
        let _level = player.level(&*host)?;
        let mut markers = saved::markers(&*host);
        markers.volume.manual_attempt(click.pos);
        saved::store_markers(host, &markers);
        Some(InteractionResult::Success)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let click = event.click;
        let mut markers = saved::markers(&*host);
        markers.volume.manual_attempt(click.pos);
        saved::store_markers(host, &markers);
        Some(InteractionResult::Success)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for MarkerVolume {
    fn block_entity_on_load(&self, side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        if let HostSide::Server(host) = side
            && let Some(pos) = event.entity.position(&*host)
        {
            loaded(&mut *host, pos, Kind::Volume);
        }
    }

    fn block_entity_update_tag(&self, event: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        let mut tag = Compound::new();
        let signals = match event.entity.nbt.get(&"Signals".into()) {
            Some(Tag::Byte(value)) => *value,
            _ => 0,
        };
        tag.insert("Signals".into(), Tag::Byte(signals));
        Some(tag)
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, _: &mut BlockEntityClientTicksEvent<'_>) {}

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        client::submit(host, event.draw, event.pos, Kind::Volume, &event.entity.nbt);
    }

    fn block_entity_render_bounding_box(&self, host: &dyn ClientHost, event: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        let bounds = client::bounds(host, event.pos, Kind::Volume, &event.entity.nbt);
        for (index, value) in bounds.into_iter().enumerate() {
            event.bounds[index] = value as f32;
        }
    }

    fn block_entity_view_distance(&self, _: &dyn ClientHost, event: &mut BlockEntityViewDistanceEvent<'_>) {
        event.distance = 256.0;
    }
}

pub struct MarkerPath;

/// `BlockMarkerBase.onNeighborChange` / `BlockMarkerVolume.neighborChanged`: a marker's own
/// support and redstone input are read again when a neighbour changes, never on a level-wide scan.
pub struct MarkerNeighbour;

#[mod_api::horizon_part]
impl BlockPart for MarkerNeighbour {
    fn neighbor_changed(&self, level: &mut dyn LevelTicksHost, event: &mut NeighborChangedEvent) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        let dimension = event.dimension.key().id();
        neighbor_changed(&*level, &dimension, pos, event.state);
    }
}

#[mod_api::horizon_part]
impl BlockPart for MarkerPath {
    fn use_item_on(&self, host: &mut dyn ServerHost, event: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        let click = event.click;
        if let Some(stack) = click.stack
            && is_map_location(stack)
        {
            return Some(InteractionResult::Pass);
        }
        let mut markers = saved::markers(&*host);
        markers.path.reverse_path(click.pos);
        saved::store_markers(host, &markers);
        Some(InteractionResult::Success)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let click = event.click;
        let mut markers = saved::markers(&*host);
        markers.path.reverse_path(click.pos);
        saved::store_markers(host, &markers);
        Some(InteractionResult::Success)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for MarkerPath {
    fn block_entity_on_load(&self, side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        if let HostSide::Server(host) = side
            && let Some(pos) = event.entity.position(&*host)
        {
            loaded(&mut *host, pos, Kind::Path);
        }
    }

    fn block_entity_client_ticks(&self, _: &dyn ClientHost, _: &mut BlockEntityClientTicksEvent<'_>) {}

    fn block_entity_submit(&self, host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
        client::submit(host, event.draw, event.pos, Kind::Path, &event.entity.nbt);
    }

    fn block_entity_render_bounding_box(&self, host: &dyn ClientHost, event: &mut BlockEntityRenderBoundingBoxEvent<'_>) {
        let bounds = client::bounds(host, event.pos, Kind::Path, &event.entity.nbt);
        for (index, value) in bounds.into_iter().enumerate() {
            event.bounds[index] = value as f32;
        }
    }

    fn block_entity_view_distance(&self, _: &dyn ClientHost, event: &mut BlockEntityViewDistanceEvent<'_>) {
        event.distance = 256.0;
    }
}

/// The marker's block item: set the facing and, for a volume mark, join a box corner.
pub struct MarkerBlockItem(pub Kind);

#[mod_api::horizon_part]
impl ItemPart for MarkerBlockItem {
    fn on_block_placed_by(&self, host: &mut dyn ServerHost, event: &mut OnBlockPlacedByEvent<'_>) {
        placed(host, event.pos, event.face, self.0);
    }
}

/// The marker connector: right-click in the air connects the marker line under the crosshair.
pub struct Connector;

#[mod_api::horizon_part]
impl ItemPart for Connector {
    fn use_item(&self, host: HostSide<'_>, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        // BCCE's client half is `PASS`. Here it is `Success`: see docs/wp19.md, differences.
        let HostSide::Server(host) = host else { return Some(InteractionResult::Success) };
        *CONNECTOR_USES.lock().unwrap() += 1;
        let Some(player) = host.player(event.player) else {
            *LAST_USE.lock().unwrap() = "no player".into();
            return None;
        };
        let Some((eye, look)) = look(&*host, player) else {
            *LAST_USE.lock().unwrap() = "no look".into();
            return None;
        };
        // `MarkerCache.CACHES`: volume first, then path. The first cache that connects wins and
        // the second is not asked (`break` in BCCE's loop).
        let mut markers = saved::markers(&*host);
        let mut changed = false;
        let mut connected = None;
        for kind in [Kind::Volume, Kind::Path] {
            let graph = markers.graph_mut(kind);
            let candidates: Vec<Pos> = graph.markers().collect();
            let mut best: Option<(Pos, Pos, f64, f64)> = None;
            for marker in candidates {
                for other in graph.valid_connections(marker) {
                    let mut pair = [marker, other];
                    pair.sort();
                    if best.is_some_and(|(a, b, _, _)| [a, b] == pair) {
                        continue;
                    }
                    let (distance_to_point, distance_to_line) = connector_line(eye, look, marker, other);
                    if distance_to_point > 3.0 || distance_to_line >= 0.3 {
                        continue;
                    }
                    let better = best.is_none_or(|(_, _, found_line, found_point)| {
                        distance_to_line < found_line
                            || (distance_to_line == found_line && distance_to_point < found_point)
                    });
                    if better {
                        best = Some((marker, other, distance_to_line, distance_to_point));
                    }
                }
            }
            if let Some((a, b, _, _)) = best {
                if graph.try_connect(a, b) || graph.try_connect(b, a) {
                    changed = true;
                    connected = Some(kind);
                    break;
                }
            }
        }
        if changed {
            saved::store_markers(host, &markers);
        }
        if let Some(kind) = connected {
            award_connection(&mut *host, player, kind);
        }
        // The volume-box action always runs after the caches, and its result is the item's.
        let used = connector_use(&mut *host, player);
        *LAST_USE.lock().unwrap() =
            format!("eye={eye:?} look={look:?} connected={connected:?} volume_box={used}");
        Some(if used { InteractionResult::SuccessServer } else { InteractionResult::Fail })
    }
}

/// BCCE's `AdvancementUtil.unlockAdvancement` after `ItemMarkerConnector.interactCache`: the
/// volume cache unlocks `buildcraftcore:markers`, the path cache `buildcraftcore:path_markers`.
/// The advancement data names a mod criterion trigger, so the game can fire it.
fn award_connection(host: &mut dyn ServerHost, player: PlayerRef, kind: Kind) {
    struct AlwaysConnect;
    impl CriterionTest for AlwaysConnect {
        fn test(&self, _: &dyn CriterionContext) -> Result<bool, CriterionTestError> {
            Ok(true)
        }
    }
    let trigger = match kind {
        Kind::Volume => "buildcraftcore:marker_connected",
        Kind::Path => "buildcraftcore:path_connected",
    };
    if let Ok(trigger) = Identifier::parse(trigger) {
        let _ = player.trigger_criterion(host, &trigger, Arc::new(AlwaysConnect));
    }
}

pub fn connector_uses() -> u32 {
    *CONNECTOR_USES.lock().unwrap()
}

pub fn last_use() -> String {
    LAST_USE.lock().unwrap().clone()
}

/// `player_advancement_progress`: keep what the game granted, so a test can see whether the
/// mod's criterion trigger completed an advancement (Horizon exposes no advancement query).
pub fn record_advancement(advancement: &str, criterion: &str, grant: bool) {
    if !grant
        || !(advancement.starts_with("buildcraftcore:")
            || advancement.starts_with("buildcraftenergy:")
            || advancement.starts_with("buildcraftfactory:")
            || advancement.starts_with("buildcraftbuilders:"))
    {
        return;
    }
    if let Ok(mut granted) = GRANTED.lock() {
        let row = format!("{advancement}/{criterion}");
        if !granted.contains(&row) {
            granted.push(row);
        }
    }
}

pub fn advancements() -> String {
    let granted = GRANTED.lock().map(|granted| granted.clone()).unwrap_or_default();
    format!("granted=[{}]", granted.join("; "))
}

fn look(host: &dyn Host, player: PlayerRef) -> Option<([f64; 3], [f64; 3])> {
    let entity = player.entity();
    let eye = entity.eye_position(host)?;
    let [yaw, pitch] = entity.rotation(host)?;
    let (yaw, pitch) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
    Some((eye, [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()]))
}

fn connector_line(eye: [f64; 3], look: [f64; 3], a: Pos, b: Pos) -> (f64, f64) {
    let start = [f64::from(a[0]) + 0.5, f64::from(a[1]) + 0.5, f64::from(a[2]) + 0.5];
    let end = [f64::from(b[0]) + 0.5, f64::from(b[1]) + 0.5, f64::from(b[2]) + 0.5];
    let mut ia = 0.0f64;
    let mut ib = 1.0f64;
    let mut step = 0.5f64;
    let mut best = start;
    let mut best_distance = f64::MAX;
    for _ in 0..10 {
        let pa: [f64; 3] = std::array::from_fn(|axis| start[axis] + (end[axis] - start[axis]) * ia);
        let pb: [f64; 3] = std::array::from_fn(|axis| start[axis] + (end[axis] - start[axis]) * ib);
        let va = closest_on_ray(pa, eye, look);
        let vb = closest_on_ray(pb, eye, look);
        let da = squared(pa, va);
        let db = squared(pb, vb);
        if da < db {
            best = pa;
            best_distance = da;
            ib -= step;
        } else {
            best = pb;
            best_distance = db;
            ia += step;
        }
        step /= 2.0;
    }
    (squared(best, eye).sqrt(), best_distance.sqrt())
}

fn closest_on_ray(point: [f64; 3], origin: [f64; 3], direction: [f64; 3]) -> [f64; 3] {
    let length = squared(direction, [0.0; 3]).sqrt();
    if length < 1e-9 {
        return origin;
    }
    let unit: [f64; 3] = direction.map(|value| value / length);
    let delta: [f64; 3] = std::array::from_fn(|axis| point[axis] - origin[axis]);
    let dot = (0..3).map(|axis| delta[axis] * unit[axis]).sum::<f64>();
    std::array::from_fn(|axis| origin[axis] + unit[axis] * dot)
}

fn squared(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|axis| (a[axis] - b[axis]).powi(2)).sum()
}

/// The volume box item: create a box in the cell the click points into.
pub struct VolumeBoxItem;

#[mod_api::horizon_part]
impl ItemPart for VolumeBoxItem {
    fn use_on(&self, host: HostSide<'_>, event: &mut UseOnEvent<'_>) -> Option<InteractionResult> {
        // `ItemVolumeBox.useOn` answers `PASS` on the client.
        let HostSide::Server(host) = host else { return Some(InteractionResult::Pass) };
        let player = host.player(event.player)?;
        let level = player.level(&*host)?;
        let at = [
            event.pos[0] + event.face[0],
            event.pos[1] + event.face[1],
            event.pos[2] + event.face[2],
        ];
        let mut data = saved::boxes(&*host);
        if data.at(at).is_some() || level.block_state(&*host, at).is_none() {
            return Some(InteractionResult::Fail);
        }
        let id = next_id(&*host, level);
        data.boxes.push(volume::VolumeBox::new(id, at));
        saved::store_boxes(host, &data);
        Some(InteractionResult::Success)
    }
}

fn next_id(host: &dyn ServerHost, level: LevelRef) -> u128 {
    let time = level.game_time(host).and_then(|time| u64::try_from(time).ok()).unwrap_or(0);
    let mut next = NEXT_ID.lock().unwrap();
    let value = *next;
    *next = next.wrapping_add(1);
    (u128::from(time) << 64) | u128::from(value)
}

/// `VolumeBoxToolActions.use`, driven by the marker connector.
pub fn connector_use(host: &mut dyn ServerHost, player: PlayerRef) -> bool {
    let Some((eye, look)) = look(&*host, player) else { return false };
    let uuid = player.uuid();
    let mut data = saved::boxes(&*host);
    if let Some(index) = data.boxes.iter().position(|volume_box| volume_box.is_editing_by(uuid)) {
        let volume_box = &mut data.boxes[index];
        let crouching = player.is_secondary_use_active(&*host) == Some(true);
        if crouching {
            volume_box.cancel_editing();
        } else {
            volume_box.confirm_editing();
        }
        saved::store_boxes(host, &data);
        return true;
    }

    // An add-on handle at a corner: sneak removes it, otherwise it answers the click.
    let mut addon_hit = None;
    for index in 0..data.boxes.len() {
        if data.boxes[index].is_editing() {
            continue;
        }
        if let Some((slot, distance)) = data.boxes[index].selects_slot(eye, look) {
            if addon_hit.is_none_or(|(_, _, found)| distance < found) {
                addon_hit = Some((index, slot, distance));
            }
        }
    }
    if let Some((index, slot, _)) = addon_hit {
        let volume_box = &mut data.boxes[index];
        if volume_box.has_addon_lock(slot) {
            return false;
        }
        if let Some(addon) = volume_box.addons.get_mut(&slot) {
            if player.is_secondary_use_active(&*host) == Some(true) {
                addon.on_removed();
                volume_box.addons.remove(&slot);
            } else {
                addon.on_right_click();
            }
            saved::store_boxes(host, &data);
            return true;
        }
    }

    let crouching = player.is_secondary_use_active(&*host) == Some(true);
    if crouching {
        let Some((id, _)) = data.nearest(eye, look) else { return false };
        let Some(index) = data.boxes.iter().position(|volume_box| volume_box.id == id) else { return false };
        if data.boxes[index].has_resize_lock() || data.boxes[index].has_remove_lock() {
            return false;
        }
        let mut volume_box = data.boxes.remove(index);
        for addon in volume_box.addons.values_mut() {
            addon.on_removed();
        }
        saved::store_boxes(host, &data);
        return true;
    }

    let mut best = None;
    for index in 0..data.boxes.len() {
        if data.boxes[index].is_editing() || data.boxes[index].has_resize_lock() {
            continue;
        }
        if let Some((corner, distance)) = data.boxes[index].selects_corner(eye, look) {
            if best.is_none_or(|(_, _, found)| distance < found) {
                best = Some((index, corner, distance));
            }
        }
    }
    let Some((index, corner, distance)) = best else { return false };
    let held = data.boxes[index].held_for_corner(corner);
    data.boxes[index].start_edit(uuid, held, distance.sqrt() + 0.5);
    saved::store_boxes(host, &data);
    true
}

/// The server side of an editing box and its locks, once per level tick.
pub fn volume_tick(host: &mut dyn ServerHost, level: LevelRef) {
    // A level with boxes but nobody editing one and no lock to re-check costs one map lookup:
    // BCCE hears editors and lock causes from events, not from a full scan every tick.
    if !saved::boxes_active(host) {
        return;
    }
    let mut data = saved::boxes(host);
    let mut dirty = false;
    let editing: Vec<u128> = data.boxes.iter().filter_map(|volume_box| volume_box.editing).collect();
    for volume_box in &mut data.boxes {
        if let Some(editor) = volume_box.editing {
            let Some(player) = player_by_uuid(host, editor) else {
                volume_box.pause_editing();
                dirty = true;
                continue;
            };
            let Some((eye, look)) = look(&*host, player) else { continue };
            let target = [
                (eye[0] + look[0] * volume_box.dist).floor() as i32,
                (eye[1] + look[1] * volume_box.dist).floor() as i32,
                (eye[2] + look[2] * volume_box.dist).floor() as i32,
            ];
            dirty |= volume_box.update_edit(target);
        } else if let Some(paused) = volume_box.paused
            && !editing.contains(&paused)
            && player_by_uuid(host, paused).is_some()
        {
            volume_box.resume_editing();
            dirty = true;
        }
    }
    for volume_box in &mut data.boxes {
        let before = volume_box.locks.len();
        volume_box.locks.retain(|lock| {
            level.block_state(host, lock.cause).is_none_or(|state| {
                state.block().id(&*host) == lock.block
            })
        });
        dirty |= before != volume_box.locks.len();
    }
    if dirty {
        saved::store_boxes(host, &data);
    }
}

fn player_by_uuid(host: &dyn ServerHost, uuid: u128) -> Option<PlayerRef> {
    host.players().server_players().into_iter().find(|player| player.uuid() == uuid)
}

/// Mount `addon` on the box containing `pos`, at the first free corner slot.
pub fn attach_test_addon(host: &mut dyn ServerHost, pos: Pos) -> Result<u8, String> {
    let mut data = saved::boxes(host);
    let Some(index) = data.boxes.iter().position(|volume_box| volume_box.area().contains(pos)) else {
        return Err("no volume box there".into());
    };
    let Some(mut addon) = addon::create("buildcraftcore:test_addon") else {
        return Err("the test addon is not registered".into());
    };
    if addon.single()
        && data.boxes[index].addons.values().any(|held| held.kind() == addon.kind())
    {
        return Err("that addon is already mounted".into());
    }
    let slot = (0..volume::SLOTS)
        .find(|slot| !data.boxes[index].addons.contains_key(slot))
        .ok_or("every corner slot is full")?;
    addon.on_added();
    data.boxes[index].addons.insert(slot, addon);
    saved::store_boxes(host, &data);
    Ok(slot)
}

/// Add a resize lock with the block at `cause` as its cause.
pub fn add_resize_lock(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, cause: Pos) -> Result<(), String> {
    let Some(state) = level.block_state(host, cause) else {
        return Err("the cause block is not loaded".into());
    };
    let block = state.block().id(&*host);
    let mut data = saved::boxes(host);
    let Some(volume_box) = data.at_mut(pos) else { return Err("no volume box there".into()) };
    volume_box.locks.push(Lock {
        cause,
        block,
        targets: vec![LockTarget::Resize],
    });
    saved::store_boxes(host, &data);
    Ok(())
}

/// Fire every test add-on mounted on a box containing `pos`, for the acceptance script.
pub fn click_addon(host: &mut dyn ServerHost, pos: Pos) -> Result<(), String> {
    let mut data = saved::boxes(host);
    let Some(volume_box) = data.at_mut(pos) else { return Err("no volume box there".into()) };
    let mut any = false;
    for addon in volume_box.addons.values_mut() {
        addon.on_right_click();
        any = true;
    }
    if !any {
        return Err("no addon mounted".into());
    }
    saved::store_boxes(host, &data);
    Ok(())
}

/// A one-line description for `/bc marker` and `/bc volume`.
pub fn describe_marker(host: &dyn Host, pos: Pos) -> String {
    let markers = saved::markers(host);
    if let Some(area) = markers.volume.area_at(pos) {
        let members: Vec<String> = markers
            .volume
            .connection_for(pos)
            .map(|connection| connection.markers().iter().map(|p| format!("{}, {}, {}", p[0], p[1], p[2])).collect())
            .unwrap_or_default();
        return format!(
            "volume min=[{},{},{}] max=[{},{},{}] members=[{}]",
            area.min[0], area.min[1], area.min[2], area.max[0], area.max[1], area.max[2], members.join("; ")
        );
    }
    if let Some(path) = markers.path.path_at(pos) {
        let members: Vec<String> = path.iter().map(|p| format!("{}, {}, {}", p[0], p[1], p[2])).collect();
        let looped = path.len() > 1 && path.first() == path.last();
        return format!("path loop={looped} members=[{}]", members.join("; "));
    }
    "not a marker".into()
}

pub fn describe_boxes(host: &dyn Host) -> String {
    let data = saved::boxes(host);
    let rows: Vec<String> = data
        .boxes
        .iter()
        .map(|volume_box| {
            let addons: Vec<String> = volume_box
                .addons
                .iter()
                .map(|(slot, addon)| format!("{slot}:{}", addon.kind()))
                .collect();
            let locks: Vec<String> = volume_box
                .locks
                .iter()
                .map(|lock| format!("{}#{:?}", lock.block, lock.targets))
                .collect();
            format!(
                "id={} min=[{},{},{}] max=[{},{},{}] editing={} addons=[{}] locks=[{}]",
                volume_box.id, volume_box.min[0], volume_box.min[1], volume_box.min[2],
                volume_box.max[0], volume_box.max[1], volume_box.max[2],
                volume_box.editing.is_some(), addons.join("; "), locks.join("; ")
            )
        })
        .collect();
    rows.join(" | ")
}

/// `/bc volume probe`: the acting player's eye and what each box's corner/add-on ray finds.
pub fn probe_boxes(host: &dyn Host, player: PlayerRef) -> Option<String> {
    let (eye, look) = look(host, player)?;
    let data = saved::boxes(host);
    let mut rows = Vec::new();
    for volume_box in &data.boxes {
        rows.push(format!(
            "id={} corner={:?} slot={:?}",
            volume_box.id,
            volume_box.selects_corner(eye, look),
            volume_box.selects_slot(eye, look)
        ));
    }
    Some(format!("eye={eye:?} look={look:?} {}", rows.join(" | ")))
}

/// Create a straight path of `count` path markers, with their blocks, for the performance check.
pub fn debug_path_line(host: &mut dyn ServerHost, level: LevelRef, start: Pos, step: Pos, count: i32) -> usize {
    let mut markers = saved::markers(host);
    let mut positions = Vec::new();
    let Some(state) = host.block_state_default(path_block()) else { return 0 };
    for index in 0..count.max(0) {
        let pos = [
            start[0] + step[0] * index,
            start[1] + step[1] * index,
            start[2] + step[2] * index,
        ];
        let _ = level.set_block(host, pos, state, BlockUpdateFlags::CLIENTS | BlockUpdateFlags::NEIGHBORS);
        markers.path.add_marker(pos);
        positions.push(pos);
    }
    if positions.len() >= 2 {
        for pair in positions.windows(2) {
            let _ = markers.path.try_connect(pair[0], pair[1]);
        }
    }
    saved::store_markers(host, &markers);
    positions.len()
}

/// `/bc marker` helper: the valid connections from a marker.
pub fn possible(host: &dyn Host, pos: Pos) -> Vec<Pos> {
    let markers = saved::markers(host);
    if markers.volume.has_marker(pos) {
        markers.volume.valid_connections(pos)
    } else {
        markers.path.valid_connections(pos)
    }
}

/// Exposed for package 20/22/23: the connector's right-click action.
pub fn use_connector(host: &mut dyn ServerHost, player: PlayerRef) -> bool {
    connector_use(host, player)
}

/// 规划器与标记连接器使用同一条视线、同一组角落命中盒。
pub fn addon_hit(host: &dyn Host, player: PlayerRef, data: &volume::VolumeData) -> Option<(u128,u8)> {
    let (eye, direction) = look(host,player)?;
    data.boxes.iter().filter(|v| !v.is_editing())
        .filter_map(|v| v.selects_slot(eye,direction).map(|(slot,d)| (v.id,slot,d)))
        .min_by(|a,b| a.2.total_cmp(&b.2)).map(|(id,slot,_)| (id,slot))
}
