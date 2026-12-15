//! Reuse of the host-side BC8 variable-model interpreter (`src/models/`) inside the mod.
//! The interpreter is single-threaded and not compiled into any host-independent crate.

#[path = "../../models/json.rs"]
pub mod json;
#[path = "../../models/expr.rs"]
pub mod expr;
#[path = "../../models/varmodel.rs"]
pub mod varmodel;
