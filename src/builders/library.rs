//! `buildcraftbuilders:library`: BCCE's `BlockElectronicLibrary` and `TileElectronicLibrary`.
//!
//! BCCE's client keeps a local blueprint directory and the server keeps its own; a download
//! copies content into the client's directory and an upload sends the actual bytes back. WASM has
//! no file system, so Horizon's library is the server's store seen through a list payload: the
//! download row re-issues the used blueprint it was given (the content is already in the
//! library), and the upload row turns a blank blueprint into the selected entry's used one. The
//! transfer still runs at BCCE's 50 ticks.

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use super::items;
use super::snapshot::snap::Key;
use super::storage;

pub const BLOCK: &str = "buildcraftbuilders:library";
pub const MENU: &str = "buildcraftbuilders:library";
pub const TRANSFER_TIME: i32 = 50;
pub const DATA_SLOTS: usize = 4;

/// The list a library screen shows: content hash, kind, name, owner, size. Encoded as text so
/// the client needs no snapshot contents to draw the rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub hash: [u8; 32],
    pub kind: u8,
    pub name: String,
    pub owner_name: String,
    pub size: [i32; 3],
}

fn encode_list(entries: &[Entry]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for entry in entries {
        out.extend_from_slice(&entry.hash);
        out.push(entry.kind);
        for side in entry.size {
            out.extend_from_slice(&side.to_le_bytes());
        }
        for text in [&entry.name, &entry.owner_name] {
            out.extend_from_slice(&(text.len() as u16).to_le_bytes());
            out.extend_from_slice(text.as_bytes());
        }
    }
    out
}

fn decode_list(bytes: &[u8]) -> Vec<Entry> {
    let mut out = Vec::new();
    let Some(count) = bytes.get(..4).and_then(|part| part.try_into().ok()).map(u32::from_le_bytes) else {
        return out;
    };
    let mut at = 4;
    for _ in 0..count.min(65536) {
        let Some(hash) = bytes.get(at..at + 32).and_then(|part| part.try_into().ok()) else { break };
        at += 32;
        let Some(kind) = bytes.get(at).copied() else { break };
        at += 1;
        let mut size = [0i32; 3];
        for side in &mut size {
            let Some(value) = bytes.get(at..at + 4).and_then(|part| part.try_into().ok()).map(i32::from_le_bytes) else {
                return out;
            };
            at += 4;
            *side = value;
        }
        let mut text = || -> Option<String> {
            let len = bytes.get(at..at + 2).and_then(|part| part.try_into().ok()).map(u16::from_le_bytes)?;
            at += 2;
            let text = bytes.get(at..at + len as usize)?;
            at += len as usize;
            String::from_utf8(text.to_vec()).ok()
        };
        let (Some(name), Some(owner_name)) = (text(), text()) else { break };
        out.push(Entry { hash, kind, name, owner_name, size });
    }
    out
}

static CLIENT_LIST: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
static LIST_TOKEN: std::sync::OnceLock<ToClient<ListPayload>> = std::sync::OnceLock::new();
/// The rows each player was last sent, by content key: a press names a row, never a live index
/// into a list that may have changed since that player's screen drew it.
static LAST_LIST: LazyLock<Mutex<BTreeMap<u128, Vec<[u8; 32]>>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));

#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct ListPayload {
    pub bytes: Vec<u8>,
}

fn receive_list(payload: ListPayload, _: &mut dyn IPayloadContext) -> Result<(), String> {
    let entries = decode_list(&payload.bytes);
    if let Ok(mut list) = CLIENT_LIST.lock() {
        *list = entries;
    }
    Ok(())
}

pub fn client_entries() -> Vec<Entry> {
    CLIENT_LIST.lock().map(|list| list.clone()).unwrap_or_default()
}

pub fn client_reset() {
    super::client_snapshots::client_reset();
    if let Ok(mut list) = CLIENT_LIST.lock() {
        list.clear();
    }
}

pub fn register_payloads(r: &mut dyn Registrar) {
    let mut handlers = r.payload_handlers();
    let mut payloads = handlers.registrar("1");
    let _ = LIST_TOKEN.set(payloads.play_to_client_typed(
        PayloadId("buildcraftbuilders:library_list".to_owned()),
        receive_list,
    ));
}

/// Sends the library list to one player.
pub fn send_list(host: &mut dyn ServerHost, player: PlayerRef) {
    let keys = storage::list(host);
    let mut hashes = Vec::with_capacity(keys.len());
    let mut entries = Vec::with_capacity(keys.len());
    for key in &keys {
        // Kind and size only: the list never needs the snapshot's contents.
        let Some((kind, size)) = storage::content_info(host, &key.hash) else { continue };
        let header = key.header.as_ref();
        hashes.push(key.hash);
        entries.push(Entry {
            hash: key.hash,
            kind,
            name: header.map_or_else(String::new, |header| header.name.clone()),
            owner_name: header.map_or_else(String::new, |header| header.owner_name.clone()),
            size,
        });
    }
    if let Ok(mut lists) = LAST_LIST.lock() {
        lists.insert(player.uuid(), hashes);
    }
    if let Some(token) = LIST_TOKEN.get() {
        let _ = token.send(host, player, &ListPayload { bytes: encode_list(&entries) });
    }
}

/// Every player with a library may show the changed rows: a deletion or a new scan must not
/// leave a stale list whose row numbers select another entry.
pub fn broadcast_list(host: &mut dyn ServerHost) {
    let players = host.players().server_players();
    for player in players {
        send_list(host, player);
    }
}

/// The content key of `player`'s row `index` in the list last sent to them.
pub fn row_key(player: PlayerRef, index: usize) -> Option<[u8; 32]> {
    LAST_LIST.lock().ok()?.get(&player.uuid()).and_then(|hashes| hashes.get(index).copied())
}

fn int(nbt: &Compound, key: &str) -> i32 {
    match nbt.get(&key.into()) {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    }
}

fn put_int(nbt: &mut Compound, key: &str, value: i32) {
    nbt.insert(key.into(), Tag::Int(value));
}

fn text_of(nbt: &Compound, key: &str) -> String {
    match nbt.get(&key.into()) {
        Some(Tag::String(value)) => value.to_string().unwrap_or_default(),
        _ => String::new(),
    }
}

fn put_text(nbt: &mut Compound, key: &str, value: &str) {
    nbt.insert(key.into(), Tag::String(value.into()));
}

pub fn reset() {
    client_reset();
    if let Ok(mut lists) = LAST_LIST.lock() {
        lists.clear();
    }
}

pub struct LibraryEntity;

#[mod_api::horizon_part]
impl BlockPart for LibraryEntity {}

#[mod_api::horizon_part]
impl BlockEntityPart for LibraryEntity {
    fn block_entity_ticks(&self, _: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_on_load(&self, side: HostSide<'_>, event: &mut BlockEntityOnLoadEvent) {
        crate::gui::menu::on_load(side, event);
    }

    /// BCCE's slot filters: the download input takes a used snapshot, the upload input a blank
    /// one; both outputs and the library's own arrangement take no insertion.
    fn can_place_item(&self, event: &mut CanPlaceItemEvent<'_>) -> Option<bool> {
        match event.slot {
            0 | 3 => Some(false),
            1 => Some(items::is_used_snapshot(event.stack)),
            2 => Some(items::is_blank_snapshot(event.stack)),
            _ => None,
        }
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        *event.reply = BlockEntityTickReply::Unchanged;
        let dim = host.dimension().to_owned();
        let Some(level) = host.level(&dim) else { return };
        let mut nbt = event.entity.nbt.clone();
        let down_out = event.entity.items.first().cloned().flatten();
        let down_in = event.entity.items.get(1).cloned().flatten();
        let up_in = event.entity.items.get(2).cloned().flatten();
        let up_out = event.entity.items.get(3).cloned().flatten();
        let mut changed = false;

        // Download: a used snapshot in slot 1 becomes the same used snapshot in slot 0. The key
        // being copied is remembered, so swapping the input restarts the transfer
        // (`onSlotChange` resets the progress) and a reload with the same input may continue.
        let download_key = down_in.as_ref().and_then(|stack| items::key_of(&*host, stack));
        let mut down = int(&nbt, "ProgressDown");
        let down_key_before = text_of(&nbt, "DownKey");
        if download_key.is_some() || down != -1 {
            let key = download_key.as_ref().map(|(_, key)| key);
            let same = key.is_some_and(|key| text_of(&nbt, "DownKey") == key.hex());
            let running = down_out.is_none() && key.is_some_and(|key| storage::has(host, key)) && (down < 0 || same);
            if running {
                let key = key.expect("a running download has a key");
                if down < 0 {
                    down = 0;
                    put_text(&mut nbt, "DownKey", &key.hex());
                }
                down += 1;
                if down >= TRANSFER_TIME {
                    event.entity.items.resize(4, None);
                    event.entity.items[0] = down_in.clone();
                    event.entity.items[1] = None;
                    down = -1;
                    put_text(&mut nbt, "DownKey", "");
                }
            } else {
                down = -1;
                put_text(&mut nbt, "DownKey", "");
            }
            changed |= down != int(&nbt, "ProgressDown") || text_of(&nbt, "DownKey") != down_key_before;
        }

        // Upload: a blank snapshot in slot 2 becomes the selected entry's used snapshot.
        let selected_hex = text_of(&nbt, "Selected");
        let selected_key = super::snapshot::sha256::from_hex(&selected_hex).map(|hash| Key { hash, header: None });
        let mut up = int(&nbt, "ProgressUp");
        let up_key_before = text_of(&nbt, "UpKey");
        let blank = up_in.as_ref().is_some_and(|stack| items::kind_of(&*host, stack).is_some() && items::key_of(&*host, stack).is_none());
        if blank || up != -1 {
            let same = selected_key.as_ref().is_some_and(|key| text_of(&nbt, "UpKey") == key.hex());
            let runs = blank
                && up_out.is_none()
                && (up < 0 || same)
                && selected_key.as_ref().is_some_and(|key| storage::has(host, key));
            if runs && let Some(key) = selected_key.as_ref() {
                if up < 0 {
                    up = 0;
                    put_text(&mut nbt, "UpKey", &key.hex());
                }
                up += 1;
                if up >= TRANSFER_TIME {
                    // One read of the contents, when the arrow reaches the end, not per tick.
                    if let Some(snapshot) = storage::get(host, key)
                        && let (Some(header), Some(stack)) = (snapshot.key.header.as_ref(), up_in.as_ref())
                        && let Some(used) = items::used_stack(&*host, snapshot.kind, &snapshot.key, header)
                    {
                        event.entity.items.resize(4, None);
                        event.entity.items[3] = Some(used);
                        event.entity.items[2] = stack.clone().shrink(1);
                    }
                    up = -1;
                    put_text(&mut nbt, "UpKey", "");
                }
            } else {
                up = -1;
                put_text(&mut nbt, "UpKey", "");
            }
            changed |= up != int(&nbt, "ProgressUp") || text_of(&nbt, "UpKey") != up_key_before;
        }

        if down != int(&nbt, "ProgressDown") {
            put_int(&mut nbt, "ProgressDown", down);
            changed = true;
        }
        if up != int(&nbt, "ProgressUp") {
            put_int(&mut nbt, "ProgressUp", up);
            changed = true;
        }
        // The selected row, so the client highlights it. It is its place in `storage::list`,
        // whose order the list payload keeps.
        let selected_row = if selected_hex.is_empty() {
            -1
        } else {
            selected_key
                .as_ref()
                .and_then(|key| storage::row_of(host, &key.hash))
                .map_or(-1, |index| index as i32)
        };
        let data = vec![down.max(0), up.max(0).min(TRANSFER_TIME), selected_row, 0];
        if event.entity.data != data {
            event.entity.data = data;
            changed = true;
        }
        crate::gui::menu::grown(host, event);
        if changed {
            event.entity.nbt = nbt;
            *event.reply = BlockEntityTickReply::Changed;
        }
        let _ = level;
    }

    fn block_entity_update_tag(&self, _: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(Compound::new())
    }

    fn screen(&self, _: &dyn Host, event: &mut ScreenEvent<'_>) -> Option<Screen> {
        (event.block == BLOCK).then(|| crate::gui::screen(&super::library_gui::SCREEN))
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        crate::gui::frame::draw(host, event.draw, event.origin, event.data, &super::library_gui::SCREEN);
    }

    fn screen_click(&self, host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        crate::gui::frame::click(host, event.at, event.right, &super::library_gui::SCREEN)
    }

    fn screen_tooltip(&self, host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        crate::gui::frame::tooltip(host, event.at, event.lines, &super::library_gui::SCREEN);
    }

    fn menu_button(&self, host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        crate::gui::frame::press(host, event, &super::library_gui::SCREEN);
    }

}

pub struct LibraryBlock;

#[mod_api::horizon_part]
impl BlockPart for LibraryBlock {
    fn state_for_placement(&self, level: &dyn LevelHost, event: &mut StateForPlacementEvent<'_>) -> Option<Option<BlockState>> {
        let facing = super::architect::placement_facing(event.context.yaw);
        let name = super::snapshot::rotate::DIRS[facing as usize];
        Some(level.state_with_property(event.state, "facing", name))
    }

    fn use_item_on(&self, _: &mut dyn ServerHost, _: &mut UseItemOnEvent<'_>) -> Option<InteractionResult> {
        Some(InteractionResult::TryWithEmptyHand)
    }

    fn use_without_item(&self, host: &mut dyn ServerHost, event: &mut UseWithoutItemEvent<'_>) -> Option<InteractionResult> {
        let level = host.player(event.click.player)?.level(host)?;
        let pos = event.click.pos;
        if let Some(entity) = host.block_entity(level, pos) {
            let mut data = Vec::with_capacity(DATA_SLOTS);
            data.resize(DATA_SLOTS, 0);
            let _ = entity.set_data_slots(host, data);
        }
        if let Some(player) = host.player(event.click.player) {
            send_list(host, player);
        }
        crate::gui::menu::open(host, event.click, level)
    }
}

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let block = r.block_key(BLOCK);
    let kind = r.block_entity_type("library").blocks(&[BLOCK]).build();
    r.block_entity_part(&kind, LibraryEntity).map_err(|error| format!("{error:?}"))?;
    r.block_part(block, LibraryBlock);
    let _item = r.item_key(BLOCK);
    let rules = crate::gui::menu::Rules {
        outputs: &[0, 3],
        filters: &[(1, items::is_used_snapshot), (2, items::is_blank_snapshot)],
        ..Default::default()
    };
    crate::gui::menu::declare(BLOCK, MENU, rules);
    r.block_container(&block, rules.container(4, MENU));
    register_payloads(r);
    Ok(())
}
