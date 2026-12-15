#[path = "../src/builders/filler/pattern.rs"]
mod pattern;
use pattern::Pattern;
#[test]
fn bcce_masks() {
    let mut groups = [0; 11];
    for line in include_str!("wp23-masks.txt").lines() {
        let mut words = line.split_whitespace();
        let [k, a, b, x, y, z] =
            std::array::from_fn(|_| words.next().unwrap().parse::<i32>().unwrap());
        let bits = words.next().unwrap().as_bytes();
        groups[k as usize] += 1;
        for inverted in [false, true] {
            let pat = Pattern {
                kind: k as u8,
                a: a as u8,
                b: b as u8,
                inverted,
            };
            assert_eq!(Pattern::decode(&pat.encode()), Some(pat));
            for i in 0..x * y * z {
                let p = [i % x, i / x / z, (i / x) % z];
                let want = if bits == b"-" {
                    None
                } else {
                    Some((bits[i as usize] == b'1') ^ inverted)
                };
                assert_eq!(pat.select([x, y, z], p), want, "{pat:?} {x}×{y}×{z} {p:?}");
            }
        }
    }
    assert_eq!(groups, [4, 4, 4, 4, 4, 4, 4, 12, 12, 72, 32]);
}
#[test]
fn invalid_parameters() {
    for bytes in [
        &[][..],
        &[11, 0, 0, 0],
        &[9, 0, 9, 0],
        &[8, 3, 0, 0],
        &[1, 0, 0, 2],
    ] {
        assert_eq!(Pattern::decode(bytes), None);
    }
}
#[path = "../src/builders/replacer/map.rs"]
mod map;
