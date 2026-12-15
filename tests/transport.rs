//! Host tests of the travelling items and of the diamond pipe's routing: no Horizon types
//! involved. The tests are in `sim.rs` itself; this is the crate root `rustc --test` is given.
//! `sim.rs` takes its `Stack` trait from the inventories, which the host tests compile here.

#[path = "../src/inventory/stack.rs"]
pub mod stack;

mod inventory {
    pub use crate::stack;
}

#[path = "../src/transport/sim.rs"]
mod sim;

#[allow(dead_code)]
#[path = "config_runtime.rs"]
mod config;
