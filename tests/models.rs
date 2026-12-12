//! Host tests of the expression interpreter, the variable model evaluator and the offline
//! bake, against BuildCraft's own model files (copied to `fixtures/`, MPL-2.0).

#[path = "../src/models/expr.rs"]
mod expr;
#[path = "../src/models/json.rs"]
mod json;
#[path = "../src/models/varmodel.rs"]
mod varmodel;
#[path = "../src/models/bake.rs"]
mod bake;

use std::collections::BTreeMap;
use std::time::Instant;

use expr::{EnumType, Expr, Scope, Value, FACING};
use json::Json;
use varmodel::{Instance, NORMALS};

const GATE: &str = include_str!("../src/models/fixtures/gate.json");
const LENS: &str = include_str!("../src/models/fixtures/lens.json");
const FILTER: &str = include_str!("../src/models/fixtures/filter.json");
const DISTILLER: &str = include_str!("../src/models/fixtures/distiller.json");
const PULSAR: &str = include_str!("../src/models/fixtures/pulsar_dynamic.json");
const STRIPES: &str = include_str!("../src/models/fixtures/stripes.json");
const GATE_DYNAMIC: &str = include_str!("../src/models/fixtures/gate_dynamic.json");

const MATERIALS: [&str; 4] = ["clay_brick", "iron", "nether_brick", "gold"];
const MODIFIERS: [&str; 5] = ["no_modifier", "lapis", "quartz", "diamond", "prismarine"];
const LOGICS: [&str; 2] = ["and", "or"];
const SIDES: [&str; 6] = varmodel::DIRECTIONS;

struct Inputs(BTreeMap<&'static str, Value>);

impl Scope for Inputs {
    fn variable(&self, _: usize) -> Value {
        Value::Long(0)
    }

    fn input(&self, name: &str) -> Option<Value> {
        self.0
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    }
}

fn run(source: &str, inputs: &[(&'static str, Value)]) -> Value {
    let names: Vec<&str> = Vec::new();
    let parsed = expr::parse(source, &names).unwrap_or_else(|error| panic!("{source}: {error:?}"));
    expr::evaluate(&parsed, &Inputs(inputs.iter().cloned().collect()))
        .unwrap_or_else(|error| panic!("{source}: {error:?}"))
}

fn long(value: i64) -> Value {
    Value::Long(value)
}

fn double(value: f64) -> Value {
    Value::Double(value)
}

fn text(value: &str) -> Value {
    Value::str(value)
}

#[test]
fn every_expression_the_shipped_models_use_evaluates() {
    let cases: [(&str, &[(&str, Value)], Value); 23] = [
        (
            "active ? power_average * 0.06 / power_max : 0.01",
            &[("active", Value::Bool(true)), ("power_average", long(50)), ("power_max", long(100))],
            double(0.03),
        ),
        (
            "active ? power_average * 0.06 / power_max : 0.01",
            &[("active", Value::Bool(false))],
            double(0.01),
        ),
        ("'#power_' + (power_average * 6 / power_max)", &[("power_average", long(50)), ("power_max", long(100))], text("#power_3")),
        ("'#power_' + (power_average * 6 / power_max)", &[("power_average", long(1)), ("power_max", long(3))], text("#power_2")),
        ("1 - abs( (state % 1) - 0.5) * 2", &[("state", double(0.0))], double(0.0)),
        ("1 - abs( (state % 1) - 0.5) * 2", &[("state", double(0.5))], double(1.0)),
        ("1 - abs( (state <= 0.5 ? 0 : (state - 0.5) % 1) - 0.5) * 2", &[("state", double(0.25))], double(0.0)),
        ("1 - abs( (state <= 0.5 ? 0 : (state - 0.5) % 1) - 0.5) * 2", &[("state", double(1.0))], double(1.0)),
        ("last >= 1.5 && current >= 1.5 ? value - 1 : value", &[("last", double(1.52)), ("current", double(1.55)), ("value", double(1.55))], double(0.55)),
        ("last >= 1.5 && current >= 1.5 ? value - 1 : value", &[("last", double(1.49)), ("current", double(1.52)), ("value", double(1.52))], double(1.52)),
        ("2 * (stage > 0.5 ? 1 - stage : stage)", &[("stage", double(0.75))], double(0.5)),
        ("2 * (stage > 0.5 ? 1 - stage : stage)", &[("stage", double(0.25))], double(0.5)),
        ("(1 - mirrored_pos) * 2 - 0.001", &[("mirrored_pos", double(0.0))], double(1.999)),
        ("material != 'clay_brick'", &[("material", text("iron"))], Value::Bool(true)),
        ("material != 'clay_brick'", &[("material", text("clay_brick"))], Value::Bool(false)),
        ("!isFilter | has_colour", &[("isFilter", Value::Bool(true)), ("has_colour", Value::Bool(false))], Value::Bool(false)),
        ("!isFilter | has_colour", &[("isFilter", Value::Bool(true)), ("has_colour", Value::Bool(true))], Value::Bool(true)),
        ("'#material_' + material", &[("material", text("nether_brick"))], text("#material_nether_brick")),
        ("auto ? 0xFF_FF_99_99 : 0xFF_22_22_22", &[("auto", Value::Bool(true))], long(0xffff9999)),
        ("auto ? 15 : 0", &[("auto", Value::Bool(false))], long(0)),
        ("convertColourToArgb(colour)", &[("colour", text("red"))], long(0xffbe2b27)),
        ("convertColourToArgb(colour)", &[("colour", text("no_such_colour"))], long(0xffffffff)),
        ("(state + change_speed)", &[("state", double(1.0)), ("change_speed", double(0.25))], double(1.25)),
    ];
    for (source, inputs, expected) in cases {
        assert_eq!(run(source, inputs), expected, "{source}");
    }
    assert_eq!(run("side != Facing.west", &[("side", Value::Enum(&FACING, 4))]), Value::Bool(false));
    assert_eq!(run("side != Facing.WEST", &[("side", Value::Enum(&FACING, 2))]), Value::Bool(true));
    assert_eq!(
        run("side.getOpposite()", &[("side", Value::Enum(&FACING, 4))]),
        Value::Enum(&FACING, 5)
    );
    assert_eq!(run("clamp(5, 1, 3)", &[]), long(3));
    assert_eq!(run("min(2, 3) + max(2, 3)", &[]), long(5));
    assert_eq!(run("floor(1.9) + ceil(1.1) + round(1.5)", &[]), long(5));
    assert_eq!(run("sqrt(16) + pow(2, 10)", &[]), double(1028.0));
    assert_eq!(
        run("isFilter | !has_colour", &[("isfilter", Value::Bool(true)), ("has_colour", Value::Bool(false))]),
        Value::Bool(true),
        "names ignore case"
    );
}

#[test]
fn a_variable_model_reads_its_parents_values_and_stateful_variables() {
    let lens = varmodel::load(LENS, &|_| None).unwrap();
    let filter = varmodel::load(FILTER, &|name| (name == "buildcraftsilicon:bcmodels/plugs/lens").then_some(LENS)).unwrap();
    assert_eq!(lens.names, ["translucent_tex", "lens_colour", "isfilter"]);
    assert_eq!(filter.names.len(), 3, "values never add a second variable");
    assert_eq!(filter.part_count(), lens.part_count() + 2);

    let mut instance = Instance::new(&filter);
    instance.input("side", "up");
    instance.input("has_colour", "false");
    instance.input("side", "up");
    assert_eq!(instance.value(&filter, "isFilter"), Some(Value::Bool(true)));
    let groups = instance.bake(&filter, 0.5).unwrap();
    // The lens' coloured pane is hidden for a filter; its two strips are added.
    assert_eq!(groups.len(), lens.part_count() + 2 - 1);
    assert!(groups.iter().flatten().all(|quad| !quad.translucent));
    assert!(groups.iter().flatten().all(|quad| !quad.sprite.starts_with('#')), "an unresolved texture");

    // A lens with a colour shows its pane, tinted with the colour's light hex, through its overlay.
    let mut instance = Instance::new(&lens);
    instance.input("has_colour", "true");
    instance.input("colour", "red");
    instance.input("side", "west");
    let groups = instance.bake(&lens, 0.5).unwrap();
    let pane = groups.last().unwrap();
    assert_eq!(pane.len(), 2);
    assert!(pane.iter().all(|quad| quad.translucent && quad.colour == 0xbe2b27 && quad.sprite == "buildcraftsilicon:plugs/overlay_lens"), "{pane:?}");
    assert!(groups[..groups.len() - 1].iter().flatten().all(|quad| quad.sprite == "buildcraftsilicon:plugs/lens"));
}

#[test]
fn the_distiller_variable_advances_wraps_and_interpolates() {
    let model = varmodel::load(DISTILLER, &|_| None).unwrap();
    assert_eq!(model.names, ["change_speed", "state", "y1", "y2", "tex"]);
    let mut instance = Instance::new(&model);
    instance.set("active", Value::Bool(true));
    instance.set("direction", Value::Enum(&FACING, 2));
    instance.set("power_average", long(50));
    instance.set("power_max", long(100));
    // 0.03 a tick; once last and current are both at least 1.5 the state drops by 1.
    let mut wraps = 0;
    let mut previous = 0.0_f64;
    for _ in 0..2000 {
        instance.tick(&model);
        let state = instance.value(&model, "state").unwrap().as_f64().unwrap();
        if state < previous - 0.5 {
            wraps += 1;
        }
        assert!((0.0..1.6).contains(&state), "{state}");
        previous = state;
    }
    assert!((57..=60).contains(&wraps), "one wrap every 33.3 ticks: {wraps}");
    let groups = instance.bake(&model, 0.0).unwrap();
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0][0].sprite, "buildcraftfactory:blocks/distiller/power_sprite_b");
    let low: Vec<[f32; 3]> = groups[0].iter().flat_map(|quad| quad.corners).collect();
    let y: Vec<f32> = low.iter().map(|corner| corner[1]).collect();
    let height = y.iter().cloned().fold(f32::MAX, f32::min);
    assert!(height >= 0.0 && height <= 12.0, "{height}");
}

#[test]
fn the_gate_reads_every_variant_and_turns_to_its_side() {
    let model = varmodel::load(GATE, &|_| None).unwrap();
    assert!(model.names.is_empty());
    let mut instance = Instance::new(&model);
    let mut total = 0;
    for material in MATERIALS {
        for logic in LOGICS {
            for modifier in MODIFIERS {
                for side in 0..6 {
                    instance.input("material", material);
                    instance.input("logic", logic);
                    instance.input("modifier", modifier);
                    instance.set("side", Value::Enum(&FACING, side as u8));
                    let groups = instance.bake(&model, 0.0).unwrap();
                    // The body always; the logic block unless the material is brick; the four
                    // modifier lights unless there is no modifier.
                    let parts = 1
                        + usize::from(material != "clay_brick")
                        + 4 * usize::from(modifier != "no_modifier");
                    assert_eq!(groups.len(), parts, "{material} {modifier}");
                    let quads: Vec<_> = groups.iter().flatten().collect();
                    assert_eq!(quads.len(), groups.len() * 6);
                    assert!(quads.iter().all(|quad| !quad.sprite.starts_with('#')), "an unresolved texture");
                    // Every part stays a box in the block.
                    for group in &groups {
                        for corner in group.iter().flat_map(|quad| quad.corners) {
                            assert!(
                                corner.iter().all(|value| (-0.01..=16.01).contains(value)),
                                "{corner:?}"
                            );
                        }
                    }
                    total += 1;
                }
            }
        }
    }
    assert_eq!(total, 240);
}

#[test]
fn the_other_shipped_models_load() {
    for (text, parts) in [(PULSAR, 10), (STRIPES, 1), (GATE_DYNAMIC, 1)] {
        let model = varmodel::load(text, &|_| None).unwrap();
        assert_eq!(model.part_count(), parts, "{text}");
    }
    let pulsar = varmodel::load(PULSAR, &|_| None).unwrap();
    let mut instance = Instance::new(&pulsar);
    for (name, value) in [("on", "true"), ("auto", "true"), ("manual", "false")] {
        instance.input(name, value);
    }
    instance.set("stage", double(0.25));
    instance.set("side", Value::Enum(&FACING, 4));
    let groups = instance.bake(&pulsar, 0.0).unwrap();
    assert_eq!(groups.len(), 9, "the off block is hidden");
    assert!(groups[0].iter().all(|quad| quad.corners.iter().all(|corner| (corner[0] - 0.999).abs() < 0.01 || (corner[0] - 2.999).abs() < 0.01)), "{:?}", groups[0][0].corners);
    assert!(groups[2..].iter().flatten().all(|quad| quad.sprite == varmodel::LED_SPRITE));
    let colours: Vec<u32> = groups[2..].iter().flatten().map(|quad| quad.colour).collect();
    assert!(colours.contains(&0xff9999) && colours.contains(&0x222222), "{colours:x?}");
}

fn texture_for(namespace: &str, sprite: &str, colour: u32) -> Option<String> {
    match sprite {
        "buildcraftlib:model/led_fallback" => Some(format!("{namespace}:block/led_{colour:06x}")),
        other => Some(other.replacen("buildcraftsilicon:gates/", &format!("{namespace}:block/"), 1)),
    }
}

fn bounds(corners: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let mut low = [f32::MAX; 3];
    let mut high = [f32::MIN; 3];
    for corner in corners {
        for axis in 0..3 {
            low[axis] = low[axis].min(corner[axis]);
            high[axis] = high[axis].max(corner[axis]);
        }
    }
    (low, high)
}

const ENGINE_BASE: &str = include_str!("../src/models/fixtures/engine_base.json");
/// The engine types with a shell model: the name BCCE's item uses for the type, the namespace of
/// its textures and their folder.
const ENGINE_KINDS: [(&str, &str, &str); 5] = [
    ("redstone", "buildcraftcore", "wood"),
    ("stone", "buildcraftenergy", "stone"),
    ("iron", "buildcraftenergy", "iron"),
    ("creative", "buildcraftcore", "creative"),
    ("fe", "buildcraftenergy", "fe"),
];

/// The engine's shell, `engine_base` through the same pipeline: one static model a kind. Each
/// kind's blockstate names it for the six facings, as the shell stays upright: only the
/// moving parts turn.
pub fn bake_engine(out: &std::path::Path, namespace: &str) -> usize {
    let models = out.join(format!("assets/{namespace}/models/block/engine"));
    let states = out.join(format!("assets/{namespace}/blockstates"));
    std::fs::create_dir_all(&models).unwrap();
    std::fs::create_dir_all(&states).unwrap();
    let texture_of = |sprite: &str, _: u32| -> Option<String> {
        let name = match sprite {
            "buildcraftlib:blocks/engine/chamber_base" => "engine/chamber".to_owned(),
            "buildcraftcore:blocks/engine/trunk" => "engine/trunk".to_owned(),
            other => {
                let (folder, face) = other.rsplit_once('/')?;
                let kind = folder.rsplit_once('/')?.1;
                if !ENGINE_KINDS.iter().any(|(_, _, kind_of)| *kind_of == kind) || !matches!(face, "back" | "side") {
                    return None;
                }
                format!("engine/{kind}_{face}")
            }
        };
        Some(format!("{namespace}:block/{name}"))
    };
    let mut variants: Vec<(String, Json)> = Vec::new();
    for (kind, folder, textures) in ENGINE_KINDS {
        let text = ENGINE_BASE
            .replace(
                "buildcraftcore:blocks/engine/wood/back",
                &format!("{folder}:blocks/engine/{textures}/back"),
            )
            .replace(
                "buildcraftcore:blocks/engine/wood/side",
                &format!("{folder}:blocks/engine/{textures}/side"),
            );
        let model = varmodel::load(&text, &|_| None).unwrap();
        let groups = Instance::new(&model).bake(&model, 0.0).unwrap();
        assert_eq!(groups.len(), 2, "the base and the trunk");
        let baked = bake::elements(&groups, &texture_of).unwrap();
        let mut map = vec![("particle".to_owned(), Json::String("#back".to_owned()))];
        // The base's bottom face is the back texture.
        map.push((
            "back".to_owned(),
            Json::String(baked.references[0].1.clone()),
        ));
        for (reference, texture) in &baked.references {
            map.push((reference.trim_start_matches('#').to_owned(), Json::String(texture.clone())));
        }
        let mut text = String::new();
        Json::Object(vec![
            ("textures".to_owned(), Json::Object(map)),
            ("elements".to_owned(), Json::Array(baked.elements)),
        ])
        .write(&mut text);
        std::fs::write(models.join(format!("{kind}.json")), text + "\n").unwrap();
        let mut facings: Vec<(String, Json)> = Vec::new();
        for side in varmodel::DIRECTIONS {
            facings.push((
                format!("facing={side}"),
                Json::Object(vec![(
                    "model".to_owned(),
                    Json::String(format!("{namespace}:block/engine/{kind}")),
                )]),
            ));
        }
        let mut text = String::new();
        Json::Object(vec![("variants".to_owned(), Json::Object(facings.clone()))]).write(&mut text);
        std::fs::write(states.join(format!("engine_{kind}.json")), text + "\n").unwrap();
        variants.extend(facings);
    }
    variants.len()
}

#[test]
fn the_engine_shell_bakes_through_the_same_pipeline() {
    let out = std::path::PathBuf::from(
        std::env::var("SPIKE_BAKE_OUT").unwrap_or_else(|_| "target/spike-bake".to_owned()),
    );
    assert_eq!(bake_engine(&out, "spike_03_engines"), 30);
    let text = std::fs::read_to_string(out.join("assets/spike_03_engines/models/block/engine/stone.json")).unwrap();
    let parsed = json::parse(&text).unwrap();
    let elements = parsed.get("elements").unwrap().array().unwrap();
    assert_eq!(elements.len(), 2, "the base and the trunk");
    assert!(text.contains("spike_03_engines:block/engine/stone_back"), "{text}");
    assert!(text.contains("spike_03_engines:block/engine/stone_side"), "{text}");
    assert!(text.contains("spike_03_engines:block/engine/trunk"), "{text}");
    assert!(!text.contains("wood"), "{text}");
    // Every face names a texture the model declares, as the game's models do.
    let declared: Vec<&str> = parsed.get("textures").unwrap().object().unwrap().iter().map(|(name, _)| name.as_str()).collect();
    assert!(declared.contains(&"particle") && declared.contains(&"back"));
    for element in elements {
        for (_, face) in element.get("faces").unwrap().object().unwrap() {
            let texture = face.get("texture").unwrap().string().unwrap();
            let name = texture.trim_start_matches('#');
            assert!(texture.starts_with('#') && declared.contains(&name), "{texture} in {declared:?}");
        }
    }
    for (kind, _, _) in ENGINE_KINDS {
        let state = std::fs::read_to_string(out.join(format!("assets/spike_03_engines/blockstates/engine_{kind}.json"))).unwrap();
        let parsed = json::parse(&state).unwrap();
        assert_eq!(parsed.get("variants").unwrap().object().unwrap().len(), 6);
    }
}

/// The block the game places: its variants are the gate's 4 materials, 2 logics, 5 modifiers
/// and 6 sides, each baked to one static model.
pub fn bake_gate(out: &std::path::Path, namespace: &str) -> (usize, usize, BTreeMap<String, u32>) {
    let model = varmodel::load(GATE, &|_| None).unwrap();
    let mut instance = Instance::new(&model);
    let models = out.join(format!("assets/{namespace}/models/block/gate"));
    let states = out.join(format!("assets/{namespace}/blockstates"));
    std::fs::create_dir_all(&models).unwrap();
    std::fs::create_dir_all(&states).unwrap();
    let mut variants: Vec<(String, Json)> = Vec::new();
    let mut leds = BTreeMap::new();
    let mut quads = 0;
    for material in MATERIALS {
        for logic in LOGICS {
            for modifier in MODIFIERS {
                for (side, side_name) in SIDES.iter().enumerate() {
                    instance.input("material", material);
                    instance.input("logic", logic);
                    instance.input("modifier", modifier);
                    instance.set("side", Value::Enum(&FACING, side as u8));
                    let groups = instance.bake(&model, 0.0).unwrap();
                    let baked = bake::elements(&groups, &|sprite, colour| texture_for(namespace, sprite, colour)).unwrap();
                    for texture in &baked.textures {
                        if let Some(colour) = texture.strip_prefix(&format!("{namespace}:block/led_")) {
                            *leds.entry(colour.to_owned()).or_insert(0) += 1;
                        }
                    }
                    quads += baked.elements.iter().map(|element| element.get("faces").and_then(Json::object).map_or(0, |faces| faces.len())).sum::<usize>();
                    let elements = baked.elements;
                    let name = format!("{material}_{logic}_{modifier}_{side_name}");
                    let mut text = String::new();
                    let mut textures: Vec<(String, Json)> = baked
                        .references
                        .iter()
                        .map(|(reference, texture)| {
                            (reference.trim_start_matches('#').to_owned(), Json::String(texture.clone()))
                        })
                        .collect();
                    if let Some((_, first)) = textures.first().cloned() {
                        textures.insert(0, ("particle".to_owned(), first));
                    }
                    Json::Object(vec![
                        ("textures".to_owned(), Json::Object(textures)),
                        ("elements".to_owned(), Json::Array(elements)),
                    ])
                    .write(&mut text);
                    std::fs::write(models.join(format!("{name}.json")), text + "\n").unwrap();
                    variants.push((
                        format!("facing={side_name},logic={logic},material={material},modifier={modifier}"),
                        Json::Object(vec![(
                            "model".to_owned(),
                            Json::String(format!("{namespace}:block/gate/{name}")),
                        )]),
                    ));
                }
            }
        }
    }
    let mut text = String::new();
    Json::Object(vec![("variants".to_owned(), Json::Object(variants))]).write(&mut text);
    std::fs::write(states.join("gate.json"), text + "\n").unwrap();
    (240, quads, leds)
}

#[test]
fn the_gate_bakes_to_static_block_models() {
    let out = std::path::PathBuf::from(
        std::env::var("SPIKE_BAKE_OUT").unwrap_or_else(|_| "target/spike-bake".to_owned()),
    );
    let (states, quads, leds) = bake_gate(&out, "spike_03_engines");
    assert_eq!(states, 240);
    assert!(quads >= 240 * 6);
    assert!(leds.is_empty(), "the gate has no leds");
    // Each written model parses again and names existing textures only.
    let models = out.join("assets/spike_03_engines/models/block/gate");
    let mut files = 0;
    for entry in std::fs::read_dir(&models).unwrap() {
        let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
        let parsed = json::parse(&text).unwrap();
        let declared: Vec<&str> = parsed.get("textures").unwrap().object().unwrap().iter().map(|(name, _)| name.as_str()).collect();
        for element in parsed.get("elements").unwrap().array().unwrap() {
            for (_, face) in element.get("faces").unwrap().object().unwrap() {
                let texture = face.get("texture").unwrap().string().unwrap();
                assert!(texture.starts_with('#') && declared.iter().any(|name| *name == &texture[1..]), "{texture}");
            }
        }
        files += 1;
    }
    assert_eq!(files, 240);
}

#[test]
fn the_gate_bounds_follow_the_side_it_is_plugged_into() {
    let model = varmodel::load(GATE, &|_| None).unwrap();
    let mut instance = Instance::new(&model);
    instance.input("material", "iron");
    instance.input("logic", "and");
    instance.input("modifier", "no_modifier");
    for (side, name) in SIDES.iter().enumerate() {
        instance.set("side", Value::Enum(&FACING, side as u8));
        let groups = instance.bake(&model, 0.0).unwrap();
        let corners: Vec<[f32; 3]> = groups[0].iter().flat_map(|quad| quad.corners).collect();
        let (low, high) = bounds(&corners);
        let extent = [high[0] - low[0], high[1] - low[1], high[2] - low[2]];
        // BuildCraft's own: the body spans 6 texels across the pipe, 6 along it and 2.01 out.
        let thin = extent.iter().position(|value| *value < 2.1).unwrap();
        let expected_axis = match side {
            0 | 1 => 1,
            2 | 3 => 2,
            _ => 0,
        };
        assert_eq!(thin, expected_axis, "{name}: {extent:?}");
        // Its outer face is the side it is plugged into.
        let outer = if side % 2 == 1 { high[thin] } else { low[thin] };
        assert!(outer < 2.1 || outer > 13.9, "{name}: {low:?} {high:?}");
    }
}

#[test]
fn parsing_and_baking_cost_microseconds_on_the_host() {
    let started = Instant::now();
    let mut parses = 0;
    for _ in 0..200 {
        for text in [GATE, LENS, FILTER, DISTILLER, PULSAR, STRIPES, GATE_DYNAMIC] {
            varmodel::load(text, &|name| (name == "buildcraftsilicon:bcmodels/plugs/lens").then_some(LENS)).unwrap();
            parses += 1;
        }
    }
    let parse_ns = started.elapsed().as_nanos() / parses as u128;
    let model = varmodel::load(GATE, &|_| None).unwrap();
    let mut instance = Instance::new(&model);
    let started = Instant::now();
    let mut bakes = 0;
    for material in MATERIALS {
        for logic in LOGICS {
            for modifier in MODIFIERS {
                for side in 0..6 {
                    instance.input("material", material);
                    instance.input("logic", logic);
                    instance.input("modifier", modifier);
                    instance.set("side", Value::Enum(&FACING, side));
                    instance.bake(&model, 0.0).unwrap();
                    bakes += 1;
                }
            }
        }
    }
    for _ in 0..10 {
        let _: Vec<_> = (0..240)
            .map(|state| {
                instance.set("side", Value::Enum(&FACING, (state % 6) as u8));
                instance.bake(&model, 0.0).unwrap()
            })
            .collect();
        bakes += 240;
    }
    let bake_ns = started.elapsed().as_nanos() / bakes as u128;
    let distiller = varmodel::load(DISTILLER, &|_| None).unwrap();
    let mut instance = Instance::new(&distiller);
    instance.set("active", Value::Bool(true));
    instance.set("direction", Value::Enum(&FACING, 2));
    instance.set("power_average", long(50));
    instance.set("power_max", long(100));
    let started = Instant::now();
    for _ in 0..10_000 {
        instance.tick(&distiller);
        instance.bake(&distiller, 0.5).unwrap();
    }
    let tick_ns = started.elapsed().as_nanos() / 10_000;
    println!("host parse={parse_ns} ns/model bake={bake_ns} ns/state distiller tick+bake={tick_ns} ns");
    // Unoptimized host numbers: the WASM build is optimized, so these are upper bounds.
    assert!(parse_ns < 2_000_000, "parse {parse_ns} ns");
    assert!(bake_ns < 1_000_000, "bake {bake_ns} ns");
    assert!(tick_ns < 1_000_000, "distiller tick + bake {tick_ns} ns");
}

#[test]
fn a_quarter_turn_moves_west_to_every_other_side() {
    for (from, name) in SIDES.iter().enumerate() {
        for to in 0..6 {
            let matrix = varmodel::quarter_turn(from, to);
            let moved = std::array::from_fn::<f32, 3, _>(|row| {
                (0..3).map(|column| matrix[row][column] * NORMALS[from][column]).sum()
            });
            for axis in 0..3 {
                assert!((moved[axis] - NORMALS[to][axis]).abs() < 1e-5, "{name} -> {}: {moved:?}", SIDES[to]);
            }
        }
    }
}

#[test]
fn enum_members_are_found_ignoring_case() {
    assert_eq!(FACING.members.len(), 6);
    assert_eq!(FACING.name, "Facing");
    let _: &EnumType = &FACING;
    let parsed: Expr = expr::parse("Facing.up", &[]).unwrap();
    assert_eq!(
        expr::evaluate(&parsed, &Inputs(BTreeMap::new())).unwrap(),
        Value::Enum(&FACING, 1)
    );
}
