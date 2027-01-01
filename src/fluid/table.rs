//! BCCE's fluids as data (`BCEnergyFluids`), with nothing of Horizon in it: every number a
//! machine or the world needs to know about a fluid is derived here, so it can be checked on the
//! host. The game side (`fluid::declare`) only hands the results to the registrar.
//!
//! Ten petroleum products times three heat tiers, plus the oil of a spout: 31 fluids, each with
//! a block; all but the spout's with a bucket (`declare_world_fluid` names it `<fluid>_bucket`).
//! The registered names are BCCE's, unchanged.
#![allow(dead_code)]

/// The namespace of every fluid here (`BCEnergy.MODID`).
pub const NS: &str = "buildcraftenergy";

/// `BCEnergyFluids.NAME`: the ten products, in the order `DATA` lists their numbers.
pub const NAMES: [&str; 10] = [
    "oil",
    "oil_residue",
    "oil_heavy",
    "oil_dense",
    "oil_distilled",
    "fuel_dense",
    "fuel_mixed_heavy",
    "fuel_light",
    "fuel_mixed_light",
    "fuel_gaseous",
];

/// `BCEnergyFluids.HEAT_NAMES`: the three heat tiers, 0 to 2.
pub const HEATS: [&str; 3] = ["cool", "hot", "searing"];

/// `BCEnergyFluids.DATA`, a row per product in `NAMES`' order:
/// density, viscosity, boil tier, spread, texture light, texture dark, sticky, ignite odds, burn odds.
/// The two texture columns are BCCE's own sprite colours; the sprites themselves carry the colour
/// (the tint is white), so nothing here reads them. The spread column is a leftover of BC8 that
/// 1.21.1 never reads; we take it as the distance a source was meant to reach (see `drop_off`).
pub const DATA: [[i32; 9]; 10] = [
    [900, 2000, 3, 6, 0xFF505050u32 as i32, 0x050505, 1, 10, 40],
    [1200, 4000, 3, 4, 0x100F10, 0x421042, 1, 0, 0],
    [850, 1800, 3, 6, 0xA08F1F, 0x423520, 1, 5, 5],
    [950, 1600, 3, 5, 0x876E77, 0x422424, 1, 7, 7],
    [750, 1400, 2, 8, 0xE4AF78, 0xB47F00, 0, 7, 7],
    [600, 800, 2, 7, 0xFFAF3F, 0xE07F00, 0, 30, 60],
    [700, 1000, 2, 7, 0xF2A700, 0xC48700, 0, 30, 60],
    [400, 600, 1, 8, 0xFFFF30, 0xE4CF00, 0, 60, 100],
    [650, 900, 1, 9, 0xF6D700, 0xC4B700, 0, 60, 100],
    [300, 500, 0, 10, 0xFAF630, 0xE0D900, 0, 100, 250],
];

/// `BCEnergyFluids.SPOUT_OIL_SPREAD_LIMIT`: how far the oil of a spout may run from its source.
pub const SPOUT_OIL_SPREAD_LIMIT: i32 = 5;

/// The temperatures of the three tiers (`TEMS`).
pub const TEMS: [i32; 3] = [300, 400, 500];

/// One of the fluids `BCEnergyFluids` registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fluid {
    /// The index of its row in `NAMES` and `DATA`.
    pub product: usize,
    /// 0, 1 or 2; a fluid at or past its boil tier is a gas.
    pub heat: u8,
    /// `BCEnergyFluids.defineSpoutOil`: crude oil that wells up from a spout, with no bucket of its own.
    pub spout: bool,
}

const fn all() -> [Fluid; 31] {
    let mut fluids = [Fluid { product: 0, heat: 0, spout: false }; 31];
    let mut index = 0;
    let mut product = 0;
    while product < 10 {
        let mut heat = 0;
        while heat < 3 {
            fluids[index] = Fluid { product, heat: heat as u8, spout: false };
            index += 1;
            heat += 1;
        }
        product += 1;
    }
    fluids[30] = Fluid { product: 0, heat: 0, spout: true };
    fluids
}

/// Every fluid, in registration order: the thirty of the products, then the spout's oil.
pub const FLUIDS: [Fluid; 31] = all();

impl Fluid {
    /// The product's name (`"oil"`).
    pub fn name(&self) -> &'static str {
        NAMES[self.product]
    }

    /// The heat tier's name (`"cool"`, `"hot"`, `"searing"`).
    pub fn heat_name(&self) -> &'static str {
        HEATS[usize::from(self.heat)]
    }

    /// The registered path: `oil`, `oil_heat_1`, `oil_heat_2`, `spout_oil` (`fullName`).
    pub fn path(&self) -> String {
        if self.spout {
            return "spout_oil".to_owned();
        }
        match self.heat {
            0 => self.name().to_owned(),
            heat => format!("{}_heat_{heat}", self.name()),
        }
    }

    /// The registered id (`buildcraftenergy:oil_heat_1`).
    pub fn id(&self) -> String {
        format!("{NS}:{}", self.path())
    }

    /// `texture`: where BCCE keeps the fluid's sprites, `buildcraftenergy:blocks/fluids/oil/cool`.
    pub fn texture(&self) -> String {
        format!("{NS}:blocks/fluids/{}/{}", self.name(), self.heat_name())
    }

    /// `getStillTextureLocation`: `buildcraftenergy:blocks/fluids/oil/cool_still`. The spout's
    /// oil is crude oil (`OIL_TYPE.get(0)`).
    pub fn still_sprite(&self) -> String {
        if self.spout {
            return format!("{NS}:blocks/fluids/oil/cool_still");
        }
        format!("{}_still", self.texture())
    }

    /// `getFlowingTextureLocation`: `buildcraftenergy:blocks/fluids/oil/cool_flow`.
    pub fn flowing_sprite(&self) -> String {
        if self.spout {
            return format!("{NS}:blocks/fluids/oil/cool_flow");
        }
        format!("{}_flow", self.texture())
    }

    /// The bucket item's registered id as BCCE has it, `buildcraftenergy:oil/cool_bucket`
    /// (`BCEnergy.ITEMS.register(name + "/" + HEAT_NAMES[heat] + "_bucket")`). The spout's oil
    /// has none: it shares the crude oil's (`OIL_BUCKET.get(0)`).
    pub fn bucket_id(&self) -> Option<String> {
        (!self.spout).then(|| format!("{NS}:{}/{}_bucket", self.name(), self.heat_name()))
    }

    /// The bucket's item model, where BCCE keeps it: `assets/buildcraftenergy/models/item/oil/cool_bucket.json`.
    pub fn bucket_model(&self) -> Option<String> {
        (!self.spout).then(|| format!("item/{}/{}_bucket", self.name(), self.heat_name()))
    }

    /// The id the bucket is registered under here: `buildcraftenergy:oil_heat_1_bucket`. A world
    /// fluid brings a bucket item named `<fluid id>_bucket` with it (`FluidLook::bucket_id` in
    /// `horizon-mod-package`, handed to the world as `register_world_fluids`'s `bucket`), while
    /// BCCE's own id is `oil/cool_bucket` (`bucket_id`). Whether an item of our own could take
    /// BCCE's id beside the generated one has not been tried yet: `docs/wp05.md` §1 records it as
    /// 待验证, together with the two places that fix the generated name.
    pub fn bucket_item_id(&self) -> Option<String> {
        (!self.spout).then(|| format!("{}_bucket", self.id()))
    }

    /// The id of its flowing form.
    pub fn flowing_id(&self) -> String {
        format!("{NS}:flowing_{}", self.path())
    }

    /// BCCE's translation key for the bucket (`item.buildcraftenergy.oil.cool_bucket`).
    pub fn bucket_name_key(&self) -> Option<String> {
        (!self.spout).then(|| format!("item.{NS}.{}.{}_bucket", self.name(), self.heat_name()))
    }

    /// The translation key of the item actually registered (`item.buildcraftenergy.oil_bucket`).
    pub fn bucket_item_name_key(&self) -> Option<String> {
        self.bucket_item_id().map(|id| format!("item.{NS}.{}", id.split_once(':').map_or("", |(_, path)| path)))
    }

    /// BCCE's translation key of the fluid (`fluid_type.buildcraftenergy.oil_heat_1`).
    pub fn name_key(&self) -> String {
        format!("fluid_type.{NS}.{}", self.path())
    }

    fn row(&self) -> [i32; 9] {
        DATA[self.product]
    }

    /// The viscosity at this heat: `baseViscosity * (4 - heat) / 4` (`tempAdjustedViscosity`).
    pub fn viscosity(&self) -> i32 {
        let base = self.row()[1];
        base * (4 - i32::from(self.heat)) / 4
    }

    /// The density at this heat: negative once the fluid is at or past its boil tier
    /// (`boilAdjustedDensity`).
    pub fn density(&self) -> i32 {
        let density = self.row()[0];
        if i32::from(self.heat) >= self.row()[2] { -density } else { density }
    }

    /// Whether it is lighter than air: a gas packs upward in a tank.
    pub fn gas(&self) -> bool {
        self.density() < 0
    }

    /// `FluidType.Properties.temperature`: 300, 400 or 500 K.
    pub fn temperature(&self) -> i32 {
        TEMS[usize::from(self.heat)]
    }

    /// `BCLiquidBlock.isStick`: an entity in it is slowed (`BCEnergyConfig.oilIsSticky`).
    pub fn sticky(&self) -> bool {
        self.row()[6] == 1
    }

    /// `getFlammability` and `getFireSpreadSpeed` of its block while `enableOilBurn` is on.
    pub fn fire(&self) -> (i32, i32) {
        (self.row()[7], self.row()[8])
    }

    /// `BCFluidFlowTiming.worldTickDelay`: a liquid takes `10 + 10 * (2 - heat)` ticks a step (30,
    /// 20, 10), a gas `max(1, viscosity / 200)`.
    pub fn tick_delay(&self) -> i32 {
        if self.gas() { (self.viscosity() / 200).max(1) } else { 10 + 10 * (2 - i32::from(self.heat)) }
    }

    /// How many levels it loses per block in Horizon's world fluid. BCCE 1.21.1 lets vanilla's
    /// spread do what it does with the tick rate and keeps the BC8 spread distance in `DATA` unused;
    /// we honour that distance: a source reaches `spread` blocks, and a liquid that loses
    /// `drop_off` levels a block reaches about `7 / drop_off`.
    pub fn drop_off(&self) -> i32 {
        let spread = self.row()[3].max(1);
        // Nearest whole number of levels, never below one and never above the seven vanilla allows.
        ((8 + spread / 2) / spread).clamp(1, 7)
    }

    /// The spout's oil cannot spread beyond this distance from a source.
    pub fn source_spread_limit(&self) -> Option<i32> {
        self.spout.then_some(SPOUT_OIL_SPREAD_LIMIT)
    }
}

/// One group of `FluidCompatRegistry` as `registerFluidCompatibility` registers it: the tag,
/// the fluid that is canonical in it (an index into `FLUIDS`) and the ids that are members
/// whatever the tag says.
pub struct CompatGroup {
    pub tag: String,
    pub canonical: usize,
    pub aliases: &'static [&'static str],
}

/// `registerFluidCompatibility`, in its order: `c:<name>` for a cool fluid, `c:<heat>_<name>`
/// otherwise, each with its own fluid canonical; then `c:oil` again with the crude oil
/// canonical and the spout's oil as aliases.
pub fn compat_groups() -> Vec<CompatGroup> {
    let mut groups: Vec<CompatGroup> = NAMES
        .iter()
        .enumerate()
        .flat_map(|(product, name)| {
            HEATS.iter().enumerate().map(move |(heat, heat_name)| CompatGroup {
                tag: if heat == 0 { format!("c:{name}") } else { format!("c:{heat_name}_{name}") },
                canonical: product * 3 + heat,
                aliases: &[],
            })
        })
        .collect();
    groups.push(CompatGroup { tag: "c:oil".to_owned(), canonical: 0, aliases: &["spout_oil", "spout_oil_flowing"] });
    groups
}

/// The fluid registered under `id`, if it is one of ours. `spout_oil` is its own entry.
pub fn by_id(id: &str) -> Option<Fluid> {
    FLUIDS.iter().copied().find(|fluid| fluid.id() == id)
}

/// The fluid `id` counts as in a tank or a pump: `spout_oil` shares crude oil's `FluidType` in
/// BCCE (`OIL_TYPE.get(0)`), so only the world block keeps its own id.
pub fn stored_id(id: &str) -> &str {
    if by_id(id).is_some_and(|fluid| fluid.spout) { "buildcraftenergy:oil" } else { id }
}

/// Whether the fluid `id` packs upward in a tank. A fluid of another mod is taken for a liquid.
pub fn is_gas(id: &str) -> bool {
    by_id(id).is_some_and(|fluid| fluid.gas())
}

/// The translation key that names the fluid `id`: BCCE's `fluid_type.buildcraftenergy.<path>`,
/// vanilla's by its block (`block.minecraft.water`), and another mod's `fluid_type.<ns>.<path>`.
pub fn name_key_of(id: &str) -> String {
    if let Some(fluid) = by_id(id) {
        return fluid.name_key();
    }
    match id {
        "minecraft:water" => "block.minecraft.water".to_owned(),
        "minecraft:lava" => "block.minecraft.lava".to_owned(),
        other => match other.split_once(':') {
            Some((namespace, path)) => format!("fluid_type.{namespace}.{path}"),
            None => format!("fluid_type.minecraft.{other}"),
        },
    }
}

/// The bucket item `id` belongs to, as the fluid that fills it.
pub fn by_bucket(id: &str) -> Option<Fluid> {
    FLUIDS.iter().copied().find(|fluid| fluid.bucket_id().as_deref() == Some(id))
}

/// The bucket item registered as `id` belongs to, as the fluid that fills it.
pub fn by_bucket_item(id: &str) -> Option<Fluid> {
    FLUIDS.iter().copied().find(|fluid| fluid.bucket_item_id().as_deref() == Some(id))
}
