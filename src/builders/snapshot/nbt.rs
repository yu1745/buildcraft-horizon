//! A tiny NBT tree and `NbtPath`, independent of the host.
//!
//! BCCE's rules address values by a path of compound keys and list indices (`["Items"]`,
//! `["tanks", "tank"]`). The host side converts a `mod_api::Compound` into [`Nbt`] once per
//! scanned block; the pure rules code never touches a Horizon type, so it runs in `tests/host.sh`.

use std::collections::BTreeMap;

use crate::models::json::Json;

#[derive(Clone, Debug, PartialEq)]
pub enum Nbt {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<u8>),
    String(String),
    List(Vec<Nbt>),
    Compound(BTreeMap<String, Nbt>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl Nbt {
    pub fn compound(entries: impl IntoIterator<Item = (impl Into<String>, Nbt)>) -> Self {
        Self::Compound(entries.into_iter().map(|(key, value)| (key.into(), value)).collect())
    }

    pub fn as_compound(&self) -> Option<&BTreeMap<String, Nbt>> {
        match self {
            Self::Compound(tag) => Some(tag),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Nbt]> {
        match self {
            Self::List(list) => Some(list),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Byte(value) => Some(i64::from(*value)),
            Self::Short(value) => Some(i64::from(*value)),
            Self::Int(value) => Some(i64::from(*value)),
            Self::Long(value) => Some(*value),
            _ => None,
        }
    }

    /// BCCE `EnumNbtCompareOperation`: `=` is NBT equality (`CompoundTag.equals`), `!=` its
    /// negation. Numbers keep their tag types, as NBT equality does.
    pub fn compare(&self, other: &Nbt) -> bool {
        self == other
    }

    /// A path's value: compound keys, then list/array indices written as decimal strings.
    pub fn get_path(&self, path: &[String]) -> Option<Nbt> {
        let Some((head, tail)) = path.split_first() else {
            return Some(self.clone());
        };
        match self {
            Self::Compound(tag) => tag.get(head.as_str()).and_then(|value| value.get_path(tail)),
            Self::List(_) | Self::ByteArray(_) | Self::IntArray(_) | Self::LongArray(_) => {
                let index: usize = head.parse().ok()?;
                match self {
                    Self::List(list) => list.get(index)?.get_path(tail),
                    Self::ByteArray(bytes) => {
                        if !tail.is_empty() {
                            return None;
                        }
                        Some(Nbt::Byte(*bytes.get(index)? as i8))
                    }
                    Self::IntArray(values) => {
                        if !tail.is_empty() {
                            return None;
                        }
                        Some(Nbt::Int(*values.get(index)?))
                    }
                    Self::LongArray(values) => {
                        if !tail.is_empty() {
                            return None;
                        }
                        Some(Nbt::Long(*values.get(index)?))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Removes `path` from a compound, as `NbtPath.remove` does. A missing path is not an error.
    pub fn remove_path(&mut self, path: &[String]) {
        let Some((head, tail)) = path.split_first() else { return };
        match self {
            Self::Compound(tag) => {
                if tail.is_empty() {
                    tag.remove(head.as_str());
                } else if let Some(value) = tag.get_mut(head.as_str()) {
                    value.remove_path(tail);
                }
            }
            Self::List(list) => {
                if let Ok(index) = head.parse::<usize>()
                    && let Some(value) = list.get_mut(index)
                {
                    value.remove_path(tail);
                }
            }
            _ => {}
        }
    }

    /// Converts a plain JSON value from the rule files. BCCE deserialises these with its NBT
    /// adapters: strings are string tags, numbers are int tags and booleans byte tags.
    pub fn from_json(json: &Json) -> Self {
        match json {
            Json::Null => Self::Compound(BTreeMap::new()),
            Json::Bool(value) => Self::Byte(i8::from(*value)),
            Json::Number(value) => {
                if value.fract() == 0.0 && value.abs() < i64::MAX as f64 {
                    Self::Int(*value as i32)
                } else {
                    Self::Double(*value)
                }
            }
            Json::String(text) => Self::String(text.clone()),
            Json::Array(items) => Self::List(items.iter().map(Self::from_json).collect()),
            Json::Object(entries) => {
                // `{"value": …, "type": …}` is Gson's typed tag form; use the value when the
                // rule files ever use it.
                if entries.len() == 2
                    && entries.iter().any(|(name, _)| name == "type")
                    && let Some((_, value)) = entries.iter().find(|(name, _)| name == "value")
                {
                    return Self::from_json(value);
                }
                Self::Compound(
                    entries
                        .iter()
                        .map(|(name, value)| (name.clone(), Self::from_json(value)))
                        .collect(),
                )
            }
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> Nbt {
        Nbt::compound([
            ("Items", Nbt::List(vec![
                Nbt::compound([("id", Nbt::String("minecraft:stone".into())), ("Count", Nbt::Byte(3))]),
                Nbt::compound([("id", Nbt::String("minecraft:dirt".into())), ("Count", Nbt::Byte(1))]),
            ])),
            ("tanks", Nbt::compound([("tank", Nbt::compound([("Fluid", Nbt::String("water".into()))]))])),
            ("n", Nbt::Int(7)),
        ])
    }

    #[test]
    fn paths_reach_compounds_and_indices() {
        let nbt = tree();
        assert_eq!(
            nbt.get_path(&["Items".into(), "1".into(), "id".into()]).and_then(|value| value.as_str().map(str::to_owned)).as_deref(),
            Some("minecraft:dirt")
        );
        assert_eq!(
            nbt.get_path(&["tanks".into(), "tank".into(), "Fluid".into()]).and_then(|value| value.as_str().map(str::to_owned)).as_deref(),
            Some("water")
        );
        assert!(nbt.get_path(&["Items".into(), "9".into()]).is_none());
        assert!(nbt.get_path(&["missing".into()]).is_none());
    }

    #[test]
    fn remove_path_takes_only_what_it_names() {
        let mut nbt = tree();
        nbt.remove_path(&["Items".into()]);
        assert!(nbt.get_path(&["Items".into()]).is_none());
        assert_eq!(nbt.get_path(&["n".into()]).and_then(|value| value.as_i64()), Some(7));
    }

    #[test]
    fn equality_keeps_tag_types() {
        assert!(Nbt::Int(1).compare(&Nbt::Int(1)));
        assert!(!Nbt::Int(1).compare(&Nbt::Byte(1)));
        assert!(!Nbt::String("1".into()).compare(&Nbt::Int(1)));
    }
}
