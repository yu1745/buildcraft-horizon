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
                c: 0,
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
        &[22, 0, 0, 0],
        &[9, 0, 9, 0],
        &[8, 3, 0, 0],
        &[1, 0, 0, 2],
        &[12, 0, 0, 0, 1],
        &[21, 0, 6, 0, 0],
    ] {
        assert_eq!(Pattern::decode(bytes), None);
    }
}
#[path = "../src/builders/replacer/map.rs"]
mod map;

#[allow(dead_code)]
#[path = "../src/builders/task.rs"]
mod task;
// task.rs reads the builder rates from WP30's config (as tests/builders.rs does).
#[allow(dead_code)]
#[path = "config_runtime.rs"]
mod config;
#[test]
fn frame_orders_use_the_builder_scheduler() {
    // 世界坐标。上层两个棱点和两个面内点，中层一棱一面，底层两棱。
    let origin = [8, 31, 9];
    let machine = [7, 31, 10];
    let size = [5, 3, 4];
    let p = Pattern {
        kind: 4,
        ..Default::default()
    };
    let points = [
        [12, 33, 12],
        [9, 33, 10],
        [8, 33, 11],
        [8, 32, 12],
        [11, 32, 12],
        [12, 31, 9],
        [8, 31, 11],
        [10, 33, 10],
    ];
    let (place, remove): (Vec<_>, Vec<_>) = points
        .into_iter()
        .partition(|q| p.select(size, std::array::from_fn(|i| q[i] - origin[i])) == Some(true));
    let planned: Vec<_> = task::sort_place_order(&place, machine)
        .into_iter()
        .map(|i| place[i])
        .collect();
    let broken: Vec<_> = task::sort_break_order(&remove, [10.5, 32.5, 11.], machine)
        .into_iter()
        .map(|i| remove[i])
        .collect();
    assert_eq!(
        planned,
        [
            [12, 31, 9],
            [8, 31, 11],
            [8, 32, 12],
            [12, 33, 12],
            [8, 33, 11]
        ]
    );
    assert_eq!(broken, [[10, 33, 10], [9, 33, 10], [11, 32, 12]]);
}

#[test]
fn bcce_flat_and_partial_sphere_masks() {
    let count = include_str!("wp23-shape-masks.txt").lines().map(|line| {
        let mut words = line.split_whitespace();
        let [kind, a, b, c, x, y, z] = std::array::from_fn(|_| words.next().unwrap().parse::<i32>().unwrap());
        let pat = Pattern { kind: kind as u8, a: a as u8, b: b as u8, c: c as u8, inverted: false };
        assert_eq!(Pattern::decode(&pat.encode()), Some(pat));
        let selected = pat.prepare([x, y, z]);
        for (i, bit) in words.next().unwrap().bytes().enumerate() {
            let i = i as i32;
            let pos = [i % x, i / x / z, (i / x) % z];
            assert_eq!(selected(pos), Some(bit == b'1'), "{pat:?} {x}×{y}×{z} {pos:?}");
        }
    }).count();
    assert!(count > 750);
}

#[test]
fn octagon_places_a_chamfered_outline() {
    let octagon = Pattern { kind: 15, b: 2, ..Pattern::default() };
    let size = [9, 3, 9];
    for y in 0..size[1] {
        assert_eq!(octagon.select(size, [0, y, 0]), Some(false));
        assert_eq!(octagon.select(size, [2, y, 0]), Some(true));
        assert_eq!(octagon.select(size, [1, y, 1]), Some(true));
        assert_eq!(octagon.select(size, [4, y, 4]), Some(false));
    }
}
