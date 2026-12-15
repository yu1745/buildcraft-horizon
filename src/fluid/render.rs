//! What a client draws of a machine's fluid: the fluid as a prism of quads cut from the fluid's own
//! still sprite (`FluidRenderer`), at any height in a block, and the client's copy of
//! `FluidSmoother` that walks the drawn amount toward what the server last told (`smoothing`).
//!
//! A face is `geom::face`: BCCE's four vertices and the rectangle of the sprite they read, which is
//! what `BlockEntityDrawContext::quad` takes. The rectangle is moved down the sprite by the frame
//! the level's game time is at (a still sprite is a strip of 16×16 frames, 32 of them for BCCE's
//! fluids). The sprite's own alpha is the only transparency a quad has: the host forces the
//! vertices' alpha to 255, so a fluid whose sprite is opaque is drawn opaque, as BCCE draws it. The
//! `_half` sprite of the same fluid (alpha halved, by the import tool) is drawn instead while
//! `/bc fluid alpha half` is in force, which is how the acceptance script shows the blending.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex, OnceLock};

use mod_api::*;

use crate::fluid::smoothing::ClientSmoother;
use crate::fluid::store::{FluidId, Stored};
use crate::fluid::{geom, store, table};
use crate::util::Pos;

/// Whether a fluid is drawn as its sprite is, or from the same sprite at half alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alpha {
    Full,
    Half,
}

impl Default for Alpha {
    fn default() -> Self {
        Alpha::Full
    }
}

/// How a fluid is drawn: the sprite, the same at half alpha, and the colour the sprite is
/// multiplied by.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub sprite: String,
    pub half: String,
    pub rgb: u32,
}

/// How the fluid registered as `id` is drawn; none for a fluid nobody registered a look for.
pub fn look(id: &str) -> Option<Look> {
    if let Some(fluid) = table::by_id(id) {
        let sprite = format!("{}:block/fluid/{}_still", table::NS, fluid.path());
        return Some(Look { half: format!("{sprite}_half"), sprite, rgb: 0xFFFFFF });
    }
    // Vanilla's sprites are packed into the client's atlas without their namespace
    // (`HudAtlas`'s `pack`: "Vanilla's sprites are packed without their namespace"), so
    // `minecraft:block/water_still` is looked up as `block/water_still`. Naming it with the
    // namespace made `draw.quad` answer false and drew nothing: the log said `quads=0` for water
    // and `quads=6` for BCCE's fluids, whose sprites keep their namespace because a content mod's
    // files are not under a walked vanilla folder.
    match id {
        "minecraft:water" => Some(Look {
            sprite: "block/water_still".to_owned(),
            half: "buildcraftlib:block/fluid/water_still_half".to_owned(),
            rgb: 0x3F76E4,
        }),
        "minecraft:lava" => Some(Look {
            sprite: "block/lava_still".to_owned(),
            half: "buildcraftlib:block/fluid/lava_still_half".to_owned(),
            rgb: 0xFFFFFF,
        }),
        _ => None,
    }
}

/// The client's copy of one machine: what the server last told, and a smoother per tank.
struct Known {
    seen: Option<Stored>,
    tanks: Vec<ClientSmoother<FluidId>>,
}

#[derive(Default)]
struct Client {
    /// The client ticks since the level came up. `report` counts them, once a tick however many
    /// machines there are: the smoothers measure the gap between two messages with it.
    now: i64,
    /// What the last report said, so the same state is not told twice.
    told: String,
    machines: BTreeMap<Pos, Known>,
    alpha: Alpha,
    draws: u32,
    /// The last tank drawn: position, tank, fluid, the amount drawn and the amount last told.
    last: String,
}

static CLIENT: LazyLock<Mutex<Client>> = LazyLock::new(|| Mutex::new(Client::default()));

fn lock() -> std::sync::MutexGuard<'static, Client> {
    CLIENT.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The most machines a client keeps smoothers for; the least recently added leaves when it is full.
const MAX_MACHINES: usize = 4096;

/// A client tick of the machine at `pos` whose block is `block`: one step of its smoothers
/// toward what the server last told, a new message taken first. Called from its
/// `block_entity_client_tick`. A smoother stands for one tank of the machine's declaration, found
/// in the message by the tank's name, so a machine that holds nothing in one tank still walks
/// that tank down to zero.
pub fn client_tick(host: &mut dyn ClientHost, pos: Pos, block: BlockKey) {
    let told = store::told(host, pos);
    let tanks: Vec<&'static str> = store::declared(block).map(|spec| spec.tanks.iter().map(|tank| tank.name).collect()).unwrap_or_default();
    let mut client = lock();
    let now = client.now;
    if client.machines.len() >= MAX_MACHINES && !client.machines.contains_key(&pos) {
        if let Some(oldest) = client.machines.keys().next().copied() {
            client.machines.remove(&oldest);
        }
    }
    let known = client.machines.entry(pos).or_insert_with(|| Known { seen: None, tanks: Vec::new() });
    if told != known.seen {
        known.tanks.resize(tanks.len(), ClientSmoother::default());
        for (index, name) in tanks.iter().enumerate() {
            let saved = told
                .as_ref()
                .and_then(|stored| stored.tanks.iter().find(|(tank, _)| tank == name))
                .and_then(|(_, fluid)| fluid.as_ref())
                .filter(|fluid| !fluid.fluid.0.is_empty() && fluid.amount > 0);
            let fluid = saved.map(|fluid| FluidId::new(&fluid.fluid.0));
            let amount = saved.map_or(0, |fluid| u32::try_from(fluid.amount).unwrap_or(u32::MAX));
            known.tanks[index].message(now, fluid, amount);
        }
        known.seen = told;
    }
    for smoother in &mut known.tanks {
        smoother.tick();
    }
}

/// A new level came up on the client, or the old one went: nothing is known of any machine.
pub fn reset() {
    let mut client = lock();
    client.now = 0;
    client.told.clear();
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

/// The fluid between `min` and `max` in a block, its faces less the hidden ones (a bit by
/// `Direction`'s number): each face is a quad from `geom::face`, reading the frame of the sprite
/// the level's game time is at. Says how many quads were drawn.
pub fn prism(draw: &mut dyn BlockEntityDrawContext, look: &Look, min: [f64; 3], max: [f64; 3], hidden: u8) -> usize {
    let alpha = lock().alpha;
    let sprite = match alpha {
        Alpha::Full => look.sprite.as_str(),
        Alpha::Half => look.half.as_str(),
    };
    // The uv rectangle is in texels of 16 per side, as draw.quad reads it. The engine animates the
    // HUD atlas in place every tick (`HudRenderer::animate`, `gfx.rs`), so the 16×16 region the
    // uv names already holds the current frame of BCCE's 32-frame strip: moving the uv by a frame
    // height draws outside the sprite (measured: nothing), so it is left at the first frame's
    // rectangle.
    let mut drawn = 0;
    for kind in 0..6 {
        if hidden >> kind & 1 == 1 {
            continue;
        }
        let Some(face) = geom::face(kind, min, max) else {
            continue;
        };
        let at: [[f32; 3]; 4] = face.corners.map(|corner| corner.map(|value| value as f32));
        let uv: [f32; 4] = [face.uv[0] as f32, face.uv[1] as f32, face.uv[2] as f32, face.uv[3] as f32];
        drawn += usize::from(draw.quad(sprite, at, uv, look.rgb));
    }
    drawn
}

/// The fluid of tank `index` of the machine at `pos`, as the client smooths it, standing in the
/// box from `min` to `max` (the tank's own box): a liquid on the box's floor, a gas under its
/// ceiling, to the share of `capacity` it holds. `hidden` are the faces not drawn, a bit by
/// `Direction`'s number. Says whether it drew anything.
pub fn tank(draw: &mut dyn BlockEntityDrawContext, pos: Pos, index: usize, capacity: u32, min: [f64; 3], max: [f64; 3], hidden: u8) -> bool {
    let partial = f64::from(draw.partial());
    let shown = {
        let client = lock();
        client
            .machines
            .get(&pos)
            .and_then(|known| known.tanks.get(index))
            .and_then(|smoother| smoother.for_render(partial).map(|(fluid, amount)| (fluid.0.clone(), amount, smoother.target())))
    };
    let Some((id, amount, target)) = shown else {
        return false;
    };
    let Some(look) = look(&id) else {
        return false;
    };
    let (low, high) = geom::tank_level(table::is_gas(&id), amount / f64::from(capacity.max(1)), min[1], max[1]);
    if high - low <= 0.0 {
        return false;
    }
    let drawn = prism(draw, &look, [min[0], low, min[2]], [max[0], high, max[2]], hidden);
    let mut client = lock();
    client.draws += drawn as u32;
    client.last = format!("{pos:?} tank={index} {id} shown={amount:.1} told={target} quads={drawn}");
    drawn > 0
}

/// What the client currently draws for tank `index` at `pos`: the fluid, the interpolated amount
/// and the amount last told, or `None` while it has nothing. Work package 14's tank renderer needs
/// a neighbour's smoothed contents to hide the face between two joined tanks; this is the same
/// `FluidSmoother` state `tank` draws from, not a second copy.
pub fn shown(pos: Pos, index: usize, partial: f64) -> Option<(String, f64, u32)> {
    let client = lock();
    let smoother = client.machines.get(&pos)?.tanks.get(index)?;
    let (fluid, amount) = smoother.for_render(partial)?;
    Some((fluid.0.clone(), amount, smoother.target()))
}

pub(crate) fn ready_to_keep(pos: Pos, key: u32) -> bool {
    let client = lock();
    let Some(known) = client.machines.get(&pos) else { return false };
    known.seen.as_ref().map_or(0, Stored::visual_key) == key
        && known.tanks.iter().all(|tank| tank.settled() && tank.amount_last == tank.target())
}

/// What the client has drawn, for the server's log (the client's WASM has no log of its own).
#[derive(Clone, Debug, PartialEq, PayloadCodec)]
pub struct Report {
    pub draws: i32,
    pub alpha: u8,
    /// The machines this client keeps smoothers for, and the tanks it was last told of.
    pub machines: i32,
    pub tanks: i32,
    /// The level tick the client has counted to.
    pub now: i32,
    pub last: String,
}

static REPORT: OnceLock<ToServer<Report>> = OnceLock::new();

fn receive(report: Report, context: &mut dyn IPayloadContext) -> Result<(), String> {
    let Ok(host) = context.server_host() else {
        return Ok(());
    };
    let line = format!(
        "fluid client alpha={} draws={} machines={} tanks={} ticks={} last=[{}]",
        if report.alpha == 0 { "full" } else { "half" },
        report.draws,
        report.machines,
        report.tanks,
        report.now,
        report.last
    );
    let _ = host.messages().console_log("buildcraft", ConsoleLevel::Info, &line);
    Ok(())
}

pub fn register_payloads(r: &mut dyn Registrar) {
    let mut handlers = r.payload_handlers();
    let mut payloads = handlers.registrar("1");
    let _ = REPORT.set(payloads.play_to_server_typed(PayloadId("buildcraft:fluid_report".to_owned()), receive));
}

/// A client tick. Once a second, and only when something it would say has changed, the client
/// tells the server what it drew. The engine hands payloads to a busy guest one a turn, in order,
/// so a payload every tick holds back every other one the mod sends (the GUI's text waited
/// seconds behind this report).
pub fn report(host: &mut dyn ClientHost) {
    let message = {
        let mut client = lock();
        client.now += 1;
        if client.now % 20 != 0 || client.machines.is_empty() {
            return;
        }
        let tanks = client.machines.values().map(|known| known.tanks.len() as i32).sum();
        let message = Report {
            draws: client.draws as i32,
            alpha: u8::from(client.alpha == Alpha::Half),
            machines: client.machines.len() as i32,
            tanks,
            now: client.now as i32,
            last: client.last.clone(),
        };
        let said = format!("{} {} {} {}", message.alpha, message.machines, message.tanks, message.last);
        if said == client.told {
            return;
        }
        client.told = said;
        message
    };
    if let Some(token) = REPORT.get() {
        let _ = token.send(host, &message);
    }
}

/// `/bc fluid alpha half|full` typed by the player, answered on the client: how the fluids are
/// drawn. `line` is the command without its slash (`bc fluid alpha half`), which is what the
/// client's `command` hook hands over.
pub fn alpha_command(line: &str) -> bool {
    let Some(word) = line.trim().strip_prefix("bc fluid alpha").map(str::trim) else {
        return false;
    };
    match word {
        "half" => set_alpha(Alpha::Half),
        "full" => set_alpha(Alpha::Full),
        _ => return false,
    }
    true
}

