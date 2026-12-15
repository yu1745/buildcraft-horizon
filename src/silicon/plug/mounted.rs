//! 复用组装台的物品键、数据和拾取格式，补充装到管道后的行为。
use super::*;
use crate::{
    transport::plug::{Pipe, render},
    util,
};

pub struct Mounted(&'static SiliconPlug);
pub static GLASS: Mounted = Mounted(&LENS);
pub static PANEL: Mounted = Mounted(&FACADE);
pub static CLOCK: Mounted = Mounted(&TIMER);
pub static SENSOR: Mounted = Mounted(&LIGHT_SENSOR);

impl Pluggable for Mounted {
    fn id(&self) -> &'static str {
        self.0.id
    }
    fn item(&self) -> Option<ItemKey> {
        self.0.item()
    }
    fn register(&self, r: &mut dyn Registrar) {
        self.0.register(r);
        if self.0.kind == Kind::Facade {
            r.register_crafting_recipe_serializer("buildcraftsilicon:facade_swap", Swap);
        }
    }
    fn create_from(&self, s: &ItemStack) -> Compound {
        self.0.create_from(s)
    }
    fn pick(&self, d: &Compound) -> Option<ItemStack> {
        self.0.pick(d)
    }
    fn bounding_box(&self, s: usize) -> geom::Box16 {
        self.0.bounding_box(s)
    }
    fn blocking(&self) -> bool {
        self.0.blocking()
    }
    fn blocks(&self, d: &Compound) -> bool {
        self.blocking() && !(self.0.kind == Kind::Facade && hollow(d))
    }
    fn watches_neighbours(&self) -> bool {
        self.0.kind == Kind::Facade
    }
    fn can_place(&self, p: &Pipe<'_>, _: usize) -> bool {
        self.0.kind != Kind::Lens || p.kind().ends_with("_item")
    }
    fn valid_stack(&self, h: &dyn Host, stack: &ItemStack) -> bool {
        if self.0.kind != Kind::Facade {
            return true;
        }
        let d = self.create_from(stack);
        let Some(phases) = phases(&d) else {
            return false;
        };
        if labels(&d).is_none_or(|v| devices::logic::phase_index(&v, None).is_err()) {
            return false;
        }
        phases.iter().all(|phase| {
            let Some(state) = state(h, phase) else {
                return false;
            };
            let id = state.block().id(h);
            let path = id.split_once(':').map_or(id.as_str(), |v| v.1);
            devices::logic::material_path(path)
                && (path.ends_with("glass")
                    || path.ends_with("_leaves")
                    || h.block_states().is_solid_render(state) == Some(true))
                && h.block_states().has_block_entity(state) == Some(false)
                && h.state_outline(state)
                    .is_some_and(|boxes| boxes.as_slice() == [[0., 0., 0., 1., 1., 1.]])
        })
    }
    fn models(&self) -> &'static [&'static str] {
        match self.0.id {
            "buildcraftsilicon:lens" => &[
                "buildcraftsilicon:plugs/lens_frame",
                "buildcraftsilicon:plugs/filter_frame",
            ],
            "buildcraftsilicon:timer" => &["buildcraftsilicon:plugs/timer"],
            "buildcraftsilicon:daylight_sensor" => &["buildcraftsilicon:plugs/light_sensor"],
            _ => &[],
        }
    }
    fn draw_at(
        &self,
        draw: &mut dyn BlockEntityDrawContext,
        h: &dyn ClientHost,
        pos: util::Pos,
        side: usize,
        d: &Compound,
    ) {
        if self.0.kind == Kind::Facade {
            project(draw, h, pos, side, d)
        } else if self.0.kind == Kind::Lens {
            let lens = crate::transport::sim::lens::Lens::from_damage(util::int(d, "Damage"));
            render::draw_model(draw, h, self.models()[usize::from(lens.filter)], side);
            let tint = lens.colour.map_or(0xffffff, |i| {
                [
                    0xf9fffe, 0xf9801d, 0xc74ebd, 0x3ab3da, 0xfed83d, 0x80c71f, 0xf38baa, 0x474f52,
                    0x9d9d97, 0x169c9c, 0x8932b8, 0x3c44aa, 0x835432, 0x5e7c16, 0xb02e26, 0x1d1d21,
                ][i as usize]
            });
            let axis = [1, 1, 2, 2, 0, 0][side];
            let mut lo = [4.; 3];
            let mut hi = [12.; 3];
            lo[axis] = if side % 2 == 0 { 0.5 } else { 14.5 };
            hi[axis] = lo[axis] + 1.;
            let tex = if lens.colour.is_some() {
                "buildcraftsilicon:plugs/overlay_lens"
            } else {
                "minecraft:block/water_flow"
            };
            let _ = draw.cube(
                lo,
                hi,
                [Some(CubeFace::new(tex).with_uv([6., 6., 10., 10.])); 6],
                tint,
            );
        } else {
            render::draw_models(self, draw, h, side)
        }
    }
}
fn facade(d: &Compound) -> Option<&Compound> {
    match d.get(&"facade".into())? {
        Tag::Compound(f) => Some(f),
        _ => None,
    }
}
fn phases(d: &Compound) -> Option<&[Tag]> {
    match facade(d)?.get(&"states".into())? {
        Tag::List(v) if (1..=17).contains(&v.len()) => Some(v),
        _ => None,
    }
}
fn hollow(d: &Compound) -> bool {
    facade(d).is_some_and(|f| util::byte(f, "isHollow") != 0)
}
fn state(h: &dyn Host, phase: &Tag) -> Option<BlockState> {
    let Tag::Compound(p) = phase else { return None };
    let Tag::Compound(s) = p.get(&"state".into())? else {
        return None;
    };
    let mut name = util::text(s, "Name")?;
    if let Some(Tag::Compound(properties)) = s.get(&"Properties".into()) {
        let mut pairs = Vec::new();
        for (k, v) in properties {
            let Tag::String(v) = v else { return None };
            pairs.push(format!("{}={}", k.to_string_lossy(), v.to_string_lossy()))
        }
        if !pairs.is_empty() {
            name.push_str(&format!("[{}]", pairs.join(",")))
        }
    }
    h.block_state_id(&name)
}
fn swap(grid: &CraftingGrid) -> Option<ItemStack> {
    let mut slots = grid.cells.iter().flatten();
    let item = slots.next()?;
    if item.item() != FACADE.item()? {
        return None;
    }
    let mut d = FACADE.create_from(item);
    phases(&d)?;
    let next = devices::logic::swap_hollow(1 + slots.count(), hollow(&d))?;
    let Tag::Compound(f) = d.get_mut(&"facade".into())? else {
        return None;
    };
    util::put(f, "isHollow", Tag::Byte(next as i8));
    FACADE.pick(&d)
}
struct Swap;
impl CraftingRecipeKind for Swap {
    type Value = String;
    fn codec(&self) -> Option<CraftingRecipeCodec<String>> {
        Some(CraftingRecipeCodec::wire())
    }
    fn decode(&self, j: &str) -> Result<String, String> {
        Ok(j.to_owned())
    }
    fn write(&self, j: &String) -> Result<String, String> {
        Ok(j.clone())
    }
    fn matches(&self, _: &String, g: CraftingGrid) -> bool {
        swap(&g).is_some()
    }
    fn assemble(&self, _: &String, g: CraftingGrid) -> Option<ItemStack> {
        swap(&g)
    }
}
fn project(
    draw: &mut dyn BlockEntityDrawContext,
    h: &dyn ClientHost,
    pos: util::Pos,
    side: usize,
    d: &Compound,
) {
    let Some(v) = phases(d) else { return };
    let selected = (util::int(d, "activeState").max(0) as usize).min(v.len() - 1);
    let Some(block) = state(h, &v[selected]) else {
        return;
    };
    let Some(sprites) = h.block_sprites(&[block]).into_iter().next().flatten() else {
        return;
    };
    let level = h.local_player().and_then(|p| p.level(h));
    let own = draw.light();
    let axis = [1, 1, 2, 2, 0, 0][side];
    let [a, b] = [(1, 2), (0, 2), (0, 1)].map(|(x, y)| [x, y])[axis];
    let pieces: &[[f32; 4]] = if hollow(d) {
        &[
            [0., 0., 0.25, 1.],
            [0.75, 0., 1., 1.],
            [0.25, 0., 0.75, 0.25],
            [0.25, 0.75, 0.75, 1.],
        ]
    } else {
        &[[0., 0., 1., 1.]]
    };
    for &[x, y, u, w] in pieces {
        let mut lo = [0.; 3];
        let mut hi = [1.; 3];
        lo[a] = x;
        lo[b] = y;
        hi[a] = u;
        hi[b] = w;
        if side % 2 == 0 {
            hi[axis] = 0.125
        } else {
            lo[axis] = 0.875
        }
        for dir in 0..6 {
            let normal = [1, 1, 2, 2, 0, 0][dir];
            let mut l = lo;
            let mut r = hi;
            if dir % 2 == 0 {
                r[normal] = l[normal]
            } else {
                l[normal] = r[normal]
            }
            let front = std::array::from_fn(|i| pos[i] + util::NORMAL[dir][i]);
            let light = level.and_then(|lev| {
                Some(
                    ((lev.brightness(h, LightLayer::Sky, front)? as u32) << 4)
                        | ((lev.brightness(h, LightLayer::Block, front)? as u32) << 12),
                )
            });
            draw.set_light(light.unwrap_or(own));
            for face in &sprites.sides[dir] {
                if let Some((corners, uv)) = face.quad_on(Direction::ALL[dir], l, r) {
                    let tint = if face.tint_index >= 0 {
                        h.block_tint_color(block, face.tint_index, pos)
                            .unwrap_or(0xffffff)
                    } else {
                        0xffffff
                    };
                    let alpha = if face.texture.ends_with("glass") {
                        0x33000000
                    } else {
                        0xff000000
                    };
                    draw.quad(&face.texture, corners, uv, (tint & 0xffffff) | alpha);
                }
            }
        }
    }
    draw.set_light(own);
}

fn labels(d: &Compound) -> Option<Vec<Option<u8>>> {
    phases(d)?
        .iter()
        .map(|p| {
            let Tag::Compound(p) = p else { return None };
            match util::text(p, "activeColour") {
                None => Some(None),
                Some(key) => crate::core::items::DYES
                    .iter()
                    .position(|x| x.eq_ignore_ascii_case(&key))
                    .map(|n| Some(n as u8)),
            }
        })
        .collect()
}
pub fn paint(h: &dyn Host, d: &mut Compound, dye: Option<usize>) -> Option<()> {
    let colours = labels(d)?;
    let at = usize::try_from(util::int(d, "activeState")).ok()?;
    let selected = devices::logic::phase_index(&colours, dye.map(|x| x as u8)).ok()?;
    if let Some(i) = selected
        && i != at
        && colours.len() > 1
    {
        util::put(d, "activeState", Tag::Int(i as i32));
        return Some(());
    }
    let old = state(h, phases(d)?.get(at)?)?;
    let next = crate::core::paint::recolored_state(h, old, dye)?;
    let Tag::Compound(f) = d.get_mut(&"facade".into())? else {
        return None;
    };
    let Tag::List(v) = f.get_mut(&"states".into())? else {
        return None;
    };
    let Tag::Compound(p) = v.get_mut(at)? else {
        return None;
    };
    let Tag::Compound(tag) = p.get_mut(&"state".into())? else {
        return None;
    };
    util::put(tag, "Name", Tag::String(next.block().id(h).as_str().into()));
    Some(())
}
