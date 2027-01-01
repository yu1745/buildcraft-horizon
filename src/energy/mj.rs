//! The host side of Minecraft Joules: BCCE's `lib/internal/mj` adapters.
//!
//! The capability itself is `energy::MJ` (`MjHandler`, microMJ). Everything here either turns a
//! battery into that capability or joins it to the game's `ENERGY` (Forge Energy, which IC2's EU
//! also is) at BCCE's default 1 MJ = 10 FE. The pure arithmetic is in `crate::mj`; these types only
//! add the storage and the capability boundary.
//!
//! Every write goes through the caller's transaction: a battery receiver stores its amount in the
//! block entity's saved compound with `merge_data` (journalled, `docs/architecture.md` 3.7/3.12), and an
//! energy adapter passes the transaction on to the game's handler. Nothing is kept in a mod-side
//! table, so an aborted transaction leaves both sides as they were.

use mod_api::*;

use crate::energy::MjHandler;
use crate::mj::{self, MjBattery};
use crate::util::{self, Pos};

pub use crate::mj::format_micro;

/// `IMjReceiver`: a machine that takes power. `receive` answers what it took (the caller keeps the
/// rest); `requested` is what it could take now; `can_receive` is `can_insert`.
pub trait MjReceiver: MjHandler {
    fn requested(&self, host: &mut dyn ServerHost) -> i64 {
        (self.capacity(host) - self.amount(host)).max(0)
    }

    fn receive(&self, host: &mut dyn ServerHost, tx: &Transaction, micro: i64) -> i64 {
        self.insert(host, tx, micro)
    }

    fn can_receive(&self) -> bool {
        self.can_insert()
    }
}

/// `IMjPassiveProvider`: power is pulled out of it rather than pushed by it (a battery behind a
/// powered wooden kinesis pipe).
pub trait MjPassiveProvider: MjHandler {
    /// Up to `max` out, at least `min`, or nothing; `extract` says whether it leaves.
    fn extract_power(&self, host: &mut dyn ServerHost, tx: &Transaction, min: i64, max: i64, extract: bool) -> i64;
}

/// `IMjRedstoneReceiver`: a receiver that takes its power in piston pulses (a wooden item pipe).
/// Its [`MjHandler::pulsed`] is true.
pub trait MjRedstoneReceiver: MjReceiver {}

/// A machine's battery behind `MJ`: BCCE's `MjBatteryReceiver`, with the amount in the block
/// entity's saved compound as `{compound: {stored: <long microMJ>}}`, the shape `MjBattery`
/// serializes.
pub struct MjBatteryReceiver {
    at: BlockSide,
    compound: &'static str,
    capacity: i64,
}

impl MjBatteryReceiver {
    pub fn new(at: BlockSide, compound: &'static str, capacity: i64) -> Self {
        Self { at, compound, capacity }
    }

    /// The battery as the saved compound holds it, clamped to the declared capacity.
    fn battery(&self, host: &dyn ServerHost) -> MjBattery {
        let stored = host
            .block_entity(self.at.level, self.at.pos)
            .and_then(|entity| entity.data(host))
            .and_then(|nbt| match nbt.get(&self.compound.into()) {
                Some(Tag::Compound(battery)) => Some(util::long(battery, "stored")),
                _ => None,
            })
            .unwrap_or(0);
        MjBattery::with_stored(self.capacity, stored)
    }

    /// Writes the battery back through the host: `merge_data` inside the caller's transaction is
    /// undone by an abort. False when the block entity cannot be written (unloaded, gone).
    fn save(&self, host: &mut dyn ServerHost, battery: &MjBattery) -> bool {
        let Some(entity) = host.block_entity(self.at.level, self.at.pos) else { return false };
        let mut data = Compound::new();
        data.insert(
            self.compound.into(),
            Tag::Compound(Compound::from([("stored".into(), Tag::Long(battery.stored()))])),
        );
        entity.merge_data(host, data).unwrap_or(false)
    }

    pub fn stored(&self, host: &mut dyn ServerHost) -> i64 {
        self.battery(host).stored()
    }
}

impl MjHandler for MjBatteryReceiver {
    fn amount(&self, host: &mut dyn ServerHost) -> i64 {
        self.battery(host).stored()
    }

    fn capacity(&self, _: &mut dyn ServerHost) -> i64 {
        self.capacity
    }

    fn insert(&self, host: &mut dyn ServerHost, _: &Transaction, micro: i64) -> i64 {
        let mut battery = self.battery(host);
        let excess = battery.add_checking(micro, true);
        let accepted = micro.max(0) - excess.max(0);
        if accepted > 0 && !self.save(host, &battery) {
            return 0;
        }
        accepted
    }

    fn can_insert(&self) -> bool {
        true
    }
}

impl MjReceiver for MjBatteryReceiver {}

/// `MjReceiverEnergyStorage`: an `ENERGY` view over an MJ receiver. `getMaxEnergyStored` is the
/// receiver's capacity in whole FE; a receiver that cannot say gets none, because Horizon has no
/// write-only battery view to give `Integer.MAX_VALUE` as BCCE does.
pub struct MjReceiverEnergyStorage {
    mj: Capability<dyn MjHandler>,
}

impl MjReceiverEnergyStorage {
    pub fn new(mj: Capability<dyn MjHandler>) -> Self {
        Self { mj }
    }
}

impl EnergyHandler for MjReceiverEnergyStorage {
    fn amount(&self, host: &mut dyn ServerHost) -> u32 {
        u32::try_from(mj::micro_to_fe(self.mj.amount(host))).unwrap_or(u32::MAX)
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> u32 {
        u32::try_from(mj::micro_to_fe(self.mj.capacity(host))).unwrap_or(u32::MAX)
    }

    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, amount: u32) -> u32 {
        if amount == 0 {
            return 0;
        }
        let accepted = self.mj.insert(host, tx, mj::fe_to_micro(i64::from(amount))).max(0);
        u32::try_from(accepted / crate::mj::micro_per_fe()).unwrap_or(u32::MAX).min(amount)
    }

    fn extract(&self, _: &mut dyn ServerHost, _: &Transaction, _: u32) -> u32 {
        0
    }
}

/// `MjToFeAutoConverter`: an FE handler as an MJ receiver (1 MJ = 10 FE, whole FE only).
pub struct MjToFeAutoConverter {
    fe: Capability<dyn EnergyHandler>,
}

impl MjToFeAutoConverter {
    pub fn new(fe: Capability<dyn EnergyHandler>) -> Self {
        Self { fe }
    }
}

impl MjHandler for MjToFeAutoConverter {
    fn amount(&self, host: &mut dyn ServerHost) -> i64 {
        mj::fe_to_micro(i64::from(self.fe.amount(host)))
    }

    fn capacity(&self, host: &mut dyn ServerHost) -> i64 {
        mj::fe_to_micro(i64::from(self.fe.capacity(host)))
    }

    /// `MjToFeAutoConverter.receivePower`: only whole FE crosses, so the fraction of an MJ stays
    /// where it was and nothing is created or dropped.
    fn insert(&self, host: &mut dyn ServerHost, tx: &Transaction, micro: i64) -> i64 {
        let fe = mj::micro_to_fe(micro);
        if fe <= 0 {
            return 0;
        }
        let offered = u32::try_from(fe).unwrap_or(u32::MAX);
        i64::from(self.fe.insert(host, tx, offered).min(offered)) * crate::mj::micro_per_fe()
    }

    fn extract(&self, host: &mut dyn ServerHost, tx: &Transaction, micro: i64) -> i64 {
        let fe = mj::micro_to_fe(micro);
        if fe <= 0 {
            return 0;
        }
        let offered = u32::try_from(fe).unwrap_or(u32::MAX);
        i64::from(self.fe.extract(host, tx, offered).min(offered)) * crate::mj::micro_per_fe()
    }

    fn can_insert(&self) -> bool {
        true
    }
}

impl MjReceiver for MjToFeAutoConverter {}

/// The `ENERGY` handler at `side` of `pos`, if the world answers one.
pub fn energy_at(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, side: Option<Direction>) -> Option<Capability<dyn EnergyHandler>> {
    level.capability(host, &ENERGY, pos, side)
}

/// The `MJ` handler at `side` of `pos`, if any.
pub fn mj_at(host: &mut dyn ServerHost, level: LevelRef, pos: Pos, side: Option<Direction>) -> Option<Capability<dyn MjHandler>> {
    level.capability(host, &crate::energy::MJ, pos, side)
}

