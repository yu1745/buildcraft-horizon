//! Writing evaluated variable models as vanilla block models, for the offline route.
//! Host independent.

use std::collections::BTreeSet;

// `super`, not `crate`: the tests and tools/bake_bcmodels compile these files from different
// crate roots, but always as siblings.
use super::json::Json;
use super::varmodel::{DIRECTIONS, Quad, face_corners, facing};

pub struct Baked {
    pub elements: Vec<Json>,
    /// The textures the elements name, for the caller to check they exist.
    pub textures: BTreeSet<String>,
    /// The model's `textures` entries, in order: `#t0` is the first texture used.
    pub references: Vec<(String, String)>,
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.005
}

/// One element per part: a part is a box whose faces are the quads on its surface. Only
/// parts that are still boxes once the rules ran (quarter turns) can be written, and a face
/// drawn from inside cannot. `sprite_of` names the texture for a quad's sprite and colour:
/// a block model has no per-quad colour, so a coloured quad needs its own texture.
pub fn elements(
    groups: &[Vec<Quad>],
    sprite_of: &dyn Fn(&str, u32) -> Option<String>,
) -> Result<Baked, String> {
    let mut baked = Baked {
        elements: Vec::new(),
        textures: BTreeSet::new(),
        references: Vec::new(),
    };
    for group in groups {
        let Some(first) = group.first() else {
            continue;
        };
        let mut from = [f32::MAX; 3];
        let mut to = [f32::MIN; 3];
        for quad in group {
            for corner in quad.corners {
                for axis in 0..3 {
                    from[axis] = from[axis].min(corner[axis]);
                    to[axis] = to[axis].max(corner[axis]);
                }
            }
        }
        let mut faces: Vec<(String, Json)> = Vec::new();
        for quad in group {
            let face = facing(&quad.corners).ok_or("a quad with no facing")?;
            let axis = match face {
                0 | 1 => 1,
                2 | 3 => 2,
                _ => 0,
            };
            let plane = if face % 2 == 1 { to[axis] } else { from[axis] };
            if !quad
                .corners
                .iter()
                .all(|corner| close(corner[axis], plane))
            {
                return Err("a face drawn from inside a part cannot be a block model face".into());
            }
            let order = face_corners(from, to, face);
            let start = (0..4)
                .find(|vertex| {
                    order[*vertex]
                        .iter()
                        .zip(quad.corners[0].iter())
                        .all(|(a, b)| close(*a, *b))
                })
                .ok_or("a quad that is not on its box's face")?;
            let texture = sprite_of(&quad.sprite, quad.colour)
                .ok_or_else(|| format!("no texture for {} in {:06x}", quad.sprite, quad.colour))?;
            baked.textures.insert(texture.clone());
            let reference = match baked.references.iter().find(|(_, known)| *known == texture) {
                Some((reference, _)) => reference.clone(),
                None => {
                    let reference = format!("#t{}", baked.references.len());
                    baked.references.push((reference.clone(), texture.clone()));
                    reference
                }
            };
            let mut face_json: Vec<(String, Json)> = vec![
                (
                    "uv".to_owned(),
                    Json::Array(quad.uv.iter().map(|value| Json::Number(f64::from(*value))).collect()),
                ),
                ("texture".to_owned(), Json::String(reference)),
            ];
            if start != 0 {
                // The quad's vertex 0 is the box face's corner `start`; the game's face baker
                // gives vertex `n` the UV corner `n + rotation`, and ours always its own.
                face_json.push((
                    "rotation".to_owned(),
                    Json::Number((((4 - start) % 4) * 90) as f64),
                ));
            }
            if quad.light > 0 {
                face_json.push(("light_emission".to_owned(), Json::Number(f64::from(quad.light))));
            }
            faces.push((DIRECTIONS[face].to_owned(), Json::Object(face_json)));
        }
        let round = |value: f32| Json::Number((f64::from(value) * 1000.0).round() / 1000.0);
        baked.elements.push(Json::Object(vec![
            (
                "from".to_owned(),
                Json::Array(from.iter().map(|value| round(*value)).collect()),
            ),
            (
                "to".to_owned(),
                Json::Array(to.iter().map(|value| round(*value)).collect()),
            ),
            (
                "shade".to_owned(),
                Json::Bool(first.shade),
            ),
            ("faces".to_owned(), Json::Object(faces)),
        ]));
    }
    Ok(baked)
}
