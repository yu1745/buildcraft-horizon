#[path = "../src/factory/pump/logic.rs"]
mod logic;
use Cell::*;
use logic::*;
const OIL: &str = "buildcraftenergy:oil";
#[test]
fn shaft() {
    let read = |p: P| match p {
        [0, 6, 0] => Source(WATER),
        [1, 5, 0] => Flow(OIL),
        [0, 3, 0] | [1, 3, 0] | [0, 3, -1] | [0, 3, -2] | [2, 3, 0] => Source(OIL),
        [0, 2, 0] => Solid,
        [0, 1, 0] => Source("minecraft:lava"),
        _ => Air,
    };
    let mut g = Graph::default();
    g.begin([0, 8, 0], "minecraft:lava");
    g.advance(-64, &read, |_| false);
    assert!(g.ready);
    assert_eq!(g.shaft, [0, 3, 0]);
    assert_eq!(g.fluid, OIL);
    assert_eq!(
        g.sources,
        [[0, 3, 0], [0, 3, -1], [1, 3, 0], [0, 3, -2], [2, 3, 0]]
    );
    assert!(!g.connected([2, 3, 0], &|p| if p == [1, 3, 0] { Air } else { read(p) }));
}
#[test]
fn range() {
    let mut g = Graph::default();
    g.begin([0, 1, 0], "");
    let read = |[x, y, z]: P| {
        if y == 0 && z == 0 && x >= 0 {
            Source(OIL)
        } else {
            Solid
        }
    };
    g.advance(-64, &read, |_| false);
    assert_eq!(g.sources.len(), 65);
    assert_eq!(g.sources.last(), Some(&[64, 0, 0]));
    assert!(!inside([0; 3], [64, 1, 0]));
}
#[test]
fn water() {
    for floor in [Air, Solid, Flow(WATER)] {
        let read = |p: P| match p {
            [0, -1, 0] => floor,
            [0, 0, -1] | [1, 0, 0] => Source(WATER),
            _ => Air,
        };
        assert_eq!(renewable([0; 3], &read), floor != Air)
    }
    assert!(!renewable([0; 3], &|p| if p[0] == 0 && p[2] == 0 {
        Source(WATER)
    } else {
        Solid
    }));
}
#[test]
fn energy() {
    let mut s = State {
        target: Some([10, -21, 33]),
        len: 7,
        ..State::default()
    };
    assert_eq!(s.receive(50, 6), 6);
    assert!(!s.work(10));
    assert_eq!(s.progress, 6);
    assert_eq!(s, State::unpack(&s.pack()));
    assert_eq!(s.receive(50, 100), 50);
    assert!(s.work(10));
    s.finish();
    assert_eq!((s.energy, s.paid, s.progress, s.received), (46, 10, 0, 56));
    assert_eq!(State::unpack(&[9]), State::default());
    assert_eq!(ease(0., 7.), 1.);
    assert_eq!(ease(6.999, 7.), 7.);
}
#[path = "../src/factory/pump/shaft.rs"]
mod shaft;
#[test]
fn descent() {
    use shaft::*;
    let at = [7, 270, 5];
    for c in [Air, Tube, Source(WATER), Flow(WATER)] {
        assert!(matches!(classify(c, 0., false), Layer::Skip));
    }
    for c in [Solid, Missing, Source(OIL), Flow("minecraft:lava")] {
        assert!(matches!(classify(c, -1., true), Layer::Stop));
    }
    assert!(matches!(classify(Soft, 0.5, true), Layer::Mine(48_000_000)));
    for y in [13, 14, 230] {
        assert_eq!(
            target(at, -64, |p| if p[1] == y {
                Layer::Mine(1)
            } else {
                Layer::Skip
            }),
            (y >= 14).then_some([7, y, 5])
        );
    }
    assert_eq!(
        target(at, -64, |p| match p[1] {
            200 => Layer::Stop,
            180 => Layer::Mine(1),
            _ => Layer::Skip,
        }),
        None
    );
}
#[path = "../src/factory/pump/fill.rs"]
mod fill;
#[test]
fn flood() {
    use fill::*;
    let mut g = Fill::default();
    let mut map = std::collections::BTreeMap::new();
    let at = [0, 0, 0];
    let cells = [
        [0, -1, 0],
        [0, 0, -1],
        [1, 0, 0],
        [0, -1, -1],
        [0, 0, -2],
        [1, 0, -1],
    ];
    for p in cells {
        map.insert(p, Air);
    }
    assert_eq!(toggle(0, 1), 0);
    assert_eq!(toggle(toggle(0, 2), 2), 0);
    let mut trace = vec![];
    for t in 1..=112 {
        if let Some(q) = g.next(at, WATER, 0, false, &|p| {
            map.get(&p).copied().unwrap_or(Solid)
        }) {
            trace.push(q);
            assert_eq!(t, 16 * (trace.len() + 1));
            map.insert(q, Source(WATER));
            g.reset();
        }
    }
    assert_eq!(trace, cells);
    assert_eq!(g.next(at, WATER, OPEN, false, &|_| Air), None);
}
#[test]
fn occupancy_and_pickup() {
    assert_eq!(tubes(0, 5).1.collect::<Vec<_>>(), [1, 2, 3, 4]);
    assert_eq!(tubes(5, 2).0.collect::<Vec<_>>(), [2, 3, 4]);
    assert_eq!(tubes(2, 0).0.collect::<Vec<_>>(), [1]);
    assert_eq!(replacement(Source(WATER), true, true), Some(Source(WATER)));
    assert_eq!(replacement(Source(WATER), true, false), Some(Air));
    assert_eq!(replacement(Source(WATER), false, true), Some(Air));
    assert_eq!(replacement(Source(OIL), true, true), Some(Air));
    assert_eq!(replacement(Flow(OIL), false, false), None);
}
#[test]
fn isolated_flow_falls_back_to_water() {
    let mut g = Graph::default();
    g.begin([0, 5, 0], "");
    let read = |p: P| match p {
        [0, 4, 0] => Source(WATER),
        [1, 3, 0] => Flow(OIL),
        _ => Air,
    };
    g.advance(0, &read, |_| false);
    assert!(!g.ready);
    g.advance(0, &read, |_| false);
    assert_eq!(g.sources, [[0, 4, 0]]);
}
#[test]
fn sliced_pool() {
    let mut g = Graph::default();
    g.begin([0, 2, 0], "");
    let read = |[x, y, z]: P| {
        if y == 0 && (-12..=12).contains(&x) && (-12..=12).contains(&z) {
            Source(OIL)
        } else {
            Air
        }
    };
    g.advance(0, &read, |_| false);
    assert!(!g.ready);
    g.advance(0, &read, |_| false);
    assert!(g.ready);
    assert_eq!(g.sources.len(), 625);
}
