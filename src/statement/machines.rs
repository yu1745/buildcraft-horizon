//! The bridge that makes the existing engines statement targets. Work package 07 owns
//! `src/energy/` and is replacing its simulation, so this module only uses what that tree already
//! exposes and does not edit it:
//!
//! - `Machine Control`: `energy::set_frozen`/`is_frozen` hold an engine still. That is the one
//!   engine-wide stop the tree has today; it is not saved and it has no `LOOP` of its own.
//! - `Has Work`: the saved `Pumping` flag, which is what BCCE's engine reports while it works.
//!
//! After 07 merges, its engine block should register the two capabilities itself and this module
//! should be dropped: the registration point is [`register`], called from [`super::register`].

use mod_api::*;

use super::{ControlMode, Controllable, Work, CONTROLLABLE, HAS_WORK};
use crate::util::{self, Pos};

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let engine = r.block_key("buildcraftcore:engine");
    r.block_capability(&CONTROLLABLE, &engine, |host, at, _, _| {
        host.block_entity(at.level, at.pos)
            .map(|entity| Box::new(EngineControl { entity, pos: at.pos }) as Box<dyn Controllable>)
    });
    r.block_capability(&HAS_WORK, &engine, |host, at, _, _| {
        host.block_entity(at.level, at.pos)
            .map(|entity| Box::new(EngineWork { entity }) as Box<dyn Work>)
    });
    let dynamo = r.block_key("buildcraftenergy:mj_dynamo");
    r.block_capability(&HAS_WORK, &dynamo, |host, at, _, _| {
        host.block_entity(at.level, at.pos)
            .map(|entity| Box::new(EngineWork { entity }) as Box<dyn Work>)
    });
    Ok(())
}

struct EngineControl {
    entity: BlockEntityRef,
    pos: Pos,
}

impl Controllable for EngineControl {
    fn mode(&self, _: &mut dyn ServerHost) -> Option<ControlMode> {
        Some(if crate::energy::is_frozen(self.pos) { ControlMode::Off } else { ControlMode::On })
    }
    fn accepts(&self, _: ControlMode) -> bool {
        true
    }
    fn set_mode(&self, host: &mut dyn ServerHost, mode: ControlMode) -> bool {
        match mode {
            ControlMode::Off => {
                // A stopped engine has stopped working: keep the saved flag truthful, or the
                // work triggers would report the work it did before the stop.
                let _ = self.entity.merge_data(host, Compound::from([("Pumping".into(), Tag::Byte(0))]));
                crate::energy::set_frozen(self.pos, true);
            }
            ControlMode::On | ControlMode::Loop => crate::energy::set_frozen(self.pos, false),
        }
        true
    }
}

struct EngineWork {
    entity: BlockEntityRef,
}

impl Work for EngineWork {
    fn has_work(&self, host: &mut dyn ServerHost) -> bool {
        self.entity.data(host).is_some_and(|nbt| util::byte(&nbt, "Pumping") != 0)
    }
}
