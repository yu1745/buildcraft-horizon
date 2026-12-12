//! Host tests of the inventory modules that name no Horizon type: the tests are in the modules
//! themselves; this is the crate root `rustc --test` is given. The sources name each other
//! `crate::inventory::…`, so they are included from `tests/inventory/mod.rs`.

#[path = "inventory/mod.rs"]
mod inventory;
