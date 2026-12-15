//! Host tests of the power pipes' arithmetic and tick order: no Horizon type involved. The
//! tests are in `src/transport/power/sim.rs` itself; this is the crate root `rustc --test` is
//! given.

#[path = "../src/transport/power/sim.rs"]
mod sim;

#[allow(dead_code)]
#[path = "config_runtime.rs"]
mod config;
