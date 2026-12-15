//! 在独立模拟测试中使用与 WASM 一致的配置、默认值和数值缓存。
#[path = "../src/config/model.rs"]
pub mod model;
#[path = "../src/config/runtime.rs"]
pub mod runtime;
pub use runtime::{get, robot_work};
pub fn apply(input: &str) {
    let mut values = model::defaults();
    values.extend(model::effective(&model::parse(input, false)));
    runtime::publish(&values);
}
