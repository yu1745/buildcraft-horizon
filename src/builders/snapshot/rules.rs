//! BCCE's builder rules (`JsonRule`, `JsonSelector`, `NbtPath`, `RequiredExtractor*`) without
//! the host. The JSON text is the merged content of BCCE's
//! `assets/<ns>/compat/buildcraft/builders/*.json`.

use std::collections::BTreeMap;

use super::json::{self, Json};

use super::nbt::Nbt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reference<T> {
    Value(T),
    Path(Vec<String>),
}

impl<T: FromText> Reference<T> {
    fn get(&self, nbt: Option<&Nbt>) -> Option<T> {
        match self {
            Self::Value(value) => Some(value.clone()),
            Self::Path(path) => {
                let nbt = nbt?;
                let value = nbt.get_path(path)?;
                match &value {
                    Nbt::String(text) => from_text(text),
                    Nbt::Byte(number) => from_i64(i64::from(*number)),
                    Nbt::Short(number) => from_i64(i64::from(*number)),
                    Nbt::Int(number) => from_i64(i64::from(*number)),
                    Nbt::Long(number) => from_i64(*number),
                    _ => None,
                }
            }
        }
    }
}

fn from_text<T: FromText>(text: &str) -> Option<T> {
    T::from_text(text)
}

fn from_i64<T: FromText>(value: i64) -> Option<T> {
    T::from_i64(value)
}

pub trait FromText: Clone {
    fn from_text(text: &str) -> Option<Self>;
    fn from_i64(value: i64) -> Option<Self>;
}

impl FromText for String {
    fn from_text(text: &str) -> Option<Self> {
        Some(text.to_owned())
    }
    fn from_i64(value: i64) -> Option<Self> {
        Some(value.to_string())
    }
}

impl FromText for i32 {
    fn from_text(text: &str) -> Option<Self> {
        text.parse().ok()
    }
    fn from_i64(value: i64) -> Option<Self> {
        i32::try_from(value).ok()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Compare {
    Equal,
    NotEqual,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expression {
    pub key: Vec<String>,
    pub operation: Compare,
    pub value: Nbt,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Selector {
    /// The block id, split out once when the rules are parsed.
    pub base: String,
    /// The selector's required state properties, split out once when the rules are parsed.
    pub properties: BTreeMap<String, String>,
    pub expressions: Vec<Expression>,
}

impl Selector {
    /// Whether the selector names this block id and state, and its NBT expressions hold.
    pub fn matches(&self, id: &str, properties: &BTreeMap<String, String>, nbt: Option<&Nbt>) -> bool {
        if self.base != id {
            return false;
        }
        for (key, value) in &self.properties {
            if properties.get(key) != Some(value) {
                return false;
            }
        }
        self.expressions.iter().all(|expression| {
            let actual = nbt.and_then(|nbt| nbt.get_path(&expression.key));
            let equal = actual.as_ref().is_some_and(|actual| actual.compare(&expression.value));
            match expression.operation {
                Compare::Equal => equal,
                Compare::NotEqual => !equal,
            }
        })
    }
}

/// `ns:block[a=b, c=d]` → (`ns:block`, `[(a,b),(c,d)]`), with BCCE's comma/space handling.
pub fn split_selector(selector: &str) -> (String, BTreeMap<String, String>) {
    let Some(open) = selector.find('[') else {
        return (selector.trim().to_owned(), BTreeMap::new());
    };
    let Some(close) = selector.rfind(']') else {
        return (selector.trim().to_owned(), BTreeMap::new());
    };
    if close < open {
        return (selector.trim().to_owned(), BTreeMap::new());
    }
    let base = selector[..open].trim().to_owned();
    let mut properties = BTreeMap::new();
    for part in selector[open + 1..close].split(',') {
        let mut pair = part.trim().splitn(2, '=');
        if let (Some(key), Some(value)) = (pair.next(), pair.next()) {
            let key = key.trim();
            if !key.is_empty() {
                properties.insert(key.to_owned(), value.trim().to_owned());
            }
        }
    }
    (base, properties)
}

/// Parses a block state string (`ns:block[a=b,c=d]`) into its id and properties.
pub fn split_state(state: &str) -> (String, BTreeMap<String, String>) {
    split_selector(state)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ItemRef {
    pub item: Reference<String>,
    pub amount: Option<Reference<i32>>,
    pub tag: Option<Reference<Nbt>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FluidRef {
    pub fluid: Reference<String>,
    pub amount: Option<Reference<i32>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RequiredExtractor {
    Constant { items: Vec<ItemRef>, fluids: Vec<FluidRef> },
    ItemFromBlock,
    Item { path: Vec<String> },
    ItemsList { path: Vec<String> },
    Tank { path: Vec<String> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub selectors: Vec<Selector>,
    pub required_extractors: Option<Vec<RequiredExtractor>>,
    pub required_block_offsets: Option<Vec<[i32; 3]>>,
    pub ignored_properties: Option<Vec<String>>,
    pub update_block_offsets: Option<Vec<[i32; 3]>>,
    pub place_block: Option<String>,
    pub can_be_replaced_with_blocks: Option<Vec<String>>,
    pub replace_nbt: Option<Nbt>,
    pub ignore: bool,
    pub capture: bool,
}

impl Rule {
    pub fn matches(&self, id: &str, properties: &BTreeMap<String, String>, nbt: Option<&Nbt>) -> bool {
        self.selectors.iter().any(|selector| selector.matches(id, properties, nbt))
    }
}

#[derive(Clone, Debug, Default)]
pub struct RuleSet {
    pub rules: Vec<Rule>,
    /// Rule indices by the block id their selectors name: a scan looks up one id instead of
    /// walking every rule for every cell.
    by_id: BTreeMap<String, Vec<usize>>,
}

impl RuleSet {
    pub fn parse(text: &str) -> Result<Self, String> {
        let json = json::parse(text)?;
        let Some(items) = json.array() else { return Err("rules are not a JSON array".into()) };
        let mut rules = Vec::with_capacity(items.len());
        for item in items {
            rules.push(parse_rule(item)?);
        }
        let mut by_id: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (index, rule) in rules.iter().enumerate() {
            let mut seen = std::collections::BTreeSet::new();
            for selector in &rule.selectors {
                if seen.insert(selector.base.clone()) {
                    by_id.entry(selector.base.clone()).or_default().push(index);
                }
            }
        }
        Ok(Self { rules, by_id })
    }

    /// BCCE's `RulesLoader.getRules`: every rule with a matching selector.
    pub fn matching<'a>(&'a self, id: &str, properties: &BTreeMap<String, String>, nbt: Option<&Nbt>) -> Vec<&'a Rule> {
        self.by_id
            .get(id)
            .map(|indices| {
                indices
                    .iter()
                    .filter_map(|index| self.rules.get(*index))
                    .filter(|rule| rule.matches(id, properties, nbt))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn ignored(&self, id: &str, properties: &BTreeMap<String, String>, nbt: Option<&Nbt>) -> bool {
        self.matching(id, properties, nbt).iter().any(|rule| rule.ignore)
    }
}

fn parse_rule(json: &Json) -> Result<Rule, String> {
    let object = json.object().ok_or("rule is not an object")?;
    let mut rule = Rule {
        selectors: Vec::new(),
        required_extractors: None,
        required_block_offsets: None,
        ignored_properties: None,
        update_block_offsets: None,
        place_block: None,
        can_be_replaced_with_blocks: None,
        replace_nbt: None,
        ignore: false,
        capture: false,
    };
    for (key, value) in object {
        match key.as_str() {
            "selectors" => {
                let list = value.array().ok_or("selectors is not an array")?;
                for selector in list {
                    rule.selectors.push(parse_selector(selector)?);
                }
            }
            "requiredExtractors" => {
                let list = value.array().ok_or("requiredExtractors is not an array")?;
                let mut extractors = Vec::with_capacity(list.len());
                for extractor in list {
                    extractors.push(parse_extractor(extractor)?);
                }
                rule.required_extractors = Some(extractors);
            }
            "requiredBlockOffsets" => rule.required_block_offsets = Some(parse_positions(value)?),
            "ignore" => rule.ignore = value == &Json::Bool(true),
            "capture" => rule.capture = value == &Json::Bool(true),
            "ignoredProperties" => rule.ignored_properties = Some(strings(value)?),
            "updateBlockOffsets" => rule.update_block_offsets = Some(parse_positions(value)?),
            "placeBlock" => rule.place_block = value.string().map(str::to_owned),
            "canBeReplacedWithBlocks" => rule.can_be_replaced_with_blocks = Some(strings(value)?),
            "replaceNbt" => rule.replace_nbt = Some(Nbt::from_json(value)),
            _ => {}
        }
    }
    Ok(rule)
}

fn parse_selector(json: &Json) -> Result<Selector, String> {
    match json {
        Json::String(base) => {
            let (base, properties) = split_selector(base);
            Ok(Selector { base, properties, expressions: Vec::new() })
        }
        Json::Object(_) => {
            let base = json.get("base").and_then(Json::string).ok_or("selector has no base")?.to_owned();
            let (base, properties) = split_selector(&base);
            let mut expressions = Vec::new();
            if let Some(list) = json.get("nbt").and_then(Json::array) {
                for expression in list {
                    let key = expression
                        .get("key")
                        .and_then(Json::array)
                        .ok_or("expression has no key")?
                        .iter()
                        .map(|part| part.string().map(str::to_owned).ok_or_else(|| "key is not text".to_owned()))
                        .collect::<Result<Vec<_>, _>>()?;
                    let operation = match expression.get("operation").and_then(Json::string) {
                        Some("=") => Compare::Equal,
                        Some("!=") => Compare::NotEqual,
                        _ => return Err("expression has an unknown operation".into()),
                    };
                    let value = expression.get("value").ok_or("expression has no value")?;
                    expressions.push(Expression { key, operation, value: Nbt::from_json(value) });
                }
            }
            Ok(Selector { base, properties, expressions })
        }
        _ => Err("selector is neither text nor an object".into()),
    }
}

fn parse_extractor(json: &Json) -> Result<RequiredExtractor, String> {
    let kind = json.get("type").and_then(Json::string).ok_or("extractor has no type")?;
    match kind {
        "constant" => {
            let mut items = Vec::new();
            if let Some(list) = json.get("items").and_then(Json::array) {
                for item in list {
                    items.push(parse_item_ref(item)?);
                }
            }
            let mut fluids = Vec::new();
            if let Some(list) = json.get("fluids").and_then(Json::array) {
                for fluid in list {
                    let fluid_ref = parse_reference_string(fluid.get("fluid").ok_or("fluid ref has no fluid")?)?;
                    let amount = fluid.get("amount").map(parse_reference_i32).transpose()?;
                    fluids.push(FluidRef { fluid: fluid_ref, amount });
                }
            }
            Ok(RequiredExtractor::Constant { items, fluids })
        }
        "item_from_block" => Ok(RequiredExtractor::ItemFromBlock),
        "item" => Ok(RequiredExtractor::Item {
            path: json.get("path").and_then(Json::array).ok_or("item extractor has no path")?
                .iter()
                .map(|part| part.string().map(str::to_owned).ok_or_else(|| "path part is not text".to_owned()))
                .collect::<Result<_, _>>()?,
        }),
        "items_list" => Ok(RequiredExtractor::ItemsList {
            path: json.get("path").and_then(Json::array).ok_or("items_list has no path")?
                .iter()
                .map(|part| part.string().map(str::to_owned).ok_or_else(|| "path part is not text".to_owned()))
                .collect::<Result<_, _>>()?,
        }),
        "tank" => Ok(RequiredExtractor::Tank {
            path: json.get("path").and_then(Json::array).ok_or("tank has no path")?
                .iter()
                .map(|part| part.string().map(str::to_owned).ok_or_else(|| "path part is not text".to_owned()))
                .collect::<Result<_, _>>()?,
        }),
        _ => Err(format!("unknown extractor type {kind}")),
    }
}

fn parse_item_ref(json: &Json) -> Result<ItemRef, String> {
    let item = parse_reference_string(json.get("item").ok_or("item ref has no item")?)?;
    let amount = json.get("amount").map(parse_reference_i32).transpose()?;
    let tag = json
        .get("tagCompound")
        .or_else(|| json.get("tag"))
        .map(|tag| -> Result<Reference<Nbt>, String> {
            match tag {
            Json::Array(path) => Ok(Reference::Path(
                path.iter()
                    .map(|part| part.string().map(str::to_owned).ok_or_else(|| "path part is not text".to_owned()))
                    .collect::<Result<_, String>>()?,
            )),
            _ => Ok(Reference::Value(Nbt::from_json(tag))),
            }
        })
        .transpose()?;
    Ok(ItemRef { item, amount, tag })
}

fn parse_reference_string(json: &Json) -> Result<Reference<String>, String> {
    match json {
        Json::String(text) => Ok(Reference::Value(text.clone())),
        Json::Array(path) => parse_reference_string_array(path),
        _ => Err("reference is neither text nor a path".into()),
    }
}

fn parse_reference_string_array(path: &[Json]) -> Result<Reference<String>, String> {
    Ok(Reference::Path(
        path.iter()
            .map(|part| part.string().map(str::to_owned).ok_or_else(|| "path part is not text".to_owned()))
            .collect::<Result<_, _>>()?,
    ))
}

fn parse_reference_i32(json: &Json) -> Result<Reference<i32>, String> {
    match json {
        Json::Number(number) => Ok(Reference::Value(*number as i32)),
        Json::Array(path) => Ok(Reference::Path(
            path.iter()
                .map(|part| part.string().map(str::to_owned).ok_or_else(|| "path part is not text".to_owned()))
                .collect::<Result<_, _>>()?,
        )),
        _ => Err("amount is neither a number nor a path".into()),
    }
}

fn parse_positions(json: &Json) -> Result<Vec<[i32; 3]>, String> {
    let list = json.array().ok_or("offsets are not an array")?;
    list.iter()
        .map(|position| {
            let values = position.array().ok_or("offset is not an array")?;
            if values.len() != 3 {
                return Err("offset does not have three numbers".into());
            }
            let mut out = [0i32; 3];
            for (slot, value) in out.iter_mut().zip(values) {
                *slot = value
                    .object()
                    .and_then(|entries| entries.iter().find(|(name, _)| name == "value").map(|(_, value)| value))
                    .or_else(|| match value {
                        Json::Number(_) => Some(value),
                        _ => None,
                    })
                    .and_then(|value| match value {
                        Json::Number(number) => Some(*number as i32),
                        _ => None,
                    })
                    .ok_or("offset component is not a number")?;
            }
            Ok(out)
        })
        .collect()
}

fn strings(json: &Json) -> Result<Vec<String>, String> {
    json.array()
        .ok_or("value is not an array")?
        .iter()
        .map(|part| part.string().map(str::to_owned).ok_or_else(|| "value is not text".to_owned()))
        .collect()
}

/// One required item, without a host's `ItemStack`.
#[derive(Clone, Debug, PartialEq)]
pub struct Stack {
    pub item: String,
    pub count: i32,
    pub data: Option<Vec<u8>>,
}

/// A fluid a snapshot needs, apart from the items: BCCE's `FluidStack`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FluidAmount {
    pub fluid: String,
    pub amount: u32,
}

/// The host answers what an id/item NBT/fluid NBT means. The pure rules never own a registry.
pub trait Lookup {
    /// BCCE `getCloneItemStack(state)`; `place` is the block that will stand there.
    fn item_for_block(&self, place: &str, state: &str) -> Option<String>;
    /// An item stack from its item NBT (an `ItemStack` compound).
    fn item_from_nbt(&self, tag: &Nbt) -> Option<Stack>;
    /// A fluid stack from its NBT (`{Fluid,Amount}`).
    fn fluid_from_nbt(&self, tag: &Nbt) -> Option<(String, u32)>;
}

/// BCCE `getBlockItemListPathsToCheck`'s common path, plus every `items_list` path of the
/// matching rules. Used to strip a copied block entity's contents.
pub fn item_list_paths(rules: &[&Rule]) -> Vec<Vec<String>> {
    let mut paths = vec![vec!["Items".to_owned()]];
    for rule in rules {
        if let Some(extractors) = &rule.required_extractors {
            for extractor in extractors {
                if let RequiredExtractor::ItemsList { path } = extractor
                    && !paths.contains(path)
                {
                    paths.push(path.clone());
                }
            }
        }
    }
    paths
}

/// BCCE `SchematicBlockDefault.computeRequiredItems`: the items one cell costs.
pub fn required_items(
    rules: &[&Rule],
    state: &str,
    place: &str,
    nbt: Option<&Nbt>,
    lookup: &dyn Lookup,
) -> Vec<Stack> {
    required_items_impl(rules, state, place, nbt, lookup, true)
}

/// `SchematicBlockDefault.computeRequiredItemsForPlacement`: the items the block itself needs,
/// without the contents a container held (those are deferred and filled after placement).
pub fn required_items_for_placement(
    rules: &[&Rule],
    state: &str,
    place: &str,
    nbt: Option<&Nbt>,
    lookup: &dyn Lookup,
) -> Vec<Stack> {
    required_items_impl(rules, state, place, nbt, lookup, false)
}

fn required_items_impl(
    rules: &[&Rule],
    state: &str,
    place: &str,
    nbt: Option<&Nbt>,
    lookup: &dyn Lookup,
    include_lists: bool,
) -> Vec<Stack> {
    let mut output = Vec::new();
    let mut any = false;
    for rule in rules {
        let Some(extractors) = &rule.required_extractors else { continue };
        any = true;
        for extractor in extractors {
            if include_lists || !matches!(extractor, RequiredExtractor::ItemsList { .. }) {
                extract(extractor, state, place, nbt, lookup, &mut output);
            }
        }
    }
    if !any {
        if let Some(item) = lookup.item_for_block(place, state) {
            output.push(Stack { item, count: 1, data: None });
        }
    }
    output.retain(|stack| stack.count > 0 && !stack.item.is_empty());
    output
}

/// `SchematicBlockDefault.computeRequiredFluids`: `constant` fluids and `tank` paths, separate
/// from the item list.
pub fn required_fluids(rules: &[&Rule], nbt: Option<&Nbt>, lookup: &dyn Lookup) -> Vec<FluidAmount> {
    let mut out: Vec<FluidAmount> = Vec::new();
    for rule in rules {
        let Some(extractors) = &rule.required_extractors else { continue };
        for extractor in extractors {
            match extractor {
                RequiredExtractor::Constant { fluids, .. } => {
                    for fluid in fluids {
                        let Some(id) = fluid.fluid.get(nbt) else { continue };
                        if id.is_empty() {
                            continue;
                        }
                        let amount = fluid.amount.as_ref().and_then(|amount| amount.get(nbt)).unwrap_or(1000).max(0) as u32;
                        add_fluid(&mut out, id, amount);
                    }
                }
                RequiredExtractor::Tank { path } => {
                    if let Some(tag) = nbt.and_then(|nbt| nbt.get_path(path))
                        && let Some((fluid, amount)) = lookup.fluid_from_nbt(&tag)
                        && !fluid.is_empty()
                        && amount > 0
                    {
                        add_fluid(&mut out, fluid, amount);
                    }
                }
                _ => {}
            }
        }
    }
    out
}

fn add_fluid(out: &mut Vec<FluidAmount>, fluid: String, amount: u32) {
    if let Some(existing) = out.iter_mut().find(|known| known.fluid == fluid) {
        existing.amount = existing.amount.saturating_add(amount);
    } else {
        out.push(FluidAmount { fluid, amount });
    }
}

/// Merge two item lists by item id and component data (BCCE's `StackUtil.mergeSameItems`).
pub fn merge_stack_public(out: &mut Vec<Stack>, stack: Stack) {
    if let Some(existing) = out
        .iter_mut()
        .find(|known| known.item == stack.item && known.data == stack.data)
    {
        existing.count = existing.count.saturating_add(stack.count);
    } else {
        out.push(stack);
    }
}

fn extract(extractor: &RequiredExtractor, state: &str, place: &str, nbt: Option<&Nbt>, lookup: &dyn Lookup, out: &mut Vec<Stack>) {
    match extractor {
        RequiredExtractor::Constant { items, .. } => {
            for item in items {
                let Some(id) = item.item.get(nbt) else { continue };
                if id.is_empty() {
                    continue;
                }
                let count = item.amount.as_ref().and_then(|amount| amount.get(nbt)).unwrap_or(1);
                out.push(Stack { item: id, count, data: None });
            }
        }
        RequiredExtractor::ItemFromBlock => {
            if let Some(item) = lookup.item_for_block(place, state) {
                out.push(Stack { item, count: 1, data: None });
            }
        }
        RequiredExtractor::Item { path } => {
            if let Some(tag) = nbt.and_then(|nbt| nbt.get_path(path))
                && let Some(stack) = lookup.item_from_nbt(&tag)
            {
                out.push(stack);
            }
        }
        RequiredExtractor::ItemsList { path } => {
            if let Some(Nbt::List(items)) = nbt.and_then(|nbt| nbt.get_path(path)) {
                for item in items {
                    if let Some(stack) = lookup.item_from_nbt(&item) {
                        out.push(stack);
                    }
                }
            }
        }
        // `Tank` is a fluid, never an item: `computeRequiredFluids` collects it.
        RequiredExtractor::Tank { .. } => {}
    }
}

/// BCCE `RequiredExtractorItemFromBlock` for an entity is not defined; entities use constants
/// and NBT paths only. This mirrors `SchematicEntityDefault.computeRequiredItems`.
pub fn required_entity_items(rules: &[&Rule], nbt: &Nbt, lookup: &dyn Lookup) -> Vec<Stack> {
    let mut output = Vec::new();
    for rule in rules {
        let Some(extractors) = &rule.required_extractors else { continue };
        for extractor in extractors {
            if matches!(extractor, RequiredExtractor::ItemFromBlock) {
                continue;
            }
            extract(extractor, "", "", Some(nbt), lookup, &mut output);
        }
    }
    output.retain(|stack| stack.count > 0 && !stack.item.is_empty());
    output
}
