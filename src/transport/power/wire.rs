//! What the server tells its clients about power pipes: BCCE's
//! `PipeFlowPower.NET_POWER_AMOUNTS` / `PipeFlowForgeEnergy.NET_POWER_AMOUNTS`, the six faces'
//! display powers and flows, only for a pipe whose display changed and only after the
//! `SafeTimeTracker(10, 2)` allows it. A pipe a player is first sent in a chunk carries its whole
//! state (`NET_ID_FULL_STATE`).

use mod_api::*;

use crate::util::Pos;

pub const ID: &str = "buildcrafttransport:power";

/// One pipe's six sections as a message carries them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub pos: Pos,
    /// Replace the client's copy without easing: a load, a removal, or a new block here.
    pub reset: bool,
    /// Wooden pipes' `_filled` arms (`PipeBehaviourWoodPower.getTextureIndex`), one bit a face.
    pub filled: u8,
    pub display: [i32; 6],
    /// 1 sent (`OUT`), -1 received (`IN`), 0 free.
    pub flow: [i8; 6],
}

impl Entry {
    pub fn of(pos: Pos, pipe: &super::sim::PowerPipe) -> Self {
        let (display, flow) = pipe.display();
        Self { pos, reset: false, filled: 0, display, flow }
    }

    /// A removed pipe: empty every face and stop drawing it.
    pub fn gone(pos: Pos) -> Self {
        Self { pos, reset: true, filled: 0, display: [0; 6], flow: [0; 6] }
    }
}

/// A tick's changes (`snapshot` false) or a whole chunk (`snapshot` true).
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub snapshot: bool,
    /// `pipes.energyLossEnabled`: the client's tooltip shows the loss line only while this is on.
    pub loss: bool,
    pub entries: Vec<Entry>,
    pub bytes: Vec<u8>,
}

impl Message {
    pub fn pack(snapshot: bool, loss: bool, entries: &[Entry]) -> Vec<Message> {
        let mut bytes = Vec::with_capacity(6 + entries.len() * 50);
        bytes.push(u8::from(snapshot));
        bytes.push(u8::from(loss));
        bytes.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        for entry in entries {
            for value in entry.pos {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            bytes.push(u8::from(entry.reset));
            bytes.push(entry.filled);
            for value in entry.display {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            for value in entry.flow {
                bytes.push(value as u8);
            }
        }
        vec![Message { snapshot, loss, entries: entries.to_vec(), bytes }]
    }

    pub fn of(snapshot: bool, bytes: Vec<u8>) -> Self {
        Self { snapshot, loss: bytes.get(1) == Some(&1), entries: Vec::new(), bytes }
    }
}

impl PayloadCodec for Message {
    fn encode(&self, out: &mut PayloadWriter) {
        out.bytes(&self.bytes, 512 * 1024);
    }

    fn decode(input: &mut PayloadReader<'_>) -> Result<Self, PayloadDecodeError> {
        let bytes = input.bytes(512 * 1024)?.to_vec();
        let snapshot = bytes.first() == Some(&1);
        let mut message = Message::of(snapshot, bytes);
        message.decode_entries()?;
        Ok(message)
    }

    fn schema(_: &mut Vec<std::any::TypeId>) -> u64 {
        payload_schema_leaf("buildcrafttransport_power_v1")
    }
}

impl Message {
    fn decode_entries(&mut self) -> Result<(), PayloadDecodeError> {
        let bytes = &self.bytes;
        if bytes.len() < 6 {
            return Err(PayloadDecodeError::UnexpectedEnd);
        }
        let count = u32::from_le_bytes(bytes[2..6].try_into().expect("four bytes")) as usize;
        let mut at = 6usize;
        let mut entries = Vec::with_capacity(count.min(4096));
        for _ in 0..count {
            if at + 14 + 24 + 6 > bytes.len() {
                return Err(PayloadDecodeError::UnexpectedEnd);
            }
            let pos = [
                i32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes")),
                i32::from_le_bytes(bytes[at + 4..at + 8].try_into().expect("four bytes")),
                i32::from_le_bytes(bytes[at + 8..at + 12].try_into().expect("four bytes")),
            ];
            at += 12;
            let reset = bytes[at] != 0;
            at += 1;
            let filled = bytes[at];
            at += 1;
            let mut display = [0i32; 6];
            for value in &mut display {
                *value = i32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"));
                at += 4;
            }
            let mut flow = [0i8; 6];
            for value in &mut flow {
                *value = bytes[at] as i8;
                at += 1;
            }
            entries.push(Entry { pos, reset, filled, display, flow });
        }
        self.entries = entries;
        Ok(())
    }
}
