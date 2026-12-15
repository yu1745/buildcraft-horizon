//! Sable 的 selector、属性与质量覆盖。动态质量只在查询时计算。
#[allow(dead_code)]
#[path = "../models/json.rs"]
mod json;
use json::Json;
use std::{collections::BTreeMap, sync::LazyLock};

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Properties {
    pub mass: f64,
    pub volume: f64,
    pub friction: f64,
    pub restitution: f64,
    pub fragile: bool,
    pub inertia: Option<[f64; 3]>,
}
struct Profile {
    priority: f64,
    base: Properties,
    masses: BTreeMap<String, f64>,
}
fn number(value: &Json) -> Option<f64> {
    match value {
        Json::Number(n) if n.is_finite() => Some(*n),
        _ => None,
    }
}
fn profile(entry: &Json) -> Option<Profile> {
    let p = entry.get("properties")?;
    let n = |key| number(p.get(key)?);
    let inertia = match p.get("sable:inertia") {
        Some(i) => {
            let [x, y, z] = i.array()? else { return None };
            Some([number(x)?, number(y)?, number(z)?])
        }
        None => None,
    };
    let Json::Bool(fragile) = p.get("sable:fragile")? else {
        return None;
    };
    let base = Properties {
        mass: n("sable:mass")?,
        volume: n("sable:volume")?,
        friction: n("sable:friction")?,
        restitution: n("sable:restitution")?,
        fragile: *fragile,
        inertia,
    };
    let mut masses = BTreeMap::new();
    if let Some(overrides) = entry.get("overrides") {
        for (key, value) in overrides.object()? {
            masses.insert(key.clone(), number(value.get("sable:mass")?)?);
        }
    }
    Some(Profile {
        priority: number(entry.get("priority")?)?,
        base,
        masses,
    })
}
static PROFILES: LazyLock<BTreeMap<String, Profile>> = LazyLock::new(|| {
    let mut index = BTreeMap::<String, Profile>::new();
    if let Ok(Json::Array(entries)) = json::parse(include_str!("physics.json")) {
        for entry in entries {
            if let Some(id) = entry.get("selector").and_then(Json::string)
                && let Some(p) = profile(&entry)
                && index.get(id).is_none_or(|old| p.priority >= old.priority)
            {
                index.insert(id.into(), p);
            }
        }
    }
    index
});
pub fn lookup(id: &str, state: &str) -> Option<Properties> {
    let p = PROFILES.get(id)?;
    let mut out = p.base;
    if let Some(mass) = p.masses.get(state) {
        out.mass = *mass;
    }
    Some(out)
}
pub fn contents(amount: u64, capacity: u64, density: i32, volume: f64) -> f64 {
    if capacity == 0 || !volume.is_finite() || volume <= 0. {
        return 0.;
    }
    (amount as f64 / capacity as f64).min(1.)
        * volume
        * if density <= 0 {
            0.02
        } else {
            (density as f64 / 1000.).min(8.)
        }
}
fn step(load: f64, unit: f64, previous: Option<u8>) -> u8 {
    if load <= 0. || !load.is_finite() {
        return 0;
    }
    let n = (load / unit).min(20.);
    previous
        .filter(|&p| p <= 20 && (n - p as f64).abs() < 0.70)
        .unwrap_or(n.round() as u8)
}
pub fn tank(amount: u64, capacity: u64, density: i32, previous: Option<u8>) -> u8 {
    step(contents(amount, capacity, density, 0.45), 0.10, previous)
}
pub fn pipe(
    kind: &str,
    arms: u32,
    plugs: usize,
    covers: usize,
    wires: usize,
    fluid: f64,
    previous: Option<u8>,
) -> u8 {
    let dry = if kind.starts_with("diamond_wood_") {
        0.15
    } else {
        match kind.split('_').next() {
            Some("structure" | "wood") => 0.10,
            Some("gold") => 0.30,
            Some("iron" | "diamond") => 0.25,
            Some("obsidian") => 0.35,
            _ => 0.20,
        }
    };
    let plugs = plugs.min(6);
    let mass = dry * (0.5 + 0.25 * arms.min(6) as f64)
        + 0.05 * (plugs + covers.min(plugs)) as f64
        + 0.01 * wires.min(8) as f64
        + fluid.max(0.);
    step(mass - 0.10, 0.05, previous)
}

#[test]
fn profiles_and_overrides() {
    assert_eq!(PROFILES.len(), 35);
    let engine = lookup("buildcraftcore:engine", "type=stone").unwrap();
    assert_eq!((engine.mass, engine.inertia), (1.5, Some([0.1; 3])));
    assert_eq!(
        lookup("buildcraftcore:engine", "type=wood").unwrap().mass,
        0.5
    );
    assert_eq!(
        lookup("buildcraftfactory:tank", "bc_physics_mass=20")
            .unwrap()
            .mass,
        2.5
    );
    assert_eq!(
        lookup("buildcrafttransport:pipe_holder", "bc_physics_mass=3")
            .unwrap()
            .mass,
        0.25
    );
    assert!(lookup("minecraft:stone", "").is_none());
}
#[test]
fn geometry_density_and_hysteresis() {
    assert_eq!(pipe("forestry_propolis", 2, 0, 0, 0, 0., None), 2);
    assert_eq!(pipe("diamond_wood_item", 2, 3, 1, 5, 0., None), 6);
    assert_eq!(tank(16000, 16000, 1000, None), 5);
    assert_eq!(tank(16000, 16000, 1000, Some(4)), 4);
    assert_eq!(tank(0, 16000, 1000, Some(1)), 0);
    assert_eq!(tank(16000, 16000, -10, None), 0);
    assert_eq!(tank(16000, 16000, 9000, None), 20);
}
