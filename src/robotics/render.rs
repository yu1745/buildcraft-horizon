//! Client side of the robot: the cube BCCE's `RenderRobot` draws, from the synced `robot_view`
//! attachment. Strictly `RenderRobot`'s geometry, UVs, yaw (`180 - yaw`) and light: the 8x8x8 body
//! textured by the board, the red side overlay whose brightness is the continuous charge ratio, and
//! the cyan bottom overlay. Both overlays are hidden while asleep or at zero charge. Held items,
//! wearables and lasers are saved and synced for package 27, but BCCE's `RenderRobot` does not draw
//! them and neither do we.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use mod_api::*;

use super::core::{BOARDS, RobotView, StationKey, render_layers};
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
    GROUPS.lock().unwrap().clear();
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
    GROUPS.lock().unwrap().clear();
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
    update_parked(host, &rows);
    if let Ok(mut shown) = SHOWN.lock() {
        shown.retain(|id, _| seen.contains(id));
        for (id, view) in rows {
            shown.insert(id, view);
        }
    }
}

pub struct RobotRenderer;

impl EntityRenderer for RobotRenderer {
    fn submit(
        &self,
        entity: &EntityRenderState,
        draw: &mut dyn BlockEntityDrawContext,
    ) -> Result<(), String> {
        let view = SHOWN
            .lock()
            .ok()
            .and_then(|shown| shown.get(&entity.id).copied())
            .unwrap_or_default();
        if view.docked && !GROUPS.lock().unwrap().is_empty() {
            return Ok(());
        }
        let layers = render_layers(&view);

        let models = MODELS.lock().unwrap();
        let indices = [
            usize::from(view.board_index),
            BOARDS.len(),
            BOARDS.len() + 1,
        ];
        draw.rotate_about([0.0, 1.0, 0.0], 180.0 - entity.yaw, [0.0; 3]);
        for (index, layer) in indices
            .into_iter()
            .zip([Some(layers.body), layers.red, layers.cyan])
        {
            if let (Some(Some(model)), Some(layer)) = (models.get(index), layer) {
                let _ = draw.model(*model, 0xff000000 | layer.tint);
            }
        }
        Ok(())
    }
}

pub fn renderer() -> Arc<dyn EntityRenderer> {
    Arc::new(RobotRenderer)
}

// 停站位置由站面确定。按模型保留实例，只有灯光、姿态或附件改变才重写。
// 保留组分配或提交失败时，改用同一批实例即时绘制。
struct Parked {
    group: Option<InstanceGroupRef>,
    model: ModelRef,
    capacity: usize,
    instances: Vec<ModelInstance>,
}
static GROUPS: LazyLock<Mutex<HashMap<usize, Parked>>> = LazyLock::new(Default::default);

fn update_parked(host: &dyn ClientHost, rows: &[(u32, RobotView)]) {
    let mut groups = GROUPS.lock().unwrap();
    let mut batches: HashMap<usize, Vec<ModelInstance>> = HashMap::new();
    if let Some(level) = host.local_player().and_then(|p| p.level(host)) {
        for (_, view) in rows.iter().filter(|(_, v)| v.docked) {
            let key = StationKey {
                pos: view.dock_pos,
                side: view.dock_side,
            };
            let Some(mut feet) = super::entity::station_center(key) else {
                continue;
            };
            feet[1] -= 0.25;
            let block = feet.map(|v| v.floor() as i32);
            let light = |layer| {
                level
                    .brightness(host, layer, block)
                    .unwrap_or(0)
                    .clamp(0, 15) as u8
            };
            let ambient =
                LightCoords::new(light(LightLayer::Block), light(LightLayer::Sky)).unwrap();
            let (s, c) = (180. - view.aim_yaw).to_radians().sin_cos();
            let pose = [c, 0., s, 0., 0., 1., 0., 0., -s, 0., c, 0.];
            let layers = render_layers(view);
            let indices = [
                usize::from(view.board_index),
                BOARDS.len(),
                BOARDS.len() + 1,
            ];
            for (index, layer) in
                indices
                    .into_iter()
                    .zip([Some(layers.body), layers.red, layers.cyan])
            {
                let Some(layer) = layer else { continue };
                let light = if layer.full_bright {
                    LightCoords::new(15, 15).unwrap()
                } else {
                    ambient
                };
                batches.entry(index).or_default().push(ModelInstance::new(
                    feet,
                    pose,
                    0xff000000 | layer.tint,
                    light,
                    Overlay::NONE,
                ));
            }
        }
    }
    groups.retain(|i, g| {
        if batches.get(i).is_some_and(|b| b.len() <= g.capacity) {
            return true;
        }
        if let Some(group) = g.group {
            let _ = group.destroy(host);
        }
        false
    });
    let models = MODELS.lock().unwrap();
    for (index, batch) in batches {
        let Some(model) = models.get(index).copied().flatten() else {
            continue;
        };
        let g = groups.entry(index).or_insert_with(|| {
            let capacity = batch.len().next_power_of_two();
            Parked {
                model,
                group: host
                    .instance_groups()
                    .create_group(model, capacity as u32)
                    .ok(),
                capacity,
                instances: Vec::new(),
            }
        });
        if g.instances != batch {
            if let Some(group) = g.group
                && (group.write(host, 0, &batch).is_err()
                    || (batch.len() < g.instances.len()
                        && group.set_len(host, batch.len() as u32).is_err()))
            {
                let _ = group.destroy(host);
                g.group = None;
            }
            g.instances = batch;
        }
    }
}

pub fn draw(event: &mut SubmitCustomGeometryEvent<'_>) {
    for g in GROUPS.lock().unwrap().values() {
        if g.group
            .is_none_or(|group| event.draw.draw_instance_group(group).is_err())
        {
            let _ = event.draw.draw_model_instances(g.model, &g.instances);
        }
    }
}
