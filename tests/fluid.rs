//! Host tests of the fluid commons: BCCE's fluid table and what is derived from it, the tank and
//! the tank manager on work package 02's filters, the client's smoother, the faces of a fluid box
//! and the drops' split. Nothing here needs the game. The tests are in `fluid/tests.rs` and in
//! the modules themselves.

#[path = "inventory/mod.rs"]
mod inventory;
#[path = "fluid/mod.rs"]
mod fluid;

#[cfg(test)]
#[path = "fluid/tests.rs"]
mod tests;

#[allow(dead_code)]
#[path = "config_runtime.rs"]
mod config;
