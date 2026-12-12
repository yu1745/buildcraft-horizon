//! The pure inventory modules, as the host tests compile them: `src/inventory/mod.rs` with its
//! host half (`nbt`, `host`, `debug`) left out, for they need the game.

#![allow(dead_code)]

#[path = "../../src/inventory/stack.rs"]
pub mod stack;
#[path = "../../src/inventory/filter.rs"]
pub mod filter;
#[path = "../../src/inventory/fluid.rs"]
pub mod fluid;
#[path = "../../src/inventory/handler.rs"]
pub mod handler;
#[path = "../../src/inventory/transactor.rs"]
pub mod transactor;
#[path = "../../src/inventory/craft.rs"]
pub mod craft;
