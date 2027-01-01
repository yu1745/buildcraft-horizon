//! 编辑器、存盘与运行时共用的校验规则。不引用宿主。
#[path = "schema.rs"]
mod schema;
pub use schema::DEFS;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Policy {
    Live,
    Restart,
    World,
}
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Bool,
    Int(i64, i64),
    Decimal(f64, f64),
    Choice(&'static str),
    Str,
}
#[derive(Debug)]
pub struct Def {
    pub key: &'static str,
    pub kind: Kind,
    pub default: &'static str,
    pub policy: Policy,
    pub category: &'static str,
}
impl Def {
    const fn new(
        key: &'static str,
        kind: Kind,
        default: &'static str,
        policy: Policy,
        category: &'static str,
    ) -> Self {
        Self {
            key,
            kind,
            default,
            policy,
            category,
        }
    }
    pub fn client(&self) -> bool {
        self.policy != Policy::World
    }
    pub fn host_key(&self) -> String {
        self.key.replace([':', '/'], ".").to_ascii_lowercase()
    }
    pub fn lang(&self) -> String {
        format!(
            "config.{}",
            self.key
                .replace([':', '/'], ".")
                .replace("balance.machine.use_config", "balance.machines.use_config")
                .replace("balance.robot.use_config", "balance.robots.use_config")
        )
    }
    pub fn validate(&self, s: &str) -> Option<String> {
        if s.encode_utf16().count() > 4096 || s.contains(['\n', '\r', '\0']) {
            return None;
        }
        match self.kind {
            Kind::Bool => match s.to_ascii_lowercase().as_str() {
                "true" => Some("true".into()),
                "false" => Some("false".into()),
                _ => None,
            },
            Kind::Int(a, b) => s
                .trim()
                .parse::<i64>()
                .ok()
                .filter(|v| (a..=b).contains(v))
                .map(|v| v.to_string()),
            Kind::Decimal(a, b) => s
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| (a..=b).contains(v))
                .map(|v| format!("{v:?}")),
            Kind::Choice(c) => c.split_whitespace().find(|v| *v == s).map(str::to_owned),
            Kind::Str => Some(s.into()),
        }
    }
    pub fn decode(&self, s: &str) -> Option<String> {
        if let Kind::Choice(c) = self.kind {
            return c.split_whitespace().nth(s.parse().ok()?).map(str::to_owned);
        }
        self.validate(s)
    }
    pub fn encode(&self, s: &str) -> String {
        if let Kind::Choice(c) = self.kind {
            return c
                .split_whitespace()
                .position(|v| v == s)
                .unwrap_or_default()
                .to_string();
        }
        s.to_owned()
    }
    pub fn tab(&self) -> usize {
        if self.client() {
            0
        } else if self.key.starts_with("buildcraft:balance/")
            || self.key.starts_with("buildcrafttransport:general/pipes/")
            || self.key.ends_with("/mjPerFe")
        {
            2
        } else {
            1
        }
    }
    pub fn switch(&self) -> Option<&'static str> {
        if self.key.ends_with("/use_config") {
            None
        } else if self.key.starts_with("buildcraft:balance/machine/") {
            Some(MACHINE)
        } else if self.key.starts_with("buildcraft:balance/robot/") {
            Some(ROBOT)
        } else {
            None
        }
    }
}
pub const MACHINE: &str = "buildcraft:balance/machine/use_config";
pub const ROBOT: &str = "buildcraft:balance/robot/use_config";
pub const AUTO: &str = "buildcraftcore:display/updates/automaticCheck";
pub const NOTIFY: &str = "buildcraftcore:display/updates/notifications";
pub type Values = std::collections::BTreeMap<&'static str, String>;
pub fn defaults() -> Values {
    DEFS.iter().map(|d| (d.key, d.default.to_owned())).collect()
}
pub fn parse(input: &str, client: bool) -> Values {
    let mut map = std::collections::BTreeMap::new();
    if input.len() <= 512 * 1024 {
        for line in input.lines().take(2048) {
            if line.starts_with(['#', '!']) {
                continue;
            }
            if let Some((key, value)) = line.split_once('=') {
                map.insert(key.trim().replace("\\:", ":"), value);
            }
        }
    }
    for (old, new) in [
        (
            "buildcraftcore:display/useBucketsStatic",
            "buildcraftcore:display/fluidVolumeUnit",
        ),
        (
            "buildcraftcore:display/useBucketsFlow",
            "buildcraftcore:display/fluidVolumeUnit",
        ),
        (
            "buildcraft:balance/robot/panel/enabled",
            "buildcraftrobotics:general/robotPanelEnabled",
        ),
        ("enabled", AUTO),
    ] {
        if let Some(mut value) = map.get(old).copied() {
            if old.contains("useBuckets") {
                value = match value {
                    "true" => "BUCKETS",
                    "false" => "MILLIBUCKETS",
                    _ => continue,
                }
            }
            map.entry(new.into()).or_insert(value);
        }
    }
    DEFS.iter()
        .filter(|d| client == d.client())
        .map(|d| {
            let mut raw = map.get(d.key).copied().unwrap_or(d.default);
            if d.key == "buildcraftcore:general/chunkLoadLevel" && raw == "ALL_TILES" {
                raw = "SELF_TILES"
            }
            (
                d.key,
                d.validate(raw).unwrap_or_else(|| d.default.to_owned()),
            )
        })
        .collect()
}
pub fn serialize(values: &Values, client: bool) -> String {
    use std::fmt::Write;
    let mut out = String::from("# BuildCraft Horizon v1\n");
    for d in DEFS.iter().filter(|d| client == d.client()) {
        let _ = writeln!(
            out,
            "{}={}",
            d.key,
            values.get(d.key).map(String::as_str).unwrap_or(d.default)
        );
    }
    out
}
pub fn effective(saved: &Values) -> Values {
    let mut next = saved.clone();
    for d in DEFS {
        if d.switch()
            .is_some_and(|k| !saved.get(k).is_some_and(|v| v == "true"))
        {
            next.insert(d.key, d.default.into());
        }
    }
    next
}

/// 只有显式给出的服务端项覆盖安装默认值。BalanceIni 的平衡配置始终跟随安装。
pub fn overlay(installed: &Values, world: &str) -> Values {
    let mut next = installed.clone();
    next.extend(world_entries(world));
    next
}
pub fn world_entries(world: &str) -> Values {
    let mut entries = Values::new();
    if world.len() > 512 * 1024 {
        return entries;
    }
    for line in world.lines().take(2048) {
        if line.starts_with(['#', '!']) {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().replace("\\:", ":");
        if let Some(d) = DEFS
            .iter()
            .find(|d| d.key == key && !d.client() && !d.key.starts_with("buildcraft:balance/"))
        {
            entries.insert(d.key, d.validate(value).unwrap_or_else(|| d.default.into()));
        }
    }
    entries
}

/// 把草稿相对 `original` 的改动并到磁盘现值 `current` 上，返回合并结果与改动项。
/// 没动过的项保留现值。动过的项若在界面打开后被别处改写，整批拒绝。
pub fn merge_draft(
    current: &Values,
    original: &Values,
    draft: &Values,
    include: impl Fn(&Def) -> bool,
) -> Result<(Values, Vec<&'static Def>), String> {
    let mut next = current.clone();
    let mut changed = Vec::new();
    for d in DEFS.iter().filter(|d| include(d) && draft[d.key] != original[d.key]) {
        let value = d.validate(&draft[d.key]).ok_or_else(|| format!("{} ?", d.key))?;
        if value != original[d.key] {
            if current.get(d.key) != original.get(d.key) {
                return Err("Configuration changed".into());
            }
            next.insert(d.key, value);
            changed.push(d);
        }
    }
    Ok((next, changed))
}

/// Revalidate edits against the server's current file. A rejected row rejects the whole batch.
pub fn checked_edits<'a>(
    saved: &Values,
    overrides: &Values,
    edits: impl IntoIterator<Item = (u16, &'a str, &'a str)>,
) -> Option<Values> {
    let mut changed = std::collections::BTreeSet::new();
    let mut next = saved.clone();
    for (index, before, after) in edits {
        let d = DEFS.get(usize::from(index))?;
        if d.client() || overrides.contains_key(d.key) || !changed.insert(d.key)
            || saved[d.key] != before
        {
            return None;
        }
        next.insert(d.key, d.validate(after)?);
    }
    Some(next)
}

/// A typed payload string is at most 4096 UTF-8 bytes on Horizon a397cae.
/// Keep the properties format and split only at Unicode scalar boundaries.
pub fn payload_parts(mut value: &str) -> Vec<String> {
    let mut parts = Vec::new();
    while !value.is_empty() {
        let n = value.floor_char_boundary(4096);
        parts.push(value[..n].to_owned());
        value = &value[n..];
    }
    parts
}
