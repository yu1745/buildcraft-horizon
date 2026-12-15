mod oil;

use mod_api::*;

pub fn register(r: &mut dyn Registrar) {
    let oil = r.block_key("buildcraftenergy:oil");
    let air = r.block_key("minecraft:air");
    let spring = r.block_key("buildcraftcore:spring");
    r.register_structure_type("oil_well", oil::structure::OilWell { oil, air, spring });
}
