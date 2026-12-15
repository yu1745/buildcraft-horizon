//! A statement edit from the menu client to the server: which slot, what it becomes. The client
//! keeps the edit until its next tick, when it sends it named by the open menu's token; the
//! server takes it only for the opening the player still has (`gui::menu::open_for`) and puts it
//! by position for the machine's next tick. This is the statement controls' own channel; a
//! button's number cannot carry an item stack.

use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use mod_api::*;

use crate::statement::core::{self, Parameter, Wrapper};
use crate::statement::host::{from_tag, to_tag};
use crate::util::Pos;

pub const SET_STATEMENT: u8 = 0;
pub const SET_PARAM: u8 = 1;
pub const CLEAR_STATEMENT: u8 = 2;
pub const CLEAR_PARAM: u8 = 3;

#[derive(PayloadCodec)]
pub struct Message {
    pub token: i32,
    pub target: u16,
    pub kind: u8,
    pub data: Vec<u8>,
}

static UP: OnceLock<ToServer<Message>> = OnceLock::new();
static OUTBOX: LazyLock<Mutex<Vec<(u16, u8, Vec<u8>)>>> = LazyLock::new(|| Mutex::new(Vec::new()));
static INBOX: LazyLock<Mutex<Vec<((String, Pos), u16, u8, Vec<u8>)>>> = LazyLock::new(|| Mutex::new(Vec::new()));
const KEEP: usize = 64;

pub fn register(r: &mut dyn Registrar) -> Result<(), String> {
    let mut handlers = r.payload_handlers();
    let mut payloads = handlers.registrar("1");
    let _ = UP.set(payloads.play_to_server_typed(PayloadId("buildcraft:gui_statement".into()), received));
    Ok(())
}

fn bytes(nbt: &core::Nbt) -> Vec<u8> {
    match to_tag(nbt) {
        Tag::Compound(map) => Tag::Compound(map).to_network_bytes().unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// A clear carries no data: its empty bytes are `Nbt::End`, not a message that failed to parse.
fn nbt(bytes: &[u8]) -> Option<core::Nbt> {
    if bytes.is_empty() {
        return Some(core::Nbt::End);
    }
    let (tag, used) = Tag::from_network_bytes(bytes, Some(1 << 20)).ok()?;
    (used == bytes.len()).then(|| from_tag(&tag))
}

fn push(kind: u8, target: u16, data: Vec<u8>) {
    if let Ok(mut outbox) = OUTBOX.lock()
        && outbox.len() < 16
    {
        outbox.push((target, kind, data));
    }
}

pub fn send_statement(target: u16, wrapper: Option<Wrapper>) {
    match wrapper {
        Some(wrapper) => push(SET_STATEMENT, target, bytes(&core::write_wrapper(wrapper))),
        None => push(CLEAR_STATEMENT, target, Vec::new()),
    }
}

pub fn send_param(target: u16, index: usize, param: Option<Parameter>) {
    let mut data = core::Nbt::compound();
    data.put("index", core::Nbt::Byte(index as i8));
    match param {
        Some(param) => {
            data.put("param", core::write_parameter(&param));
            push(SET_PARAM, target, bytes(&data));
        }
        None => push(CLEAR_PARAM, target, bytes(&data)),
    }
}

pub fn pick(target: u16, choice: &crate::gui::statement::Choice) {
    match choice {
        crate::gui::statement::Choice::Statement(wrapper) => send_statement(target, *wrapper),
        crate::gui::statement::Choice::Param(param) => send_param(target, 0, param.clone()),
    }
}

pub fn flush(host: &mut dyn ClientHost) {
    let messages = std::mem::take(&mut *OUTBOX.lock().unwrap());
    if messages.is_empty() {
        return;
    }
    let Some(up) = UP.get() else { return };
    let token = host
        .screen_extra_data()
        .and_then(|extra| extra.get(..4).and_then(|bytes| bytes.try_into().ok()).map(i32::from_le_bytes));
    let Some(token) = token else {
        return;
    };
    for (target, kind, data) in messages {
        let _ = up.send(host, &Message { token, target, kind, data });
    }
}

fn received(message: Message, context: &mut dyn IPayloadContext) -> Result<(), String> {
    context.enqueue_work(Arc::new(Work(message))).map(|_| ()).map_err(|error| format!("{error:?}"))
}

struct Work(Message);

impl PayloadWork for Work {
    fn run(&self, context: &mut dyn IPayloadContext) -> Result<(), String> {
        let player = context.player().map_err(|error| format!("{error:?}"))?;
        let host = context.server_host().map_err(|error| format!("{error:?}"))?;
        if self.0.token < 0 {
            if let Some(data) = nbt(&self.0.data) {
                crate::silicon::gate::edit(host, player, &self.0, &data);
            }
            return Ok(());
        }
        let Some((level, pos)) = crate::gui::menu::open_for(host, player, self.0.token) else {
            return Ok(());
        };
        let Some(name) = level.dimension().id(host) else { return Ok(()) };
        let mut inbox = INBOX.lock().unwrap();
        if inbox.len() >= KEEP {
            inbox.remove(0);
        }
        inbox.push(((name.to_owned(), pos), self.0.target, self.0.kind, self.0.data.clone()));
        Ok(())
    }
}

/// The server, from the machine's tick: the edits waiting for it.
pub fn drain(dimension: &str, pos: Pos) -> Vec<(u16, u8, core::Nbt)> {
    let mut edits = Vec::new();
    let mut inbox = INBOX.lock().unwrap();
    let mut kept = Vec::new();
    for (place, target, kind, data) in inbox.drain(..) {
        if place.0 == dimension && place.1 == pos {
            if let Some(nbt) = nbt(&data) {
                edits.push((target, kind, nbt));
            }
        } else {
            kept.push((place, target, kind, data));
        }
    }
    *inbox = kept;
    edits
}

pub fn reset() {
    OUTBOX.lock().unwrap().clear();
    INBOX.lock().unwrap().clear();
}

/// 连接按钮只传控件号，空载荷表示把这一对相邻行的连接翻转一次。
pub const TOGGLE_LINK: u8 = 4;
pub fn toggle_link(target: u16) {
    push(TOGGLE_LINK, target, Vec::new());
}
