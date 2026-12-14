//! The gates a level evaluates in `level_tick_post`. A gate registers here with its rules and
//! connections, keyed by dimension, position and face; every tick this module takes a snapshot of
//! one level's gates, resolves them against the live world, and merges the result back. No host
//! call is made while the lock is held, and a gate a hook registered, removed or re-ruled during
//! the tick keeps the hook's version.
//!
//! Package 12 can use this instead of resolving in its pipe's tick: it registers the gate when
//! its pluggable is placed or loaded, updates the rules when the GUI changes them, and reads the
//! last `Resolution` for its LEDs. The debug statement block and `/bc statement stress` use the
//! same path, which is what the performance check measures.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::statement::core::{self, Rule};
use crate::statement::host::{Container, ServerWorld};
use crate::util::Pos;

pub use super::gates::Gate;

static GATES: LazyLock<Mutex<super::gates::Gates>> = LazyLock::new(|| Mutex::new(super::gates::Gates::default()));
/// How many gates are registered: zero lets `level_tick_post` return before taking the lock.
static COUNT: AtomicUsize = AtomicUsize::new(0);

fn count_changed(gates: &super::gates::Gates) {
    COUNT.store(gates.count(), Ordering::Relaxed);
}

pub fn register_gate(gate: Gate) {
    let mut gates = GATES.lock().unwrap();
    gates.register(gate);
    count_changed(&gates);
}

/// Removes the gate on `pos` and `side`.
pub fn unregister(level: &str, pos: Pos, side: Option<u8>) {
    let mut gates = GATES.lock().unwrap();
    gates.unregister(level, pos, side);
    count_changed(&gates);
}

/// Removes every gate at `pos` (all faces), as a broken pipe takes its pluggables with it.
pub fn unregister_at(level: &str, pos: Pos) {
    let mut gates = GATES.lock().unwrap();
    gates.unregister_at(level, pos);
    count_changed(&gates);
}

pub fn gate(level: &str, pos: Pos, side: Option<u8>) -> Option<Gate> {
    GATES.lock().unwrap().gate(level, pos, side)
}

pub fn replace_rules(
    level: &str,
    pos: Pos,
    side: Option<u8>,
    rules: Vec<Rule>,
    connections: Vec<bool>,
    and_logic: bool,
) -> bool {
    let mut gates = GATES.lock().unwrap();
    gates.replace_rules(level, pos, side, rules, connections, and_logic)
}

pub fn count() -> usize {
    COUNT.load(Ordering::Relaxed)
}

pub fn level_tick_post(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    if COUNT.load(Ordering::Relaxed) == 0 {
        return;
    }
    let snapshot = GATES.lock().unwrap().snapshot(name);
    if snapshot.is_empty() {
        return;
    }
    let mut cache = crate::statement::host::Cache::default();
    let mut processed = Vec::with_capacity(snapshot.len());
    for mut gate in snapshot {
        let (pos, side, revision) = (gate.pos, gate.side, gate.revision());
        let previous = gate.outputs;
        gate.outputs = [0; 7];
        let mut container = ManagerContainer {
            pos: gate.pos,
            target: gate.target.unwrap_or(gate.pos),
            side: gate.side,
            redstone: gate.redstone,
            outputs: &mut gate.outputs,
        };
        let mut world = ServerWorld { host: &mut *host, level, container: &mut container, cache: &mut cache };
        gate.last = core::resolve(&mut world, &mut gate.rules, &gate.connections, gate.and_logic);
        if previous != gate.outputs
            && let Some(state) = level.block_state(&*host, gate.pos)
        {
            let _ = level.update_neighbors(host, gate.pos, state, mod_api::NeighbourUpdate::Neighbours);
        }
        processed.push((pos, side, revision, gate));
    }
    GATES.lock().unwrap().merge(name, processed);
}

pub fn reset() {
    GATES.lock().unwrap().reset();
    COUNT.store(0, Ordering::Relaxed);
}

pub fn unloaded(name: &str) {
    let mut gates = GATES.lock().unwrap();
    gates.unloaded(name);
    count_changed(&gates);
}

struct ManagerContainer<'a> {
    pos: Pos,
    target: Pos,
    side: Option<u8>,
    redstone: bool,
    outputs: &'a mut [i32; 7],
}

impl Container for ManagerContainer<'_> {
    fn pos(&self) -> Pos {
        self.pos
    }

    fn target(&self) -> Pos {
        self.target
    }

    fn side(&self) -> Option<u8> {
        self.side
    }

    fn is_redstone(&self) -> bool {
        self.redstone
    }

    fn redstone_input(&mut self, host: &mut dyn ServerHost, side: Option<u8>) -> i32 {
        let name = host.dimension();
        let Some(level) = host.level(name) else { return 0 };
        match side {
            None => level.best_neighbor_signal(host, self.pos).unwrap_or(0),
            Some(side) if side < 6 => {
                let at = std::array::from_fn(|axis| self.pos[axis] + crate::util::NORMAL[usize::from(side)][axis]);
                level
                    .signal(host, at, Direction::ALL[usize::from(side) ^ 1])
                    .unwrap_or(0)
            }
            Some(_) => 0,
        }
    }

    fn set_redstone_output(&mut self, _: &mut dyn ServerHost, side: Option<u8>, value: i32) -> bool {
        let index = usize::from(side.unwrap_or(6).min(6));
        self.outputs[index] = value;
        true
    }
}
