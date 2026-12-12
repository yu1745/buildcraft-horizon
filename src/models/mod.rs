//! BuildCraft's BC8 variable models, evaluated on the host: the expression interpreter, the
//! model evaluator and the offline bake. This is host code, not part of the mod: `Rc` is not
//! wasm-thread-safe and the bake runs once per model, when resources are imported
//! (`tools/bake_bcmodels`). The mod gets vanilla block models. The files are `include`d by
//! `#[path]` where they are used, so this crate root is not compiled into `buildcraft.hmod`.

pub mod bake;
pub mod expr;
pub mod json;
pub mod varmodel;
