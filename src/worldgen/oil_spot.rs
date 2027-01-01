//! BCEnergy.onPlayerTick 的油点进度。用区段调色板预筛，不申请加载或生成区块。
use mod_api::*;
use std::cell::RefCell;
use std::collections::BTreeMap;

const ID: &str = "buildcraftenergy:fine_riches";
const OIL: &str = "buildcraftenergy:oil";
const SPOUT: &str = "buildcraftenergy:spout_oil";
const SPRING: &str = "buildcraftcore:spring";
type Pos = [i32; 3];

struct Negative {
    dimension: String,
    center: Pos,
    tick: i64,
}
thread_local! {
    static MISSES: RefCell<BTreeMap<u128, Negative>> = const { RefCell::new(BTreeMap::new()) };
}

pub fn reset() {
    MISSES.with_borrow_mut(|m| m.clear());
}

fn near(h: &dyn Host, level: LevelRef, [x, y, z]: Pos) -> bool {
    let (Some(oil), Some(spout), Some(spring)) = (h.block_key(OIL), h.block_key(SPOUT), h.block_key(SPRING)) else {
        return false;
    };
    let vertical = (y - 8) >> 4..=(y + 8) >> 4;
    for cx in (x - 12) >> 4..=(x + 12) >> 4 {
        for cz in (z - 12) >> 4..=(z + 12) >> 4 {
            let Some(chunk) = level.chunk_ref(h, [cx, cz]) else {
                continue;
            };
            if ![oil, spout, spring].into_iter().any(|key| {
                chunk
                    .sections_with_block(h, key)
                    .is_some_and(|ys| ys.iter().any(|sy| vertical.contains(sy)))
            }) {
                continue;
            }
            // 调色板可能保留失效条目。只在命中候选区段后读快照并检查实际格。
            for section in chunk.sections(h).unwrap_or_default() {
                if !vertical.contains(&section.y) {
                    continue;
                }
                let matches: Vec<bool> = section
                    .block_palette
                    .iter()
                    .map(|state| {
                        let (key, props) = state.split_once('[').unwrap_or((state, ""));
                        key == OIL
                            || key == SPOUT
                            || (key == SPRING
                                && props
                                    .trim_end_matches(']')
                                    .split(',')
                                    .any(|p| p == "type=oil"))
                    })
                    .collect();
                for (i, &idx) in section.blocks.iter().enumerate() {
                    if matches.get(idx as usize) == Some(&true)
                        && (cx * 16 + (i as i32 & 15)).abs_diff(x) <= 12
                        && (cz * 16 + ((i as i32 >> 4) & 15)).abs_diff(z) <= 12
                        && (section.y * 16 + (i as i32 >> 8)).abs_diff(y) <= 8
                    {
                        return true;
                    }
                }
            }
        }
    }
    false
}

pub fn tick(h: &mut dyn ServerHost, level: LevelRef, dim: &str) {
    let Some(now) = level.game_time(h).filter(|time| time % 40 == 0) else {
        return;
    };
    let players = h.players().server_players();
    MISSES.with_borrow_mut(|m| m.retain(|id, _| players.iter().any(|p| p.uuid() == *id)));
    for player in players {
        if player.level(h) != Some(level) {
            continue;
        }
        let Some(center) = player.entity().block_position(h) else {
            continue;
        };
        let id = player.uuid();
        if MISSES.with_borrow(|m| {
            m.get(&id).is_some_and(|old| {
                old.dimension == dim
                    && (0..200).contains(&(now - old.tick))
                    && old
                        .center
                        .iter()
                        .zip(center)
                        .map(|(&a, b)| (i64::from(a) - i64::from(b)).pow(2))
                        .sum::<i64>()
                        <= 16
            })
        }) {
            continue;
        }
        if crate::energy::advance::earned(h, player, ID) {
            continue;
        }
        if near(h, level, center) {
            crate::energy::advance::grant_player(h, player, ID);
            MISSES.with_borrow_mut(|m| m.remove(&id));
        } else {
            MISSES.with_borrow_mut(|m| {
                m.insert(
                    id,
                    Negative {
                        dimension: dim.to_owned(),
                        center,
                        tick: now,
                    },
                )
            });
        }
    }
}
