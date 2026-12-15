//! 指南的纯 Rust 验收，连同 WP03 的中文换行算法一起编译。
#![allow(dead_code)]
#[path = "../src/gui/help.rs"]
pub mod help;
#[path = "../src/gui/pos.rs"]
pub mod pos;
pub mod gui {
    pub use crate::{help, pos};
}
#[path = "../src/guide/book.rs"]
mod book;
use book::*;
use std::collections::BTreeSet;

const WOOD: &str = "buildcraftcore:item/gear_wood";
const GATE: &str = "buildcraftsilicon:item/plug_gate";
fn text(l: &Layout) -> String {
    l.pages
        .iter()
        .flatten()
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}
#[test]
fn bilingual_contents() {
    for zh in [false, true] {
        let b = Book::load(zh);
        let pipe = "buildcraftcompat:pipe/forestry_propolis";
        assert_eq!(b.entries.iter().filter(|e| e.id != pipe).count(), 229);
        assert_eq!(b.entries.iter().filter(|e| e.id == pipe && e.listed).count(), 1);
        assert_eq!(b.entries.len(), 230);
        let page = b.document(pipe, 0);
        let recipes: Vec<_> = page.pages.iter().flatten().filter_map(|line| {
            if let Kind::Recipe(i) = line.kind {
                Some((b.recipes[i].id, b.recipes[i].result.count))
            } else { None }
        }).collect();
        assert_eq!(recipes, [("buildcraftcompat:pipe_item_propolis", 8), ("buildcraftcompat:propolis", 1)]);
        let c = b.contents(0, "");
        assert_eq!(c.pages.len(), 30);
        assert_eq!(
            c.tabs.iter().map(|t| t.2).collect::<Vec<_>>(),
            [2, 6, 10, 18, 23, 28, 29]
        );
        assert_eq!(
            c.pages[10][2].text,
            if zh { "木齿轮" } else { "Wooden Gear" }
        );
        assert_eq!(c.pages[10][2].action, Some(Action::Link(WOOD.into())));
        assert!(text(&b.document(WOOD, 5)).contains(if zh {
            "每台机器"
        } else {
            "Every machine"
        }));
        for mode in 0..3 {
            let l = b.contents(mode, "");
            assert_eq!(
                l.pages
                    .iter()
                    .flatten()
                    .filter(|l| matches!(l.kind, Kind::Entry(_)))
                    .count(),
                b.entries.iter().filter(|e| e.listed).count()
            );
        }
    }
}
#[test]
fn all_documents_fit_and_recipes_are_unique() {
    for zh in [false, true] {
        let b = Book::load(zh);
        for e in &b.entries {
            for flags in 0..4 {
                let d = b.document(e.id, flags);
                let mut ids = BTreeSet::new();
                for line in d.pages.iter().flatten() {
                    assert!(!matches!(line.kind, Kind::Error), "{} {flags}", e.id);
                    assert!(
                        line.y >= 0
                            && line.y
                                + if matches!(line.kind, Kind::Recipe(_)) {
                                    60
                                } else {
                                    10
                                }
                                <= 190
                    );
                    if let Kind::Recipe(i) = line.kind {
                        assert!(ids.insert(b.recipes[i].id));
                    }
                }
            }
        }
    }
}
#[test]
fn malformed_page_is_local() {
    let mut b = Book::load(false);
    let ok = text(&b.document(WOOD, 5));
    b.entries.iter_mut().find(|e| e.id == GATE).unwrap().body = "<lore>\\nBroken";
    assert!(matches!(b.document(GATE, 5).pages[0][0].kind, Kind::Error));
    assert_eq!(text(&b.document(WOOD, 5)), ok);
    assert_eq!(b.contents(0, "").pages.len(), 30);
}
#[test]
fn chapter_links_history_and_restore() {
    let mut r = Reader::new(Book::load(false), Bookmark::default());
    r.act(Action::Jump(10));
    r.act(Action::Link(GATE.into()));
    r.act(Action::Link("#Gate Placement".into()));
    assert!(r.mark.spread >= 2);
    r.act(Action::Turn(1));
    let first = r.saved();
    r.act(Action::Link(WOOD.into()));
    r.act(Action::Turn(999));
    assert_eq!(r.mark.spread, r.layout().last());
    r.act(Action::Link("minecraft:stick".into()));
    assert_eq!(r.mark.id, "minecraft:stick");
    r.act(Action::Back);
    assert_eq!(r.mark.id, WOOD);
    r.act(Action::Back);
    assert_eq!(r.saved(), first);
    r.act(Action::Back);
    assert_eq!(r.mark.spread, 5);
    assert!(r.doc.is_none());
    let mut r = Reader::new(Book::load(false), first.clone());
    assert_eq!(r.saved(), first);
    r.act(Action::Contents);
    r.act(Action::Toggle(4));
    r.act(Action::Link(GATE.into()));
    assert_eq!(r.saved().id, "");
    assert_eq!(r.saved().spread, 0);
}
#[test]
fn search_options_and_code() {
    let b = Book::load(false);
    assert!(text(&b.contents(2, "wooden gear")).contains("Wooden Gear"));
    assert!(!text(&b.contents(1, "no_such_document")).contains("Wooden Gear"));
    assert!(text(&b.document(WOOD, 2)).contains("Hint:"));
    assert!(!text(&b.document(WOOD, 5)).contains("Hint:"));
    assert!(
        b.document("buildcraftlib:config/guide_page_format", 5)
            .pages
            .iter()
            .flatten()
            .any(|l| matches!(l.kind, Kind::Code))
    );
}
#[test]
fn registered_recipes() {
    let b = Book::load(false);
    let get = |id: &str| b.recipes.iter().find(|r| r.id == id).unwrap();
    let w = get("buildcraftcore:gears/gear_wood");
    assert_eq!(
        w.slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.as_ref().map(|s| (i, s.id)))
            .collect::<Vec<_>>(),
        [
            (1, "minecraft:stick"),
            (3, "minecraft:stick"),
            (5, "minecraft:stick"),
            (7, "minecraft:stick")
        ]
    );
    let a = get("buildcraftsilicon:assembly/redstone_chipset");
    assert!(a.assembly);
    assert_eq!(a.energy, 10_000_000_000);
    assert_eq!(a.result.id, "buildcraftsilicon:redstone_chipset/red");
    assert_eq!(a.slots[0].as_ref().unwrap().id, "minecraft:redstone");
    assert!(
        get("buildcraftsilicon:assembly/gate/or_iron_no_modifier")
            .result
            .nbt
            .contains("logic:1b")
    );
}

#[test]
fn translated_entries_keep_all_internal_links() {
    let en = Book::load(false);
    let zh = Book::load(true);
    for e in &en.entries {
        let other = zh.entry(e.id).unwrap();
        assert_eq!(
            (e.item, e.listed, e.statement),
            (other.item, other.listed, other.statement)
        );
        let links = |body: &'static str| {
            body.split("<link ")
                .skip(1)
                .map(|s| s.split_once("to=\"").unwrap().1.split_once('"').unwrap().0)
                .collect::<Vec<_>>()
        };
        let targets = links(e.body);
        assert_eq!(targets, links(other.body), "{}", e.id);
        for id in targets {
            assert!(
                en.entry(id).is_some() && zh.entry(id).is_some(),
                "{} -> {id}",
                e.id
            );
        }
    }
}

#[test]
fn recipe_catalog_and_book_ingredients() {
    let b = Book::load(false);
    assert_eq!(
        b.recipes.len(),
        include_str!("../src/guide/recipes.tsv").lines().count()
    );
    assert_eq!(
        b.recipes
            .iter()
            .map(|r| r.id)
            .collect::<BTreeSet<_>>()
            .len(),
        b.recipes.len()
    );
    let recipe = b
        .recipes
        .iter()
        .find(|r| r.id == "buildcraftlib:guide_book")
        .unwrap();
    assert_eq!(recipe.result.id, "buildcraftlib:guide");
    assert_eq!(
        recipe
            .slots
            .iter()
            .flatten()
            .map(|s| (s.id, s.count))
            .collect::<Vec<_>>(),
        [
            ("buildcraftcore:gears/gear_wood", 1),
            ("minecraft:paper", 1),
            ("minecraft:paper", 1),
            ("minecraft:paper", 1)
        ]
    );
}
