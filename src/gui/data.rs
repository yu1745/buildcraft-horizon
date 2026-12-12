//! What a menu says over its data slots besides numbers. A slot carries a 16-bit word, too little
//! for a name, so text travels a character a slot; an item travels as its place in the item
//! registry's order (`crate::gui::items`), a long as three words (`crate::util::words`).

/// Text over the menu's data slots: one character a slot, so Latin names and Chinese ones both
/// fit (a character past the basic plane is a question mark). Up to `slots` characters; the rest
/// is cut off. The slots are padded with 0, which ends the text. A character from U+8000 up
/// travels as the negative number of its half-word ([`unpack_text`]).
pub fn pack_text(text: &str, slots: usize, out: &mut Vec<i32>) {
    for character in text.chars().take(slots) {
        out.push(u16::try_from(character as u32).map_or(i32::from(b'?'), i32::from));
    }
    out.extend(std::iter::repeat_n(0, slots.saturating_sub(text.chars().count().min(slots))));
}

/// The text [`pack_text`] wrote at `at`: nothing when the slots are not all there.
pub fn unpack_text(data: &[i32], at: usize, slots: usize) -> String {
    data.get(at..at + slots)
        .unwrap_or_default()
        .iter()
        .copied()
        .take_while(|value| *value != 0)
        // The half-word as it went over the wire, whatever its sign.
        .filter_map(|value| i16::try_from(value).ok().map(i16::to_le_bytes))
        .map(|[low, high]| u16::from_le_bytes([low, high]))
        .map(|word| char::from_u32(u32::from(word)).unwrap_or('?'))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{pack_text, unpack_text};

    #[test]
    fn a_name_travels_a_character_a_slot_whatever_its_sign() {
        let mut data = Vec::new();
        // Five given, four taken: "ab" and two Chinese characters.
        pack_text("ab罐胶x", 4, &mut data);
        // 罐 is U+7F50: a positive 16-bit word. 胶 is U+80F6: past the positive half, negative as an i16.
        assert_eq!(data, [97, 98, 0x7f50, 0x80f6]);
        let sent: Vec<i32> = data.iter().map(|value| i32::from(*value as i16)).collect();
        assert_eq!(sent, [97, 98, 32592, -32522]);
        assert_eq!(unpack_text(&sent, 0, 4), "ab罐胶");
        // The rest of the slots are 0, which ends the text.
        let mut padded = Vec::new();
        pack_text("x", 4, &mut padded);
        assert_eq!(padded, [120, 0, 0, 0]);
        assert_eq!(unpack_text(&padded, 0, 4), "x");
        assert_eq!(unpack_text(&padded, 1, 2), "");
        // Slots that are not all there: nothing.
        assert_eq!(unpack_text(&padded, 9, 4), "");
        assert_eq!(unpack_text(&[], 0, 4), "");
        // A character past the basic plane is a question mark when it is packed.
        let mut beyond = Vec::new();
        pack_text("\u{1F600}", 1, &mut beyond);
        assert_eq!(beyond, [i32::from(b'?')]);
        assert!(pack_text("abc", 0, &mut Vec::new()) == ());
    }
}
