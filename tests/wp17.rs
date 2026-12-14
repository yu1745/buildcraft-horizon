//! Host tests of work package 17's pure rules: recipe data/matching, distiller energy and
//! progress/refund, heat-exchanger chains, integer flow balance and warm-up.

#[path = "../src/factory/recipe/mod.rs"]
mod recipe;
#[path = "../src/factory/distiller/logic.rs"]
mod distiller;
#[path = "../src/factory/heat_exchange/logic.rs"]
mod heat_exchange;
