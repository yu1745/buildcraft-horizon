//! The builder rules loaded once from the imported JSON, and the host's answers to the pure
//! [`Lookup`] questions.

use std::sync::LazyLock;

use mod_api::*;

use super::nbt_convert::tag_to_nbt;
use super::snapshot::nbt::Nbt;
pub use super::snapshot::rules::{FluidAmount, Stack, merge_stack_public, split_state};
use super::snapshot::rules::{self, Lookup, Rule, RuleSet};

const RULES_JSON: &str = include_str!("../../assets/buildcraftbuilders/horizon/builders_rules.json");

pub static RULES: LazyLock<RuleSet> = LazyLock::new(|| {
    RuleSet::parse(RULES_JSON).unwrap_or_else(|error| panic!("buildcraft builders rules: {error}"))
});

pub fn rules() -> &'static RuleSet {
    &RULES
}

/// The rules that name this block state (or entity id), with the block entity NBT for the
/// selector expressions.
pub fn matching(state: &str, nbt: Option<&Nbt>) -> Vec<&'static Rule> {
    let (id, properties) = rules::split_state(state);
    rules().matching(&id, &properties, nbt)
}

pub fn matching_entity(id: &str, nbt: Option<&Nbt>) -> Vec<&'static Rule> {
    rules().matching(id, &Default::default(), nbt)
}

/// The host's item/fluid registry, as the pure rules ask for it.
pub struct Resolver<'a> {
    pub host: &'a dyn Host,
}

impl Lookup for Resolver<'_> {
    fn item_for_block(&self, place: &str, state: &str) -> Option<String> {
        if place == "buildcrafttransport:pipe_holder" {
            let (_, properties) = rules::split_state(state);
            let item = format!("buildcrafttransport:{}", properties.get("kind")?);
            let key = self.host.item_key(&Identifier::parse(&item).ok()?)?;
            return self.host.item_block(key).filter(|block| Some(*block) == self.host.block_key(place)).map(|_| item);
        }
        // BCCE `RequiredExtractorItemFromBlock`: five engines share one block, and the state's
        // `type` picks the item.
        if place == "buildcraftcore:engine" {
            let (_, properties) = rules::split_state(state);
            return match properties.get("type").map(String::as_str) {
                Some("wood") => Some("buildcraftcore:engine_redstone".into()),
                Some("stone") => Some("buildcraftenergy:engine_stone".into()),
                Some("iron") => Some("buildcraftenergy:engine_iron".into()),
                Some("creative") => Some("buildcraftcore:engine_creative".into()),
                Some("fe") => Some("buildcraftenergy:engine_fe".into()),
                _ => None,
            };
        }
        let identifier = Identifier::parse(place).ok()?;
        self.host.item_key(&identifier).map(|_| place.to_owned())
    }

    fn item_from_nbt(&self, tag: &Nbt) -> Option<Stack> {
        let compound = tag.as_compound()?;
        let id = compound
            .get("id")
            .or_else(|| compound.get("Item"))
            .and_then(Nbt::as_str)?
            .to_owned();
        let count = compound
            .get("count")
            .or_else(|| compound.get("Count"))
            .and_then(Nbt::as_i64)
            .unwrap_or(1);
        if count <= 0 {
            return None;
        }
        Some(Stack { item: id, count: count as i32, data: component_data(tag) })
    }

    fn fluid_from_nbt(&self, tag: &Nbt) -> Option<(String, u32)> {
        let compound = tag.as_compound()?;
        let fluid = compound
            .get("Fluid")
            .or_else(|| compound.get("fluid"))
            .and_then(Nbt::as_str)?
            .to_owned();
        let amount = compound
            .get("Amount")
            .or_else(|| compound.get("amount"))
            .and_then(Nbt::as_i64)
            .unwrap_or(1000)
            .max(0) as u32;
        Some((fluid, amount))
    }
}

/// A component signature for payment: the item NBT without its slot and with the count set to
/// one, so two stacks of the same item and components compare equal (`isSameItemSameComponents`).
pub fn component_data(tag: &Nbt) -> Option<Vec<u8>> {
    let Nbt::Compound(mut compound) = tag.clone() else { return None };
    compound.remove("Slot");
    for key in ["count", "Count"] {
        if compound.contains_key(key) {
            compound.insert(key.to_owned(), Nbt::Int(1));
        }
    }
    super::nbt_convert::encode(&Nbt::Compound(compound))
}

/// The block entity's full saved data, as `entity.data(host)` gives it.
pub fn block_entity_nbt(host: &dyn Host, entity: BlockEntityRef) -> Option<Nbt> {
    entity.data(host).map(|data| tag_to_nbt(&Tag::Compound(data)))
}

/// The item list entries of a path as network NBT blobs, for the deferred inventory.
pub fn item_list_blobs(nbt: &Nbt, path: &[String]) -> Vec<Vec<u8>> {
    match nbt.get_path(path) {
        Some(Nbt::List(items)) => items
            .iter()
            .filter_map(|item| super::nbt_convert::encode(item))
            .collect(),
        _ => Vec::new(),
    }
}
