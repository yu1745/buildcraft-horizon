//! Client side of the robot: the cube BCCE's `RenderRobot` draws, from the synced `robot_view`
//! attachment. Strictly `RenderRobot`'s geometry, UVs, yaw (`180 - yaw`) and light: the 8x8x8 body
//! textured by the board, the red side overlay whose brightness is the continuous charge ratio, and
//! the cyan bottom overlay. Both overlays are hidden while asleep or at zero charge. Held items,
//! wearables and lasers are saved and synced for package 27, but BCCE's `RenderRobot` does not draw
//! them and neither do we.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use mod_api::*;

use super::core::{BOARDS, RobotView, red_overlay_tint};
use super::entity::{MOD, VIEW};

// 模型顶点以脚为原点，在资源加载时一次烘焙。覆盖层由模型提供 15 级自发光。
static MODELS: Mutex<Vec<Option<ModelRef>>> = Mutex::new(Vec::new());

fn textures() -> impl Iterator<Item = &'static str> {
    BOARDS
        .iter()
        .map(|b| b.robot_texture)
        .chain(["overlay_side", "overlay_bottom"])
}
pub fn forms(forms: &mut Vec<StandaloneModelForm>) {
    forms.extend(textures().map(|t| StandaloneModelForm::Combined {
        id: format!("{MOD}:live/{t}"),
        parts: vec![format!("{MOD}:entity/{t}")],
    }));
}
pub fn baked(host: &mut dyn ClientHost) {
    let models = textures()
        .map(|t| {
            Identifier::parse(&format!("{MOD}:live/{t}"))
                .ok()
                .and_then(|id| host.render_assets().model(&id).ok())
        })
        .collect();
    *MODELS.lock().unwrap() = models;
}

/// What the client knows of each robot this tick, by network entity id. Updated once per client
/// tick from the synced views; the renderer reads one entry, never cloning the map.
static SHOWN: LazyLock<Mutex<HashMap<u32, RobotView>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn reset() {
    if let Ok(mut shown) = SHOWN.lock() {
        shown.clear();
    }
}

pub fn client_tick(host: &mut dyn ClientHost) {
    let Ok(query) = host.query(&VIEW) else {
        return;
    };
    let mut rows = HashMap::new();
    for row in query.iter().flatten() {
        let AttachmentHolder::Entity(entity) = row.holder else {
            continue;
        };
        let Some(view) = RobotView::decode(&row.value) else {
            continue;
        };
        rows.insert(entity.id(), view);
    }
    if let Ok(mut shown) = SHOWN.lock() {
        *shown = rows;
    }
}

thread_local! {
    static SUBMITS: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

pub fn trace_submits(start: bool) -> Option<u32> {
    SUBMITS.replace(start.then_some(0))
}

pub struct RobotRenderer;

impl EntityRenderer for RobotRenderer {
    fn submit(
        &self,
        entity: &EntityRenderState,
        draw: &mut dyn BlockEntityDrawContext,
    ) -> Result<(), String> {
        if let Some(count) = SUBMITS.get() {
            SUBMITS.set(Some(count + 1));
        }
        let Some(view) = SHOWN
            .lock()
            .ok()
            .and_then(|shown| shown.get(&entity.id).copied())
        else {
            return Ok(());
        };
        if view.docked {
            return Ok(());
        }
        let look = view.look();
        draw_robot(
            draw,
            view.board_index,
            entity.yaw,
            look.overlays.then_some(look.red),
        );
        Ok(())
    }
}

fn draw_robot(draw: &mut dyn BlockEntityDrawContext, board: u8, yaw: f32, red: Option<u8>) {
    let models = MODELS.lock().unwrap();
    let indices = [usize::from(board), BOARDS.len(), BOARDS.len() + 1];
    draw.rotate_about([0.0, 1.0, 0.0], 180.0 - yaw, [0.0; 3]);
    for (index, layer) in indices.into_iter().zip([
        Some(0xffffff),
        red.map(red_overlay_tint),
        red.map(|_| 0xffffff),
    ]) {
        if let (Some(Some(model)), Some(layer)) = (models.get(index), layer) {
            let _ = draw.model(*model, 0xff000000 | layer);
        }
    }
}

pub fn renderer() -> Arc<dyn EntityRenderer> {
    Arc::new(RobotRenderer)
}

// 停站的机身与灯条跟随插件一起提交，由管道的 keep 保留至外观或亮度变化。
// 服务端只发送显示所需的板索引、偏航和量化亮度，不能据此恢复机器人或电池。
pub fn parked(draw: &mut dyn BlockEntityDrawContext, side: usize, data: &Compound) {
    let Some(Tag::IntArray(values)) = data.get(&"robotLook".into()) else {
        return;
    };
    let &[board, yaw, red] = values.as_slice() else {
        return;
    };
    let mut origin = crate::util::NORMAL[side].map(|d| 0.5 + 0.5 * d as f32);
    origin[1] -= 0.25;
    draw.push();
    draw.translate(origin);
    draw_robot(
        draw,
        board as u8,
        f32::from_bits(yaw as u32),
        u8::try_from(red).ok(),
    );
    draw.pop();
}
