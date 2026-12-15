//! What the server tells its clients about travelling items: one payload a tick with every
//! half-pipe crossing that began in it, and, for a chunk a player is sent, the crossings in it.
//! Encoded by hand into bytes: Horizon's payload codec takes no `ItemStack`, so a stack goes as its
//! NBT in network form (`Tag::to_network_bytes`), whatever its components.

use mod_api::*;

use crate::inventory::nbt::{stack_bytes, stack_of_bytes};
use crate::transport::sim::{Item, Observer};
use crate::util::Pos;

/// The payload's id.
pub const ID: &str = "buildcrafttransport:items";
/// The most one message carries: well under a packet's limit, so the frame is never refused.
const FRAME: usize = 192 * 1024;
/// Room allowed for a start before its stack: position, side, half, colour, times, speed, identity
/// and the stack's length.
const OVERHEAD: usize = 50;

/// One half-pipe crossing as it began.
#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    pub pos: Pos,
    pub item: Item<ItemStack>,
}

/// The crossings a tick began, collected as the pipes advance.
impl Observer<ItemStack> for Vec<Start> {
    fn started(&mut self, pos: Pos, item: &Item<ItemStack>) {
        self.push(Start { pos, item: item.clone() });
    }
}

/// A message: the crossings of a tick (`snapshot` false) or the whole state of pipes a player is
/// just being sent (`snapshot` true).
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub snapshot: bool,
    pub bytes: Vec<u8>,
}

impl PayloadCodec for Message {
    fn encode(&self, out: &mut PayloadWriter) {
        out.bytes(&[u8::from(self.snapshot)], 1);
        out.bytes(&self.bytes, FRAME);
    }

    fn decode(input: &mut PayloadReader<'_>) -> Result<Self, PayloadDecodeError> {
        let flag = input.bytes(1)?;
        let snapshot = flag.first() == Some(&1);
        input.bytes(FRAME).map(|bytes| Self { snapshot, bytes: bytes.to_vec() })
    }

    fn schema(_: &mut Vec<std::any::TypeId>) -> u64 {
        payload_schema_leaf("buildcrafttransport_items_v1")
    }
}

fn take<'a>(rest: &mut &'a [u8], length: usize) -> Option<&'a [u8]> {
    let (head, tail) = rest.split_at_checked(length)?;
    *rest = tail;
    Some(head)
}

fn number<const N: usize>(rest: &mut &[u8]) -> Option<[u8; N]> {
    Some(take(rest, N)?.try_into().ok()?)
}

impl Message {
    /// `starts` in messages of at most `frame` crossings and `FRAME` bytes each.
    pub fn pack(host: &dyn Host, starts: &[Start], frame: usize, snapshot: bool) -> Vec<Message> {
        let mut messages: Vec<Message> = Vec::new();
        let mut count = 0usize;
        let mut bytes: Vec<u8> = Vec::with_capacity(2 + frame.min(512) * 64);
        bytes.extend_from_slice(&0u32.to_le_bytes());
        let mut previous = None;
        let mut nbt = Vec::new();
        for start in starts {
            if previous != Some(&start.item.stack) {
                let Some(encoded) = stack_bytes(host, &start.item.stack) else { continue };
                nbt = encoded;
                previous = Some(&start.item.stack);
            }
            let needed = OVERHEAD + nbt.len();
            if count == frame || (count > 0 && bytes.len() + needed > FRAME) {
                bytes[..4].copy_from_slice(&(count as u32).to_le_bytes());
                messages.push(Message { snapshot, bytes: std::mem::take(&mut bytes) });
                bytes.extend_from_slice(&0u32.to_le_bytes());
                count = 0;
            }
            for value in start.pos {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            bytes.push(start.item.side);
            bytes.push(u8::from(start.item.to_center));
            bytes.push(start.item.colour.map_or(0, |colour| colour.min(15) + 1));
            bytes.extend_from_slice(&start.item.started.to_le_bytes());
            bytes.extend_from_slice(&start.item.finishes.to_le_bytes());
            bytes.extend_from_slice(&start.item.speed.to_le_bytes());
            bytes.extend_from_slice(&start.item.uid.to_le_bytes());
            bytes.extend_from_slice(&(nbt.len() as u32).to_le_bytes());
            bytes.extend_from_slice(&nbt);
            count += 1;
        }
        if count > 0 {
            bytes[..4].copy_from_slice(&(count as u32).to_le_bytes());
            messages.push(Message { snapshot, bytes });
        }
        messages
    }

    /// The crossings a message tells of. None when its bytes are not whole crossings.
    pub fn unpack(&self, host: &dyn Host) -> Option<Vec<Start>> {
        let mut rest = self.bytes.as_slice();
        let count = u32::from_le_bytes(number::<4>(&mut rest)?) as usize;
        let mut starts = Vec::with_capacity(count.min(8192));
        for _ in 0..count {
            let mut pos = [0; 3];
            for value in &mut pos {
                *value = i32::from_le_bytes(number::<4>(&mut rest)?);
            }
            let side = take(&mut rest, 1)?[0] % 6;
            let to_center = take(&mut rest, 1)?[0] & 1 != 0;
            let colour = match take(&mut rest, 1)?[0] {
                0 => None,
                code => Some((code - 1).min(15)),
            };
            let started = i64::from_le_bytes(number::<8>(&mut rest)?);
            let finishes = i64::from_le_bytes(number::<8>(&mut rest)?);
            let speed = f32::from_le_bytes(number::<4>(&mut rest)?);
            let uid = i64::from_le_bytes(number::<8>(&mut rest)?);
            let length = u32::from_le_bytes(number::<4>(&mut rest)?) as usize;
            let stack = stack_of_bytes(host, take(&mut rest, length)?)?;
            starts.push(Start {
                pos,
                item: Item {
                    stack,
                    uid,
                    to_center,
                    side,
                    started,
                    finishes,
                    speed,
                    tried: 0,
                    colour,
                },
            });
        }
        rest.is_empty().then_some(starts)
    }
}
