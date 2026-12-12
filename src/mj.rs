//! Minecraft Joules, BuildCraft's own energy: amounts are microMJ in an `i64` (`MjAmount`, 1 MJ to a
//! million), so an engine's buffer and its losses are whole numbers however small. The handler trait
//! and the capability key are in `energy`, where the hosts are; this file is what the host-free
//! simulations share.

/// MicroMJ to one MJ (`MjAmount.MICRO_MJ_PER_MJ`).
pub const MICRO: i64 = 1_000_000;
/// MicroMJ to one Forge Energy unit: BCCE's default `MjFeConversion.DEFAULT_MJ_PER_FE`, 1 MJ = 10 FE
/// (and so 10 EU, which Horizon's energy counts the same way).
pub const MICRO_PER_FE: i64 = MICRO / 10;
