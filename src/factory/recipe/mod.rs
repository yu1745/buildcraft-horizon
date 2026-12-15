//! Pure recipe data and matching for work package 17.
//!
//! The JSON under `data/buildcraftfactory/refinery/recipe/` is the converted form of BCCE's
//! distiller and heat-exchanger recipes. Disabled entries stay in the data and keep their reason;
//! nothing is dropped when a fluid or the classic oil industry is not available.

use std::collections::BTreeMap;

#[path = "../../models/json.rs"]
pub mod json;

use json::Json;

pub const DEFAULT_PRIORITY: u32 = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Industry {
    Modern,
    Classic,
    Any,
}

impl Industry {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "modern" => Some(Self::Modern),
            "classic" => Some(Self::Classic),
            "any" => Some(Self::Any),
            _ => None,
        }
    }

    fn accepts(self, current: Industry) -> bool {
        self == Self::Any || self == current
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FluidAmount {
    pub fluid: String,
    pub mb: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DistillRecipe {
    pub id: String,
    pub source: String,
    pub industry: Industry,
    pub priority: u32,
    pub required_fluids: Vec<String>,
    pub absent_fluids: Vec<String>,
    pub input: FluidAmount,
    pub gas: Option<FluidAmount>,
    pub liquid: Option<FluidAmount>,
    pub power_micro_mj: i64,
    pub enabled: bool,
    pub disabled_reason: Option<String>,
}

impl DistillRecipe {
    /// `DistillationProgressIdentity.of` with BCCE's FNV-1a stable fluid hash. Static datapack
    /// recipes have componentless variants, so the id and its trailing zero byte are the whole
    /// hashed payload.
    pub fn identity(&self) -> String {
        format!(
            "{}|{:x}:{}|{}|{}|{}",
            self.id,
            stable_hash64(&self.input.fluid),
            self.input.mb,
            output_identity(self.gas.as_ref()),
            output_identity(self.liquid.as_ref()),
            self.power_micro_mj,
        )
    }
}

fn output_identity(output: Option<&FluidAmount>) -> String {
    match output {
        None => "-".to_owned(),
        Some(output) => format!("{:x}:{}", stable_hash64(&output.fluid), output.mb),
    }
}

/// BCCE's `FluidVariant.stableHash64` for a fluid without components.
pub fn stable_hash64(fluid_id: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in fluid_id.as_bytes().iter().copied().chain(std::iter::once(0)) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// `DistillationProgressIdentity.fromSaved`: a dynamic matcher cannot survive a reload.
pub fn from_saved_identity(identity: &str) -> String {
    if identity.contains("|dynamic@") { String::new() } else { identity.to_owned() }
}

/// `FluidCompatRegistry.canonicalize` for the registered fluids relevant here. Besides dropping
/// the flowing prefix, the only alias group with an alias is `c:oil` (spout oil -> crude oil).
pub fn canonical_fluid(fluid: &str) -> String {
    let (namespace, path) = fluid.split_once(':').unwrap_or(("minecraft", fluid));
    let path = path.strip_prefix("flowing_").unwrap_or(path);
    if namespace == "buildcraftenergy" && path == "spout_oil" {
        "buildcraftenergy:oil".to_owned()
    } else {
        format!("{namespace}:{path}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeatKind {
    Heating,
    Cooling,
}

impl HeatKind {
    fn parse(name: &str) -> Option<Self> {
        match name {
            "heating" => Some(Self::Heating),
            "cooling" => Some(Self::Cooling),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeatRecipe {
    pub id: String,
    pub source: String,
    pub kind: HeatKind,
    pub industry: Industry,
    pub priority: u32,
    pub required_fluids: Vec<String>,
    pub absent_fluids: Vec<String>,
    pub input: FluidAmount,
    pub output: Option<FluidAmount>,
    pub heat_from: i32,
    pub heat_to: i32,
    pub enabled: bool,
    pub disabled_reason: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct RecipeSet {
    pub distiller: Vec<DistillRecipe>,
    pub heat: Vec<HeatRecipe>,
    distill_keys: Vec<String>,
    distill_by_fluid: BTreeMap<String, Vec<usize>>,
    heating_by_fluid: BTreeMap<String, Vec<usize>>,
    cooling_by_fluid: BTreeMap<String, Vec<usize>>,
}

impl RecipeSet {
    pub fn new(distiller: Vec<DistillRecipe>, heat: Vec<HeatRecipe>) -> Self {
        let mut set = Self { distiller, heat, ..Self::default() };
        set.index();
        set
    }

    fn index(&mut self) {
        self.distill_keys = self.distiller.iter().map(DistillRecipe::identity).collect();
        self.distill_by_fluid.clear();
        self.heating_by_fluid.clear();
        self.cooling_by_fluid.clear();
        for (index, recipe) in self.distiller.iter().enumerate() {
            if recipe.enabled {
                self.distill_by_fluid.entry(canonical_fluid(&recipe.input.fluid)).or_default().push(index);
            }
        }
        for list in self.distill_by_fluid.values_mut() {
            list.sort_by(|left, right| {
                let left = &self.distiller[*left];
                let right = &self.distiller[*right];
                right.priority.cmp(&left.priority).then_with(|| left.id.cmp(&right.id))
            });
        }
        for (index, recipe) in self.heat.iter().enumerate() {
            if !recipe.enabled {
                continue;
            }
            let map = match recipe.kind {
                HeatKind::Heating => &mut self.heating_by_fluid,
                HeatKind::Cooling => &mut self.cooling_by_fluid,
            };
            map.entry(canonical_fluid(&recipe.input.fluid)).or_default().push(index);
        }
        for map in [&mut self.heating_by_fluid, &mut self.cooling_by_fluid] {
            for list in map.values_mut() {
                list.sort_by(|left, right| {
                    let left = &self.heat[*left];
                    let right = &self.heat[*right];
                    right.priority.cmp(&left.priority).then_with(|| left.id.cmp(&right.id))
                });
            }
        }
    }

    pub fn find_distill(&self, fluid: &str) -> Option<&DistillRecipe> {
        self.distill_match(fluid).map(|(recipe, _)| recipe)
    }

    pub fn distill_match(&self, fluid: &str) -> Option<(&DistillRecipe, &str)> {
        let index = Self::first(&self.distill_by_fluid, fluid)?;
        Some((&self.distiller[index], &self.distill_keys[index]))
    }

    fn first(index: &BTreeMap<String, Vec<usize>>, fluid: &str) -> Option<usize> {
        index.get(fluid).or_else(|| index.get(&canonical_fluid(fluid)))?.first().copied()
    }

    pub fn find_heating(&self, fluid: &str) -> Option<&HeatRecipe> {
        self.heat.get(Self::first(&self.heating_by_fluid, fluid)?)
    }

    pub fn find_cooling(&self, fluid: &str) -> Option<&HeatRecipe> {
        self.heat.get(Self::first(&self.cooling_by_fluid, fluid)?)
    }

    pub fn disabled_distill(&self) -> impl Iterator<Item = &DistillRecipe> {
        self.distiller.iter().filter(|recipe| !recipe.enabled)
    }

    pub fn disabled_heat(&self) -> impl Iterator<Item = &HeatRecipe> {
        self.heat.iter().filter(|recipe| !recipe.enabled)
    }
}

pub fn parse_distiller(
    text: &str,
    industry: Industry,
    mut available: impl FnMut(&str) -> bool,
) -> Result<Vec<DistillRecipe>, String> {
    let root = json::parse(text)?;
    let list = root.get("recipes").and_then(Json::array).ok_or("distiller data has no recipes array")?;
    let mut out = Vec::with_capacity(list.len());
    for (at, entry) in list.iter().enumerate() {
        let id = string(entry, "id").to_owned();
        let source = string_or(entry, "source", "");
        let recipe_industry = Industry::parse(string_or(entry, "industry", "any"))
            .ok_or_else(|| format!("{id}: invalid industry"))?;
        let priority = number(entry, "priority").unwrap_or(f64::from(DEFAULT_PRIORITY)) as u32;
        let required_fluids = strings(entry, "required_fluids");
        let absent_fluids = strings(entry, "absent_fluids");
        let input = fluid_amount(entry.get("input"), &id, "input")?;
        let gas = match entry.get("gas") {
            None | Some(Json::Null) => None,
            Some(value) => Some(fluid_amount(Some(value), &id, "gas")?),
        };
        let liquid = match entry.get("liquid") {
            None | Some(Json::Null) => None,
            Some(value) => Some(fluid_amount(Some(value), &id, "liquid")?),
        };
        if gas.is_none() && liquid.is_none() {
            return Err(format!("{id}: distiller recipe has no output"));
        }
        let power = number(entry, "power_uj").ok_or_else(|| format!("{id}: missing power_uj"))?;
        if power < 0.0 || !power.is_finite() {
            return Err(format!("{id}: invalid power_uj"));
        }
        let mut reasons = Vec::new();
        if !recipe_industry.accepts(industry) {
            reasons.push(format!("运行模式为 {:?}，配方属于 {:?}", industry, recipe_industry));
        }
        let missing: Vec<&str> = required_fluids.iter().map(String::as_str).filter(|fluid| !available(fluid)).collect();
        if !missing.is_empty() {
            reasons.push(format!("缺少所需流体 {}", missing.join(", ")));
        }
        let present: Vec<&str> = absent_fluids.iter().map(String::as_str).filter(|fluid| available(fluid)).collect();
        if !present.is_empty() {
            reasons.push(format!("不应存在的流体已注册 {}", present.join(", ")));
        }
        let disabled_reason = (!reasons.is_empty()).then(|| reasons.join("；"));
        out.push(DistillRecipe {
            id,
            source: source.to_owned(),
            industry: recipe_industry,
            priority,
            required_fluids,
            absent_fluids,
            input,
            gas,
            liquid,
            power_micro_mj: power as i64,
            enabled: disabled_reason.is_none(),
            disabled_reason,
        });
        let _ = at;
    }
    Ok(out)
}

pub fn parse_heat_exchange(
    text: &str,
    industry: Industry,
    mut available: impl FnMut(&str) -> bool,
) -> Result<Vec<HeatRecipe>, String> {
    let root = json::parse(text)?;
    let list = root.get("recipes").and_then(Json::array).ok_or("heat exchanger data has no recipes array")?;
    let mut out = Vec::with_capacity(list.len());
    for entry in list {
        let id = string(entry, "id").to_owned();
        let source = string_or(entry, "source", "");
        let kind = HeatKind::parse(string(entry, "kind")).ok_or_else(|| format!("{id}: invalid kind"))?;
        let recipe_industry = Industry::parse(string_or(entry, "industry", "any"))
            .ok_or_else(|| format!("{id}: invalid industry"))?;
        let priority = number(entry, "priority").unwrap_or(f64::from(DEFAULT_PRIORITY)) as u32;
        let required_fluids = strings(entry, "required_fluids");
        let absent_fluids = strings(entry, "absent_fluids");
        let input = fluid_amount(entry.get("input"), &id, "input")?;
        let output = match entry.get("output") {
            None | Some(Json::Null) => None,
            Some(value) => Some(fluid_amount(Some(value), &id, "output")?),
        };
        let heat_from = number(entry, "heat_from").ok_or_else(|| format!("{id}: missing heat_from"))? as i32;
        let heat_to = number(entry, "heat_to").ok_or_else(|| format!("{id}: missing heat_to"))? as i32;
        if kind == HeatKind::Heating && heat_to <= heat_from {
            return Err(format!("{id}: heating must increase heat"));
        }
        if kind == HeatKind::Cooling && heat_to >= heat_from {
            return Err(format!("{id}: cooling must decrease heat"));
        }
        let mut reasons = Vec::new();
        if !recipe_industry.accepts(industry) {
            reasons.push(format!("运行模式为 {:?}，配方属于 {:?}", industry, recipe_industry));
        }
        let missing: Vec<&str> = required_fluids.iter().map(String::as_str).filter(|fluid| !available(fluid)).collect();
        if !missing.is_empty() {
            reasons.push(format!("缺少所需流体 {}", missing.join(", ")));
        }
        let present: Vec<&str> = absent_fluids.iter().map(String::as_str).filter(|fluid| available(fluid)).collect();
        if !present.is_empty() {
            reasons.push(format!("不应存在的流体已注册 {}", present.join(", ")));
        }
        let disabled_reason = (!reasons.is_empty()).then(|| reasons.join("；"));
        out.push(HeatRecipe {
            id,
            source: source.to_owned(),
            kind,
            industry: recipe_industry,
            priority,
            required_fluids,
            absent_fluids,
            input,
            output,
            heat_from,
            heat_to,
            enabled: disabled_reason.is_none(),
            disabled_reason,
        });
    }
    Ok(out)
}

fn string<'a>(value: &'a Json, key: &str) -> &'a str {
    value.get(key).and_then(Json::string).unwrap_or("")
}

fn string_or<'a>(value: &'a Json, key: &str, or: &'a str) -> &'a str {
    value.get(key).and_then(Json::string).unwrap_or(or)
}

fn number(value: &Json, key: &str) -> Option<f64> {
    match value.get(key) {
        Some(Json::Number(number)) => Some(*number),
        _ => None,
    }
}

fn strings(value: &Json, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(Json::array)
        .map(|items| items.iter().filter_map(Json::string).map(str::to_owned).collect())
        .unwrap_or_default()
}

fn fluid_amount(value: Option<&Json>, id: &str, field: &str) -> Result<FluidAmount, String> {
    let value = value.ok_or_else(|| format!("{id}: missing {field}"))?;
    let fluid = value
        .get("fluid")
        .and_then(Json::string)
        .filter(|fluid| !fluid.is_empty())
        .ok_or_else(|| format!("{id}: {field}.fluid is missing"))?;
    let mb = value
        .get("amount_mb")
        .and_then(|amount| match amount {
            Json::Number(number) if *number > 0.0 && number.fract() == 0.0 => Some(*number as u32),
            _ => None,
        })
        .ok_or_else(|| format!("{id}: {field}.amount_mb must be a positive integer"))?;
    Ok(FluidAmount { fluid: fluid.to_owned(), mb })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical_and_hash_follow_bcce() {
        assert_eq!(canonical_fluid("buildcraftenergy:flowing_oil"), "buildcraftenergy:oil");
        assert_eq!(canonical_fluid("buildcraftenergy:spout_oil"), "buildcraftenergy:oil");
        assert_eq!(canonical_fluid("minecraft:flowing_water"), "minecraft:water");
        assert_eq!(stable_hash64("buildcraftenergy:oil"), 0x3389_b6e8_9283_2a2b);
    }

    #[test]
    fn mode_and_fluid_conditions_disable_without_dropping() {
        let text = r#"{"recipes":[
            {"id":"a:modern","industry":"modern","input":{"fluid":"a:x","amount_mb":2},
             "liquid":{"fluid":"a:y","amount_mb":1},"power_uj":5000000},
            {"id":"a:forestry","industry":"any","required_fluids":["forestry:biomass"],
             "absent_fluids":["forestry:ethanol"],"input":{"fluid":"a:x","amount_mb":2},
             "liquid":{"fluid":"a:y","amount_mb":1},"power_uj":5000000}
        ]}"#;
        let recipes = parse_distiller(text, Industry::Modern, |id| id == "a:x").unwrap();
        assert_eq!(recipes.len(), 2);
        assert!(recipes[0].enabled);
        assert!(!recipes[1].enabled);
        assert!(recipes[1].disabled_reason.as_deref().unwrap().contains("forestry:biomass"));
        let set = RecipeSet::new(recipes, Vec::new());
        assert_eq!(set.find_distill("a:flowing_x").unwrap().id, "a:modern");
        assert_eq!(set.disabled_distill().count(), 1);
    }

    #[test]
    fn equal_priority_is_resolved_by_id() {
        let entry = |id: &str| {
            format!(r#"{{"id":"{id}","input":{{"fluid":"a:x","amount_mb":1}},"gas":{{"fluid":"a:g","amount_mb":1}},"power_uj":0}}"#)
        };
        let text = format!(r#"{{"recipes":[{},{}]}}"#, entry("a:z"), entry("a:a"));
        let recipes = parse_distiller(&text, Industry::Modern, |_| true).unwrap();
        let set = RecipeSet::new(recipes, Vec::new());
        assert_eq!(set.find_distill("a:x").unwrap().id, "a:a");
    }
}
