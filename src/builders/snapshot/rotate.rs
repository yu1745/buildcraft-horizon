//! Turning a block state a quarter turn clockwise, without a host `BlockState.rotate`.
//!
//! Horizon 1878df8 has no rotate for an arbitrary state (spike-06). BCCE relies on vanilla
//! `BlockState.rotate`, whose special cases are re-implemented here by property name: stairs,
//! rails, chests, doors, beds, buttons/levers and this mod's pipes and engines.

use std::collections::BTreeMap;

use super::rules::{split_state};

/// The six directions as states spell them, in `Snapshot.facing` order.
pub const DIRS: [&str; 6] = ["down", "up", "north", "south", "west", "east"];

/// `Rotation.rotate(Direction)` for a horizontal direction; down and up stay.
pub fn turn_dir(dir: &str, turns: u8) -> String {
    const HORIZONTAL: [&str; 4] = ["north", "east", "south", "west"];
    match HORIZONTAL.iter().position(|known| *known == dir) {
        Some(index) => HORIZONTAL[(index + usize::from(turns % 4)) % 4].to_owned(),
        None => dir.to_owned(),
    }
}

/// The opposite horizontal direction, for beds and chest lids.
pub fn opposite(dir: &str) -> &'static str {
    match dir {
        "north" => "south",
        "south" => "north",
        "east" => "west",
        "west" => "east",
        "up" => "down",
        "down" => "up",
        _ => "north",
    }
}

fn swap_axis(value: &str) -> Option<&'static str> {
    match value {
        "x" => Some("z"),
        "z" => Some("x"),
        "y" => Some("y"),
        _ => None,
    }
}

/// Rotates a state string (`ns:block[a=b,c=d]`) clockwise `turns` quarter turns.
pub fn rotate_state(state: &str, turns: u8) -> String {
    let turns = turns % 4;
    if turns == 0 {
        return state.to_owned();
    }
    let (base, properties) = split_state(state);
    if properties.is_empty() {
        return state.to_owned();
    }
    let mut out: BTreeMap<String, String> = BTreeMap::new();
    for (key, value) in &properties {
        let (output_key, rotated): (String, String) = match key.as_str() {
            "facing" | "horizontal_facing" | "facing_horizontal" => (key.clone(), turn_dir(value, turns)),
            "axis" => (
                key.clone(),
                swap_axis(value).map(str::to_owned).unwrap_or_else(|| value.clone()),
            ),
            "rotation" => (
                key.clone(),
                value
                    .parse::<i32>()
                    .map(|rotation| ((rotation + i32::from(turns) * 4).rem_euclid(16)).to_string())
                    .unwrap_or_else(|_| value.clone()),
            ),
            "shape" => (key.clone(), rotate_shape(value, turns).to_owned()),
            "type" if base.ends_with("chest") || base.ends_with("trapped_chest") => {
                let rotated = if turns == 2 {
                    match value.as_str() {
                        "left" => "right",
                        "right" => "left",
                        other => other,
                    }
                } else {
                    value.as_str()
                };
                (key.clone(), rotated.to_owned())
            }
            "hinge" => {
                let rotated = if turns == 2 {
                    match value.as_str() {
                        "left" => "right",
                        "right" => "left",
                        other => other,
                    }
                } else {
                    value.as_str()
                };
                (key.clone(), rotated.to_owned())
            }
            "north" | "south" | "east" | "west" => (turn_dir(key, turns), value.clone()),
            _ => (key.clone(), value.clone()),
        };
        out.insert(output_key, rotated);
    }
    let mut text = base;
    text.push('[');
    for (index, (key, value)) in out.into_iter().enumerate() {
        if index > 0 {
            text.push(',');
        }
        text.push_str(&key);
        text.push('=');
        text.push_str(&value);
    }
    text.push(']');
    text
}

fn rotate_shape(value: &str, turns: u8) -> &str {
    // Stairs and fences: the left/right handedness swaps on a quarter turn; `straight`,
    // `ascending_*` and `north_south`/`east_west` are handled by `facing` or the rail arm below.
    match (value, turns % 2) {
        ("inner_left", 1) => "inner_right",
        ("inner_right", 1) => "inner_left",
        ("outer_left", 1) => "outer_right",
        ("outer_right", 1) => "outer_left",
        ("north_south", _) => "east_west",
        ("east_west", _) => "north_south",
        ("ascending_north", 1) => "ascending_east",
        ("ascending_east", 1) => "ascending_south",
        ("ascending_south", 1) => "ascending_west",
        ("ascending_west", 1) => "ascending_north",
        ("ascending_north", 2) => "ascending_south",
        ("ascending_south", 2) => "ascending_north",
        ("ascending_east", 2) => "ascending_west",
        ("ascending_west", 2) => "ascending_east",
        ("ascending_north", 3) => "ascending_west",
        ("ascending_west", 3) => "ascending_south",
        ("ascending_south", 3) => "ascending_east",
        ("ascending_east", 3) => "ascending_north",
        _ => value,
    }
}

/// Turns a relative position inside a box clockwise `turns` times, keeping its Y.
pub fn turn_pos([x, y, z]: [i32; 3], turns: u8) -> [i32; 3] {
    match turns % 4 {
        1 => [-z, y, x],
        2 => [-x, y, -z],
        3 => [z, y, -x],
        _ => [x, y, z],
    }
}

/// The box a rotated snapshot occupies: the quarter turn swaps X and Z.
pub fn turned_size([x, y, z]: [i32; 3], turns: u8) -> [i32; 3] {
    if turns % 2 == 1 { [z, y, x] } else { [x, y, z] }
}

/// A cell's position after a quarter turn, inside the turned box.
pub fn turn_local(local: [i32; 3], size: [i32; 3], turns: u8) -> [i32; 3] {
    let [x, y, z] = local;
    match turns % 4 {
        1 => [size[2] - 1 - z, y, x],
        2 => [size[0] - 1 - x, y, size[2] - 1 - z],
        3 => [z, y, size[0] - 1 - x],
        _ => local,
    }
}

/// The half turn opposite: `RotationUtil.invert`.
pub fn invert(turns: u8) -> u8 {
    (4 - turns % 4) % 4
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directions_turn_clockwise() {
        assert_eq!(turn_dir("north", 1), "east");
        assert_eq!(turn_dir("east", 1), "south");
        assert_eq!(turn_dir("up", 3), "up");
        assert_eq!(turn_dir("north", 4), "north");
    }

    #[test]
    fn states_turn_their_own_properties() {
        assert_eq!(rotate_state("minecraft:oak_stairs[facing=east,half=bottom,shape=inner_left]", 1),
            "minecraft:oak_stairs[facing=south,half=bottom,shape=inner_right]");
        assert_eq!(rotate_state("minecraft:oak_log[axis=x]", 1), "minecraft:oak_log[axis=z]");
        assert_eq!(rotate_state("minecraft:oak_door[facing=west,half=lower,hinge=left,open=false]", 2),
            "minecraft:oak_door[facing=east,half=lower,hinge=right,open=false]");
        assert_eq!(rotate_state("minecraft:lever[face=wall,facing=north,powered=true]", 1),
            "minecraft:lever[face=wall,facing=east,powered=true]");
    }

    #[test]
    fn non_cubic_cells_land_inside_the_turned_box() {
        let size = [3, 2, 5];
        for turns in 0..4 {
            let turned = turned_size(size, turns);
            for x in 0..size[0] {
                for z in 0..size[2] {
                    let local = turn_local([x, 1, z], size, turns);
                    assert!(local[0] >= 0 && local[0] < turned[0], "{turns}: {local:?}");
                    assert!(local[2] >= 0 && local[2] < turned[2], "{turns}: {local:?}");
                }
            }
        }
    }
}
