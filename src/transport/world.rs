//! The server side of item pipes: what the world does for an item that leaves a pipe or is taken
//! out of an inventory, and the saved form of a level's travelling items.

use std::sync::Arc;

use mod_api::*;

use crate::inventory::nbt::{read_stack, stack_tag};
use crate::transport::sim::{self, Item, Net, Sink};

use crate::util::Pos;

/// The level a push of power or a tick runs in.
pub struct World<'a> {
    pub host: &'a mut dyn ServerHost,
    pub level: LevelRef,
}

impl Sink for World<'_> {
    type Stack = ItemStack;
    fn lens(&self, pos: Pos, side: u8) -> Option<sim::lens::Lens> {
        super::plug::lens(self.level, pos, side)
    }

    fn individual(&self, stack: &ItemStack) -> Option<sim::propolis::Individual> {
        crate::compat::screen::individual(stack)
    }

    fn insert(&mut self, pos: Pos, side: u8, stack: ItemStack) -> Option<ItemStack> {
        let Some(handler) = self.level.capability(self.host, &ITEMS, pos, Some(Direction::ALL[side as usize])) else {
            return Some(stack);
        };
        let count = stack.count();
        let resource = ItemResource::of(&stack);
        let mut rest = None;
        let _ = self.host.transaction(|host, tx| -> Result<(), ()> {
            let went = handler.insert_any(host, tx, &resource, count);
            rest = (went < count).then(|| resource.to_stack(count - went)).flatten();
            Ok(())
        });
        rest
    }

    fn drop(&mut self, pos: Pos, side: u8, stack: ItemStack) {
        // BCCE's `dropItem`: out of the pipe's side, moving away from it.
        let normal = sim::NORMAL[side as usize];
        let [x, y, z] = pos.map(f64::from);
        let at = std::array::from_fn::<f64, 3, _>(|axis| [x, y, z][axis] + 0.5 + f64::from(normal[axis]) * 0.5);
        let spawned = self.level.spawn_item_with_motion(
            self.host,
            at[0],
            at[1],
            at[2],
            stack,
            normal.map(|value| f64::from(value) * 0.1),
            10,
        );
        if let Ok(Some(entity)) = spawned {
            let now = self.level.game_time(self.host).unwrap_or(0);
            super::note_dropped(entity, now + 20, now);
        }
    }

    fn extract(&mut self, pos: Pos, side: u8, max: u32, execute: bool) -> Option<ItemStack> {
        let around = sim::offset(pos, side);
        let face = Some(Direction::ALL[sim::opposite(side) as usize]);
        let handler = self.level.capability(self.host, &ITEMS, around, face)?;
        for index in 0..handler.size(self.host) {
            let Some(resource) = handler.resource(self.host, index) else { continue };
            // 实际抽取时只做一次事务，模拟则在同一入口回滚。
            let mut taken = 0;
            let result = self.host.transaction(|host, tx| -> Result<(), ()> {
                taken = handler.extract(host, tx, index, &resource, max);
                if execute { Ok(()) } else { Err(()) }
            });
            if execute && result.is_err() {return None}
            if taken == 0 {continue}
            return (taken > 0).then(|| resource.to_stack(taken)).flatten();
        }
        None
    }

    fn extract_matching(&mut self, pos: Pos, side: u8, max: u32, execute: bool, wanted: &dyn Fn(&ItemStack) -> bool) -> Option<ItemStack> {
        let around = sim::offset(pos, side);
        let face = Some(Direction::ALL[sim::opposite(side) as usize]);
        let handler = self.level.capability(self.host, &ITEMS, around, face)?;
        for index in 0..handler.size(self.host) {
            let Some(resource) = handler.resource(self.host, index) else { continue };
            if !resource.to_stack(1).is_some_and(|one| wanted(&one)) {
                continue;
            }
            let mut taken = 0;
            let _ = self.host.transaction(|host, tx| -> Result<(), ()> {
                taken = handler.extract(host, tx, index, &resource, max);
                Err(())
            });
            if taken == 0 {
                continue;
            }
            if execute {
                taken = self
                    .host
                    .transaction(|host, tx| Ok::<u32, ()>(handler.extract(host, tx, index, &resource, taken)))
                    .unwrap_or(0);
            }
            return (taken > 0).then(|| resource.to_stack(taken)).flatten();
        }
        None
    }
}

/// One travelling item as it is saved: its `uid`, its 24 bytes and its stack.
pub fn item_tag(host: &dyn Host, item: &Item<ItemStack>) -> Tag {
    encoded_item(item, stack_tag(host, &item.stack))
}

fn encoded_item(item: &Item<ItemStack>, stack: Tag) -> Tag {
    let mut entry = Compound::new();
    entry.insert("u".into(), Tag::Long(item.uid));
    entry.insert("b".into(), Tag::ByteArray(item.encode().to_vec()));
    entry.insert("s".into(), stack);
    Tag::Compound(entry)
}

pub fn read_item(host: &dyn Host, tag: &Tag) -> Option<Item<ItemStack>> {
    let Tag::Compound(entry) = tag else { return None };
    let Tag::ByteArray(bytes) = entry.get(&"b".into())? else { return None };
    let mut item = Item::decode(read_stack(host, entry.get(&"s".into()))?, bytes.as_slice().try_into().ok()?)?;
    if let Some(Tag::Long(uid)) = entry.get(&"u".into()) {
        item.uid = *uid;
    }
    Some(item)
}

/// A pipe as it is saved: its position, the side a wooden pipe faces, and its items.
fn pipe_tag(pos: Pos, dir: i8, items: &[Item<ItemStack>], encode: &mut impl FnMut(&ItemStack) -> Tag) -> Tag {
    Tag::Compound(
        [
            ("p".into(), Tag::IntArray(pos.to_vec())),
            ("d".into(), Tag::Int(i32::from(dir))),
            ("items".into(), Tag::List(items.iter().map(|item| encoded_item(item, encode(&item.stack))).collect())),
        ]
        .into(),
    )
}

const NAMESPACE: &str = "buildcrafttransport";
/// Items a page of the saved travelling items holds, so no one value grows without bound.
const PAGE: usize = 200;

/// Saves the level's pipes that hold something (items, or a wooden pipe's facing): pages under the
/// level attachment `buildcrafttransport`.
pub fn save(host: &mut dyn ServerHost, net: &Net<ItemStack>) -> bool {
    let pipes: Vec<(Pos, i8, &[Item<ItemStack>])> = net
        .pipes
        .iter()
        .filter(|(_, pipe)| !pipe.items.is_empty() || pipe.dir >= 0)
        .map(|(pos, pipe)| (*pos, pipe.dir, pipe.items.as_slice()))
        .collect();
    let before = net_pages(host);
    let pages = pipes.len().div_ceil(PAGE).max(1);
    let mut meta = Compound::new();
    meta.insert("pages".into(), Tag::Int(pages as i32));
    meta.insert("next".into(), Tag::Long(net.next_uid));
    if !put(host, "items", meta) {
        return false;
    }
    // 仅本次保存内复用完整堆叠的编码，组件、数量不同则重新编码。
    let mut last: Option<(ItemStack, Tag)> = None;
    for page in 0..pages {
        let mut encode = |stack: &ItemStack| {
            if let Some((previous, tag)) = &last && previous == stack {
                return tag.clone();
            }
            let tag = stack_tag(host, stack);
            last = Some((stack.clone(), tag.clone()));
            tag
        };
        let listed: Vec<Tag> = pipes
            .iter()
            .skip(page * PAGE)
            .take(PAGE)
            .map(|(pos, dir, items)| pipe_tag(*pos, *dir, items, &mut encode))
            .collect();
        let body = Compound::from([("pipes".into(), Tag::List(listed))]);
        if !put(host, &format!("items_{page}"), body) {
            return false;
        }
    }
    for page in pages..before {
        let _ = host.attachments().discard(Holder::Level, NAMESPACE, &format!("items_{page}"), false);
    }
    true
}

/// Pages already stored, so a save that needs fewer clears the rest.
fn net_pages(host: &mut dyn ServerHost) -> usize {
    let pages = get(host, "items").and_then(|meta| meta.get(&"pages".into()).cloned());
    match pages {
        Some(Tag::Int(pages)) if pages > 0 => pages as usize,
        _ => 0,
    }
}

fn put(host: &mut dyn ServerHost, name: &str, data: Compound) -> bool {
    host.attachments()
        .store(
            Holder::Level,
            NAMESPACE,
            name,
            Arc::new(data.clone()),
            AttachmentForm {
                encoded: Some(data),
                policy: AttachmentPolicy {
                    copy_on_death: false,
                    sync: false,
                },
                write: AttachmentWrite::Set,
            },
        )
        .is_ok()
}

fn get(host: &mut dyn ServerHost, name: &str) -> Option<Compound> {
    let store = host.attachments();
    if let Ok(Some(value)) = store.decoded(Holder::Level, NAMESPACE, name)
        && let Some(compound) = value.downcast_ref::<Compound>()
    {
        return Some(compound.clone());
    }
    host.attachments().saved(Holder::Level, NAMESPACE, name).ok().flatten()
}

/// The pipes the level saved: each pipe's position, the side its wooden pipe faces, and its items.
pub fn load(host: &mut dyn ServerHost) -> Option<(i64, Vec<(Pos, i8, Vec<Item<ItemStack>>)>)> {
    let meta = get(host, "items")?;
    let next = match meta.get(&"next".into()) {
        Some(Tag::Long(next)) => *next,
        _ => 1,
    };
    let pages = match meta.get(&"pages".into()) {
        Some(Tag::Int(pages)) if *pages > 0 => *pages as usize,
        _ => 0,
    };
    let mut saved = Vec::new();
    for page in 0..pages {
        let pipes = get(host, &format!("items_{page}")).and_then(|page| page.get(&"pipes".into()).cloned());
        let Some(Tag::List(list)) = pipes else {
            return None;
        };
        for pipe in list {
            let Tag::Compound(pipe) = pipe else { return None };
            let pos = match pipe.get(&"p".into()) {
                Some(Tag::IntArray(pos)) if pos.len() == 3 => [pos[0], pos[1], pos[2]],
                _ => return None,
            };
            let dir = match pipe.get(&"d".into()) {
                Some(Tag::Int(dir)) if (0..6).contains(dir) => *dir as i8,
                _ => -1,
            };
            let items = match pipe.get(&"items".into()) {
                Some(Tag::List(items)) => items.iter().filter_map(|item| read_item(host, item)).collect(),
                _ => Vec::new(),
            };
            saved.push((pos, dir, items));
        }
    }
    Some((next, saved))
}
