//! What the subsystems share: positions, directions, the block entity's saved compound, and the
//! ways BuildCraft has of writing a number for a player to read.

use mod_api::*;

pub type Pos = [i32; 3];
/// The six directions in `Direction`'s order (its ordinal): down, up, north, south, west, east.
pub const SIDES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];
pub const NORMAL: [Pos; 6] = [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];

/// `Direction`'s number for a direction's name.
pub fn direction(name: &str) -> Option<usize> {
    SIDES.iter().position(|side| side.eq_ignore_ascii_case(name))
}

/// The property `key` of the block at `pos`, as its value is spelled.
pub fn property(host: &dyn ServerHost, level: LevelRef, pos: Pos, key: &str) -> Option<String> {
    let states = host.block_states();
    level.block_state(host, pos).and_then(|state| state.property(&states, key).ok().flatten()).map(str::to_owned)
}

/// A compound's `key` without allocating a Java string per lookup (the SDK's own key buffer is
/// private): compare the stored UTF-16 units to the key's ASCII bytes.
fn field<'a>(nbt: &'a Compound, key: &str) -> Option<&'a Tag> {
    let bytes = key.as_bytes();
    nbt.iter().find_map(|(name, tag)| {
        (name.0.len() == bytes.len()
            && name.0.iter().zip(bytes).all(|(unit, byte)| *unit == u16::from(*byte)))
            .then_some(tag)
    })
}

pub fn long(nbt: &Compound, key: &str) -> i64 {
    match field(nbt, key) {
        Some(Tag::Long(value)) => *value,
        Some(Tag::Int(value)) => i64::from(*value),
        _ => 0,
    }
}

pub fn int(nbt: &Compound, key: &str) -> i32 {
    match field(nbt, key) {
        Some(Tag::Int(value)) => *value,
        _ => 0,
    }
}

pub fn float(nbt: &Compound, key: &str) -> f32 {
    match field(nbt, key) {
        Some(Tag::Float(bits)) => f32::from_bits(*bits),
        _ => 0.0,
    }
}

pub fn double(nbt: &Compound, key: &str) -> Option<f64> {
    match field(nbt, key) {
        Some(Tag::Double(bits)) => Some(f64::from_bits(*bits)),
        _ => None,
    }
}

pub fn byte(nbt: &Compound, key: &str) -> i8 {
    match field(nbt, key) {
        Some(Tag::Byte(value)) => *value,
        _ => 0,
    }
}

pub fn text(nbt: &Compound, key: &str) -> Option<String> {
    match field(nbt, key) {
        Some(Tag::String(value)) => value.to_string().ok(),
        _ => None,
    }
}

/// A stable hash of `text`, for comparing a saved owner name without allocating one per tick.
fn text_hash_units(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for unit in text.encode_utf16() {
        hash ^= u64::from(unit);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// The hash of a compound's string `key` (`0` when it is absent), without building the string.
pub fn text_hash(nbt: &Compound, key: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    if let Some(Tag::String(value)) = field(nbt, key) {
            for unit in &value.0 {
                hash ^= u64::from(*unit);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
    }
    hash
}

/// The same hash for a plain string.
pub fn text_hash_of(text: &str) -> u64 {
    text_hash_units(text)
}

pub fn put(nbt: &mut Compound, key: &str, value: Tag) {
    nbt.insert(key.into(), value);
}

pub fn log(host: &dyn ServerHost, args: std::fmt::Arguments<'_>) {
    let _ = host.messages().console_log("buildcraft", ConsoleLevel::Info, &args.to_string());
}

/// A long over the menu's 16-bit slots: its low three words, each as a slot carries it.
pub fn words(value: i64, out: &mut Vec<i32>) {
    out.extend((0..3).map(|word| i32::from((value >> (16 * word)) as i16)));
}

/// The long three slots carry, written by `words`.
pub fn long_of(data: &[i32], index: usize) -> i64 {
    let word = |offset: usize| i64::from(data[index + offset] as i16) & 0xffff;
    word(0) | (word(1) << 16) | (word(2) << 32)
}

/// `DisplayFormat.formatNumber` of BuildCraft's default (plain numbers): the value in MJ with at
/// most six decimals, trailing zeros left out, never an exponent.
pub fn mj_number(micro: i64) -> String {
    crate::mj::format_micro(micro)
}

/// `DisplayFormat.formatTemperature` in Celsius: the shortest decimal spelling of the double,
/// cut to two decimals (halves round away from zero), trailing zeros left out, then ` °C`.
pub fn heat_number(celsius: f64) -> String {
    if !celsius.is_finite() {
        return "--".to_owned();
    }
    #[cfg(test)]
    let unit = 0;
    #[cfg(not(test))]
    let unit = crate::config::get().temperature;
    let (celsius, suffix) = match unit {
        1 => (celsius + 273.15, "K"),
        2 => (celsius * 1.8 + 32.0, "°F"),
        _ => (celsius, "°C"),
    };
    let spelled = format!("{celsius}");
    let negative = spelled.starts_with('-');
    let unsigned = spelled.trim_start_matches('-');
    let (whole, decimals) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    let hundredths = match (decimals.as_bytes().first(), decimals.as_bytes().get(1)) {
        (Some(_), Some(second)) => {
            let mut value = 10 * (decimals.as_bytes()[0] - b'0') + (second - b'0');
            // Half-up: a third digit of five or more rounds the second one away from zero.
            if decimals.as_bytes().get(2).is_some_and(|third| *third >= b'5') {
                value += 1;
            }
            value
        }
        (Some(first), None) => 10 * (first - b'0'),
        _ => 0,
    };
    let (carry, hundredths) = (hundredths >= 100, hundredths % 100);
    let whole: i128 = whole.parse().unwrap_or(0) + i128::from(carry);
    let sign = if negative && (whole != 0 || hundredths != 0) { "-" } else { "" };
    let fraction = match hundredths {
        0 => String::new(),
        value if value % 10 == 0 => format!("{}", value / 10),
        value => format!("{value:02}"),
    };
    if fraction.is_empty() {
        format!("{sign}{whole} {suffix}")
    } else {
        format!("{sign}{whole}.{fraction} {suffix}")
    }
}

/// The translation `key` with its first placeholder taken by `value`.
pub fn filled(pattern: Option<String>, key: &str, value: &str) -> String {
    pattern.unwrap_or_else(|| key.to_owned()).replacen("%s", value, 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mj_is_written_plain_with_its_zeros_left_out() {
        assert_eq!(mj_number(35_000_000), "35");
        assert_eq!(mj_number(0), "0");
        assert_eq!(mj_number(10_000), "0.01");
        assert_eq!(mj_number(1), "0.000001");
        assert_eq!(mj_number(12_345_678), "12.345678");
        assert_eq!(mj_number(1_000_000_000), "1000");
        assert_eq!(mj_number(-5), "0");
    }

    #[test]
    fn heat_is_cut_to_two_decimals_rounding_halves_up() {
        assert_eq!(heat_number(27.82), "27.82 °C");
        assert_eq!(heat_number(20.0), "20 °C");
        assert_eq!(heat_number(27.8), "27.8 °C");
        assert_eq!(heat_number(27.825), "27.83 °C");
        assert_eq!(heat_number(27.815), "27.82 °C");
        assert_eq!(heat_number(99.999), "100 °C");
        assert_eq!(heat_number(250.0), "250 °C");
        assert_eq!(heat_number(f64::NAN), "--");
    }

    #[test]
    fn a_long_survives_three_slots() {
        let mut data = Vec::new();
        words(1_000_000, &mut data);
        words(-1, &mut data);
        words(0x0000_ffff_ffff_ffff, &mut data);
        assert_eq!(data.len(), 9);
        assert_eq!(long_of(&data, 0), 1_000_000);
        assert_eq!(long_of(&data, 3), -1);
        assert_eq!(long_of(&data, 6), 0x0000_ffff_ffff_ffff);
    }
}
