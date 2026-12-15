//! Host tests of a fluid pipe's sections: no Horizon type involved. The tests are in
//! `src/transport/fluid/sim.rs` itself; this is the crate root `rustc --test` is given.

#[path = "../src/transport/fluid/sim.rs"]
mod sim;

#[allow(dead_code)]
#[path = "config_runtime.rs"]
mod config;
