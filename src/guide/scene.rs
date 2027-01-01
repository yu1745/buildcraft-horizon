//! 可旋转的立体图。方块、编号和朝向来自 `scenes.tsv`，第一次画到时解析方块状态。
use super::book::Scene as Source;
use mod_api::{item::containers::ModBlockEntityFields, *};
use std::collections::BTreeMap;

type Point = [f32; 3];
const COLORS: [u32; 6] = [0xf2b33d, 0x55d7f0, 0x8fd14f, 0xf07ab0, 0xb08cff, 0xff8a5c];

fn colour(number: u32) -> u32 {
    COLORS[(number.max(1) as usize - 1) % COLORS.len()]
}

struct Projection {
    right: Point,
    down: Point,
    depth: Point,
}
impl Projection {
    fn new(yaw: f32, pitch: f32) -> Self {
        let (sin, cos) = yaw.to_radians().sin_cos();
        let (tilt, level) = pitch.to_radians().sin_cos();
        Self {
            right: [-cos, 0., -sin],
            down: [tilt * sin, -level, -tilt * cos],
            depth: [level * sin, tilt, -level * cos],
        }
    }
    fn project(&self, point: Point) -> Point {
        [self.right, self.down, self.depth]
            .map(|axis| axis[0] * point[0] + axis[1] * point[1] + axis[2] * point[2])
    }
    fn inverse(&self, point: Point) -> Point {
        std::array::from_fn(|i| {
            self.right[i] * point[0] + self.down[i] * point[1] + self.depth[i] * point[2]
        })
    }
}

/// 屏幕场景不画流体，用颜色接近的方块代替，悬停仍显示流体名。
fn drawn_as(id: &str) -> Option<&'static str> {
    match id {
        "minecraft:water" => Some("minecraft:light_blue_stained_glass"),
        "minecraft:lava" => Some("minecraft:magma_block"),
        _ => None,
    }
}

/// 场景方块在游戏里的状态。写法有误或方块不存在时为空。
pub fn resolve(host: &dyn ClientHost, state: &str) -> Option<BlockState> {
    let id = state.split('[').next().unwrap_or_default();
    host.block_state_id(drawn_as(id).unwrap_or(state))
}

pub struct Model {
    scene: Scene,
    /// 编号、范围的两角和说明。
    notes: Vec<(u32, Point, Point, &'static str)>,
    labels: Vec<([i32; 3], &'static str)>,
    home: SceneView,
    view: SceneView,
    zoom: f32,
}
impl Model {
    pub fn new(host: &dyn ClientHost, source: &Source, size: [f32; 2]) -> Option<Self> {
        let mut scene = Scene::new(Vec::new());
        let mut labels = Vec::new();
        let mut states = BTreeMap::new();
        let projection = Projection::new(source.yaw, source.pitch);
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for &(pos, text) in &source.blocks {
            let Some(state) = *states.entry(text).or_insert_with(|| resolve(host, text)) else {
                continue;
            };
            let id = text.split('[').next().unwrap_or_default();
            // 箱子没有自己的方块模型，由方块实体渲染器绘制。
            let entity = (id == "minecraft:chest")
                .then(|| Identifier::parse(id).ok())
                .flatten()
                .map(|id| {
                    SceneBlockEntity::new(
                        id,
                        ModBlockEntityFields {
                            nbt: Compound::new(),
                            items: Vec::new(),
                            data: Vec::new(),
                        },
                    )
                });
            scene.blocks.push(SceneBlock::new(pos, state, entity));
            labels.push((pos, id));
            let center = projection.project(pos.map(|v| v as f32 + 0.5));
            for axis in 0..3 {
                min[axis] = min[axis].min(center[axis]);
                max[axis] = max[axis].max(center[axis]);
            }
        }
        if scene.blocks.is_empty() {
            return None;
        }
        let center = projection.inverse(std::array::from_fn(|i| (min[i] + max[i]) * 0.5));
        let extent = |axis: usize, vector: Point| {
            max[axis] - min[axis] + vector.into_iter().map(f32::abs).sum::<f32>()
        };
        let scale = ((size[0] - 12.) / extent(0, projection.right))
            .min((size[1] - 12.) / extent(1, projection.down))
            .min(30.);
        let view = SceneView::new(center, source.yaw, source.pitch, scale);
        let notes = (1..)
            .zip(&source.notes)
            .map(|(number, note)| (number, note.from, note.to, note.text))
            .collect();
        Some(Self {
            scene,
            notes,
            labels,
            home: view,
            view,
            zoom: 1.,
        })
    }
    /// 靠近观察者的一面跟随指针转动。
    pub fn rotate(&mut self, delta: [f32; 2]) {
        self.view.yaw = (self.view.yaw + delta[0]).rem_euclid(360.);
        self.view.pitch = (self.view.pitch + delta[1]).clamp(-89., 89.);
    }
    pub fn pan(&mut self, delta: [f32; 2]) {
        let basis = Projection::new(self.view.yaw, self.view.pitch);
        let offset = basis.inverse([delta[0], delta[1], 0.]);
        for (center, movement) in self.view.center.iter_mut().zip(offset) {
            *center -= movement / (self.view.scale * self.zoom);
        }
    }
    pub fn zoom(&mut self, delta: f32) {
        self.zoom = (self.zoom * 1.2_f32.powf(delta)).clamp(0.35, 4.);
    }
    pub fn reset(&mut self) {
        self.view = self.home;
        self.zoom = 1.;
    }
    /// 朝向、中心和缩放，供 F4 诊断核对拖动和复位。
    pub fn pose(&self) -> String {
        let [x, y, z] = self.view.center;
        format!(
            "{:.0}/{:.0}/{:.2}/{x:.1},{y:.1},{z:.1}",
            self.view.yaw, self.view.pitch, self.zoom
        )
    }
    fn tooltip(
        &self,
        host: &dyn ClientHost,
        point: Point,
        projection: &Projection,
    ) -> Option<Vec<String>> {
        let offset = projection.inverse(point);
        let origin: Point = std::array::from_fn(|i| self.view.center[i] + offset[i]);
        // 指针射线进入方框的深度，越大越靠近观察者。
        let enter = |min: Point, max: Point| {
            let (mut near, mut far) = (f32::INFINITY, f32::NEG_INFINITY);
            for axis in 0..3 {
                let ray = projection.depth[axis];
                if ray.abs() < 0.00001 {
                    if origin[axis] < min[axis] || origin[axis] > max[axis] {
                        return None;
                    }
                    continue;
                }
                let start = (min[axis] - origin[axis]) / ray;
                let end = (max[axis] - origin[axis]) / ray;
                near = near.min(start.max(end));
                far = far.max(start.min(end));
            }
            (near >= far).then_some(near)
        };
        let block = self
            .labels
            .iter()
            .filter_map(|(pos, id)| {
                let min = pos.map(|v| v as f32);
                Some((enter(min, min.map(|v| v + 1.))?, *id))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0));
        // 前面没有其他方块挡住时才算指着编号。
        let note = self
            .notes
            .iter()
            .filter_map(|n| Some((enter(n.1, n.2)?, n)))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .filter(|(depth, _)| block.is_none_or(|(front, _)| *depth + 0.6 >= front))
            .map(|(_, n)| format!("{}. {}", n.0, n.3));
        let name = block.and_then(|(_, id)| {
            Identifier::parse(id)
                .ok()
                .and_then(|id| host.item_key(&id))
                .and_then(|key| ItemStack::new(key, 1))
                .map(|stack| host.hover_name(&stack))
                .or_else(|| host.translate(&format!("block.{}", id.replace(':', "."))))
        });
        let lines: Vec<_> = name.into_iter().chain(note).collect();
        (!lines.is_empty()).then_some(lines)
    }
    pub fn draw(
        &self,
        host: &dyn ClientHost,
        d: &mut dyn DrawContext,
        [left, top, width, height]: [f32; 4],
        mouse: Option<[f32; 2]>,
    ) -> Option<Vec<String>> {
        let rect = [left, top, left + width, top + height];
        let mut view = self.view;
        view.scale *= self.zoom;
        let projection = Projection::new(view.yaw, view.pitch);
        d.draw_scene(rect, &self.scene, view).ok()?;
        let mut lines = Vec::new();
        for (number, from, to, _) in &self.notes {
            for axis in 0..3 {
                for mask in (0..8).filter(|mask| mask & (1 << axis) == 0) {
                    let start: Point = std::array::from_fn(|bit| {
                        if mask & (1 << bit) == 0 {
                            from[bit]
                        } else {
                            to[bit]
                        }
                    });
                    let mut end = start;
                    end[axis] = to[axis];
                    lines.push(SceneOverlay::line(
                        start,
                        end,
                        1.,
                        0xdd000000 | colour(*number),
                        SceneDepth::ThroughWalls,
                    ));
                }
            }
        }
        if !lines.is_empty() {
            let _ = d.draw_scene_with_overlays(rect, &Scene::new(vec![]), view, &lines);
        }
        for (number, from, to, _) in &self.notes {
            let center: Point =
                std::array::from_fn(|i| (from[i] + to[i]) * 0.5 - view.center[i]);
            let [x, y, _] = projection.project(center);
            let at = [
                (left + width * 0.5 + x * view.scale - 4.).round(),
                (top + height * 0.5 + y * view.scale - 5.).round(),
            ];
            // 平移和缩放可能把编号带出画面。
            if (left..left + width - 9.).contains(&at[0])
                && (top..top + height - 10.).contains(&at[1])
            {
                badge(d, *number, at);
            }
        }
        let [x, y] = mouse?;
        self.tooltip(
            host,
            [
                (x - left - width * 0.5) / view.scale,
                (y - top - height * 0.5) / view.scale,
                0.,
            ],
            &projection,
        )
    }
}

pub fn badge(d: &mut dyn DrawContext, number: u32, [x, y]: [f32; 2]) {
    let text = number.to_string();
    let width = d.text_width(&text) + 3.;
    d.fill([x - 1., y - 1., width + 2., 12.], 0xff101317);
    d.fill([x, y, width, 10.], 0xff000000 | colour(number));
    d.text(&text, [x + 2., y + 1.], 0xff101317, false);
}
