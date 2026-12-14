//! `mod_api::Tag` ↔ the pure snapshot [`Nbt`].

use mod_api::*;

use super::snapshot::nbt::Nbt;

pub fn tag_to_nbt(tag: &Tag) -> Nbt {
    match tag {
        Tag::End => Nbt::Compound(Default::default()),
        Tag::Byte(value) => Nbt::Byte(*value),
        Tag::Short(value) => Nbt::Short(*value),
        Tag::Int(value) => Nbt::Int(*value),
        Tag::Long(value) => Nbt::Long(*value),
        Tag::Float(bits) => Nbt::Float(f32::from_bits(*bits)),
        Tag::Double(bits) => Nbt::Double(f64::from_bits(*bits)),
        Tag::ByteArray(bytes) => Nbt::ByteArray(bytes.clone()),
        Tag::String(text) => Nbt::String(text.to_string().unwrap_or_default()),
        Tag::List(list) => Nbt::List(list.iter().map(tag_to_nbt).collect()),
        Tag::Compound(compound) => Nbt::Compound(
            compound
                .iter()
                .map(|(key, value)| (key.to_string().unwrap_or_default(), tag_to_nbt(value)))
                .collect(),
        ),
        Tag::IntArray(values) => Nbt::IntArray(values.clone()),
        Tag::LongArray(values) => Nbt::LongArray(values.clone()),
    }
}

pub fn nbt_to_tag(nbt: &Nbt) -> Tag {
    match nbt {
        Nbt::Byte(value) => Tag::Byte(*value),
        Nbt::Short(value) => Tag::Short(*value),
        Nbt::Int(value) => Tag::Int(*value),
        Nbt::Long(value) => Tag::Long(*value),
        Nbt::Float(value) => Tag::Float(value.to_bits()),
        Nbt::Double(value) => Tag::Double(value.to_bits()),
        Nbt::ByteArray(bytes) => Tag::ByteArray(bytes.clone()),
        Nbt::String(text) => Tag::String(text.as_str().into()),
        Nbt::List(list) => Tag::List(list.iter().map(nbt_to_tag).collect()),
        Nbt::Compound(compound) => Tag::Compound(
            compound
                .iter()
                .map(|(key, value)| (key.as_str().into(), nbt_to_tag(value)))
                .collect(),
        ),
        Nbt::IntArray(values) => Tag::IntArray(values.clone()),
        Nbt::LongArray(values) => Tag::LongArray(values.clone()),
    }
}

pub fn compound_to_nbt(compound: &Compound) -> Nbt {
    tag_to_nbt(&Tag::Compound(compound.clone()))
}

pub fn nbt_to_compound(nbt: &Nbt) -> Option<Compound> {
    match nbt_to_tag(nbt) {
        Tag::Compound(compound) => Some(compound),
        _ => None,
    }
}

pub fn encode(tag: &Nbt) -> Option<Vec<u8>> {
    nbt_to_tag(tag).to_network_bytes().ok()
}

pub fn decode(bytes: &[u8]) -> Option<Nbt> {
    let (tag, used) = Tag::from_network_bytes(bytes, Some(64 * 1024 * 1024)).ok()?;
    (used == bytes.len()).then(|| tag_to_nbt(&tag))
}
