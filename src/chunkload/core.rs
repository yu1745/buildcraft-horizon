//! The ownership side of the chunk loader, without any Horizon type.
//!
//! `ChunkRef::set_forced` is vanilla `/forceload`: it is persistent, but it has no owner and no
//! reference count. Several machines may want the same chunk, and the chunk must stay forced
//! until the last of them releases it. This registry keeps that count, remembers whether the
//! chunk was already forced when this mod first claimed it (the administrator's own
//! `/forceload`, which must never be removed), and leaves orphaned records for the load-time
//! reconciliation.
//!
//! Release is a queue: a block removal happens inside a read-only hook, so the actual
//! `set_forced(false)` runs in a later level tick, a bounded number at a time.

use std::collections::{BTreeMap, BTreeSet};

/// A chunk position, `[x, z]`.
pub type Chunk = [i32; 2];
/// A block position, `[x, y, z]`.
pub type Pos = [i32; 3];

/// One machine or block entity that wants chunks.
pub type Owner = u128;

pub fn owner_of(pos: Pos) -> Owner {
    (u128::from(pos[0] as u32) << 64) | (u128::from(pos[1] as u32) << 32) | u128::from(pos[2] as u32)
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
struct Record {
    /// The chunk was already `/forceload`ed when this mod first asked for it.
    held_before: bool,
    owners: BTreeSet<Owner>,
    /// A release has been handed to a tick but not confirmed yet.
    releasing: bool,
}

/// The ref-counted view of one dimension's forced chunks.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Registry {
    owners: BTreeMap<Owner, BTreeSet<Chunk>>,
    chunks: BTreeMap<Chunk, Record>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    /// What `owner` asks for now. Returns the chunks that must be forced (new records, or an
    /// owned record that is no longer forced) and whether anything changed at all; chunks whose
    /// last owner left are queued by [`Self::take_releases`].
    pub fn claim(&mut self, owner: Owner, wanted: &BTreeSet<Chunk>, forced_now: &BTreeSet<Chunk>) -> (Vec<Chunk>, bool) {
        let previous = self.owners.get(&owner).cloned().unwrap_or_default();
        if previous == *wanted {
            return (Vec::new(), false);
        }
        for chunk in previous.difference(wanted) {
            self.drop_owner(*chunk, owner);
        }
        let mut force = Vec::new();
        for chunk in wanted {
            let record = self.chunks.entry(*chunk).or_insert_with(|| Record {
                held_before: forced_now.contains(chunk),
                owners: BTreeSet::new(),
                releasing: false,
            });
            record.owners.insert(owner);
            // Claimed again before the queued release ran: the chunk stays ours and must not be
            // unforced (and must be forced again if it no longer is).
            record.releasing = false;
            if !forced_now.contains(chunk) && !record.releasing {
                force.push(*chunk);
            }
        }
        if wanted.is_empty() {
            self.owners.remove(&owner);
        } else {
            self.owners.insert(owner, wanted.clone());
        }
        (force, true)
    }

    /// What `owner` wants, for the idempotent early return.
    pub fn wants(&self, owner: Owner) -> Option<&BTreeSet<Chunk>> {
        self.owners.get(&owner)
    }

    /// `owner` releases everything; the chunks with no other owner join the release queue.
    pub fn release(&mut self, owner: Owner) {
        let empty = BTreeSet::new();
        self.claim(owner, &empty, &BTreeSet::new());
    }

    fn drop_owner(&mut self, chunk: Chunk, owner: Owner) {
        let held_before = {
            let Some(record) = self.chunks.get_mut(&chunk) else { return };
            record.owners.remove(&owner);
            if !record.owners.is_empty() {
                return;
            }
            record.held_before
        };
        if held_before {
            // The administrator's own `/forceload`: forget the record, leave the world alone.
            self.chunks.remove(&chunk);
        } else if let Some(record) = self.chunks.get_mut(&chunk) {
            record.releasing = true;
        }
    }

    /// 预取完成之前可能已经拆机，释放中的记录不得再次申请。调试孤儿没有所有者。
    pub fn needs_force(&self, chunk: Chunk) -> bool {
        self.chunks.get(&chunk).is_some_and(|record| !record.releasing)
    }

    /// The chunks a tick may unforce now, a bounded batch.
    pub fn take_releases(&mut self, limit: usize) -> Vec<Chunk> {
        let mut out = Vec::new();
        for (chunk, record) in &mut self.chunks {
            if out.len() >= limit {
                break;
            }
            if record.releasing && record.owners.is_empty() {
                out.push(*chunk);
                record.releasing = false;
            }
        }
        out
    }

    /// The world's `set_forced(false)` succeeded: the record can go. A refusal keeps it in the
    /// queue so the next tick tries again rather than silently leaking a forced chunk.
    pub fn released(&mut self, chunk: Chunk, ok: bool) {
        if ok {
            self.chunks.remove(&chunk);
        } else if let Some(record) = self.chunks.get_mut(&chunk) {
            record.releasing = true;
        }
    }

    /// `forced` changed: a chunk we thought ours is no longer forced.
    pub fn forced(&mut self, chunk: Chunk, ok: bool) {
        if ok {
            if let Some(record) = self.chunks.get_mut(&chunk) {
                record.releasing = false;
            }
        }
    }

    /// Load-time reconciliation: every record without a live owner is one of ours (the saved
    /// `held_before` says whether to leave it), so it joins the release queue.
    pub fn reconcile(&mut self) -> usize {
        let orphaned: Vec<Chunk> = self
            .chunks
            .iter()
            .filter(|(_, record)| record.owners.is_empty())
            .filter(|(_, record)| !record.held_before)
            .map(|(chunk, _)| *chunk)
            .collect();
        let mut count = 0;
        for chunk in orphaned {
            if let Some(record) = self.chunks.get_mut(&chunk) {
                record.releasing = true;
                count += 1;
            }
        }
        // A chunk the administrator had already forced is not ours to release.
        self.chunks.retain(|_, record| !(record.owners.is_empty() && record.held_before));
        count
    }

    /// A chunk forced by this mod, for `/bc chunk` and the tests.
    pub fn is_ours(&self, chunk: Chunk) -> bool {
        self.chunks.contains_key(&chunk)
    }

    /// Whether any record waits for a release tick.
    pub fn has_releases(&self) -> bool {
        self.chunks.values().any(|record| record.releasing && record.owners.is_empty())
    }

    pub fn held_before(&self, chunk: Chunk) -> bool {
        self.chunks.get(&chunk).is_some_and(|record| record.held_before)
    }

    pub fn owner_count(&self, chunk: Chunk) -> usize {
        self.chunks.get(&chunk).map_or(0, |record| record.owners.len())
    }

    pub fn chunks(&self) -> Vec<(Chunk, bool, usize)> {
        self.chunks
            .iter()
            .map(|(chunk, record)| (*chunk, record.held_before, record.owners.len()))
            .collect()
    }

    /// Test hook: a saved record with no owner, as a crash between claiming and the first tick
    /// would leave it.
    pub fn add_orphan(&mut self, chunk: Chunk) {
        self.chunks.insert(
            chunk,
            Record { held_before: false, owners: BTreeSet::new(), releasing: false },
        );
    }

    /// The saved form: chunks and `held_before`; live owners are this run's, rebuilt by each
    /// machine's `on_load` after a restart.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"BCL1");
        out.extend_from_slice(&(self.chunks.len() as u32).to_le_bytes());
        for (chunk, record) in &self.chunks {
            out.extend_from_slice(&chunk[0].to_le_bytes());
            out.extend_from_slice(&chunk[1].to_le_bytes());
            out.push(u8::from(record.held_before));
        }
        out
    }

    pub fn decode(bytes: &[u8]) -> Self {
        if bytes.len() < 8 || &bytes[..4] != b"BCL1" {
            return Self::default();
        }
        let count = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        if count > 1_000_000 || bytes.len() < 8 + count * 9 {
            return Self::default();
        }
        let mut registry = Self::default();
        for index in 0..count {
            let at = 8 + index * 9;
            let chunk = [
                i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()),
                i32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()),
            ];
            registry.chunks.insert(
                chunk,
                Record { held_before: bytes[at + 8] != 0, owners: BTreeSet::new(), releasing: false },
            );
        }
        registry
    }
}
