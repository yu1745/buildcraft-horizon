//! The gates a level evaluates in `level_tick_post`. A gate registers here with its rules and
//! connections; every tick this module takes the list out of its lock, resolves each gate of the
//! level against the live world, and puts it back. No host call is made while the lock is held.
//!
//! Package 12 can use this instead of resolving in its pipe's tick: it registers the gate when
//! its pluggable is placed or loaded, updates the rules when the GUI changes them, and reads the
//! last `Resolution` for its LEDs. The debug statement block and `/bc statement stress` use the
//! same path, which is what the performance check measures.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::statement::core::{self, Resolution, Rule};
use crate::statement::host::{Container, ServerWorld};
use crate::util::Pos;

/// One registered gate.
#[derive(Clone, Debug)]
pub struct Gate {
    pub level: String,
    pub pos: Pos,
    /// The block the statements reach; `None` for the gate's own position.
    pub target: Option<Pos>,
    pub side: Option<u8>,
    pub redstone: bool,
    pub rules: Vec<Rule>,
    pub connections: Vec<bool>,
    pub and_logic: bool,
    pub last: Resolution,
    /// Written by actions on this container, by face (`6` for all sides).
    pub outputs: [i32; 7],
}

impl Gate {
    pub fn new(level: &str, pos: Pos, side: Option<u8>, redstone: bool) -> Self {
        Self {
            level: level.to_owned(),
            pos,
            target: None,
            side,
            redstone,
            rules: Vec::new(),
            connections: Vec::new(),
            and_logic: false,
            last: Resolution::default(),
            outputs: [0; 7],
        }
    }
}

static GATES: LazyLock<Mutex<Vec<Gate>>> = LazyLock::new(|| Mutex::new(Vec::new()));
/// How many gates are registered: zero lets `level_tick_post` return before taking the lock.
static COUNT: AtomicUsize = AtomicUsize::new(0);

fn count_changed() {
    COUNT.store(GATES.lock().unwrap().len(), Ordering::Relaxed);
}

pub fn register_gate(gate: Gate) {
    let mut gates = GATES.lock().unwrap();
    match gates.iter_mut().find(|known| known.level == gate.level && known.pos == gate.pos) {
        Some(known) => *known = gate,
        None => gates.push(gate),
    }
    drop(gates);
    count_changed();
}

pub fn unregister(level: &str, pos: Pos) {
    let mut gates = GATES.lock().unwrap();
    gates.retain(|gate| !(gate.level == level && gate.pos == pos));
    drop(gates);
    count_changed();
}

pub fn gate(level: &str, pos: Pos) -> Option<Gate> {
    GATES.lock().unwrap().iter().find(|gate| gate.level == level && gate.pos == pos).cloned()
}

pub fn replace_rules(level: &str, pos: Pos, rules: Vec<Rule>, connections: Vec<bool>, and_logic: bool) -> bool {
    let mut gates = GATES.lock().unwrap();
    let Some(gate) = gates.iter_mut().find(|gate| gate.level == level && gate.pos == pos) else {
        return false;
    };
    gate.rules = rules;
    gate.connections = connections;
    gate.and_logic = and_logic;
    true
}

pub fn count() -> usize {
    COUNT.load(Ordering::Relaxed)
}

pub fn level_tick_post(host: &mut dyn ServerHost, level: LevelRef, name: &str) {
    if COUNT.load(Ordering::Relaxed) == 0 {
        return;
    }
    let mut gates = std::mem::take(&mut *GATES.lock().unwrap());
    let mut cache = crate::statement::host::Cache::default();
    for gate in gates.iter_mut().filter(|gate| gate.level == name) {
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
    }
    *GATES.lock().unwrap() = gates;
}

pub fn reset() {
    GATES.lock().unwrap().clear();
    COUNT.store(0, Ordering::Relaxed);
}

pub fn unloaded(name: &str) {
    let mut gates = GATES.lock().unwrap();
    gates.retain(|gate| gate.level != name);
    drop(gates);
    count_changed();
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
