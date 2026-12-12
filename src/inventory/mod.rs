//! Work package 02: inventories, transactions and filters.
//!
//! The pure modules (`stack`, `fluid`, `filter`, `handler`, `transactor`, `craft`) name no Horizon type,
//! so `tests/host.sh inventory` runs them on the host against BCCE's behaviour. The host modules
//! (`nbt`, `host`, `craft_host`, `debug`) put them on Horizon's block entities, capabilities,
//! transactions and recipe matcher.
//! `docs/wp02.md` has the "how to use" for the packages that build machines on this.

pub mod craft;
pub mod craft_host;
pub mod debug;
pub mod filter;
pub mod fluid;
pub mod handler;
pub mod host;
pub mod nbt;
pub mod stack;
pub mod transactor;
