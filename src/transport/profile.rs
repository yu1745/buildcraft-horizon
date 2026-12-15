//! 只在 bc pipe_trace 开启的 40 刻向宿主写边界。WASM 服务端没有可直接读的
//! 单调时钟。103 侧用 perf_counter_ns 记录日志到达时间，含异步输出误差。
//! 该诊断与 bc perf 的正式计时完全分开。
use mod_api::*;
use std::cell::Cell;

thread_local! {
    static LEFT: Cell<u8> = const { Cell::new(0) };
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
}

pub fn start() {
    LEFT.set(40);
}

pub fn begin(host: &dyn ServerHost, name: &str) {
    let n = LEFT.get();
    ACTIVE.set(n != 0 && name == "minecraft:overworld");
    if ACTIVE.get() {
        LEFT.set(n - 1);
        mark(host, "start");
    }
}

pub fn mark(host: &dyn ServerHost, label: &str) {
    if ACTIVE.get() {
        let _ = host.messages().console_log("buildcraft", ConsoleLevel::Info, &format!("pipe_trace {label}"));
    }
}

pub fn end(host: &dyn ServerHost) {
    mark(host, "end");
    ACTIVE.set(false);
}
