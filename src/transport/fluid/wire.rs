//! What the server tells its clients about fluid pipes: `PipeFlowFluids.NET_FLUID_AMOUNTS`'
//! seven amounts and directions, only for a pipe whose amounts or directions changed, at the
//! `networkUpdateRate` its tracker allows.

use mod_api::*;

use crate::transport::fluid::{sim, Pipe, PipeFluid};
use crate::util::Pos;

pub const ID: &str = "buildcrafttransport:fluids";

/// One pipe's seven sections as a message carries them.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub pos: Pos,
    /// The fluid's id, none when the pipe is empty.
    pub fluid: Option<String>,
    /// Replace this pipe's client copy without interpolating from its old one: a load, a removal,
    /// or a new block at the same position.
    pub reset: bool,
    pub amounts: [u32; 7],
    /// 1 sent (`OUT`), -1 received (`IN`), 0 free.
    pub dirs: [i8; 7],
}

impl Entry {
    pub fn of(pos: Pos, pipe: &Pipe<PipeFluid>) -> Self {
        let mut entry = Self {
            pos,
            fluid: pipe.fluid.as_ref().map(|fluid| fluid.id.clone()),
            reset: false,
            amounts: [0; 7],
            dirs: [0; 7],
        };
        for (index, section) in pipe.sections.iter().enumerate() {
            entry.amounts[index] = section.amount;
            entry.dirs[index] = section.dir();
        }
        entry
    }
}

/// A tick's changes (`snapshot` false) or a whole chunk's state (`snapshot` true).
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub snapshot: bool,
    pub entries: Vec<Entry>,
    pub bytes: Vec<u8>,
}

impl Message {
    pub fn pack(snapshot: bool, entries: &[Entry]) -> Vec<Message> {
        let mut bytes = Vec::with_capacity(5 + entries.len() * 48);
        bytes.push(u8::from(snapshot));
        bytes.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        for entry in entries {
            for value in entry.pos {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            match &entry.fluid {
                Some(fluid) => {
                    let bytes_of = fluid.as_bytes();
                    bytes.extend_from_slice(&(bytes_of.len().min(u16::MAX as usize) as u16).to_le_bytes());
                    bytes.extend_from_slice(&bytes_of[..bytes_of.len().min(u16::MAX as usize)]);
                }
                None => bytes.extend_from_slice(&0u16.to_le_bytes()),
            }
            bytes.push(u8::from(entry.reset));
            for amount in entry.amounts {
                bytes.extend_from_slice(&amount.to_le_bytes());
            }
            for dir in entry.dirs {
                bytes.push(dir as u8);
            }
        }
        vec![Message { snapshot, entries: entries.to_vec(), bytes }]
    }

    pub fn of(snapshot: bool, bytes: Vec<u8>) -> Self {
        Self { snapshot, entries: Vec::new(), bytes }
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
        payload_schema_leaf("buildcrafttransport_fluids_v1")
    }
}

impl Message {
    fn decode_entries(&mut self) -> Result<(), PayloadDecodeError> {
        let bytes = &self.bytes;
        if bytes.len() < 5 {
            return Err(PayloadDecodeError::UnexpectedEnd);
        }
        let count = u32::from_le_bytes(bytes[1..5].try_into().expect("four bytes")) as usize;
        let mut at = 5usize;
        let mut entries = Vec::with_capacity(count.min(4096));
        for _ in 0..count {
            if at + 12 > bytes.len() {
                return Err(PayloadDecodeError::UnexpectedEnd);
            }
            let pos = [
                i32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes")),
                i32::from_le_bytes(bytes[at + 4..at + 8].try_into().expect("four bytes")),
                i32::from_le_bytes(bytes[at + 8..at + 12].try_into().expect("four bytes")),
            ];
            at += 12;
            if at + 2 > bytes.len() {
                return Err(PayloadDecodeError::UnexpectedEnd);
            }
            let length = u16::from_le_bytes(bytes[at..at + 2].try_into().expect("two bytes")) as usize;
            at += 2;
            if at + length + 1 + 28 + 7 > bytes.len() {
                return Err(PayloadDecodeError::UnexpectedEnd);
            }
            let fluid = (length > 0).then(|| String::from_utf8_lossy(&bytes[at..at + length]).into_owned());
            at += length;
            let reset = bytes[at] != 0;
            at += 1;
            let mut amounts = [0u32; 7];
            for amount in &mut amounts {
                *amount = u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"));
                at += 4;
            }
            let mut dirs = [0i8; 7];
            for dir in &mut dirs {
                *dir = bytes[at] as i8;
                at += 1;
            }
            entries.push(Entry { pos, fluid, reset, amounts, dirs });
        }
        self.entries = entries;
        Ok(())
    }
}

/// The `Dir` of a section's `ticksInDirection`.
pub fn dir_of(ticks: i32) -> i8 {
    ticks.signum() as i8
}

/// A section's direction from the wire's three values.
pub fn ticks_of(dir: i8) -> i32 {
    match dir {
        1 => sim::COOLDOWN_OUTPUT,
        -1 => sim::COOLDOWN_INPUT,
        _ => 0,
    }
}
