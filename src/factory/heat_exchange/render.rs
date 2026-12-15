//! `RenderHeatExchange`: the two tanks of each section, the two animated flow strips between Start
//! and End, and the client-side progress clock that mirrors BCCE's section tick.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

use mod_api::*;

use crate::factory::heat_exchange::logic::{Face, DEFAULT_WARMUP, TANK_CAPACITY};
use crate::factory::heat_exchange::{block, read_visible};
use crate::fluid::render;
use crate::util::Pos;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Anim {
    kind: u8,
    middle_count: u8,
    end: Pos,
    state: u8,
    progress: i32,
}

static ANIMS: LazyLock<Mutex<BTreeMap<Pos, Anim>>> = LazyLock::new(|| Mutex::new(BTreeMap::new()));
static SPAWN_SEED: AtomicU64 = AtomicU64::new(0x9e37_79b9_7f4a_7c15);

fn lock() -> std::sync::MutexGuard<'static, BTreeMap<Pos, Anim>> {
    ANIMS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn reset() {
    lock().clear();
}

pub fn forget_chunk(chunk: [i32; 2]) {
    lock().retain(|pos, _| (pos[0] >> 4, pos[2] >> 4) != (chunk[0], chunk[1]));
}

fn part_of(host: &dyn Host, state: BlockState) -> &'static str {
    let states = host.block_states();
    match state.property(&states, "part").ok().flatten() {
        Some("start") => "start",
        Some("end") => "end",
        _ => "middle",
    }
}

fn facing_of(host: &dyn Host, state: BlockState) -> Option<Face> {
    let states = host.block_states();
    state.property(&states, "facing").ok().flatten().and_then(Face::from_name)
}

pub fn client_tick(host: &mut dyn ClientHost, pos: Pos, state: BlockState) {
    let part = part_of(host, state);
    if part == "middle" {
        lock().remove(&pos);
        return;
    }
    render::client_tick(host, pos, block());
    let visible = read_visible(host, pos);
    let facing = facing_of(host, state);
    let running = {
        let mut cache = lock();
        if visible.kind == 0 {
            cache.remove(&pos);
            return;
        }
        let entry = cache.entry(pos).or_insert(Anim::default());
        let fresh = entry.kind != visible.kind
            || entry.middle_count != visible.middle_count
            || entry.end != visible.end
            || entry.state != visible.state;
        if fresh {
            *entry = Anim {
                kind: visible.kind,
                middle_count: visible.middle_count,
                end: visible.end,
                state: visible.state,
                progress: visible.progress,
            };
        }
        match entry.state {
            1 | 2 => {
                if entry.progress < DEFAULT_WARMUP {
                    entry.progress += 1;
                }
                if entry.progress >= DEFAULT_WARMUP {
                    entry.progress = DEFAULT_WARMUP;
                    entry.state = 2;
                }
            }
            3 => {
                if entry.progress > 0 {
                    entry.progress -= 1;
                }
                if entry.progress <= 0 {
                    entry.progress = 0;
                    entry.state = 0;
                }
            }
            _ => {}
        }
        (entry.state == 2 && entry.end != [0, 0, 0]).then_some(entry.end)
    };
    if let (Some(end), Some(facing)) = (running, facing) {
        spawn_particles(host, pos, end, facing);
    }
}

fn jitter(seed: &mut u64) -> f64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    ((*seed >> 11) as f64 / (1u64 << 53) as f64) - 0.5
}

fn center(pos: Pos) -> [f64; 3] {
    [f64::from(pos[0]) + 0.5, f64::from(pos[1]) + 0.5, f64::from(pos[2]) + 0.5]
}

/// BCCE's `ExchangeSectionStart.spewForth`: two particles half a step apart, starting one block
/// out along `normal` with velocity `0.4 * normal`, each with a small random spread.
fn spew(host: &mut dyn ClientHost, key: ParticleKey, from: [f64; 3], normal: [i32; 3], seed: &mut u64) {
    let vec = [f64::from(normal[0]), f64::from(normal[1]), f64::from(normal[2])];
    let base = [from[0] + vec[0], from[1] + vec[1], from[2] + vec[2]];
    let motion = [vec[0] * 0.4, vec[1] * 0.4, vec[2] * 0.4];
    let options = ParticleOptions::simple(key);
    let (mut x, mut y, mut z) = (base[0], base[1], base[2]);
    for index in 0..2 {
        let dx = motion[0] + jitter(seed) * 0.1;
        let dy = motion[1] + jitter(seed) * 0.1;
        let dz = motion[2] + jitter(seed) * 0.1;
        let interp = f64::from(index) / 2.0;
        x -= dx * interp;
        y -= dy * interp;
        z -= dz * interp;
        let _ = host.add_particle(&options, [x, y, z], [dx, dy, dz]);
    }
}

fn spawn_particles(host: &mut dyn ClientHost, start: Pos, end: Pos, facing: Face) {
    let c_in = render::shown(end, 0, 1.0);
    let h_in = render::shown(start, 0, 1.0);
    let mut seed = SPAWN_SEED.fetch_add(0x9e37_79b9_7f4a_7c15, Ordering::Relaxed);
    if c_in.as_ref().is_some_and(|(id, _, _)| id == "minecraft:lava")
        && let Some(key) = crate::factory::heat_exchange::smoke_key()
    {
        spew(host, key, center(start), facing.clockwise().normal(), &mut seed);
    }
    if h_in.as_ref().is_some_and(|(id, _, _)| id == "minecraft:water")
        && let Some(key) = crate::factory::heat_exchange::cloud_key()
    {
        spew(host, key, center(end), [0, 1, 0], &mut seed);
    }
}

fn rotate_box(min: [f64; 3], max: [f64; 3], steps: usize) -> ([f64; 3], [f64; 3]) {
    // `matrix.mulPose(Axis.YP.rotationDegrees(90))`: (x, z) goes to (z, 1 - x).
    let rotate = |point: [f64; 3]| -> [f64; 3] { [point[2], point[1], 1.0 - point[0]] };
    let (mut low, mut high) = (min, max);
    for _ in 0..steps % 4 {
        let a = rotate(low);
        let b = rotate(high);
        low = std::array::from_fn(|axis| a[axis].min(b[axis]));
        high = std::array::from_fn(|axis| a[axis].max(b[axis]));
    }
    (low, high)
}

/// The Y rotation BCCE applies to the section's box for `chain_face`: east none, north +90,
/// west 180, south -90.
fn rotation_steps(chain_face: Face) -> usize {
    match chain_face {
        Face::East => 0,
        Face::North => 1,
        Face::West => 2,
        Face::South => 3,
    }
}

const INLINE_MIN: [f64; 3] = [0.0, 0.251, 0.251];
const INLINE_MAX: [f64; 3] = [0.125, 0.749, 0.749];
const OUTLINE_MIN: [f64; 3] = [0.126, 0.876, 0.126];
const OUTLINE_MAX: [f64; 3] = [0.874, 0.999, 0.874];

fn box_along(normal: [i32; 3], a: f64, b: f64) -> ([f64; 3], [f64; 3]) {
    let mut min = [0.25, 0.25, 0.25];
    let mut max = [0.75, 0.75, 0.75];
    if normal[0] != 0 {
        let x1 = a * f64::from(normal[0]);
        let x2 = b * f64::from(normal[0]);
        min[0] = x1.min(x2);
        max[0] = x1.max(x2);
    } else if normal[2] != 0 {
        let z1 = a * f64::from(normal[2]);
        let z2 = b * f64::from(normal[2]);
        min[2] = z1.min(z2);
        max[2] = z1.max(z2);
    }
    (min, max)
}

fn draw_tank_at(
    draw: &mut dyn BlockEntityDrawContext,
    pos: Pos,
    index: usize,
    min: [f64; 3],
    max: [f64; 3],
    steps: usize,
) -> bool {
    let (min, max) = rotate_box(min, max, steps);
    render::tank(draw, pos, index, TANK_CAPACITY, min, max, 0)
}

fn draw_strip(
    draw: &mut dyn BlockEntityDrawContext,
    normal: [i32; 3],
    a: f64,
    b: f64,
    fluid: Option<&(String, f64, u32)>,
) {
    if b <= a {
        return;
    }
    let Some((id, _, _)) = fluid else { return };
    let Some(look) = render::look(id) else { return };
    let (min, max) = box_along(normal, a, b);
    let _ = render::prism(draw, &look, min, max, 0);
}

pub fn submit(host: &dyn ClientHost, event: &mut BlockEntitySubmitEvent<'_>) {
    let part = part_of(host, event.state);
    if part == "middle" {
        event.draw.keep();
        return;
    }
    let Some(facing) = facing_of(host, event.state) else {
        event.draw.keep();
        return;
    };
    let ready = crate::factory::track(event.pos, event.state);
    let anim = lock().get(&event.pos).copied().unwrap_or_else(|| {
        let visible = read_visible(host, event.pos);
        Anim {
            kind: visible.kind,
            middle_count: visible.middle_count,
            end: visible.end,
            state: visible.state,
            progress: visible.progress,
        }
    });
    let partial = f64::from(event.draw.partial());
    let light = event.draw.light();
    event.draw.set_light(light | 0xf000);
    let chain_face = facing.counter_clockwise();
    if part == "start" {
        let steps = rotation_steps(chain_face);
        draw_tank_at(&mut *event.draw, event.pos, 1, INLINE_MIN, INLINE_MAX, steps);
        let mut outline_min = OUTLINE_MIN;
        let mut outline_max = OUTLINE_MAX;
        outline_min[1] -= 0.875;
        outline_max[1] -= 0.875;
        draw_tank_at(&mut *event.draw, event.pos, 0, outline_min, outline_max, steps);
        if anim.middle_count >= 1 && anim.state >= 1 && anim.state <= 3 {
            let end = if anim.end == [0, 0, 0] {
                chain_face.offset(event.pos, i32::from(anim.middle_count) + 1)
            } else {
                anim.end
            };
            let progress = (anim.progress as f64 / f64::from(DEFAULT_WARMUP)).clamp(0.0, 1.0);
            let p0 = 0.135;
            let p1 = f64::from(anim.middle_count) + 1.855;
            let total = p1 - p0;
            let (a, b) = match anim.state {
                1 => (p0, p0 + total * progress),
                2 => (p0, p1),
                3 => (p0 + total * (1.0 - progress), p1),
                _ => (p0, p0),
            };
            if b > a {
                let start_fluid = render::shown(event.pos, 0, partial);
                let end_fluid = render::shown(end, 0, partial);
                let time = event.draw.game_time() as f64 + partial;
                let phase = (time % 31.0) / 31.0;
                let split = a + (b - a) * phase;
                let normal = chain_face.normal();
                draw_strip(&mut *event.draw, normal, a, split, start_fluid.as_ref());
                draw_strip(&mut *event.draw, normal, split, b, end_fluid.as_ref());
            }
        }
    } else {
        let steps = (rotation_steps(chain_face) + 2) % 4;
        draw_tank_at(&mut *event.draw, event.pos, 0, INLINE_MIN, INLINE_MAX, steps);
        draw_tank_at(&mut *event.draw, event.pos, 1, OUTLINE_MIN, OUTLINE_MAX, steps);
    }
    event.draw.set_light(light);

    let settled = (0..2).all(|index| match render::shown(event.pos, index, partial) {
        Some((_, shown, target)) => (shown - f64::from(target)).abs() <= 0.5,
        None => true,
    });
    if ready && anim.state == 0 && settled {
        crate::factory::settled(event.pos);
        event.draw.keep();
    }
}
