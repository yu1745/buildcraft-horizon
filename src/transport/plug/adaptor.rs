//! 动力适配器阻断管臂，把本面的能力请求转回管道行为。
use super::{Pipe, Pluggable, geom};
use crate::energy::MjHandler;
use mod_api::*;
use std::sync::OnceLock;
pub struct Adaptor(OnceLock<ItemKey>);
pub static ADAPTOR: Adaptor = Adaptor(OnceLock::new());
impl Pluggable for Adaptor {
    fn id(&self) -> &'static str {
        "buildcrafttransport:power_adaptor"
    }
    fn item(&self) -> Option<ItemKey> {
        self.0.get().copied()
    }
    fn register(&self, r: &mut dyn Registrar) {
        let _ = self
            .0
            .set(r.item_key("buildcrafttransport:plug_power_adaptor"));
    }
    fn bounding_box(&self, s: usize) -> geom::Box16 {
        geom::side_box(s, [3; 3], [13; 3], 0, 4)
    }
    fn blocking(&self) -> bool {
        true
    }
    fn can_place(&self, p: &Pipe<'_>, _: usize) -> bool {
        crate::silicon::plug::devices::accepts(p.kind())
    }
    fn models(&self) -> &'static [&'static str] {
        &["buildcrafttransport:plugs/power_adapter"]
    }
    fn mj(&self, at: BlockSide) -> Option<Box<dyn MjHandler>> {
        Some(Box::new(crate::transport::WoodPipe { at }))
    }
}
