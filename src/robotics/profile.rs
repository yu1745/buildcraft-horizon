//! 只在 /bc robot perf 启动的诊断窗口发边界标记。采样端使用同一台 103 的单调时钟。
//! 日志异步到达，单个标记的时间不可作为回调峰值。正式 bc perf 与此窗口分离。
use mod_api::*;
use std::cell::Cell;
thread_local! {
    static LEFT: Cell<u8> = const { Cell::new(0) };
}
pub fn start() {
    LEFT.set(12);
}
#[inline]
pub fn mark(h: &dyn ServerHost, label: &str) {
    if LEFT.get() != 0 {
        let _ = h.messages().console_log(
            "buildcraft",
            ConsoleLevel::Info,
            &format!("robot_trace {label}"),
        );
    }
}
pub fn end(h: &dyn ServerHost, dim: &str) {
    if LEFT.get() != 0 && dim == "minecraft:overworld" {
        mark(h, "level_end");
        LEFT.set(LEFT.get() - 1);
    }
}
