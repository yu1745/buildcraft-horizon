//! The pure inventory modules, as the host tests compile them: `src/inventory/mod.rs` with its
//! host half (`nbt`, `host`) left out, for they need the game.

#![allow(dead_code)]

#[path = "../../src/inventory/stack.rs"]
pub mod stack;
