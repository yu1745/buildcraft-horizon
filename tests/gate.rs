#![allow(dead_code)]
#[path = "../src/silicon/gate/program.rs"]
mod program;
#[path = "../src/statement/core.rs"]
mod st;
use program::*;
use st::{Nbt, Resolution, Wrapper};

#[test]
fn variants() {
    let mut names = std::collections::BTreeSet::new();
    for i in 0..25 {
        let v = Variant::from_index(i).unwrap();
        assert!(names.insert(v.name()));
        if i == 0 {
            assert_eq!(v.slots(), 1);
            assert_eq!(v.flip(), None);
            continue;
        }
        let row = (i - 1) / 8;
        let m = (i - 1) % 4;
        assert_eq!(
            v.slots(),
            [[2, 2, 1, 1], [4, 4, 2, 2], [8, 8, 4, 4]][row][m]
        );
        assert_eq!(v.args(), [(0, 0), (1, 0), (1, 1), (3, 3)][m]);
        let other = v.flip().unwrap();
        assert_ne!(other.and(), v.and());
        assert_eq!(
            (other.material(), other.modifier()),
            (v.material(), v.modifier())
        );
        assert_eq!(other.flip(), Some(v));
    }
    assert!(Variant::from_index(25).is_none());
}
#[test]
fn persistence() {
    st::register_core();
    let v = Variant(24);
    let mut p = Program::read(v, &Nbt::End);
    p.links[1] = true;
    p.rules[2]
        .trigger
        .set(Wrapper::wrap(&st::TRIGGER_REDSTONE_ACTIVE, None));
    p.rules[2]
        .trigger
        .set_param(0, Some(st::Parameter::GateSideOnly(true)));
    p.rules[1]
        .action
        .set(Wrapper::wrap(&st::ACTION_REDSTONE, None));
    let n = p.write();
    assert_eq!(n.get("connections"), Some(&Nbt::Short(2)));
    assert_eq!(n.as_compound().unwrap().len(), 3);
    let loaded = Program::read(v, &n);
    assert_eq!(loaded.write(), n);
    assert_eq!(
        loaded.rules[2].trigger.params[0],
        Some(st::Parameter::GateSideOnly(true))
    );
    assert_eq!(
        loaded.rules[1].action.get().unwrap().id(),
        "buildcraft:redstone.output"
    );
}
#[test]
fn led_needs_real_action() {
    let mut p = Program::read(Variant(1), &Nbt::End);
    let r = Resolution {
        trigger_on: vec![true, false],
        action_on: vec![true, true],
        is_on: false,
    };
    assert_eq!(p.lights(&r), [0, 1, 3]);
    p.rules[1]
        .action
        .set(Wrapper::wrap(&st::ACTION_REDSTONE, None));
    assert_eq!(p.lights(&r), [1, 1, 3]);
}

#[test]
fn recipes_match_logic_flip() {
    let dir = std::path::Path::new(file!())
        .parent()
        .unwrap()
        .join("../data/buildcraftsilicon/recipe/gate_logic_change");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 24);
    for i in 1..Variant::COUNT {
        let v = Variant::from_index(i).unwrap();
        let data = std::fs::read_to_string(dir.join(format!("{}.json", v.name()))).unwrap();
        assert!(data.contains(&format!("\"buildcraftsilicon:plug/gate/{}\"", v.name())));
        assert!(data.contains(&format!(
            "\"id\": \"buildcraftsilicon:plug/gate/{}\"",
            v.flip().unwrap().name()
        )));
    }
}

#[test]
fn geometry() {
    assert_eq!(Variant(0).origin(0), (61, 16));
    assert_eq!(Variant(17).origin(3), (25, 70));
    assert_eq!(Variant(17).origin(4), (97, 16));
    assert_eq!(Variant(18).origin(7), (97, 70));
    assert_eq!(Variant(24).origin(3), (7, 70));
    for v in (0..25).map(Variant) {
        let (t, a) = v.args();
        let mut cells = std::collections::BTreeSet::new();
        for row in 0..v.slots() {
            let (x, y) = v.origin(row);
            for i in 0..3 + t + a {
                assert!(x + i * 18 >= 7 && x + (i + 1) * 18 <= 169);
                assert!(cells.insert((x + i * 18, y)));
            }
        }
        assert_eq!(cells.len(), v.slots() * (3 + t + a));
    }
}

#[path = "../src/silicon/gate/signals.rs"]
mod signals;

#[test]
fn copier() {
    st::register_core();
    let mut source = Program::read(Variant(1), &Nbt::End);
    source.rules[0]
        .trigger
        .set(Wrapper::wrap(&st::TRIGGER_REDSTONE_ACTIVE, None));
    source.rules[1]
        .action
        .set(Wrapper::wrap(&st::ACTION_REDSTONE, None));
    source.links[0] = true;
    let mut n = source.write();
    n.put("lit", Nbt::Byte(1));
    n.put("wireBroadcasts", Nbt::Short(1));
    for v in [Variant(1), Variant(5), Variant(24)] {
        assert_eq!(Program::paste(v, &n).unwrap().write(), source.write());
    }
    assert!(Program::paste(Variant(0), &n).is_none());
    n.put("action[-1]", Nbt::compound());
    assert!(Program::paste(Variant(24), &n).is_none());
}

#[test]
fn assembled_gate() {
    for i in 0..25 {
        let v = Variant(i);
        assert_eq!(
            Variant::from_item(v.material() as i8, (!v.and()) as i8, v.modifier() as i8),
            v
        );
    }
    assert_eq!(Variant::from_item(-1, 1, 1), Variant(0));
    assert_eq!(Variant::from_item(2, 7, -1), Variant(9));
}
