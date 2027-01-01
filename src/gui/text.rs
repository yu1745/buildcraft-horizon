//! A text field's text, from the client to the server. The client edits the text itself
//! ([`crate::gui::frame::Ui::field`]); Enter in the field sends it, named by the open menu's token.
//! The server takes the message on its main thread, checks that the token is an opening of the
//! player who sent it, and puts the text by the block's position in an inbox: a machine with a
//! text field calls [`drain`] from its `block_entity_tick`, where the block entity can be written
//! without reloading it from NBT (which would cut an empty container's item list short,
//! `docs/architecture.md` 3.12).

use std::sync::{Arc, LazyLock, Mutex, OnceLock};

use mod_api::*;

use crate::gui::frame::Menu;
use crate::gui::widget::Id;

/// The client's message: the opening's token, the field's number, its text.
#[derive(PayloadCodec)]
pub struct Message {
    pub token: i32,
    pub id: u8,
    pub text: String,
}

/// The longest text taken: a field of a menu names a robot or a blueprint.
pub const MAX_CHARS: usize = 64;

static UP: OnceLock<ToServer<Message>> = OnceLock::new();
static OUTBOX: LazyLock<Mutex<Vec<(Id, String)>>> = LazyLock::new(|| Mutex::new(Vec::new()));
/// By dimension and position: the machine's next tick in that level takes them.
static INBOX: LazyLock<Mutex<Vec<((String, [i32; 3]), Id, String)>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// The most texts waiting for their machines' next ticks.
const KEEP: usize = 64;

/// Registers the payload. From `Hooks::register`.
pub fn register(payloads: &mut PayloadRegistrar<'_>) {
    let _ = UP.set(payloads.play_to_server_typed(PayloadId("buildcraft:gui_text".into()), received));
}

/// The client: the text of field `id` was submitted with Enter. It goes out on the next client tick.
pub fn submit(id: Id, text: String) {
    if let Ok(mut outbox) = OUTBOX.lock()
        && outbox.len() < 8
    {
        outbox.push((id, text.chars().take(MAX_CHARS * 4).collect()));
    }
}

/// `client_tick_post`: what was submitted goes to the server, named by the open menu's token.
pub fn flush(host: &mut dyn ClientHost) {
    let messages = std::mem::take(&mut *OUTBOX.lock().unwrap());
    if messages.is_empty() {
        return;
    }
    let Some(up) = UP.get() else { return };
    let Some(token) = host
        .screen_extra_data()
        .and_then(|extra| extra.get(..4).and_then(|bytes| bytes.try_into().ok()).map(i32::from_le_bytes))
    else {
        return;
    };
    for (id, text) in messages {
        let _ = up.send(host, &Message { token, id: id.0 as u8, text });
    }
}

fn received(message: Message, context: &mut dyn IPayloadContext) -> Result<(), String> {
    // Onto the server's main thread; there it runs at once.
    context.enqueue_work(Arc::new(Work(message))).map(|_| ()).map_err(|error| format!("{error:?}"))
}

struct Work(Message);

impl PayloadWork for Work {
    fn run(&self, context: &mut dyn IPayloadContext) -> Result<(), String> {
        let player = context.player().map_err(|error| format!("{error:?}"))?;
        let host = context.server_host().map_err(|error| format!("{error:?}"))?;
        // Only for a menu of ours the player still has open ([`crate::gui::menu::open_for`]), and
        // for the machine it is the menu of.
        let Some((level, pos)) = crate::gui::menu::open_for(host, player, self.0.token) else {
            return Ok(());
        };
        let Some(name) = level.dimension().id(host) else {
            return Ok(());
        };
        let mut inbox = INBOX.lock().unwrap();
        // The oldest make room: the lists are read by the machines' next ticks.
        if inbox.len() >= KEEP {
            inbox.remove(0);
        }
        inbox.push(((name.to_owned(), pos), Id(u16::from(self.0.id)), self.0.text.chars().take(MAX_CHARS).collect()));
        Ok(())
    }
}

/// The server, from the `block_entity_tick` of a machine whose menu has a text field: the text
/// submitted in its menu goes to [`Menu::typed`], and the tick answers `Changed` if any was taken.
pub fn drain(host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>, menu: &'static dyn Menu) {
    // A block entity ticks with its level in place.
    let key = (host.dimension().to_owned(), event.pos);
    let mut texts = Vec::new();
    if let Ok(mut inbox) = INBOX.lock() {
        let mut kept = Vec::new();
        for (place, id, text) in inbox.drain(..) {
            if place == key {
                texts.push((id, text));
            } else {
                kept.push((place, id, text));
            }
        }
        *inbox = kept;
    }
    let mut changed = false;
    for (id, text) in texts {
        changed |= menu.typed(host, &mut event.entity, id, &text);
    }
    if changed {
        *event.reply = BlockEntityTickReply::Changed;
    }
}

/// A new level or session: nothing is in the inboxes.
pub fn reset() {
    OUTBOX.lock().unwrap().clear();
    INBOX.lock().unwrap().clear();
}
