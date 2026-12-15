//! 两台机器用同一张附件表。事务内只接受实际写入量，事务结束由 WP17 的表对账。
use super::logic::{COST, Charge};
use crate::{
    energy::{MJ, MjHandler},
    factory::hot::CRAFT,
    statement::{self, Controllable, Work, core::ControlMode},
    util::{self, Pos},
};
use mod_api::*;

pub(crate) static STATE: AttachmentType<Charge> = AttachmentType {
    namespace: "buildcraftfactory",
    name: "craft_charge",
    default: Charge::default,
    copy_on_death: false,
    sync: false,
    codec: Some(AttachmentCodec {
        encode: |s| {
            Ok(Compound::from([
                ("powerStored".into(), Tag::Long(s.power)),
                ("progress".into(), Tag::Int(s.progress)),
                ("off".into(), Tag::Byte(s.off as i8)),
            ]))
        },
        decode: |n| {
            Ok(Charge::restore(
                util::long(n, "powerStored"),
                util::int(n, "progress"),
                util::byte(n, "off") != 0,
            ))
        },
    }),
};
struct Port(Pos, bool);
impl MjHandler for Port {
    fn amount(&self, h: &mut dyn ServerHost) -> i64 {
        CRAFT.read(h, self.0).power
    }
    fn capacity(&self, _: &mut dyn ServerHost) -> i64 {
        if self.1 { 1_000_000 } else { COST }
    }
    fn insert(&self, h: &mut dyn ServerHost, _: &Transaction, micro: i64) -> i64 {
        let mut charge = *CRAFT.read(h, self.0);
        let accepted = micro.min(self.capacity(h) - charge.power).max(0);
        charge.power += accepted;
        if accepted > 0 && CRAFT.external(h, self.0, charge).is_some() {
            accepted
        } else {
            0
        }
    }
}
impl Work for Port {
    fn has_work(&self, h: &mut dyn ServerHost) -> bool {
        let s = CRAFT.read(h, self.0);
        !s.off && if self.1 { s.progress > 0 } else { s.power > 0 }
    }
}
impl Controllable for Port {
    fn accepts(&self, m: ControlMode) -> bool {
        m != ControlMode::Loop
    }
    fn mode(&self, h: &mut dyn ServerHost) -> Option<ControlMode> {
        Some(if CRAFT.read(h, self.0).off {
            ControlMode::Off
        } else {
            ControlMode::On
        })
    }
    fn set_mode(&self, h: &mut dyn ServerHost, m: ControlMode) -> bool {
        if !self.accepts(m) {
            return false;
        }
        let mut s = *CRAFT.read(h, self.0);
        if s.off == (m == ControlMode::Off) {
            return false;
        }
        s.off = m == ControlMode::Off;
        CRAFT.put(h.dimension(), self.0, s);
        true
    }
}
pub fn register(r: &mut dyn Registrar, b: BlockKey, chute: bool) {
    r.block_capability(&MJ, &b, move |_, at, _, _| {
        Some(Box::new(Port(at.pos, chute)) as Box<dyn MjHandler>)
    });
    r.block_capability(&statement::HAS_WORK, &b, move |_, at, _, _| {
        Some(Box::new(Port(at.pos, chute)) as Box<dyn Work>)
    });
    r.block_capability(&statement::CONTROLLABLE, &b, move |_, at, _, _| {
        Some(Box::new(Port(at.pos, chute)) as Box<dyn Controllable>)
    });
}
