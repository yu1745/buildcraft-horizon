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
        // 上游 229 页，十四篇教程，以及两个 Horizon 新增方块的页面。
        let added = |e: &&Entry| {
            e.kind == "guide" && e.group == "tutorial"
                || matches!(e.id, "buildcraftcompat:block/mj_converter" | "buildcraftcore:block/list_display")
        };
        assert_eq!(b.entries.iter().filter(|e| e.id != pipe && !added(e)).count(), 229);
        assert_eq!(b.entries.iter().filter(added).count(), 16);
        assert_eq!(b.entries.iter().filter(|e| e.id == pipe && e.listed).count(), 1);
        assert_eq!(b.entries.len(), 246);
        let page = b.document(pipe, 0);
        let recipes: Vec<_> = page.pages.iter().flatten().filter_map(|line| {
            if let Kind::Recipe(i) = line.kind {
                Some((b.recipes[i].id, b.recipes[i].result.count))
            } else { None }
        }).collect();
        assert_eq!(recipes, [("buildcraftcompat:pipe_item_propolis", 8), ("buildcraftcompat:propolis", 1)]);
        let c = b.contents(0, "");
        assert_eq!(c.pages.len(), 31);
        assert_eq!(
            c.tabs.iter().map(|t| t.2).collect::<Vec<_>>(),
            [2, 4, 8, 12, 20, 25, 30]
        );
        assert_eq!(
            c.pages[12][2].text,
            if zh { "木齿轮" } else { "Wooden Gear" }
        );
        assert_eq!(c.pages[12][2].action, Some(Action::Link(WOOD.into())));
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
    assert_eq!(b.contents(0, "").pages.len(), 31);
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

/// 教程、立体图、物品索引和命令查页。
#[test]
fn tutorials_scenes_and_topics() {
    for zh in [false, true] {
        let b = Book::load(zh);
        assert_eq!(b.scenes.len(), include_str!("../src/guide/scenes.tsv").lines().count());
        let mut drawn = BTreeSet::new();
        for e in b.entries.iter().filter(|e| e.group == "tutorial") {
            assert!(e.listed && !e.title.is_empty(), "{}", e.id);
            let page = b.document(e.id, 5);
            assert!(page.pages.len() > 1, "{}", e.id);
            for lines in &page.pages {
                // 一页里没有元素互相重叠或画出页面。
                let mut bottom = 0;
                for line in lines {
                    let height = match line.kind {
                        Kind::Scene(i) => {
                            drawn.insert(i);
                            SCENE_HEIGHT
                        }
                        Kind::Recipe(_) => 60,
                        _ => 10,
                    };
                    assert!(line.y >= bottom - 1, "{} {}", e.id, line.text);
                    bottom = line.y + height;
                    assert!(bottom <= 190, "{} {}", e.id, line.text);
                }
            }
        }
        assert_eq!(drawn.len(), b.scenes.len());
        for scene in &b.scenes {
            assert!(!scene.notes.is_empty() && scene.notes.iter().all(|n| !n.text.is_empty()), "{}", scene.id);
            assert_eq!(scene.notes[0].text.is_ascii(), !zh, "{}", scene.id);
        }
    }
    let b = Book::load(true);
    for line in include_str!("../src/guide/topics.tsv").lines() {
        let (key, page) = line.split_once('\t').unwrap();
        assert_eq!(topic(key), Some(page));
        assert!(b.entry(page).is_some(), "{key} -> {page}");
    }
    for (key, page) in [
        ("buildcraftcore:engine[iron]", "buildcraftenergy:block/engine_iron"),
        ("buildcrafttransport:pipe_holder[gold_fluid]", "buildcrafttransport:pipe/gold_fluid"),
        ("buildcrafttransport:wire/red", "buildcrafttransport:item/wire"),
        ("buildcraftenergy:oil_heavy/searing_bucket", "buildcraftenergy:item/oil_heavy"),
        ("buildcraftsilicon:gate", "buildcraftsilicon:item/plug_gate"),
    ] {
        assert_eq!(topic(key), Some(page));
        assert_eq!(b.target(key).as_deref(), Some(page));
    }
    for (name, page) in [
        ("quarry", "buildcraftbuilders:block/quarry"),
        ("oil", "buildcraftlib:guide/oil"),
        ("engine_stone", "buildcraftenergy:block/engine_stone"),
        ("minecraft:stick", "minecraft:stick"),
        ("no_such_page", "no_such_page"),
    ] {
        assert_eq!(find(name), page);
    }
}

#[test]
fn robot_recipes_show_only_their_own_career() {
    let b = Book::load(false);
    let recipes = |id: &str| -> Vec<_> {
        b.document(id, 5)
            .pages
            .iter()
            .flatten()
            .filter_map(|l| if let Kind::Recipe(i) = l.kind { Some(&b.recipes[i]) } else { None })
            .filter(|r| r.explicit)
            .collect()
    };
    let miner = recipes("buildcraftrobotics:robot/miner");
    assert_eq!(miner.iter().map(|r| r.id).collect::<Vec<_>>(), [
        "buildcraftrobotics:programming_table/miner",
        "buildcraftrobotics:integration_table/miner"
    ]);
    assert_eq!(miner[0].energy, 3_200_000_000);
    assert_eq!(miner[1].energy, 5_000_000_000);
    assert!(miner[1].result.nbt.contains("robot_key:\"miner\""));
    assert!(recipes("buildcraftrobotics:item/redstone_board").is_empty());
}

#[test]
fn forward_history_and_language_switch() {
    let mut r = Reader::new(Book::load(false), Bookmark::default());
    r.act(Action::Jump(10));
    let index = r.mark.spread;
    r.act(Action::Link(WOOD.into()));
    r.act(Action::Link(GATE.into()));
    r.act(Action::Turn(1));
    r.act(Action::Back);
    r.act(Action::Back);
    assert!(r.doc.is_none() && r.mark.spread == index);
    // 目录里再后退不会改变任何东西。
    r.act(Action::Back);
    assert_eq!(r.mark.spread, index);
    r.act(Action::Forward);
    assert_eq!(r.mark.id, WOOD);
    r.act(Action::Forward);
    assert_eq!((r.mark.id.as_str(), r.mark.spread), (GATE, 1));
    assert!(!r.can_forward());
    r.relocalize(Book::load(true));
    assert_eq!((r.mark.id.as_str(), r.mark.spread), (GATE, 1));
    assert_eq!(r.layout().title, r.book.entry(GATE).unwrap().title);
    r.act(Action::Back);
    assert_eq!(r.mark.id, WOOD);
    r.act(Action::Link("minecraft:stick".into()));
    assert!(!r.can_forward());
}

#[test]
fn named_recipes_appear_and_headings_keep_their_content() {
    for zh in [true, false] {
        let b = Book::load(zh);
        for e in &b.entries {
            let d = b.document(e.id, 5);
            let shown: Vec<_> = d
                .pages
                .iter()
                .flatten()
                .filter_map(|l| match l.kind {
                    Kind::Recipe(i) => Some(b.recipes[i].id),
                    _ => None,
                })
                .collect();
            if e.group == "tutorial" {
                for tag in e.body.split("<recipe_id id=\"").skip(1) {
                    let id = tag.split('"').next().unwrap();
                    assert!(shown.contains(&id), "{} 缺少配方 {id}", e.id);
                }
                for page in &d.pages[..d.pages.len() - 1] {
                    let last = page.last().unwrap();
                    assert!(
                        !matches!(last.kind, Kind::Heading(..) | Kind::Sub),
                        "{} 页末只剩标题 {}",
                        e.id,
                        last.text
                    );
                }
            }
        }
    }
}
