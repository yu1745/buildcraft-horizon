//! The MJ battery, the FE boundary and the dynamo simulation (work package 06), without the game.

#[path = "../src/mj.rs"]
mod mj;

#[path = "energy/mod.rs"]
mod energy;

#[allow(dead_code)]
#[path = "config_runtime.rs"]
mod config;

#[test]
fn configured_fe_uses_whole_units_at_the_minimum_ratio() {
    config::apply("buildcraftcore:power/mjPerFe=0.0001");
    assert_eq!(mj::micro_to_fe(299), 2);
    assert_eq!(mj::fe_to_micro(3), 300);
}
