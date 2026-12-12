//! Items across a menu's data slots. A data slot carries 16 bits, too little for an item's name,
//! so a menu names an item by its place in the item registry's order: the same list
//! `host.item_keys()` gives the server and the client ("every item key in registry order, mod
//! items after vanilla's"). Beyond 32767 items a slot would wrap; a menu then shows no item there.
//!
//! The list is read from the host once per side and kept: the registries do not change while a
//! session is up.

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

use mod_api::*;

static TABLES: LazyLock<Mutex<BTreeMap<&'static str, Vec<ItemKey>>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));

fn with<R>(side: &'static str, load: impl FnOnce() -> Vec<ItemKey>, read: impl FnOnce(&[ItemKey]) -> R) -> R {
    let known = TABLES.lock().unwrap().get(side).cloned();
    let fresh = known.is_none();
    let keys = known.unwrap_or_else(load);
    if fresh {
        TABLES.lock().unwrap().insert(side, keys.clone());
    }
    read(&keys)
}

/// The client's item keys, in the registry's order. `read` is given them without any lock held.
pub fn with_client<R>(host: &dyn ClientHost, read: impl FnOnce(&[ItemKey]) -> R) -> R {
    with("client", || host.item_keys(), read)
}

/// The server's.
pub fn with_server<R>(host: &dyn ServerHost, read: impl FnOnce(&[ItemKey]) -> R) -> R {
    with("server", || host.item_keys(), read)
}

/// The item at `index` in the client's list.
pub fn client_key(host: &dyn ClientHost, index: i32) -> Option<ItemKey> {
    with_client(host, |keys| key(keys, index))
}

/// The item's place in the server's list.
pub fn server_index(host: &dyn ServerHost, item: ItemKey) -> Option<u16> {
    with_server(host, |keys| index(keys, item))
}

/// A new level: the lists are read again.
pub fn reset() {
    TABLES.lock().unwrap().clear();
}

/// The item at `index` of `keys`: nothing for 0 or past the end.
pub fn key(keys: &[ItemKey], index: i32) -> Option<ItemKey> {
    usize::try_from(index).ok().and_then(|index| keys.get(index)).copied()
}

/// Where `item` stands in `keys`, if it is one of the first 32767.
pub fn index(keys: &[ItemKey], item: ItemKey) -> Option<u16> {
    keys.iter().position(|known| *known == item).and_then(|index| u16::try_from(index).ok())
}

/// Writes `stack` into two data slots: its item's place in the server's list (0 for none) and
/// its count. What a menu reads back with [`client_key`].
pub fn publish(host: &dyn ServerHost, stack: Option<&ItemStack>, data: &mut Vec<i32>) {
    match stack {
        Some(stack) => {
            data.push(i32::from(server_index(host, stack.item()).unwrap_or(0)));
            data.push(stack.count().min(i32::MAX as u32) as i32);
        }
        None => data.extend([0, 0]),
    }
}

/// The stack two data slots carry ([`publish`]): none for an empty pair.
pub fn read(host: &dyn ClientHost, pair: Option<&[i32]>) -> Option<ItemStack> {
    let pair = pair.filter(|pair| pair.len() == 2 && pair[0] > 0 && pair[1] > 0)?;
    let (item, count) = (pair[0], pair[1]);
    client_key(host, item).and_then(|key| ItemStack::new(key, u32::try_from(count).unwrap_or(1)))
}
