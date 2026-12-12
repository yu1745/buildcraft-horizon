//! Work package 02: inventories, transactions and filters.
//!
//! `stack` names no Horizon type, so `tests/host.sh inventory` runs it on the host against BCCE's
//! behaviour; `nbt` and `host` put it on Horizon's item stacks and block entities.

pub mod host;
pub mod nbt;
pub mod stack;
