//! BuildCraft's BC8 variable models, evaluated on the host: the expression interpreter, the
//! model evaluator and the offline bake. This is host code, not part of the mod: `Rc` is not
//! wasm-thread-safe and the bake runs once per model, when resources are imported
//! (`tools/bake_bcmodels`). The mod gets vanilla block models. The files are `include`d by
//! `#[path]` where they are used (tests/models.rs, tools/bake_bcmodels.rs), so this crate root is
//! not compiled into `buildcraft.hmod`. The four files address each other as `super::` for the
//! same reason: they are siblings under whichever root includes them.

pub mod bake;
pub mod expr;
pub mod json;
pub mod varmodel;
