//! What a client draws of a machine's fluid: the fluid as a prism of quads cut from the fluid's own
//! still sprite (`FluidRenderer`), at any height in a block, and the client's copy of
//! `FluidSmoother` that walks the drawn amount toward what the server last told.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::*;

use crate::fluid::smoother::ClientSmoother;
use crate::fluid::store::Stored;
use crate::fluid::tank::FluidId;
use crate::fluid::{geom, store, table};
use crate::util::Pos;

/// The still sprites' animation, as their `mcmeta` files have it: BCCE's are 32 frames of 3 ticks,
/// water is 32 frames of one tick, lava 20 frames of two.
const BCCE_FRAMES: i64 = 32;
const BCCE_FRAMETIME: f64 = 3.0;

/// Whether a fluid is drawn as its sprite is (BCCE's own alpha, which is all but opaque for its
/// fluids) or at half alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alpha {
    Full,
    Half,
}

/// How a fluid is drawn: the sprite, the same at half alpha, the colour the sprite is multiplied
/// by, and how many frames the sprite's strip has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub sprite: String,
    pub half: String,
    pub rgb: u32,
    pub frames: i64,
    pub frametime: f64,
}

/// How the fluid registered as `id` is drawn; none for a fluid nobody registered a look for.
pub fn look(id: &str) -> Option<Look> {
    if let Some(fluid) = table::by_id(id) {
        let sprite = format!("{}:block/fluid/{}_still", table::NS, fluid.path());
        return Some(Look { half: format!("{sprite}_half"), sprite, rgb: 0xFFFFFF, frames: BCCE_FRAMES, frametime: BCCE_FRAMETIME });
    }
    match id {
        "minecraft:water" => Some(Look {
            sprite: "minecraft:block/water_still".to_owned(),
            half: "buildcraftlib:block/fluid/water_still_half".to_owned(),
            rgb: 0x3F76E4,
            frames: 32,
            frametime: 1.0,
        }),
        "minecraft:lava" => Some(Look {
            sprite: "minecraft:block/lava_still".to_owned(),
            half: "buildcraftlib:block/fluid/lava_still_half".to_owned(),
            rgb: 0xFFFFFF,
            frames: 20,
            frametime: 2.0,
        }),
        _ => None,
    }
}

struct Known {
    /// What the server last told of the machine, as this client read it.
    seen: Option<Stored>,
    tanks: Vec<ClientSmoother<FluidId>>,
}

#[derive(Default)]
struct Client {
    now: i64,
    machines: BTreeMap<Pos, Known>,
    alpha: Alpha,
    draws: u32,
    /// The last tank drawn: position, tank, fluid, the amount drawn and the amount last told.
    last: String,
}

impl Default for Alpha {
    fn default() -> Self {
        Alpha::Full
    }
}

static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(|| Mutex::new(Client::default()));

fn lock() -> std::sync::MutexGuard<'static, Client> {
    CLIENT.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The most machines a client keeps smoothers for; the least recently added leaves when it is full.
const MAX_MACHINES: usize = 4096;

/// A client tick: one step of every machine's smoothers toward what the server last told. Called
/// for a machine from its `block_entity_client_tick` with its position.
pub fn client_tick(host: &mut dyn ClientHost, pos: Pos) {
    let host: &dyn Host = &*host;
    let told = store::told(host, pos);
    let mut client = lock();
    client.now += 1;
    let now = client.now;
    if client.machines.len() >= MAX_MACHINES && !client.machines.contains_key(&pos) {
        if let Some(oldest) = client.machines.keys().next().copied() {
            client.machines.remove(&oldest);
        }
    }
    let known = client.machines.entry(pos).or_insert_with(|| Known { seen: None, tanks: Vec::new() });
    if told != known.seen {
        let tanks = told.as_ref().map(|stored| stored.tanks.as_slice()).unwrap_or_default();
        known.tanks.resize(tanks.len(), ClientSmoother::default());
        for (smoother, saved) in known.tanks.iter_mut().zip(tanks) {
            let fluid = (!saved.fluid.is_empty() && saved.amount > 0).then(|| FluidId::new(saved.fluid.clone()));
            smoother.message(now, fluid, saved.amount.max(0) as u32);
        }
        known.seen = told;
    }
    for smoother in &mut known.tanks {
        smoother.tick();
    }
}

/// A new level came up on the client: nothing is known of any machine.
pub fn reset() {
    let mut client = lock();
    client.now = 0;
    client.machines.clear();
    client.draws = 0;
    client.last.clear();
}

/// How the fluids are drawn from now on.
pub fn set_alpha(alpha: Alpha) {
    lock().alpha = alpha;
}

pub fn alpha() -> Alpha {
    lock().alpha
}

/// The fluid as a prism between `min` and `max`, its faces less the hidden ones (a bit by
/// `Direction`'s number). Each face is cut into tiles of one block, and each tile reads its own
/// place in the fluid's still sprite, the frame the level's game time is at. Says how many quads
/// were drawn.
pub fn prism(draw: &mut dyn BlockEntityDrawContext, look: &Look, min: [f64; 3], max: [f64; 3], hidden: u8) -> usize {
    let alpha = lock().alpha;
    let sprite = match alpha {
        Alpha::Full => look.sprite.as_str(),
        Alpha::Half => look.half.as_str(),
    };
    let frame = geom::frame(draw.game_time() as f64 + f64::from(draw.partial()), look.frames, look.frametime);
    let mut drawn = 0;
    for face in 0..6 {
        if hidden >> face & 1 == 1 {
            continue;
        }
        for tile in geom::tiles(face, min, max) {
            let (u0, v0) = (tile.from[0], tile.from[1]);
            let (u1, v1) = (tile.to[0], tile.to[1]);
            let at = [
                geom::point(face, min, max, u0, v0),
                geom::point(face, min, max, u0, v1),
                geom::point(face, min, max, u1, v1),
                geom::point(face, min, max, u1, v0),
            ];
            let at: [[f32; 3]; 4] = at.map(|corner| corner.map(|value| value as f32));
            let uv: [f32; 4] = [u0 as f32 * 16.0, (frame as f64 + v0) as f32 * 16.0, u1 as f32 * 16.0, (frame as f64 + v1) as f32 * 16.0];
            drawn += usize::from(draw.quad(sprite, at, uv, look.rgb));
        }
    }
    drawn
}

/// The fluid of tank `index` of the machine at `pos`, as the client smooths it, standing in the
/// box from `min` to `max` (the tank's own box: `[0.13, 0.01, 0.13]` to `[0.86, 0.99, 0.86]`
/// for BCCE's tank block): a liquid on the box's floor, a gas under its ceiling, to the share of
/// `capacity` it holds. `hidden` are the faces not drawn, a bit by `Direction`'s number. Says
/// whether it drew anything.
pub fn tank(draw: &mut dyn BlockEntityDrawContext, pos: Pos, index: usize, capacity: u32, min: [f64; 3], max: [f64; 3], hidden: u8) -> bool {
    let partial = f64::from(draw.partial());
    let shown = {
        let mut client = lock();
        let known = client.machines.get(&pos);
        known.and_then(|known| known.tanks.get(index)).and_then(|smoother| smoother.for_render(partial)).map(|(fluid, amount)| (fluid.id.clone(), amount, known.tanks[index].target()))
    };
    let Some((id, amount, target)) = shown else {
        return false;
    };
    let Some(look) = look(&id) else {
        return false;
    };
    let (low, high) = geom::tank_level(table::is_gas(&id), amount / f64::from(capacity.max(1)), min[1], max[1]);
    let drawn = prism(draw, &look, [min[0], low, min[2]], [max[0], high, max[2]], hidden);
    let mut client = lock();
    client.draws += drawn as u32;
    client.last = format!("{pos:?} tank={index} {id} shown={amount:.1} told={target} quads={drawn}");
    drawn > 0
}

/// What the client has drawn, for the server's log (the client's WASM has no log of its own).
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Report {
    pub draws: i32,
    pub alpha: u8,
    pub last: String,
}

static REPORT: OnceLock<ToServer<Report>> = OnceLock::new();

fn receive(report: Report, context: &mut dyn IPayloadContext) -> Result<(), String> {
    let Ok(host) = context.server_host() else {
        return Ok(());
    };
    let line = format!("fluid client alpha={} draws={} last=[{}]", if report.alpha == 0 { "full" } else { "half" }, report.draws, report.last);
    let _ = host.messages().console_log("buildcraft", ConsoleLevel::Info, &line);
    Ok(())
}

pub fn register_payloads(r: &mut dyn Registrar) {
    let mut handlers = r.payload_handlers();
    let mut payloads = handlers.registrar("1");
    let _ = REPORT.set(payloads.play_to_server_typed(PayloadId("buildcraft:fluid_report".to_owned()), receive));
}

/// Once a second the client tells the server what it drew.
pub fn report(host: &mut dyn ClientHost) {
    let (now, draws, alpha, last) = {
        let client = lock();
        (client.now, client.draws, client.alpha, client.last.clone())
    };
    if now % 20 != 0 {
        return;
    }
    if let Some(token) = REPORT.get() {
        let _ = token.send(host, &Report { draws: draws as i32, alpha: u8::from(alpha == Alpha::Half), last });
    }
}

/// `/bc fluid alpha half|full` typed by the player, answered on the client: how the fluids are drawn.
pub fn client_chat(event: &mut ClientChatEvent<'_>) -> bool {
    let Some(word) = event.message.trim().strip_prefix("/bc fluid alpha").map(str::trim) else {
        return false;
    };
    match word {
        "half" => set_alpha(Alpha::Half),
        "full" => set_alpha(Alpha::Full),
        _ => return false,
    }
    true
}
