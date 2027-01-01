//! Fluid on items: the component a container item carries its fluid in, the fluid handler of such
//! an item and of the buckets of BCCE's fluids, what the item shows and says, and the drops of a
//! fluid whose block goes away (`FluidDropRuntime`).
#![allow(dead_code)]

use std::sync::{Mutex, OnceLock};

use mod_api::*;

use crate::fluid::table;

/// The component a container item carries its fluid in: `{fluid: id, amount: mB, components?}`.
pub const CONTENT: &str = "buildcraftlib:fluid_content";

/// `FluidType.BUCKET_VOLUME`.
pub const BUCKET: u32 = 1000;

/// The debug container item: no creative tab, no recipe; `/give buildcraftlib:fluid_canister`.
pub const CANISTER: &str = "buildcraftlib:fluid_canister";
pub const CANISTER_CAPACITY: u32 = 16_000;

/// The item keys `register` resolved.
pub struct Keys {
    pub empty_bucket: ItemKey,
    /// The bucket item of each of BCCE's fluids, by the fluid's id.
    pub buckets: Vec<(String, ItemKey)>,
    /// The item a partial amount drops as, until work package 01's fragile shard is registered.
    pub canister: ItemKey,
    /// The fragile fluid shard, once a work package registers it (`register_shard`).
    pub shard: Option<ItemKey>,
}

static KEYS: OnceLock<Keys> = OnceLock::new();
static SHARD: Mutex<Option<ItemKey>> = Mutex::new(None);
/// Set while the empty bucket's handler asks for the game's own (water and lava), so this mod's
/// provider of it steps aside for that one lookup.
static ASKING_GAME: Mutex<bool> = Mutex::new(false);

pub fn keys() -> &'static Keys {
    KEYS.get().expect("registered")
}

/// The component's id as the game registers it; the registration hook asks for this.
pub fn component_id() -> &'static str {
    CONTENT
}

fn content_id() -> ComponentId {
    ComponentId::new(CONTENT).expect("our own component")
}

/// What a container item holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    /// The fluid's registered id.
    pub fluid: String,
    /// Millibuckets.
    pub amount: u32,
    /// The fluid's data components, if it has any.
    pub components: Option<Compound>,
}

/// What `stack` holds, if it is a container item with fluid in it.
pub fn contents(stack: &ItemStack) -> Option<Content> {
    let Tag::Compound(data) = ItemResource::of(stack).component(&content_id())? else {
        return None;
    };
    let (Some(Tag::String(fluid)), Some(Tag::Int(amount))) = (data.get(&"fluid".into()), data.get(&"amount".into())) else {
        return None;
    };
    let components = match data.get(&"components".into()) {
        Some(Tag::Compound(components)) => Some(components.clone()),
        _ => None,
    };
    let amount = u32::try_from(*amount).ok()?;
    (amount > 0).then(|| Content { fluid: fluid.to_string_lossy(), amount, components })
}

/// The fluid a stack carries, as BCCE's `FluidItems` service reads it: the `CONTENT` component
/// first, then a vanilla or BCCE bucket, then a fragile shard's own data. This is what a diamond
/// pipe's filter slots and a wooden diamond pipe's nine slots compare against
/// (`PipeBehaviourDiamondFluid.sideCheck` puts a `WATER_BUCKET` in a slot too).
pub fn fluid_of(host: &dyn Host, stack: &ItemStack) -> Option<Content> {
    if let Some(content) = contents(stack) {
        return Some(content);
    }
    if let Some((fluid, amount)) = crate::core::fragile::fluid(stack) {
        return Some(Content { fluid, amount, components: None });
    }
    let id = stack.item().id(host);
    let fluid = match id.as_str() {
        "minecraft:water_bucket" => "minecraft:water".to_owned(),
        "minecraft:lava_bucket" => "minecraft:lava".to_owned(),
        _ => keys().buckets.iter().find(|(_, item)| stack.item() == *item).map(|(fluid, _)| fluid.clone())?,
    };
    Some(Content { fluid, amount: BUCKET, components: None })
}

/// `stack` holding `content` (a copy: `stack` is left as it is).
pub fn with_content(stack: &ItemStack, content: &Content) -> Option<ItemStack> {
    let mut data = Compound::new();
    data.insert("fluid".into(), Tag::String(content.fluid.as_str().into()));
    data.insert("amount".into(), Tag::Int(content.amount.min(i32::MAX as u32) as i32));
    if let Some(components) = &content.components {
        data.insert("components".into(), Tag::Compound(components.clone()));
    }
    let mut out = stack.clone();
    out.set_components(Compound::from([(CONTENT.into(), Tag::Compound(data))])).ok()?;
    Some(out)
}

/// A resource of `amount` of the fluid registered as `id`, with its data components; none for a
/// fluid nobody registered.
pub fn resource_of(host: &mut dyn ServerHost, id: &str, amount: u32, components: Option<&Compound>) -> Option<FluidResource> {
    let key = host.fluid_key(id)?;
    let mut stack = FluidStack::new(key, amount.max(1));
    if let Some(components) = components {
        stack.components = Some(Box::new(mod_api::Components::from(components.clone())));
    }
    Some(FluidResource::of(&stack))
}

fn id_of(host: &mut dyn ServerHost, resource: &FluidResource) -> Option<String> {
    resource.fluid().key().map(|key| key.id(host))
}

fn components_of(resource: &FluidResource) -> Option<Compound> {
    resource.to_stack(1).components.map(|components| components.as_nbt().clone())
}

/// A container item that keeps its fluid in the `CONTENT` component: a tank item, a canister, a
/// fragile shard. It holds up to `capacity`; what goes in and out changes the stack in place.
pub struct Container {
    place: ItemPlace,
    item: ItemKey,
    capacity: u32,
}

impl Container {
    fn content(&self, host: &mut dyn ServerHost) -> Option<Content> {
        contents(&self.place.stack(host)?)
    }

    /// The stack at the place becomes one of `item` holding `content`; 1 when it went through.
    fn write(&self, host: &mut dyn ServerHost, tx: &Transaction, content: Option<&Content>) -> u32 {
        let Some(empty) = ItemStack::new(self.item, 1) else {
            return 0;
        };
        let stack = match content {
            Some(content) => match with_content(&empty, content) {
                Some(stack) => stack,
                None => return 0,
            },
            None => empty,
        };
        self.place.exchange(host, tx, &ItemResource::of(&stack), 1)
    }
}

impl ResourceHandler<FluidResource> for Container {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        1
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<FluidResource> {
        if index != 0 {
            return None;
        }
        let content = self.content(host)?;
        resource_of(host, &content.fluid, 1, content.components.as_ref())
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        if index != 0 {
            return 0;
        }
        self.content(host).map_or(0, |content| content.amount)
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &FluidResource) -> u32 {
        if index != 0 {
            return 0;
        }
        let Some(id) = id_of(host, resource) else {
            return 0;
        };
        match self.content(host) {
            Some(held) if held.fluid != id => 0,
            Some(held) => self.capacity.saturating_sub(held.amount),
            None => self.capacity,
        }
    }

    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &FluidResource, amount: u32) -> u32 {
        if index != 0 || amount == 0 {
            return 0;
        }
        let Some(id) = id_of(host, resource) else {
            return 0;
        };
        let (fluid, have) = match self.content(host) {
            Some(held) if held.fluid == id => (id, held.amount),
            Some(_) => return 0,
            None => (id, 0),
        };
        let take = amount.min(self.capacity.saturating_sub(have));
        if take == 0 {
            return 0;
        }
        let content = Content { fluid, amount: have + take, components: components_of(resource) };
        if self.write(host, tx, Some(&content)) == 1 { take } else { 0 }
    }

    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &FluidResource, amount: u32) -> u32 {
        if index != 0 || amount == 0 {
            return 0;
        }
        let Some(id) = id_of(host, resource) else {
            return 0;
        };
        let Some(held) = self.content(host) else {
            return 0;
        };
        if held.fluid != id {
            return 0;
        }
        let take = amount.min(held.amount);
        let left = held.amount - take;
        let next = (left > 0).then(|| Content { fluid: held.fluid, amount: left, components: held.components });
        if self.write(host, tx, next.as_ref()) == 1 { take } else { 0 }
    }
}

/// A full bucket of one of BCCE's fluids: it gives a bucketful out and becomes the empty bucket.
struct Full {
    place: ItemPlace,
    fluid: String,
}

impl ResourceHandler<FluidResource> for Full {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        1
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<FluidResource> {
        (index == 0).then(|| resource_of(host, &self.fluid, BUCKET, None)).flatten()
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        if index == 0 && self.resource(host, 0).is_some() { BUCKET } else { 0 }
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &FluidResource) -> u32 {
        match (index, id_of(host, resource)) {
            (0, Some(id)) if id == self.fluid => BUCKET,
            _ => 0,
        }
    }

    fn insert(&self, _: &mut dyn ServerHost, _: &Transaction, _: usize, _: &FluidResource, _: u32) -> u32 {
        0
    }

    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &FluidResource, amount: u32) -> u32 {
        if index != 0 || amount < BUCKET || id_of(host, resource).as_deref() != Some(self.fluid.as_str()) {
            return 0;
        }
        let empty = ItemResource::of(&ItemStack::of(keys().empty_bucket));
        if self.place.exchange(host, tx, &empty, 1) == 1 { BUCKET } else { 0 }
    }
}

/// The game's own handler of the bucket at `place`.
fn game(host: &mut dyn ServerHost, place: &ItemPlace) -> Option<Capability<dyn ResourceHandler<FluidResource>>> {
    *ASKING_GAME.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = true;
    let found = place.capability(host, &ITEM_FLUIDS);
    *ASKING_GAME.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = false;
    found
}

/// The empty bucket: water and lava as the game fills it, BCCE's fluids by the same rule, a
/// bucketful at a time and whole.
struct Empty {
    place: ItemPlace,
}

impl Empty {
    /// The bucket item the fluid `id` fills, if it is one of BCCE's.
    fn fills(id: &str) -> Option<ItemKey> {
        let id = table::stored_id(id);
        keys().buckets.iter().find(|(fluid, _)| fluid == id).map(|(_, item)| *item)
    }

    /// Here exchanged for `item`: a bucketful when it went through.
    fn exchange(&self, host: &mut dyn ServerHost, tx: &Transaction, item: ItemKey) -> u32 {
        if self.place.exchange(host, tx, &ItemResource::of(&ItemStack::of(item)), 1) == 1 { BUCKET } else { 0 }
    }
}

impl ResourceHandler<FluidResource> for Empty {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        1
    }

    fn resource(&self, _: &mut dyn ServerHost, _: usize) -> Option<FluidResource> {
        None
    }

    fn amount(&self, _: &mut dyn ServerHost, _: usize) -> u32 {
        0
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, resource: &FluidResource) -> u32 {
        if index != 0 {
            return 0;
        }
        match id_of(host, resource) {
            Some(id) if Self::fills(&id).is_some() => BUCKET,
            _ => game(host, &self.place).map_or(0, |game| (game.capacity(host, index, resource) > 0).then_some(BUCKET).unwrap_or(0)),
        }
    }

    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &FluidResource, amount: u32) -> u32 {
        if index != 0 || amount < BUCKET {
            return 0;
        }
        match id_of(host, resource) {
            Some(id) => match Self::fills(&id) {
                Some(item) => self.exchange(host, tx, item),
                None => game(host, &self.place).map_or(0, |game| game.insert(host, tx, index, resource, amount)),
            },
            None => 0,
        }
    }

    fn extract(&self, _: &mut dyn ServerHost, _: &Transaction, _: usize, _: &FluidResource, _: u32) -> u32 {
        0
    }
}

/// The game's empty bucket only picks up fluids that generate a bucket of their own, and the
/// spout's oil shares the crude oil's. `BucketItem.use` for that one source block: the same ray
/// and permission checks, then the bucket and the block change in one transaction.
pub fn pick_up_spout(host: HostSide<'_>, event: &mut RightClickItemEvent<'_>) -> Flow {
    let HostSide::Server(host) = host else {
        return Flow::Continue;
    };
    let click = event.click;
    if click.stack.item() != keys().empty_bucket {
        return Flow::Continue;
    }
    let aimed = |host: &dyn ServerHost| {
        let player = host.player(click.player)?;
        let level = player.level(host)?;
        let eye = player.entity().eye_position(host)?;
        let [yaw, pitch] = player.entity().rotation(host)?.map(|v| f64::from(v).to_radians());
        let look = [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()];
        let reach = if player.is_creative(host)? { 5.0 } else { 4.5 };
        let end = std::array::from_fn(|i| eye[i] + look[i] * reach);
        let hit = level.clip(host, eye, end, ClipBlock::Outline, ClipFluid::SourceOnly)?;
        (!hit.miss && crate::fluid::declare::is_spout(level.block(host, hit.block)?)).then_some((player, level, hit))
    };
    let Some((player, level, hit)) = aimed(host) else {
        return Flow::Continue;
    };
    let allowed = player.may_interact(host, hit.block) == Some(true)
        && player.may_use_item_at(host, hit.block, hit.face, click.stack) == Some(true);
    let place = ItemPlace::PlayerHand { player: click.player, hand: click.hand };
    let picked = allowed
        && place.capability(host, &ITEM_FLUIDS).is_some_and(|bucket| {
            fluid_util::try_pickup_world_fluid(host, &bucket, Some(player), level, hit.block).is_some()
        });
    *event.cancellation_result = if picked { InteractionResult::SuccessServer } else { InteractionResult::Fail };
    Flow::Cancel
}

/// `ItemFragileFluidContainer.FragileFluidHandler`: a shard only gives its fluid out, as much as is
/// asked for, and is gone once it is empty.
struct ShardFluid {
    place: ItemPlace,
}

impl ShardFluid {
    fn held(&self, host: &mut dyn ServerHost) -> Option<(ItemResource, ItemStack, String, u32)> {
        let resource = self.place.resource(host)?;
        let stack = resource.to_stack(1)?;
        let (id, amount) = crate::core::fragile::fluid(&stack)?;
        Some((resource, stack, id, amount))
    }
}

impl ResourceHandler<FluidResource> for ShardFluid {
    fn size(&self, _: &mut dyn ServerHost) -> usize {
        1
    }

    fn resource(&self, host: &mut dyn ServerHost, index: usize) -> Option<FluidResource> {
        if index != 0 {
            return None;
        }
        let (_, _, id, _) = self.held(host)?;
        resource_of(host, &id, 1, None)
    }

    fn amount(&self, host: &mut dyn ServerHost, index: usize) -> u32 {
        if index != 0 {
            return 0;
        }
        self.held(host).map_or(0, |(_, _, _, amount)| amount)
    }

    fn capacity(&self, host: &mut dyn ServerHost, index: usize, _: &FluidResource) -> u32 {
        // A shard that carries the rest of a large tank holds more than the usual 500 mB.
        if index != 0 {
            return 0;
        }
        self.amount(host, 0).max(crate::core::fragile::MAX_FLUID_HELD)
    }

    fn is_valid(&self, _: &mut dyn ServerHost, _: usize, _: &FluidResource) -> bool {
        false
    }

    fn insert(&self, _: &mut dyn ServerHost, _: &Transaction, _: usize, _: &FluidResource, _: u32) -> u32 {
        0
    }

    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, index: usize, resource: &FluidResource, amount: u32) -> u32 {
        if index != 0 || amount == 0 {
            return 0;
        }
        let Some((held, stack, id, have)) = self.held(host) else { return 0 };
        if id_of(host, resource).as_deref() != Some(id.as_str()) {
            return 0;
        }
        let take = amount.min(have);
        let done = if take == have {
            self.place.extract(host, tx, &held, 1)
        } else {
            match crate::core::fragile::set_fluid(host, &stack, &id, have - take) {
                Some(left) => self.place.exchange(host, tx, &ItemResource::of(&left), 1),
                None => 0,
            }
        };
        if done == 1 { take } else { 0 }
    }
}

/// What a container item shows and says: the fluid it holds in its tooltip, and as the fluid its
/// `neoforge:fluid_container` model draws.
pub struct FluidItem;

#[mod_api::horizon_part]
impl ItemPart for FluidItem {
    fn tooltip(&self, _: &dyn ClientHost, event: &mut TooltipEvent<'_>) {
        if let Some(content) = contents(event.stack) {
            // The fluid's own name as the language files give it (`fluid_type...`), not its id.
            let name = Text::translate(&table::name_key_of(&content.fluid), Vec::new());
            let line = name.append(Text::literal(format!(" · {} mB", content.amount)));
            event.lines.push((line, u32::MAX));
        }
    }

    fn contained_fluid(&self, host: &dyn ClientHost, event: &mut ContainedFluidEvent<'_>) {
        *event.fluid = contents(event.stack).and_then(|content| host.fluid_key(&content.fluid));
    }
}

/// Whether the stack in a player's hand is a fluid container a machine answers to: a bucket, or an
/// item that carries fluid in the `CONTENT` component. What a client can tell.
pub fn is_container(host: &dyn ClientHost, stack: &ItemStack) -> bool {
    let id = stack.item().id(host);
    // The empty bucket too: a click the client does not claim is followed by an item use, which the
    // server then runs with the bucket it has just filled, pouring it out again.
    id == "minecraft:bucket" || id.ends_with("_bucket") || contents(stack).is_some() || crate::core::fragile::fluid(stack).is_some()
}

/// Makes `item` a fluid container: its part shows the fluid it holds, and it answers
/// `ITEM_FLUIDS` as a tank of `capacity` millibuckets that keeps its fluid in the `CONTENT`
/// component.
pub fn register_container(r: &mut dyn Registrar, item: &str, capacity: u32) {
    let key = r.item_key(item);
    r.item_part(key, FluidItem);
    r.item_capability(&ITEM_FLUIDS, item, move |_, place| {
        Some(Box::new(Container { place: place.clone(), item: key, capacity }) as Box<dyn ResourceHandler<FluidResource>>)
    });
}

/// The item a partial amount of fluid drops as: work package 01's fragile fluid shard, which
/// shatters when it lands.
pub fn register_shard(item: ItemKey) {
    *SHARD.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(item);
}

/// `FluidDropRuntime.addFluidDrops`: the stacks `content` drops as when the block holding it goes
/// away. Every millibucket is in them: a fragile shard for each bucketful and for what is left over
/// where the shard is registered; otherwise a full bucket for each bucketful and a canister for
/// what is left over.
pub fn fluid_drops(content: &Content) -> Vec<ItemStack> {
    let mut drops = Vec::new();
    let shard = *SHARD.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut left = content.amount;
    while left > 0 {
        let amount = left.min(BUCKET);
        left -= amount;
        let part = Content { fluid: content.fluid.clone(), amount, components: content.components.clone() };
        let stack = match shard {
            Some(shard) => with_content(&ItemStack::of(shard), &part),
            None if amount == BUCKET => keys().buckets.iter().find(|(fluid, _)| *fluid == part.fluid).map(|(_, item)| ItemStack::of(*item)),
            None => with_content(&ItemStack::of(keys().canister), &part),
        };
        drops.extend(stack);
    }
    drops
}

/// The fluid handlers of the buckets of BCCE's fluids and of the empty bucket, and the debug
/// canister.
pub fn register(r: &mut dyn Registrar) {
    let empty_bucket = r.item_key("minecraft:bucket");
    // The bucket of a world fluid is the item its declaration brings: `<fluid id>_bucket`
    // (`FluidLook::bucket_id`), not BCCE's own `oil/cool_bucket` (`table::bucket_id`); see
    // `table::bucket_item_id`.
    let buckets: Vec<(String, ItemKey)> = table::FLUIDS.iter().filter_map(|fluid| fluid.bucket_item_id().map(|id| (fluid.id(), r.item_key(&id)))).collect();
    let canister = r.item_key(CANISTER);
    let _ = KEYS.set(Keys { empty_bucket, buckets, canister, shard: None });
    for (fluid, _) in &keys().buckets {
        let fluid = fluid.clone();
        let id = format!("{fluid}_bucket");
        let key = r.item_key(&id);
        r.item_part(key, FluidItem);
        r.item_capability(&ITEM_FLUIDS, &id, move |_, place| {
            Some(Box::new(Full { place: place.clone(), fluid: fluid.clone() }) as Box<dyn ResourceHandler<FluidResource>>)
        });
    }
    r.item_capability_before_game(&ITEM_FLUIDS, "minecraft:bucket", |_, place| {
        if *ASKING_GAME.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) {
            return None;
        }
        Some(Box::new(Empty { place: place.clone() }) as Box<dyn ResourceHandler<FluidResource>>)
    });
    register_container(r, CANISTER, CANISTER_CAPACITY);
    r.item_capability(&ITEM_FLUIDS, crate::core::items::FRAGILE_FLUID_SHARD, |_, place| {
        Some(Box::new(ShardFluid { place: place.clone() }) as Box<dyn ResourceHandler<FluidResource>>)
    });
}
