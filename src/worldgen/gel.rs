//! 水凝胶只沿已加载的水、凝胶和可替换水草广搜。每次随机刻最多看 512 格。
use crate::util::{NORMAL, Pos};
use mod_api::*;
use std::collections::{HashSet, VecDeque};

pub const ID: &str = "buildcraftfactory:water_gel";
const STAGES: [&str; 7] = [
    "spread_0",
    "spread_1",
    "spread_2",
    "spread_3",
    "gelling_0",
    "gelling_1",
    "gel",
];
pub struct Gel;

fn add(a: Pos, b: Pos) -> Pos {
    std::array::from_fn(|i| a[i] + b[i])
}

fn enqueue(pos: Pos, queue: &mut VecDeque<Pos>, seen: &mut HashSet<Pos>, rng: &mut LegacyRandom) {
    let mut sides = NORMAL;
    for i in (1..6).rev() {
        let j = rng.next_int_bound(i as i32 + 1).unwrap_or(0) as usize;
        sides.swap(i, j);
    }
    for side in sides {
        let p = add(pos, side);
        if seen.insert(p) {
            queue.push_back(p)
        }
    }
}

fn aquatic(level: &dyn LevelHost, state: BlockState, name: &str) -> bool {
    matches!(
        name,
        "minecraft:kelp"
            | "minecraft:kelp_plant"
            | "minecraft:seagrass"
            | "minecraft:tall_seagrass"
    ) || (name.starts_with("minecraft:")
        && !name.starts_with("minecraft:dead_")
        && (name.ends_with("_coral")
            || name.ends_with("_coral_fan")
            || name.ends_with("_coral_wall_fan"))
        && level.state_property(state, "waterlogged") == Some("true"))
}

#[mod_api::horizon_part]
impl BlockPart for Gel {
    fn random_tick(&self, level: &mut dyn LevelWriteHost, e: &mut RandomTickEvent) -> Flow {
        let pos = [e.pos.x, e.pos.y, e.pos.z];
        let Some(index) = STAGES
            .iter()
            .position(|&s| Some(s) == level.state_property(e.state, "stage"))
        else {
            return Flow::Cancel;
        };
        let Some(next) = STAGES.get(index + 1) else {
            return Flow::Cancel;
        };
        let Some(state) = level.block_state_id(&format!("{ID}[stage={next}]")) else {
            return Flow::Cancel;
        };
        let flags = BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS;
        if index >= 4 {
            if !NORMAL.iter().any(|&side| {
                level
                    .block_state(add(pos, side))
                    .and_then(|s| level.state_block(s))
                    == Some("minecraft:water")
            }) {
                level.set_block(pos, state, flags);
            }
            return Flow::Cancel;
        }
        let Some(mut rng) = level.random() else {
            return Flow::Cancel;
        };
        let mut queue = VecDeque::new();
        let mut seen = HashSet::from([pos]);
        let mut targets = Vec::new();
        enqueue(pos, &mut queue, &mut seen, &mut rng);
        for _ in 0..512 {
            let Some(p) = queue.pop_front() else { break };
            if !level.is_loaded(p) {
                continue;
            }
            let Some(old) = level.block_state(p) else {
                continue;
            };
            let Some(name) = level.state_block(old) else {
                continue;
            };
            let plant = aquatic(level, old, name);
            let water = name == "minecraft:water";
            if plant || water && level.state_property(old, "level") == Some("0") {
                targets.push(p);
                if targets.len() == 3 {
                    break;
                }
            }
            if water || plant || name == ID {
                enqueue(p, &mut queue, &mut seen, &mut rng)
            }
        }
        let advance = targets.len() == 3 || rng.next_double() < 0.5;
        level.set_random(rng);
        if advance {
            for p in targets {
                level.set_block(p, state, flags);
            }
            level.set_block(pos, state, flags);
            level.play_sound(
                "minecraft:block.slime_block.place",
                pos.map(|x| x as f64 + 0.5),
                4,
                1.0,
                [0.4, 0.6, 0.8, 1.0][index],
            );
        }
        Flow::Cancel
    }
}

// ClipFluid 只有 None。先让宿主截到第一个实心轮廓，再遍历射线穿过的体素找水源。
fn water(host: &dyn ServerHost, player: PlayerRef, level: LevelRef) -> Option<(Pos, BlockFace)> {
    let eye = player.entity().eye_position(host)?;
    let [yaw, pitch] = player
        .entity()
        .rotation(host)?
        .map(|v| f64::from(v).to_radians());
    let dir = [
        -yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    ];
    let reach = if player.is_creative(host)? { 5.0 } else { 4.5 };
    let end = std::array::from_fn(|i| eye[i] + dir[i] * reach);
    let clip = level.clip(host, eye, end, ClipBlock::Outline, ClipFluid::None)?;
    let limit = if clip.miss {
        reach
    } else {
        (0..3)
            .map(|i| (clip.location[i] - eye[i]).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    let mut cell = eye.map(|v| v.floor() as i32);
    let mut face = BlockFace::Up;
    let source = host.block_state_id("minecraft:water[level=0]")?;
    for _ in 0..12 {
        if level.block_state(host, cell) == Some(source) {
            return Some((cell, face));
        }
        let times: [f64; 3] = std::array::from_fn(|i| {
            if dir[i].abs() < 1e-12 {
                f64::INFINITY
            } else {
                (f64::from(cell[i] + i32::from(dir[i] > 0.0)) - eye[i]) / dir[i]
            }
        });
        let axis = (0..3).min_by(|&a, &b| times[a].total_cmp(&times[b]))?;
        if times[axis] >= limit {
            break;
        }
        let up = dir[axis] > 0.0;
        cell[axis] += if up { 1 } else { -1 };
        face = if up {
            [BlockFace::West, BlockFace::Down, BlockFace::North]
        } else {
            [BlockFace::East, BlockFace::Up, BlockFace::South]
        }[axis];
    }
    None
}

#[mod_api::horizon_part]
impl ItemPart for Gel {
    fn use_item(&self, host: HostSide<'_>, e: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        let HostSide::Server(host) = host else {
            return Some(InteractionResult::Success);
        };
        let player = host.player(e.player)?;
        let level = player.level(host)?;
        let Some((pos, face)) = water(host, player, level) else {
            return Some(InteractionResult::Fail);
        };
        let state = host.block_state_id("buildcraftfactory:water_gel[stage=spread_0]")?;
        Some(super::place(
            host, player, level, e.hand, e.stack, pos, face, state,
        ))
    }
}
