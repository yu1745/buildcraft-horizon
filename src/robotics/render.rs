//! Client side of the robot: the cube BCCE's `RenderRobot` draws, from the synced `robot_view`
//! attachment. Strictly `RenderRobot`'s geometry, UVs, yaw (`180 - yaw`) and light: the 8x8x8 body
//! textured by the board, the red side overlay whose brightness is the continuous charge ratio, and
//! the cyan bottom overlay. Both overlays are hidden while asleep or at zero charge. Held items,
//! wearables and lasers are saved and synced for package 27, but BCCE's `RenderRobot` does not draw
//! them and neither do we.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use mod_api::*;

use super::core::{red_overlay_tint, RobotView};
use super::entity::{MOD, VIEW};

const MIN: f32 = -0.25;
const MAX: f32 = 0.25;
/// Horizon packs light as `sky | block << 8`, 16 per light level (`mobs::render::FULL_BRIGHT`).
const FULL_BRIGHT: u32 = 0xF0_F0;

/// What the client knows of each robot this tick, by network entity id. Updated once per client
/// tick from the synced views; the renderer reads one entry, never cloning the map.
static SHOWN: LazyLock<Mutex<HashMap<u32, RobotView>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn reset() {
    if let Ok(mut shown) = SHOWN.lock() {
        shown.clear();
    }
}

pub fn client_tick(host: &mut dyn ClientHost) {
    let Ok(query) = host.query(&VIEW) else {
        return;
    };
    let mut seen = Vec::new();
    let mut rows = Vec::new();
    for row in query.iter().flatten() {
        let AttachmentHolder::Entity(entity) = row.holder else {
            continue;
        };
        let Some(view) = RobotView::decode(&row.value) else {
            continue;
        };
        seen.push(entity.id());
        rows.push((entity.id(), view));
    }
    if let Ok(mut shown) = SHOWN.lock() {
        shown.retain(|id, _| seen.contains(id));
        for (id, view) in rows {
            shown.insert(id, view);
        }
    }
}

fn cube(draw: &mut dyn BlockEntityDrawContext, sprite: &str, tint: u32) {
    // RenderRobot.renderRobotCube's six quads, converted to Horizon's corner order and UV layout:
    // Horizon maps corner 0..3 to (u0,v0), (u0,v1), (u1,v1), (u1,v0), and takes the face normal
    // from (c1-c0) x (c2-c0). Taking BCCE's [v1, v4, v3, v2] with its UV rectangle V-flipped gives
    // every world corner the same texel as RenderRobot and an outward normal.
    let faces: [([[f32; 3]; 4], [f32; 4]); 6] = [
        // up: BCCE corners (MIN,MAX,MIN) (MAX,MAX,MIN) (MAX,MAX,MAX) (MIN,MAX,MAX), UV 16,0..24,8
        ([[MIN, MAX, MIN], [MIN, MAX, MAX], [MAX, MAX, MAX], [MAX, MAX, MIN]], [8.0, 4.0, 12.0, 0.0]),
        // down: UV 8,0..16,8
        ([[MIN, MIN, MAX], [MIN, MIN, MIN], [MAX, MIN, MIN], [MAX, MIN, MAX]], [4.0, 4.0, 8.0, 0.0]),
        // north: UV 8,8..16,16
        ([[MIN, MIN, MIN], [MIN, MAX, MIN], [MAX, MAX, MIN], [MAX, MIN, MIN]], [4.0, 8.0, 8.0, 4.0]),
        // south: UV 24,8..32,16
        ([[MAX, MIN, MAX], [MAX, MAX, MAX], [MIN, MAX, MAX], [MIN, MIN, MAX]], [12.0, 8.0, 16.0, 4.0]),
        // west: UV 0,8..8,16
        ([[MIN, MIN, MAX], [MIN, MAX, MAX], [MIN, MAX, MIN], [MIN, MIN, MIN]], [0.0, 8.0, 4.0, 4.0]),
        // east: UV 16,8..24,16
        ([[MAX, MIN, MIN], [MAX, MAX, MIN], [MAX, MAX, MAX], [MAX, MIN, MAX]], [8.0, 8.0, 12.0, 4.0]),
    ];
    for (corners, uv) in faces {
        let _ = draw.quad(sprite, corners, uv, tint);
    }
}

pub struct RobotRenderer;

impl EntityRenderer for RobotRenderer {
    fn submit(&self, entity: &EntityRenderState, draw: &mut dyn BlockEntityDrawContext) -> Result<(), String> {
        let view = SHOWN
            .lock()
            .ok()
            .and_then(|shown| shown.get(&entity.id).copied())
            .unwrap_or_default();
        let board = view.board();
        let texture = format!("{MOD}:entity/{}", board.robot_texture);

        draw.push();
        // The entity's feet are 0.25 below the 8x8x8 cube's centre.
        draw.translate([0.0, 0.25, 0.0]);
        draw.rotate_about([0.0, 1.0, 0.0], 180.0 - entity.yaw, [0.0; 3]);
        cube(draw, &texture, 0xFFFFFF);
        let look = view.look();
        if look.overlays {
            let light = draw.light();
            draw.set_light(FULL_BRIGHT);
            cube(draw, &format!("{MOD}:entity/overlay_side"), red_overlay_tint(look.red));
            cube(draw, &format!("{MOD}:entity/overlay_bottom"), 0xFFFFFF);
            draw.set_light(light);
        }
        draw.pop();
        Ok(())
    }
}

pub fn renderer() -> Arc<dyn EntityRenderer> {
    Arc::new(RobotRenderer)
}
