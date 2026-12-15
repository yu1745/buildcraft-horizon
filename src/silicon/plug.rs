//! Data-only pipe pluggables for WP24's assembly products.
//!
//! Gate, lens, facade, timer, pulsar and daylight sensor items are produced by the assembly table
//! in this package, while their behaviour (gate logic, lens filtering, facade rendering and the
//! statement triggers) belongs to packages 12 and 13. These definitions carry the item's
//! `minecraft:custom_data` onto a pipe and put it back on pick/drop, with BCCE's ids and
//! bounding boxes, so a produced item can be mounted and recovered before those packages exist.

use std::sync::OnceLock;

use mod_api::*;

use crate::core::data;
use crate::transport::plug::{geom, Pluggable};

pub struct SiliconPlug {
    id: &'static str,
    item_id: &'static str,
    kind: Kind,
    item: OnceLock<ItemKey>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Gate,
    Lens,
    Facade,
    Device,
}

impl SiliconPlug {
    fn item(&self) -> Option<ItemKey> {
        self.item.get().copied()
    }
}

pub static GATE: SiliconPlug = SiliconPlug {
    id: "buildcraftsilicon:gate",
    item_id: "buildcraftsilicon:plug/gate",
    kind: Kind::Gate,
    item: OnceLock::new(),
};
pub static LENS: SiliconPlug = SiliconPlug {
    id: "buildcraftsilicon:lens",
    item_id: "buildcraftsilicon:plug/lens",
    kind: Kind::Lens,
    item: OnceLock::new(),
};
pub static FACADE: SiliconPlug = SiliconPlug {
    id: "buildcraftsilicon:facade",
    item_id: "buildcraftsilicon:plug/facade",
    kind: Kind::Facade,
    item: OnceLock::new(),
};
pub static TIMER: SiliconPlug = SiliconPlug {
    id: "buildcraftsilicon:timer",
    item_id: "buildcraftsilicon:plug/timer",
    kind: Kind::Device,
    item: OnceLock::new(),
};
pub static PULSAR: SiliconPlug = SiliconPlug {
    id: "buildcraftsilicon:pulsar",
    item_id: "buildcraftsilicon:plug/pulsar",
    kind: Kind::Device,
    item: OnceLock::new(),
};
pub static LIGHT_SENSOR: SiliconPlug = SiliconPlug {
    id: "buildcraftsilicon:daylight_sensor",
    item_id: "buildcraftsilicon:plug/light_sensor",
    kind: Kind::Device,
    item: OnceLock::new(),
};

impl Pluggable for SiliconPlug {
    fn id(&self) -> &'static str {
        self.id
    }

    fn item(&self) -> Option<ItemKey> {
        self.item()
    }

    fn bounding_box(&self, side: usize) -> geom::Box16 {
        match self.kind {
            Kind::Lens => geom::side_box(side, [3; 3], [13; 3], 0, 2),
            Kind::Facade => geom::side_box(side, [0; 3], [16; 3], 0, 2),
            Kind::Gate | Kind::Device => geom::side_box(side, [5; 3], [11; 3], 2, 4),
        }
    }

    fn blocking(&self) -> bool {
        self.kind != Kind::Lens
    }

    fn create_from(&self, stack: &ItemStack) -> Compound {
        let custom = data::custom_data(stack);
        if custom.is_empty() { Compound::new() } else { custom }
    }

    fn pick(&self, data: &Compound) -> Option<ItemStack> {
        let item = self.item()?;
        let mut stack = ItemStack::of(item);
        if self.kind != Kind::Device && !data.is_empty() {
            let mut patch = Compound::new();
            patch.insert("minecraft:custom_data".into(), Tag::Compound(data.clone()));
            stack.set_components(patch).ok()?;
        }
        Some(stack)
    }

    fn register(&self, registrar: &mut dyn Registrar) {
        let _ = self.item.set(registrar.item_key(self.item_id));
    }
}
pub mod devices;
pub mod mounted;
