//! The gate table behind [`super::manager`]: one gate per (dimension, position, face), and the
//! merge that lets a tick resolve a snapshot while the world hooks register, remove or change
//! gates. Pure: no Horizon type is named here, so `tests/statement.rs` runs it on its own.
//!
//! BCCE has one gate per pipe side (`Gate` is a pipe pluggable), so a pipe's six faces can each
//! carry one. A tick takes a snapshot and resolves it outside the lock; what the hooks did in the
//! meantime wins on write-back: a gate removed during the tick stays removed, a gate registered or
//! re-ruled during it keeps the hook's version.

use std::collections::{BTreeMap, HashMap};

use super::core::{self, Resolution, Rule};

/// One registered gate.
#[derive(Clone, Debug)]
pub struct Gate {
    pub level: String,
    pub pos: core::Pos,
    /// The block the statements reach; `None` for the gate's own position.
    pub target: Option<core::Pos>,
    pub side: Option<u8>,
    pub redstone: bool,
    pub rules: Vec<Rule>,
    pub connections: Vec<bool>,
    pub and_logic: bool,
    pub last: Resolution,
    /// Written by actions on this container, by face (`6` for all sides).
    pub outputs: [i32; 7],
    /// A gate's version: a register or rule change during a tick makes the snapshot's write-back
    /// stale. The table sets it; callers leave it at zero.
    revision: u64,
}

impl Gate {
    pub fn new(level: &str, pos: core::Pos, side: Option<u8>, redstone: bool) -> Self {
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
            revision: 0,
        }
    }

    fn key(&self) -> (core::Pos, Option<u8>) {
        (self.pos, self.side)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
}

/// Every registered gate, by dimension and then by position and face.
#[derive(Default)]
pub struct Gates {
    levels: HashMap<String, BTreeMap<(core::Pos, Option<u8>), Gate>>,
    revision: u64,
}

impl Gates {
    /// Adds `gate`, replacing the same position and face only.
    pub fn register(&mut self, mut gate: Gate) {
        self.revision = self.revision.wrapping_add(1);
        gate.revision = self.revision;
        self.levels.entry(gate.level.clone()).or_default().insert(gate.key(), gate);
    }

    /// Removes the gate at `pos` and `side`.
    pub fn unregister(&mut self, level: &str, pos: core::Pos, side: Option<u8>) -> bool {
        let Some(gates) = self.levels.get_mut(level) else { return false };
        let removed = gates.remove(&(pos, side)).is_some();
        if gates.is_empty() {
            self.levels.remove(level);
        }
        removed
    }

    /// Removes every gate at `pos`, all six faces at once (a broken pipe).
    pub fn unregister_at(&mut self, level: &str, pos: core::Pos) {
        let Some(gates) = self.levels.get_mut(level) else { return };
        gates.retain(|(at, _), _| *at != pos);
        if gates.is_empty() {
            self.levels.remove(level);
        }
    }

    pub fn gate(&self, level: &str, pos: core::Pos, side: Option<u8>) -> Option<Gate> {
        self.levels.get(level)?.get(&(pos, side)).cloned()
    }

    pub fn replace_rules(
        &mut self,
        level: &str,
        pos: core::Pos,
        side: Option<u8>,
        rules: Vec<Rule>,
        connections: Vec<bool>,
        and_logic: bool,
    ) -> bool {
        let Some(gate) = self.levels.get_mut(level).and_then(|gates| gates.get_mut(&(pos, side))) else {
            return false;
        };
        self.revision = self.revision.wrapping_add(1);
        gate.revision = self.revision;
        gate.rules = rules;
        gate.connections = connections;
        gate.and_logic = and_logic;
        true
    }

    /// The gates of `level`, to resolve outside the lock.
    pub fn snapshot(&self, level: &str) -> Vec<Gate> {
        self.levels.get(level).map(|gates| gates.values().cloned().collect()).unwrap_or_default()
    }

    /// Writes a resolved snapshot back, leaving anything the hooks changed during the tick:
    /// `(pos, side, revision, after)` is each gate as it resolved and the version it was taken at.
    pub fn merge(&mut self, level: &str, processed: Vec<(core::Pos, Option<u8>, u64, Gate)>) {
        let Some(gates) = self.levels.get_mut(level) else { return };
        for (pos, side, revision, after) in processed {
            let Some(live) = gates.get_mut(&(pos, side)) else { continue };
            if live.revision != revision {
                continue;
            }
            live.rules = after.rules;
            live.last = after.last;
            live.outputs = after.outputs;
        }
    }

    pub fn count(&self) -> usize {
        self.levels.values().map(BTreeMap::len).sum()
    }

    pub fn unloaded(&mut self, level: &str) {
        self.levels.remove(level);
    }

    pub fn reset(&mut self) {
        self.levels.clear();
        self.revision = 0;
    }
}
