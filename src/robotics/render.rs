//! Client side of the robot: the cube BCCE's `RenderRobot` draws, from the synced `robot_view`
//! attachment. Strictly `RenderRobot`'s geometry, UVs, yaw (`180 - yaw`) and light: the 8x8x8 body
//! textured by the board, the red side overlay whose brightness is the continuous charge ratio, and
//! the cyan bottom overlay. Both overlays are hidden while asleep or at zero charge. Held items,
//! wearables and lasers are saved and synced for package 27, but BCCE's `RenderRobot` does not draw
//! them and neither do we.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use mod_api::*;

use super::core::{render_layers, CubeFace, RobotView, CUBE_FACES};
use super::entity::{MOD, VIEW};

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
    for CubeFace { corners, uv } in CUBE_FACES {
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
        let layers = render_layers(&view);

        draw.push();
        // The entity's feet are 0.25 below the 8x8x8 cube's centre.
        draw.translate([0.0, 0.25, 0.0]);
        draw.rotate_about([0.0, 1.0, 0.0], 180.0 - entity.yaw, [0.0; 3]);
        cube(draw, &format!("{MOD}:entity/{}", layers.body.texture), layers.body.tint);
        if let Some(red) = layers.red {
            let light = draw.light();
            draw.set_light(FULL_BRIGHT);
            cube(draw, &format!("{MOD}:entity/{}", red.texture), red.tint);
            if let Some(cyan) = layers.cyan {
                cube(draw, &format!("{MOD}:entity/{}", cyan.texture), cyan.tint);
            }
            draw.set_light(light);
        }
        draw.pop();
        Ok(())
    }
}

pub fn renderer() -> Arc<dyn EntityRenderer> {
    Arc::new(RobotRenderer)
}
