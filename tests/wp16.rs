#[path = "../src/inventory/stack.rs"]
mod stack;
mod inventory {
    pub(crate) use crate::stack;
}
#[path = "../src/factory/workbench/logic.rs"]
mod logic;
#[path="../src/factory/chute/logic.rs"] mod chute;
