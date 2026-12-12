//! Evaluation of BuildCraft's variable models (`JsonVariableModel`): JSON whose numbers,
//! textures and visibility may be expressions. Produces quads in texels (16 per block).
//! Host independent: no `mod_api` types.

use std::collections::HashMap;

// `super`, not `crate`: the tests and tools/bake_bcmodels compile these files from different
// crate roots, but always as siblings.
use super::expr::{self, Expr, Scope, Value, FACING};
use super::json::{self, Json};

/// Minecraft's `Direction` order, which is also `mod_api::Direction`'s.
pub const DIRECTIONS: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
pub const NORMALS: [[f32; 3]; 6] = [
    [0.0, -1.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, -1.0],
    [0.0, 0.0, 1.0],
    [-1.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
];
/// The sprite `led` parts sample: one white texel.
pub const LED_SPRITE: &str = "buildcraftlib:model/led_fallback";

pub fn direction(name: &str) -> Option<usize> {
    DIRECTIONS
        .iter()
        .position(|known| known.eq_ignore_ascii_case(name))
}

/// One textured quad. Vertex `n` of `corners` shows UV corner `n` of a face's rectangle:
/// top left, bottom left, bottom right, top right as seen from its front, the order the
/// game's own face baker gives its vertices. Seen from the front the vertices run so that
/// `(v1 - v0) x (v2 - v0)` points at the viewer.
#[derive(Clone, Debug, PartialEq)]
pub struct Quad {
    pub corners: [[f32; 3]; 4],
    /// `u0, v0, u1, v1` in texels of the sprite.
    pub uv: [f32; 4],
    pub sprite: String,
    /// `0xRRGGBB`.
    pub colour: u32,
    pub light: u8,
    pub shade: bool,
    pub translucent: bool,
}

impl Quad {
    /// The same quad seen from behind (`copyAndInvertNormal`).
    pub fn inverted(&self) -> Self {
        let mut back = self.clone();
        back.corners = [self.corners[0], self.corners[3], self.corners[2], self.corners[1]];
        back
    }
}

/// The face a quad looks out of, as `FaceBakery`'s `facing` reads the vertex order.
pub fn facing(corners: &[[f32; 3]; 4]) -> Option<usize> {
    let a: [f32; 3] = std::array::from_fn(|axis| corners[1][axis] - corners[0][axis]);
    let b: [f32; 3] = std::array::from_fn(|axis| corners[2][axis] - corners[0][axis]);
    let cross = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let length = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
    if length == 0.0 {
        return None;
    }
    let normal = cross.map(|value| value / length);
    let mut best = 0.0_f32;
    let mut result = None;
    for (index, normal_of_face) in NORMALS.into_iter().enumerate() {
        let dot: f32 = normal
            .iter()
            .zip(normal_of_face)
            .map(|(a, b)| a * b)
            .sum();
        if dot > best {
            best = dot;
            result = Some(index);
        }
    }
    result
}

/// The game's own corner order for a box face (`FaceBakery`'s vertex order): vertex `n` is UV
/// corner `n` when the face's `rotation` is 0.
pub fn face_corners(from: [f32; 3], to: [f32; 3], face: usize) -> [[f32; 3]; 4] {
    const SELECTORS: [[[usize; 3]; 4]; 6] = [
        [[0, 0, 1], [0, 0, 0], [1, 0, 0], [1, 0, 1]],
        [[0, 1, 0], [0, 1, 1], [1, 1, 1], [1, 1, 0]],
        [[1, 1, 0], [1, 0, 0], [0, 0, 0], [0, 1, 0]],
        [[0, 1, 1], [0, 0, 1], [1, 0, 1], [1, 1, 1]],
        [[0, 1, 0], [0, 0, 0], [0, 0, 1], [0, 1, 1]],
        [[1, 1, 1], [1, 0, 1], [1, 0, 0], [1, 1, 0]],
    ];
    SELECTORS[face].map(|selector| {
        std::array::from_fn(|axis| if selector[axis] == 0 { from[axis] } else { to[axis] })
    })
}

#[derive(Clone, Debug)]
enum Node {
    Const(f64),
    Expr(Expr),
}

impl Node {
    fn read(&self, scope: &dyn Scope) -> Result<f64, expr::ExprError> {
        match self {
            Self::Const(value) => Ok(*value),
            // A boolean compiles to a number as 0 or 1 (`visible`, `shade`).
            Self::Expr(expression) => match expr::evaluate(expression, scope)? {
                value @ Value::Bool(_) => Ok(f64::from(u8::from(value == Value::Bool(true)))),
                value => value
                    .as_f64()
                    .ok_or_else(|| expr::ExprError::Type("a number was expected".into())),
            },
        }
    }
}

#[derive(Clone, Debug)]
struct Face {
    uv: [Node; 4],
    texture: Expr,
    visible: Node,
    invert: Node,
    both_sides: Node,
    rotation: Node,
}

impl Face {
    fn led() -> [Self; 6] {
        std::array::from_fn(|_| Self {
            uv: std::array::from_fn(|slot| Node::Const(if slot % 2 == 0 { 1.0 } else { 2.0 })),
            texture: Expr::Const(Value::str(LED_SPRITE)),
            visible: Node::Const(1.0),
            invert: Node::Const(0.0),
            both_sides: Node::Const(0.0),
            rotation: Node::Const(0.0),
        })
    }
}

#[derive(Clone, Debug)]
struct Part {
    from: [Node; 3],
    to: [Node; 3],
    visible: Node,
    shade: Node,
    light: Node,
    colour: Node,
    /// Direction index and its face.
    faces: Vec<(usize, Face)>,
    translucent: bool,
}

#[derive(Clone, Debug)]
struct Rule {
    when: Expr,
    from: Expr,
    to: Expr,
    origin: [Node; 3],
}

struct VarDef {
    source: Expr,
    rounder: Option<Expr>,
    interpolate: bool,
    /// Declared with a `getter`: it keeps its value between ticks (`NodeStateful`). The others
    /// are worked out again whenever they are read (`NodeUpdatable.refresh`).
    stateful: bool,
}

#[derive(Clone, Debug, Default)]
struct Texture {
    location: String,
    /// `u0, v0, u1, v1` in texels of the sprite file.
    uv: Option<[f32; 4]>,
}

/// A parsed variable model.
pub struct Model {
    /// The variables the model declares, lower cased as BuildCraft keeps them.
    pub names: Vec<String>,
    vars: Vec<VarDef>,
    parts: Vec<Part>,
    rules: Vec<Rule>,
    textures: HashMap<String, Texture>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LoadError {
    Json,
    Variable(usize),
    Shape(&'static str),
}

/// Reads a model, with `parents` giving the text of a `parent` model by name.
pub fn load(text: &str, parents: &dyn Fn(&str) -> Option<&str>) -> Result<Model, LoadError> {
    let mut model = Model {
        names: Vec::new(),
        vars: Vec::new(),
        parts: Vec::new(),
        rules: Vec::new(),
        textures: HashMap::new(),
    };
    let json = json::parse(text).map_err(|_| LoadError::Json)?;
    merge(&json, parents, &mut model, false)?;
    Ok(model)
}

fn object(value: &Json) -> Result<&[(String, Json)], LoadError> {
    value
        .object()
        .ok_or(LoadError::Shape("an object was expected"))
}

fn vector(value: &Json, names: &[String], size: usize) -> Result<Vec<Node>, LoadError> {
    let items = value
        .array()
        .filter(|items| items.len() == size)
        .ok_or(LoadError::Shape("an array of the wrong size"))?;
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    items
        .iter()
        .map(|item| match item {
            Json::Number(number) => Ok(Node::Const(*number)),
            Json::String(text) => expr::parse(text, &names)
                .map(Node::Expr)
                .map_err(|_| LoadError::Shape("an expression does not parse")),
            _ => Err(LoadError::Shape("a number or an expression was expected")),
        })
        .collect()
}

fn array3(nodes: Vec<Node>) -> Result<[Node; 3], LoadError> {
    nodes
        .into_iter()
        .collect::<Vec<_>>()
        .try_into()
        .map_err(|_| LoadError::Shape("three numbers were expected"))
}

/// The model and its parents, nearest first, as `JsonVariableObject` reads `values`: a name
/// declared lower down keeps its meaning.
fn lineage(json: &Json, parents: &dyn Fn(&str) -> Option<&str>) -> Result<Vec<Json>, LoadError> {
    let mut chain = Vec::new();
    let mut level = json.clone();
    loop {
        chain.push(level.clone());
        let Some(parent) = level.get("parent").and_then(Json::string) else {
            return Ok(chain);
        };
        let name = parent.strip_suffix(".json").unwrap_or(parent);
        let text = (parents)(name).ok_or(LoadError::Shape("the parent model is missing"))?;
        level = json::parse(text).map_err(|_| LoadError::Json)?;
    }
}

fn declare_variables(section: Option<&Json>, model: &mut Model) -> Result<(), LoadError> {
    for (name, value) in section.map(object).transpose()?.unwrap_or(&[]) {
        let name = name.to_lowercase();
        // A name declared earlier keeps its meaning.
        if model.names.contains(&name) {
            continue;
        }
        let typed = value.object();
        let definition = match typed {
            Some(_) => value
                .get("value")
                .ok_or(LoadError::Shape("a typed variable needs a value"))?,
            None => value,
        };
        let text = definition
            .string()
            .ok_or(LoadError::Shape("a variable's value must be text"))?;
        model.names.push(name);
        let names: Vec<&str> = model.names.iter().map(String::as_str).collect();
        let index = model.vars.len();
        let source = expr::parse(text, &names).map_err(|_| LoadError::Variable(index))?;
        let field = |key: &str| -> Option<&Json> {
            typed.and_then(|fields| {
                fields
                    .iter()
                    .find(|(name, _)| name == key)
                    .map(|(_, value)| value)
            })
        };
        let rounder = match field("rounder") {
            Some(value) => Some(
                expr::parse(value.string().unwrap_or_default(), &[])
                    .map_err(|_| LoadError::Variable(index))?,
            ),
            None => None,
        };
        let getter = field("getter").and_then(Json::string);
        let interpolate = getter.is_some_and(|getter| getter.eq_ignore_ascii_case("interpolate_partial_ticks"));
        model.vars.push(VarDef {
            source,
            rounder,
            interpolate,
            stateful: getter.is_some() || typed.is_some_and(|fields| fields.iter().any(|(key, _)| key == "type")),
        });
    }
    Ok(())
}

fn merge(
    json: &Json,
    parents: &dyn Fn(&str) -> Option<&str>,
    model: &mut Model,
    inherited: bool,
) -> Result<(), LoadError> {
    if !inherited {
        // A model's `values` override every variable above them, so they are declared first,
        // from this model up; `variables` are then declared from the root down.
        for level in lineage(json, parents)? {
            declare_variables(level.get("values"), model)?;
        }
    }
    if let Some(Json::String(parent)) = json.get("parent") {
        let name = parent.strip_suffix(".json").unwrap_or(parent);
        let text = (parents)(name).ok_or(LoadError::Shape("the parent model is missing"))?;
        let parent = json::parse(text).map_err(|_| LoadError::Json)?;
        merge(&parent, parents, model, true)?;
    }
    declare_variables(json.get("variables"), model)?;
    for (name, value) in json
        .get("textures")
        .map(object)
        .transpose()?
        .unwrap_or(&[])
    {
        let texture = match value {
            Json::String(location) => Texture {
                location: location.clone(),
                uv: None,
            },
            value @ Json::Object(_) => {
                let mut texels = [0.0_f32; 4];
                for (slot, item) in value
                    .get("uv")
                    .ok_or(LoadError::Shape("a texture object needs uv"))?
                    .array()
                    .ok_or(LoadError::Shape("a texture uv must be an array"))?
                    .iter()
                    .take(4)
                    .enumerate()
                {
                    texels[slot] = match item {
                        Json::Number(number) => *number as f32,
                        _ => return Err(LoadError::Shape("a texture uv must be numeric")),
                    };
                }
                Texture {
                    location: value
                        .get("location")
                        .and_then(Json::string)
                        .ok_or(LoadError::Shape("a texture object needs a location"))?
                        .to_owned(),
                    uv: Some(texels),
                }
            }
            _ => return Err(LoadError::Shape("a texture must be a string or an object")),
        };
        model.textures.insert(name.clone(), texture);
    }
    let inlines = json.get("inlines").and_then(Json::object);
    let mut section = |key: &str, translucent: bool| -> Result<(), LoadError> {
        for element in json.get(key).and_then(Json::array).unwrap_or(&[]) {
            model
                .parts
                .push(part(element, inlines, &model.names, translucent)?);
        }
        Ok(())
    };
    if !inherited && json.get("elements").is_some() {
        section("elements", false)?;
    } else {
        section("elements", false)?;
        section("cutout", false)?;
        section("translucent", true)?;
    }
    for rule in json
        .get("rules")
        .and_then(Json::array)
        .unwrap_or(&[])
    {
        let kind = rule
            .get("type")
            .and_then(Json::string)
            .ok_or(LoadError::Shape("a rule needs a type"))?;
        if kind != "builtin:rotate_facing" {
            return Err(LoadError::Shape("only builtin:rotate_facing is read"));
        }
        let text = |key: &str| -> Result<&str, LoadError> {
            rule.get(key)
                .and_then(Json::string)
                .ok_or(LoadError::Shape("rotate_facing needs when, from and to"))
        };
        let names: Vec<&str> = model.names.iter().map(String::as_str).collect();
        let read = |key: &str| -> Result<Expr, LoadError> {
            expr::parse(text(key)?, &names)
                .map_err(|_| LoadError::Shape("a rule's expression does not parse"))
        };
        let origin = match rule.get("origin") {
            Some(value) => array3(vector(value, &model.names, 3)?)?,
            None => [Node::Const(8.0), Node::Const(8.0), Node::Const(8.0)],
        };
        model.rules.push(Rule {
            when: read("when")?,
            from: read("from")?,
            to: read("to")?,
            origin,
        });
    }
    Ok(())
}

/// A single number, or an expression for one.
fn scalar(value: &Json, names: &[String]) -> Result<Node, LoadError> {
    match value {
        Json::Number(number) => Ok(Node::Const(*number)),
        Json::String(text) => {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            expr::parse(text, &names)
                .map(Node::Expr)
                .map_err(|_| LoadError::Shape("an expression does not parse"))
        }
        _ => Err(LoadError::Shape("a number or an expression was expected")),
    }
}

fn part(
    element: &Json,
    inlines: Option<&[(String, Json)]>,
    names: &[String],
    translucent: bool,
) -> Result<Part, LoadError> {
    let mut merged: Vec<(String, Json)> = Vec::new();
    if let Some(name) = element.get("inline").and_then(Json::string) {
        let template = inlines
            .and_then(|entries| entries.iter().find(|(key, _)| key == name))
            .map(|(_, value)| value)
            .ok_or(LoadError::Shape("the inline template is missing"))?;
        merged.extend(object(template)?.iter().cloned());
    }
    for (key, value) in object(element)? {
        merged.retain(|(name, _)| name != key);
        merged.push((key.clone(), value.clone()));
    }
    let merged = Json::Object(merged);
    let pick = |key: &str, fallback: f64| -> Result<Node, LoadError> {
        Ok(match merged.get(key) {
            Some(value) => scalar(value, names)?,
            None => Node::Const(fallback),
        })
    };
    let from = array3(vector(
        merged
            .get("from")
            .ok_or(LoadError::Shape("a part needs from"))?,
        names,
        3,
    )?)?;
    let to = array3(vector(
        merged
            .get("to")
            .ok_or(LoadError::Shape("a part needs to"))?,
        names,
        3,
    )?)?;
    let faces: Vec<(usize, Face)> = if merged.get("type").and_then(Json::string) == Some("led") {
        Face::led()
            .into_iter()
            .enumerate()
            .collect()
    } else {
        let flag = |fields: &[(String, Json)], key: &str, fallback: f64| -> Result<Node, LoadError> {
            Ok(match fields.iter().find(|(name, _)| name == key) {
                Some((_, value)) => scalar(value, names)?,
                None => Node::Const(fallback),
            })
        };
        let mut faces = Vec::new();
        for (name, value) in object(
            merged
                .get("faces")
                .ok_or(LoadError::Shape("a cuboid needs faces"))?,
        )? {
            let face = direction(name).ok_or(LoadError::Shape("unknown face name"))?;
            let fields = object(value)?;
            let texture = fields
                .iter()
                .find(|(key, _)| key == "texture")
                .map(|(_, value)| value)
                .and_then(Json::string)
                .ok_or(LoadError::Shape("a face needs a texture"))?;
            // A plain `#name` is a texture reference; anything else is an expression.
            let texture = if texture.starts_with('#') {
                Expr::Const(Value::str(texture))
            } else {
                let names: Vec<&str> = names.iter().map(String::as_str).collect();
                expr::parse(texture, &names)
                    .map_err(|_| LoadError::Shape("a face's texture does not parse"))?
            };
            let uv: [Node; 4] = vector(
                fields
                    .iter()
                    .find(|(key, _)| key == "uv")
                    .map(|(_, value)| value)
                    .ok_or(LoadError::Shape("a face needs uv"))?,
                names,
                4,
            )?
            .into_iter()
            .collect::<Vec<_>>()
            .try_into()
            .map_err(|_| LoadError::Shape("uv must have four numbers"))?;
            faces.push((
                face,
                Face {
                    uv,
                    texture,
                    visible: flag(fields, "visible", 1.0)?,
                    invert: flag(fields, "invert", 0.0)?,
                    both_sides: flag(fields, "both_sides", 0.0)?,
                    rotation: flag(fields, "rotation", 0.0)?,
                },
            ));
        }
        faces
    };
    Ok(Part {
        from,
        to,
        visible: pick("visible", 1.0)?,
        shade: pick("shade", 1.0)?,
        light: pick("light", 0.0)?,
        colour: pick("colour", -1.0)?,
        faces,
        translucent,
    })
}

impl Model {
    /// Resolves a texture reference through the model's `textures`, as `lookupTexture` does.
    pub fn texture(&self, lookup: &str) -> Texture {
        let mut texture = Texture {
            location: lookup.to_owned(),
            uv: None,
        };
        let mut attempts = 0;
        while texture.location.starts_with('#') && attempts < 10 {
            // A model written in the plain format names its textures without the `#`.
            let parent = self
                .textures
                .get(&texture.location)
                .or_else(|| self.textures.get(texture.location.trim_start_matches('#')));
            match parent {
                Some(parent) => {
                    texture.uv = match (parent.uv, texture.uv) {
                        (Some(parent), Some(own)) => Some([
                            parent[0] + own[0] * (parent[2] - parent[0]),
                            parent[1] + own[1] * (parent[3] - parent[1]),
                            parent[0] + own[2] * (parent[2] - parent[0]),
                            parent[1] + own[3] * (parent[3] - parent[1]),
                        ]),
                        (parent, None) => parent,
                        (None, own) => own,
                    };
                    texture.location = parent.location.clone();
                }
                None => break,
            }
            attempts += 1;
        }
        texture
    }

    pub fn rule_count(&self) -> usize {
        self.rules.len()
    }

    pub fn part_count(&self) -> usize {
        self.parts.len()
    }
}

/// One placed instance of a model: its variables' values and the host's inputs.
pub struct Instance {
    current: Vec<Value>,
    last: Vec<Value>,
    inputs: HashMap<&'static str, Value>,
}

#[derive(Clone, Copy)]
struct ReadScope<'a> {
    model: &'a Model,
    current: &'a [Value],
    last: &'a [Value],
    inputs: &'a HashMap<&'static str, Value>,
    partial: f32,
    /// A source reads the variable itself; the model reads it through its getter.
    plain: bool,
}

impl Scope for ReadScope<'_> {
    fn variable(&self, index: usize) -> Value {
        let (Some(current), Some(last)) = (self.current.get(index), self.last.get(index)) else {
            return Value::Long(0);
        };
        if self.plain || !self.model.vars[index].interpolate {
            return current.clone();
        }
        match (last, current) {
            (Value::Double(a), Value::Double(b)) => {
                Value::Double(a + (b - a) * f64::from(self.partial))
            }
            (Value::Long(a), Value::Long(b)) => {
                Value::Long(a + ((b - a) as f64 * f64::from(self.partial)).round() as i64)
            }
            _ => current.clone(),
        }
    }

    fn input(&self, name: &str) -> Option<Value> {
        self.inputs
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    }
}

struct RounderScope<'a> {
    inner: ReadScope<'a>,
    last: Value,
    current: Value,
    value: Value,
}

impl Scope for RounderScope<'_> {
    fn variable(&self, index: usize) -> Value {
        self.inner.variable(index)
    }

    fn input(&self, name: &str) -> Option<Value> {
        match name {
            "last" => Some(self.last.clone()),
            "current" => Some(self.current.clone()),
            "value" => Some(self.value.clone()),
            other => self.inner.input(other),
        }
    }
}

impl Instance {
    /// A new instance has run one tick from zeros, so its variables have their types.
    pub fn new(model: &Model) -> Self {
        let mut instance = Self {
            current: vec![Value::Long(0); model.vars.len()],
            last: vec![Value::Long(0); model.vars.len()],
            inputs: HashMap::new(),
        };
        instance.tick(model);
        instance.last = instance.current.clone();
        instance
    }

    pub fn set(&mut self, name: &'static str, value: Value) {
        self.inputs.insert(name, value);
    }

    /// A host input given as text, typed as the game's variables are: booleans and numbers
    /// read as such, the rest as strings.
    pub fn input(&mut self, name: &'static str, text: &str) {
        let value = match text {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            other => match direction(other) {
                Some(side) => Value::Enum(&FACING, side as u8),
                None => match other.parse::<i64>() {
                    Ok(long) => Value::Long(long),
                    Err(_) => match other.parse::<f64>() {
                        Ok(double) => Value::Double(double),
                        Err(_) => Value::str(other),
                    },
                },
            },
        };
        self.inputs.insert(name, value);
    }

    pub fn value(&self, model: &Model, name: &str) -> Option<Value> {
        model
            .names
            .iter()
            .position(|known| known.eq_ignore_ascii_case(name))
            .map(|index| self.values(model)[index].clone())
    }

    /// The variables now: the ticked values, with every variable that is not stateful worked
    /// out again from its source, in order, as a render's `refresh` does.
    pub fn values(&self, model: &Model) -> Vec<Value> {
        let mut values = self.current.clone();
        for index in 0..model.vars.len() {
            if model.vars[index].stateful {
                continue;
            }
            let scope = ReadScope {
                model,
                current: &values,
                last: &self.last,
                inputs: &self.inputs,
                partial: 1.0,
                plain: true,
            };
            if let Ok(value) = expr::evaluate(&model.vars[index].source, &scope) {
                values[index] = value;
            }
        }
        values
    }

    /// One client tick: every variable takes its source's value, as `ModelVariableData.tick`.
    pub fn tick(&mut self, model: &Model) {
        for index in 0..model.vars.len() {
            let scope = ReadScope {
                model,
                current: &self.current,
                last: &self.last,
                inputs: &self.inputs,
                partial: 1.0,
                plain: true,
            };
            let Ok(mut current) = expr::evaluate(&model.vars[index].source, &scope) else {
                continue;
            };
            let previous = self.current[index].clone();
            let mut last = previous.clone();
            if let Some(rounder) = &model.vars[index].rounder {
                // `NodeStateful.Instance.tick`: the rounder is applied to the old value, then
                // to the new one, both against the same unrounded `last` and `current`.
                let round = |last: &Value, value: &Value| {
                    expr::evaluate(
                        rounder,
                        &RounderScope {
                            inner: scope,
                            last: last.clone(),
                            current: current.clone(),
                            value: value.clone(),
                        },
                    )
                    .unwrap_or_else(|_| value.clone())
                };
                last = round(&previous, &previous);
                let rounded = round(&previous, &current);
                current = rounded;
            }
            self.current[index] = current;
            self.last[index] = last;
        }
    }

    /// Evaluates the model: its parts' quads, each part's in a group of its own, with the
    /// rules applied.
    pub fn bake(&self, model: &Model, partial: f32) -> Result<Vec<Vec<Quad>>, expr::ExprError> {
        let current = self.values(model);
        let scope = ReadScope {
            model,
            current: &current,
            last: &self.last,
            inputs: &self.inputs,
            partial,
            plain: false,
        };
        let mut groups: Vec<Vec<Quad>> = Vec::new();
        for part in &model.parts {
            if part.visible.read(&scope)? == 0.0 {
                continue;
            }
            let mut from = [0.0_f32; 3];
            let mut to = [0.0_f32; 3];
            for axis in 0..3 {
                from[axis] = part.from[axis].read(&scope)? as f32;
                to[axis] = part.to[axis].read(&scope)? as f32;
            }
            let mut colour = part.colour.read(&scope)? as i64;
            if colour < 0 {
                colour = 0xff_ff_ff;
            }
            let mut group = Vec::new();
            for (face, baked) in &part.faces {
                if baked.visible.read(&scope)? == 0.0 {
                    continue;
                }
                let sprite = model.texture(&expr::evaluate(&baked.texture, &scope)?.text());
                let mut uv = [0.0_f32; 4];
                for (slot, node) in baked.uv.iter().enumerate() {
                    uv[slot] = node.read(&scope)? as f32;
                }
                // The face's rectangle lies in the texture's own rectangle.
                if let Some([u0, v0, u1, v1]) = sprite.uv {
                    uv = [
                        u0 + uv[0] * (u1 - u0) / 16.0,
                        v0 + uv[1] * (v1 - v0) / 16.0,
                        u0 + uv[2] * (u1 - u0) / 16.0,
                        v0 + uv[3] * (v1 - v0) / 16.0,
                    ];
                }
                // `rotateTextureUp`: vertex n shows the texel corner (n + rotation) mod 4.
                let rotation = (baked.rotation.read(&scope)? as i64).rem_euclid(4) as usize;
                let mut corners = face_corners(from, to, *face);
                corners.rotate_right(rotation);
                let quad = Quad {
                    corners,
                    uv,
                    sprite: sprite.location.clone(),
                    colour: colour as u32 & 0xff_ff_ff,
                    light: part.light.read(&scope)? as i64 as u8 & 15,
                    shade: part.shade.read(&scope)? != 0.0,
                    translucent: part.translucent,
                };
                let inverted = baked.invert.read(&scope)? != 0.0;
                let both = baked.both_sides.read(&scope)? != 0.0;
                if both {
                    group.push(quad.clone());
                }
                if inverted || both {
                    group.push(quad.inverted());
                } else {
                    group.push(quad);
                }
            }
            groups.push(group);
        }
        for rule in &model.rules {
            if !matches!(expr::evaluate(&rule.when, &scope)?, Value::Bool(true)) {
                continue;
            }
            let direction_of = |expression: &Expr| -> Result<usize, expr::ExprError> {
                match expr::evaluate(expression, &scope)? {
                    Value::Enum(kind, index) if std::ptr::eq(kind, &FACING) => Ok(index as usize),
                    Value::Str(name) => direction(&name)
                        .ok_or_else(|| expr::ExprError::Type(name.to_string())),
                    other => Err(expr::ExprError::Type(other.text())),
                }
            };
            let matrix = quarter_turn(direction_of(&rule.from)?, direction_of(&rule.to)?);
            let origin: [f32; 3] = std::array::from_fn(|axis| {
                rule.origin[axis]
                    .read(&scope)
                    .map(|value| value as f32)
                    .unwrap_or(8.0)
            });
            turn(&mut groups, matrix, origin);
        }
        Ok(groups)
    }
}

/// Turns every corner of `groups` by `matrix` about `origin`, as a model rule does.
pub fn turn(groups: &mut [Vec<Quad>], matrix: [[f32; 3]; 3], origin: [f32; 3]) {
    for quad in groups.iter_mut().flatten() {
        for corner in &mut quad.corners {
            let relative: [f32; 3] = std::array::from_fn(|axis| corner[axis] - origin[axis]);
            *corner = std::array::from_fn(|axis| {
                (matrix[axis][0] * relative[0]
                    + matrix[axis][1] * relative[1]
                    + matrix[axis][2] * relative[2])
                    + origin[axis]
            });
        }
    }
}

/// The quarter turn `MutableQuad.rotate(from, to)` makes: one about `from x to`, or a half
/// turn about the axis BuildCraft picks for opposite faces.
pub fn quarter_turn(from: usize, to: usize) -> [[f32; 3]; 3] {
    let a = NORMALS[from];
    let b = NORMALS[to];
    if from == to {
        return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    }
    let axis = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    if axis == [0.0, 0.0, 0.0] {
        // `MutableQuad.rotate`: west to east and north to south turn about Y, down to up about Z.
        let axis = if from < 2 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
        // Half a turn about `axis`: 2 a a^T - I.
        return std::array::from_fn(|row| {
            std::array::from_fn(|column| {
                if row == column {
                    2.0 * axis[row] * axis[column] - 1.0
                } else {
                    2.0 * axis[row] * axis[column]
                }
            })
        });
    }
    // Rodrigues at 90 degrees: v' = axis x v + axis (axis . v).
    let skew = |row: usize, column: usize| -> f32 {
        if row == column {
            return 0.0;
        }
        let third = 3 - row - column;
        if matches!((row, column), (0, 1) | (1, 2) | (2, 0)) {
            -axis[third]
        } else {
            axis[third]
        }
    };
    std::array::from_fn(|row| {
        std::array::from_fn(|column| skew(row, column) + axis[row] * axis[column])
    })
}
