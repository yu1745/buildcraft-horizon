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
                if turns % 2 == 1 {
                    swap_axis(value).map(str::to_owned).unwrap_or_else(|| value.clone())
                } else {
                    value.clone()
                },
            ),
            "rotation" => (
                key.clone(),
                value
                    .parse::<i32>()
                    .map(|rotation| ((rotation + i32::from(turns) * 4).rem_euclid(16)).to_string())
                    .unwrap_or_else(|_| value.clone()),
            ),
            "orientation" => (key.clone(), rotate_orientation(value, turns)),
            // Vanilla only rotates a rail's `shape`; a stair's shape, a door's hinge and a
            // chest's type are the mirror's business, not a rotation's.
            "shape" if base.ends_with("rail") => (key.clone(), rotate_rail_shape(value, turns)),
            "shape" | "type" | "hinge" => (key.clone(), value.clone()),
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

/// `RailBlock.rotate`: the four curved shapes turn with the box, the two straight ones swap on
/// an odd turn, and an ascending rail's direction turns like any horizontal direction.
fn rotate_rail_shape(value: &str, turns: u8) -> String {
    if let Some(direction) = value.strip_prefix("ascending_") {
        return format!("ascending_{}", turn_dir(direction, turns));
    }
    let (start, end) = match value {
        "north_south" | "east_west" => {
            return if turns % 2 == 1 {
                if value == "north_south" { "east_west" } else { "north_south" }.to_owned()
            } else {
                value.to_owned()
            };
        }
        "north_east" => ("north", "east"),
        "south_east" => ("south", "east"),
        "south_west" => ("south", "west"),
        "north_west" => ("north", "west"),
        _ => return value.to_owned(),
    };
    let (start, end) = (turn_dir(start, turns), turn_dir(end, turns));
    // Rail names put the north/south arm first (`south_west`, never `west_south`).
    if matches!(start.as_str(), "east" | "west") && matches!(end.as_str(), "north" | "south") {
        format!("{end}_{start}")
    } else {
        format!("{start}_{end}")
    }
}

/// `Rotation.rotate(Orientation)`: both the front and the top direction turn; the enum's name
/// keeps the front first (`north_up`, `up_north`).
fn rotate_orientation(value: &str, turns: u8) -> String {
    let Some((front, top)) = value.split_once('_') else { return value.to_owned() };
    format!("{}_{}", turn_dir(front, turns), turn_dir(top, turns))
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
            "minecraft:oak_stairs[facing=south,half=bottom,shape=inner_left]");
        assert_eq!(rotate_state("minecraft:oak_log[axis=x]", 1), "minecraft:oak_log[axis=z]");
        assert_eq!(rotate_state("minecraft:oak_door[facing=west,half=lower,hinge=left,open=false]", 2),
            "minecraft:oak_door[facing=east,half=lower,hinge=left,open=false]");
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
