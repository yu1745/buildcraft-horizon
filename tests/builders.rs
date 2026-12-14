//! Host tests for work package 20's snapshot data: the byte codec, rotation, rules, required
//! items and the security filters. No Horizon type is involved.

#[path = "../src/builders/snapshot/mod.rs"]
mod snapshot;
#[path = "../src/builders/task.rs"]
mod task;

use std::collections::BTreeMap;

use snapshot::nbt::Nbt;
use snapshot::rules::{Lookup, RuleSet, Stack};
use snapshot::schematic::{self, BlockKind, SchematicBlock};
use snapshot::snap::{self, Header, Snapshot};

#[test]
fn palette_full_rejects_a_new_state_but_keeps_known_ones() {
    let mut palette = Vec::new();
    let mut known = BTreeMap::new();
    for index in 0..snap::MAX_PALETTE {
        let mut block = SchematicBlock::air();
        block.kind = BlockKind::Default;
        block.state = format!("minecraft:test_{index}");
        block.place_block = block.state.clone();
        assert_eq!(snap::palette_index(&mut palette, &mut known, block), Some(index as u16));
    }
    let mut extra = SchematicBlock::air();
    extra.kind = BlockKind::Default;
    extra.state = "minecraft:test_extra".into();
    extra.place_block = extra.state.clone();
    assert_eq!(snap::palette_index(&mut palette, &mut known, extra), None);
    assert_eq!(palette.len(), snap::MAX_PALETTE);
    // A content already in the palette still resolves when the palette is full.
    let mut same = SchematicBlock::air();
    same.kind = BlockKind::Default;
    same.state = "minecraft:test_7".into();
    same.place_block = same.state.clone();
    assert_eq!(snap::palette_index(&mut palette, &mut known, same), Some(7));
}

#[test]
fn hanging_entities_take_their_block_and_facing_from_nbt() {
    let frame = Nbt::compound([
        ("block_pos", Nbt::IntArray(vec![1, 2, 3])),
        ("Facing", Nbt::Byte(5)),
    ]);
    assert_eq!(schematic::hanging_from_nbt(&frame, [9, 9, 9]), ([1, 2, 3], 5));
    // A painting's `facing` is a 2D direction: south 0, west 1, north 2, east 3.
    for (raw, want) in [(0i8, 3u8), (1, 4), (2, 2), (3, 5)] {
        let painting = Nbt::compound([
            ("block_pos", Nbt::IntArray(vec![-4, 7, 8])),
            ("facing", Nbt::Byte(raw)),
        ]);
        assert_eq!(schematic::hanging_from_nbt(&painting, [0, 0, 0]), ([-4, 7, 8], want));
    }
    // Anything else has no attachment position of its own and faces north.
    let plain = Nbt::compound([("id", Nbt::String("minecraft:armor_stand".into()))]);
    assert_eq!(schematic::hanging_from_nbt(&plain, [4, 5, 6]), ([4, 5, 6], 2));
}

#[test]
fn tall_plants_and_falling_blocks_cover_the_121_ids() {
    for name in [
        "sunflower", "lilac", "rose_bush", "peony", "tall_grass", "large_fern", "pitcher_plant", "tall_seagrass",
    ] {
        let lower = format!("minecraft:{name}[half=lower]");
        let upper = format!("minecraft:{name}[half=upper]");
        assert!(!schematic::is_secondary_half(&lower), "{lower}");
        assert!(schematic::is_secondary_half(&upper), "{upper}");
        assert_eq!(schematic::second_half(&lower), Some([0, 1, 0]), "{lower}");
        assert_eq!(schematic::virtual_required_offsets(&lower), vec![[0, -1, 0]], "{lower}");
    }
    for name in [
        "sand",
        "red_sand",
        "gravel",
        "dragon_egg",
        "scaffolding",
        "anvil",
        "chipped_anvil",
        "damaged_anvil",
        "red_concrete_powder",
    ] {
        let state = format!("minecraft:{name}");
        assert!(schematic::virtual_required_offsets(&state).contains(&[0, -1, 0]), "{state}");
    }
}

#[test]
fn a_blueprint_starts_with_air_at_palette_zero() {
    let snapshot = Snapshot::blueprint([2, 1, 2], 2);
    assert_eq!(snapshot.palette.len(), 1);
    assert_eq!(snapshot.palette_index([0, 0, 0]), Some(0));
    assert_eq!(snapshot.palette_index([1, 0, 1]), Some(0));
    assert!(!snapshot.filled([0, 0, 0]));
    assert!(!snapshot.filled([1, 0, 1]));
}

#[test]
fn snapshot_fetch_access_is_operator_owner_or_item_holder() {
    let base = snap::FetchAccess { permission: 0, owner: Some(10), player: 20, holds_key: false };
    assert!(!base.allows());
    assert!(snap::FetchAccess { permission: 2, ..base }.allows());
    assert!(snap::FetchAccess { owner: Some(20), ..base }.allows());
    assert!(snap::FetchAccess { holds_key: true, ..base }.allows());
    assert!(!snap::FetchAccess { permission: 1, owner: None, ..base }.allows());
}

#[test]
fn rotation_keeps_the_properties_vanilla_keeps() {
    use snapshot::rotate::rotate_state;

    // (input, the state after 0, 1, 2 and 3 clockwise quarter turns). Every state is spelled
    // with its properties in the order `rotate_state` writes them, so the whole string is
    // compared; no case is a plain round trip.
    let cases: &[(&str, [&str; 4])] = &[
        (
            "minecraft:oak_stairs[facing=east,half=top,shape=inner_left,waterlogged=false]",
            [
                "minecraft:oak_stairs[facing=east,half=top,shape=inner_left,waterlogged=false]",
                "minecraft:oak_stairs[facing=south,half=top,shape=inner_left,waterlogged=false]",
                "minecraft:oak_stairs[facing=west,half=top,shape=inner_left,waterlogged=false]",
                "minecraft:oak_stairs[facing=north,half=top,shape=inner_left,waterlogged=false]",
            ],
        ),
        (
            "minecraft:oak_door[facing=west,half=upper,hinge=right,open=true,powered=false]",
            [
                "minecraft:oak_door[facing=west,half=upper,hinge=right,open=true,powered=false]",
                "minecraft:oak_door[facing=north,half=upper,hinge=right,open=true,powered=false]",
                "minecraft:oak_door[facing=east,half=upper,hinge=right,open=true,powered=false]",
                "minecraft:oak_door[facing=south,half=upper,hinge=right,open=true,powered=false]",
            ],
        ),
        (
            "minecraft:chest[facing=north,type=left,waterlogged=false]",
            [
                "minecraft:chest[facing=north,type=left,waterlogged=false]",
                "minecraft:chest[facing=east,type=left,waterlogged=false]",
                "minecraft:chest[facing=south,type=left,waterlogged=false]",
                "minecraft:chest[facing=west,type=left,waterlogged=false]",
            ],
        ),
        (
            "minecraft:oak_log[axis=x]",
            ["minecraft:oak_log[axis=x]", "minecraft:oak_log[axis=z]", "minecraft:oak_log[axis=x]", "minecraft:oak_log[axis=z]"],
        ),
        (
            "minecraft:rail[shape=north_south,waterlogged=false]",
            [
                "minecraft:rail[shape=north_south,waterlogged=false]",
                "minecraft:rail[shape=east_west,waterlogged=false]",
                "minecraft:rail[shape=north_south,waterlogged=false]",
                "minecraft:rail[shape=east_west,waterlogged=false]",
            ],
        ),
        (
            "minecraft:rail[shape=south_east,waterlogged=false]",
            [
                "minecraft:rail[shape=south_east,waterlogged=false]",
                "minecraft:rail[shape=south_west,waterlogged=false]",
                "minecraft:rail[shape=north_west,waterlogged=false]",
                "minecraft:rail[shape=north_east,waterlogged=false]",
            ],
        ),
        (
            "minecraft:powered_rail[powered=false,shape=ascending_east,waterlogged=false]",
            [
                "minecraft:powered_rail[powered=false,shape=ascending_east,waterlogged=false]",
                "minecraft:powered_rail[powered=false,shape=ascending_south,waterlogged=false]",
                "minecraft:powered_rail[powered=false,shape=ascending_west,waterlogged=false]",
                "minecraft:powered_rail[powered=false,shape=ascending_north,waterlogged=false]",
            ],
        ),
        (
            "minecraft:jigsaw[orientation=north_up]",
            [
                "minecraft:jigsaw[orientation=north_up]",
                "minecraft:jigsaw[orientation=east_up]",
                "minecraft:jigsaw[orientation=south_up]",
                "minecraft:jigsaw[orientation=west_up]",
            ],
        ),
        (
            "minecraft:vine[east=false,north=false,south=true,up=false,west=true]",
            [
                "minecraft:vine[east=false,north=false,south=true,up=false,west=true]",
                "minecraft:vine[east=false,north=true,south=false,up=false,west=true]",
                "minecraft:vine[east=true,north=true,south=false,up=false,west=false]",
                "minecraft:vine[east=true,north=false,south=true,up=false,west=false]",
            ],
        ),
        (
            "minecraft:oak_fence[east=false,north=true,south=false,waterlogged=false,west=true]",
            [
                "minecraft:oak_fence[east=false,north=true,south=false,waterlogged=false,west=true]",
                "minecraft:oak_fence[east=true,north=true,south=false,waterlogged=false,west=false]",
                "minecraft:oak_fence[east=true,north=false,south=true,waterlogged=false,west=false]",
                "minecraft:oak_fence[east=false,north=false,south=true,waterlogged=false,west=true]",
            ],
        ),
        (
            "minecraft:redstone_wire[east=side,north=none,power=7,south=up,west=side]",
            [
                "minecraft:redstone_wire[east=side,north=none,power=7,south=up,west=side]",
                "minecraft:redstone_wire[east=none,north=side,power=7,south=side,west=up]",
                "minecraft:redstone_wire[east=side,north=up,power=7,south=none,west=side]",
                "minecraft:redstone_wire[east=up,north=side,power=7,south=side,west=none]",
            ],
        ),
        (
            "minecraft:oak_sign[rotation=3,waterlogged=false]",
            [
                "minecraft:oak_sign[rotation=3,waterlogged=false]",
                "minecraft:oak_sign[rotation=7,waterlogged=false]",
                "minecraft:oak_sign[rotation=11,waterlogged=false]",
                "minecraft:oak_sign[rotation=15,waterlogged=false]",
            ],
        ),
        (
            "minecraft:red_bed[facing=north,occupied=false,part=head]",
            [
                "minecraft:red_bed[facing=north,occupied=false,part=head]",
                "minecraft:red_bed[facing=east,occupied=false,part=head]",
                "minecraft:red_bed[facing=south,occupied=false,part=head]",
                "minecraft:red_bed[facing=west,occupied=false,part=head]",
            ],
        ),
    ];
    for (input, expected) in cases {
        for turns in 0..4 {
            assert_eq!(
                rotate_state(input, turns),
                expected[turns as usize],
                "{input} after {turns} quarter turns"
            );
        }
    }
}

struct Mock;

impl Lookup for Mock {
    fn item_for_block(&self, place: &str, _state: &str) -> Option<String> {
        (!place.is_empty() && place != "minecraft:air").then(|| place.to_owned())
    }

    fn item_from_nbt(&self, tag: &Nbt) -> Option<Stack> {
        let compound = tag.as_compound()?;
        let id = compound.get("id").and_then(Nbt::as_str)?.to_owned();
        let count = compound.get("Count").and_then(Nbt::as_i64).unwrap_or(1) as i32;
        Some(Stack { item: id, count, data: None })
    }

    fn fluid_from_nbt(&self, tag: &Nbt) -> Option<(String, u32)> {
        let compound = tag.as_compound()?;
        Some((
            compound.get("Fluid").and_then(Nbt::as_str)?.to_owned(),
            compound.get("Amount").and_then(Nbt::as_i64).unwrap_or(1000) as u32,
        ))
    }
}

const RULES: &str = r#"[
  {
    "selectors": ["minecraft:chest", "minecraft:trapped_chest"],
    "requiredExtractors": [
      {"type": "item_from_block"},
      {"type": "items_list", "path": ["Items"]}
    ]
  },
  {
    "selectors": ["minecraft:oak_door[half=lower]"],
    "requiredExtractors": [{"type": "constant", "items": [{"item": "minecraft:oak_door"}]}]
  },
  {
    "selectors": ["minecraft:oak_door[half=upper]"],
    "requiredExtractors": []
  },
  {
    "selectors": ["minecraft:oak_log"],
    "requiredExtractors": [{"type": "constant", "items": [{"item": "minecraft:oak_log"}]}]
  },
  {
    "selectors": ["minecraft:command_block"],
    "ignore": true
  },
  {
    "selectors": ["minecraft:beacon"],
    "requiredExtractors": [
      {"type": "constant",
       "items": [{"item": "minecraft:glass", "amount": 3}],
       "fluids": [{"fluid": "minecraft:water", "amount": 1000}]}
    ]
  },
  {
    "selectors": ["buildcraftfactory:tank"],
    "requiredExtractors": [{"type": "tank", "path": ["tanks", "tank"]}]
  }
]"#;

fn default_block(state: &str, place: &str, nbt: Option<Nbt>) -> SchematicBlock {
    SchematicBlock {
        kind: BlockKind::Default,
        state: state.into(),
        is_flowing: false,
        required_offsets: Vec::new(),
        ignored_properties: Vec::new(),
        tile_nbt: nbt.map(|nbt| encode(&nbt)),
        deferred: Vec::new(),
        tile_rotation: 0,
        place_block: place.into(),
        update_offsets: Vec::new(),
        replaceable: Vec::new(),
    }
}

/// A minimal network NBT encoder for the tests: only compounds, strings, ints, bytes and lists.
fn encode(tag: &Nbt) -> Vec<u8> {
    fn type_of(tag: &Nbt) -> u8 {
        match tag {
            Nbt::Byte(_) => 1,
            Nbt::Int(_) => 3,
            Nbt::String(_) => 8,
            Nbt::Compound(_) => 10,
            Nbt::List(_) => 9,
            _ => 0,
        }
    }
    fn body(out: &mut Vec<u8>, tag: &Nbt) {
        match tag {
            Nbt::Byte(value) => out.push(*value as u8),
            Nbt::Int(value) => out.extend_from_slice(&value.to_be_bytes()),
            Nbt::String(text) => {
                out.extend_from_slice(&(text.len() as u16).to_be_bytes());
                out.extend_from_slice(text.as_bytes());
            }
            Nbt::Compound(entries) => {
                for (key, value) in entries {
                    out.push(type_of(value));
                    out.extend_from_slice(&(key.len() as u16).to_be_bytes());
                    out.extend_from_slice(key.as_bytes());
                    body(out, value);
                }
                out.push(0);
            }
            Nbt::List(items) => {
                out.push(items.first().map(type_of).unwrap_or(0));
                out.extend_from_slice(&(items.len() as i32).to_be_bytes());
                for item in items {
                    body(out, item);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    out.push(10);
    out.extend_from_slice(&0u16.to_be_bytes());
    body(&mut out, tag);
    out
}

fn decode(bytes: &[u8]) -> Option<Nbt> {
    // The test encoder writes the root compound's type and empty name first; every value then
    // follows in the same order as `encode`.
    struct Cursor<'a> {
        bytes: &'a [u8],
        at: usize,
    }
    impl<'a> Cursor<'a> {
        fn byte(&mut self) -> Option<u8> {
            let value = *self.bytes.get(self.at)?;
            self.at += 1;
            Some(value)
        }
        fn short(&mut self) -> Option<u16> {
            let value = u16::from_be_bytes(self.bytes.get(self.at..self.at + 2)?.try_into().ok()?);
            self.at += 2;
            Some(value)
        }
        fn int(&mut self) -> Option<i32> {
            let value = i32::from_be_bytes(self.bytes.get(self.at..self.at + 4)?.try_into().ok()?);
            self.at += 4;
            Some(value)
        }
        fn text(&mut self) -> Option<String> {
            let length = self.short()? as usize;
            let text = self.bytes.get(self.at..self.at + length)?;
            self.at += length;
            String::from_utf8(text.to_vec()).ok()
        }
        fn body(&mut self, kind: u8) -> Option<Nbt> {
            Some(match kind {
                1 => Nbt::Byte(self.byte()? as i8),
                3 => Nbt::Int(self.int()?),
                8 => Nbt::String(self.text()?),
                9 => {
                    let kind = self.byte()?;
                    let length = self.int()?.max(0) as usize;
                    Nbt::List((0..length).map(|_| self.body(kind)).collect::<Option<Vec<_>>>()?)
                }
                10 => {
                    let mut entries = BTreeMap::new();
                    loop {
                        let kind = self.byte()?;
                        if kind == 0 {
                            break;
                        }
                        let key = self.text()?;
                        entries.insert(key, self.body(kind)?);
                    }
                    Nbt::Compound(entries)
                }
                _ => return None,
            })
        }
    }
    let mut cursor = Cursor { bytes, at: 0 };
    if cursor.byte()? != 10 {
        return None;
    }
    let _root_name = cursor.text()?;
    let tag = cursor.body(10)?;
    (cursor.at == bytes.len()).then_some(tag)
}

#[test]
fn rules_match_properties_and_nbt() {
    let rules = RuleSet::parse(RULES).unwrap();
    let mut properties = BTreeMap::new();
    properties.insert("half".into(), "lower".into());
    assert_eq!(rules.matching("minecraft:oak_door", &properties, None).len(), 1);
    properties.insert("half".into(), "upper".into());
    assert_eq!(rules.matching("minecraft:oak_door", &properties, None).len(), 1);
    assert!(rules.ignored("minecraft:command_block", &BTreeMap::new(), None));
    let (base, properties) = snapshot::rules::split_selector("minecraft:chest");
    let selector = snapshot::rules::Selector {
        base,
        properties,
        expressions: vec![snapshot::rules::Expression {
            key: vec!["Lock".into()],
            operation: snapshot::rules::Compare::Equal,
            value: Nbt::String("x".into()),
        }],
    };
    let nbt = Nbt::compound([("Lock", Nbt::String("x".into()))]);
    assert!(selector.matches("minecraft:chest", &BTreeMap::new(), Some(&nbt)));
    assert!(!selector.matches("minecraft:chest", &BTreeMap::new(), None));
}

#[test]
fn chest_contents_are_priced_and_stripped() {
    let rules = RuleSet::parse(RULES).unwrap();
    let mut properties = BTreeMap::new();
    properties.insert("facing".into(), "north".into());
    let matching = rules.matching("minecraft:chest", &properties, None);
    assert_eq!(matching.len(), 1);
    let paths = snapshot::rules::item_list_paths(&matching);
    assert_eq!(paths, vec![vec!["Items".to_owned()]]);
    let nbt = Nbt::compound([
        ("Items", Nbt::List(vec![
            Nbt::compound([("id", Nbt::String("minecraft:stone".into())), ("Count", Nbt::Byte(3))]),
            Nbt::compound([("id", Nbt::String("minecraft:dirt".into())), ("Count", Nbt::Byte(1))]),
        ])),
        ("CustomName", Nbt::String("keep".into())),
    ]);
    let block = default_block("minecraft:chest[facing=north,type=single]", "minecraft:chest", Some(nbt.clone()));
    let mut stripped = block.tile_nbt.as_deref().map(|_| nbt.clone()).unwrap();
    schematic::strip_inventory_paths(&mut stripped, &paths);
    assert!(stripped.get_path(&["Items".into()]).is_none());
    assert!(stripped.get_path(&["CustomName".into()]).is_some());
    let items = snapshot::rules::required_items(&matching, &block.state, &block.place_block, Some(&nbt), &Mock);
    assert_eq!(items.len(), 3, "{items:?}");
    let stone: i32 = items.iter().filter(|stack| stack.item == "minecraft:stone").map(|stack| stack.count).sum();
    assert_eq!(stone, 3);
    assert!(items.iter().any(|stack| stack.item == "minecraft:chest" && stack.count == 1));
}

#[test]
fn doors_charge_once_and_never_for_the_upper_half() {
    let rules = RuleSet::parse(RULES).unwrap();
    let matching = rules.matching("minecraft:oak_door", &BTreeMap::from([("half".into(), "lower".into())]), None);
    let block = default_block("minecraft:oak_door[facing=east,half=lower,hinge=left,open=false]", "minecraft:oak_door", None);
    let items = schematic::block_required_items(&matching, &block, None, &Mock, &decode);
    assert_eq!(items.iter().map(|stack| stack.count).sum::<i32>(), 1);
    let upper = default_block("minecraft:oak_door[facing=east,half=upper,hinge=left,open=false]", "minecraft:oak_door", None);
    assert!(schematic::block_required_items(&matching, &upper, None, &Mock, &decode).is_empty());
    assert_eq!(schematic::second_half(&block.state), Some([0, 1, 0]));
}

#[test]
fn blueprint_requirements_multiply_the_palette_count() {
    let rules = RuleSet::parse(RULES).unwrap();
    let mut blueprint = Snapshot::blueprint([2, 1, 2], 2);
    blueprint.palette.push(default_block("minecraft:oak_log[axis=y]", "minecraft:oak_log", None));
    for at in [[0, 0, 0], [1, 0, 0], [0, 0, 1]] {
        blueprint.set_palette_index(at, 1);
    }
    blueprint.compute_key();
    let items = blueprint.requirements(&rules, &Mock, &decode).items;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].item, "minecraft:oak_log");
    assert_eq!(items[0].count, 3);
}

#[test]
fn fluids_and_deferred_contents_are_not_free() {
    let rules = RuleSet::parse(RULES).unwrap();
    // A fluid constant and a tank are fluids, never item stacks.
    let beacon = rules.matching("minecraft:beacon", &BTreeMap::new(), None);
    let fluids = snapshot::rules::required_fluids(&beacon, None, &Mock);
    assert_eq!(fluids.len(), 1);
    assert_eq!(fluids[0].fluid, "minecraft:water");
    assert_eq!(fluids[0].amount, 1000);
    assert_eq!(
        snapshot::rules::required_items(&beacon, "minecraft:beacon", "minecraft:beacon", None, &Mock),
        vec![Stack { item: "minecraft:glass".into(), count: 3, data: None }]
    );

    let tank_nbt = Nbt::compound([("tanks", Nbt::compound([
        ("tank", Nbt::compound([("Fluid", Nbt::String("buildcraftenergy:oil".into())), ("Amount", Nbt::Int(4000))])),
    ]))]);
    let tank = rules.matching("buildcraftfactory:tank", &BTreeMap::new(), Some(&tank_nbt));
    let fluids = snapshot::rules::required_fluids(&tank, Some(&tank_nbt), &Mock);
    assert_eq!(fluids, vec![snapshot::rules::FluidAmount { fluid: "buildcraftenergy:oil".into(), amount: 4000 }]);
    assert!(snapshot::rules::required_items(&tank, "buildcraftfactory:tank", "buildcraftfactory:tank", Some(&tank_nbt), &Mock).is_empty());

    // A chest's own item is charged; its contents are deferred, and the full requirement has
    // both (five stone and two diamonds with their slots).
    let chest = rules.matching("minecraft:chest", &BTreeMap::new(), None);
    let mut block = default_block("minecraft:chest[facing=north,type=single]", "minecraft:chest", None);
    let stack = |slot: i8, id: &str, count: i8| {
        Nbt::compound([
            ("Slot", Nbt::Byte(slot)),
            ("id", Nbt::String(id.into())),
            ("Count", Nbt::Byte(count)),
        ])
    };
    block.deferred = vec![
        snapshot::schematic::DeferredStack { slot: 0, side: -1, nbt: encode(&stack(0, "minecraft:stone", 5)) },
        snapshot::schematic::DeferredStack { slot: 1, side: -1, nbt: encode(&stack(1, "minecraft:diamond", 2)) },
    ];
    let placement = schematic::placement_items(&chest, &block, None, &Mock);
    assert_eq!(placement, vec![Stack { item: "minecraft:chest".into(), count: 1, data: None }]);
    let full = schematic::block_required_items(&chest, &block, None, &Mock, &decode);
    assert!(full.iter().any(|stack| stack.item == "minecraft:chest" && stack.count == 1), "{full:?}");
    assert!(full.iter().any(|stack| stack.item == "minecraft:stone" && stack.count == 5), "{full:?}");
    assert!(full.iter().any(|stack| stack.item == "minecraft:diamond" && stack.count == 2), "{full:?}");
}

#[test]
fn fluids_in_a_blueprint_need_buckets() {
    let rules = RuleSet::parse(RULES).unwrap();
    let mut blueprint = Snapshot::blueprint([1, 1, 1], 2);
    blueprint.palette.push(SchematicBlock {
        kind: BlockKind::Fluid,
        state: "minecraft:water[level=0]".into(),
        is_flowing: false,
        required_offsets: Vec::new(),
        ignored_properties: Vec::new(),
        tile_nbt: None,
        deferred: Vec::new(),
        tile_rotation: 0,
        place_block: "minecraft:water".into(),
        update_offsets: Vec::new(),
        replaceable: Vec::new(),
    });
    blueprint.set_palette_index([0, 0, 0], 1);
    blueprint.compute_key();
    let required = blueprint.requirements(&rules, &Mock, &decode);
    assert!(required.items.is_empty(), "{required:?}");
    assert_eq!(required.fluids, vec![snapshot::rules::FluidAmount { fluid: "minecraft:water".into(), amount: 1000 }]);
}

#[test]
fn security_refuses_privileged_and_forged_blocks() {
    let rules = RuleSet::parse(RULES).unwrap();
    let command = default_block("minecraft:command_block[facing=up]", "minecraft:command_block", None);
    assert!(schematic::validate_default(&command, &[], Some("minecraft:command_block".into())).is_err());
    let log = default_block("minecraft:oak_log[axis=y]", "minecraft:oak_log", None);
    let matching = rules.matching("minecraft:oak_log", &BTreeMap::new(), None);
    assert!(schematic::validate_default(&log, &matching, Some("minecraft:oak_log".into())).is_ok());
    let mut forged = log.clone();
    forged.place_block = "minecraft:diamond_block".into();
    assert!(schematic::validate_default(&forged, &matching, Some("minecraft:oak_log".into())).is_err());
}

#[test]
fn header_survives_and_key_ignores_it() {
    let mut snapshot = Snapshot::blueprint([1, 1, 1], 2);
    snapshot.key.header = Some(Header { name: "named".into(), ..Header::default() });
    snapshot.compute_key();
    let bytes = snapshot.to_bytes();
    let read = Snapshot::from_bytes(&bytes).unwrap();
    assert_eq!(read.key.header.as_ref().unwrap().name, "named");
    let mut renamed = read.clone();
    renamed.key.header = Some(Header { name: "other".into(), ..Header::default() });
    renamed.compute_key();
    assert_eq!(renamed.key.hash, read.key.hash);
}
