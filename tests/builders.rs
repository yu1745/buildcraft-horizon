//! Host tests for work package 20's snapshot data: the byte codec, rotation, rules, required
//! items and the security filters. No Horizon type is involved.

#[path = "../src/builders/snapshot/mod.rs"]
mod snapshot;
#[path = "../src/builders/task.rs"]
mod task;
#[path = "../src/builders/surface.rs"]
mod surface;
#[path = "../src/builders/robot.rs"]
mod robot;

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

// ---------------------------------------------------------------------------------------------
// Work package 21's robot contract (`IRobotBuilderTarget` as pure data).

#[derive(Clone, Debug)]
struct MockCell {
    world: &'static str,
    target: Option<&'static str>,
    can_place: bool,
    ready: bool,
    requirements: Vec<Stack>,
    requires_fluid: bool,
    hardness: f32,
    break_denied: bool,
    place_denied: bool,
    busy: bool,
    fail_break: bool,
    fail_build: bool,
    partial_build: bool,
}

impl MockCell {
    fn place(world: &'static str, target: &'static str, requirements: Vec<Stack>) -> Self {
        Self {
            world,
            target: Some(target),
            can_place: true,
            ready: true,
            requirements,
            requires_fluid: false,
            hardness: 1.5,
            break_denied: false,
            place_denied: false,
            busy: false,
            fail_break: false,
            fail_build: false,
            partial_build: false,
        }
    }

    fn debris(world: &'static str, target: &'static str, hardness: f32) -> Self {
        let mut cell = Self::place(world, target, Vec::new());
        cell.can_place = false;
        cell.ready = false;
        cell.hardness = hardness;
        cell
    }
}

struct MockTarget {
    builder: [i32; 3],
    cells: BTreeMap<[i32; 3], MockCell>,
    break_order: Vec<[i32; 3]>,
    place_order: Vec<[i32; 3]>,
    can_excavate: bool,
    need_material: bool,
    can_robots_build: bool,
}

impl MockTarget {
    fn new(cells: impl IntoIterator<Item = ([i32; 3], MockCell)>) -> Self {
        let cells: BTreeMap<_, _> = cells.into_iter().collect();
        let mut break_order: Vec<_> = cells.keys().copied().collect();
        break_order.sort();
        let place_order = break_order.clone();
        Self {
            builder: [0, 0, 0],
            cells,
            break_order,
            place_order,
            can_excavate: true,
            need_material: true,
            can_robots_build: true,
        }
    }

    fn cell(&self, at: [i32; 3]) -> &MockCell {
        self.cells.get(&at).expect("fixture cell")
    }

    fn cell_mut(&mut self, at: [i32; 3]) -> &mut MockCell {
        self.cells.get_mut(&at).expect("fixture cell")
    }
}

impl robot::RobotBuilderView for MockTarget {
    type Saved = &'static str;

    fn can_robots_build(&self) -> bool {
        self.can_robots_build
    }

    fn builder_pos(&self) -> [i32; 3] {
        self.builder
    }

    fn contains(&self, at: [i32; 3]) -> bool {
        self.cells.contains_key(&at)
    }

    fn can_excavate(&self) -> bool {
        self.can_excavate
    }

    fn need_material(&self) -> bool {
        self.need_material
    }

    fn break_order(&self) -> &[[i32; 3]] {
        &self.break_order
    }

    fn place_order(&self) -> &[[i32; 3]] {
        &self.place_order
    }

    fn is_busy(&self, at: [i32; 3]) -> bool {
        self.cells.get(&at).is_some_and(|cell| cell.busy)
    }

    fn check(&mut self, at: [i32; 3]) -> u8 {
        let Some(cell) = self.cells.get(&at) else { return task::CHECK_UNKNOWN };
        let target_air = cell.target.is_none();
        let empty = cell.world == "air";
        let correct = if target_air {
            empty
        } else {
            cell.target == Some(cell.world)
        };
        let can_place = !target_air && !correct && cell.can_place && cell.ready;
        task::classify(target_air, empty, correct, can_place)
    }

    fn is_empty(&self, at: [i32; 3]) -> bool {
        self.cell(at).world == "air"
    }

    fn is_block_correct(&self, at: [i32; 3]) -> bool {
        let cell = self.cell(at);
        match cell.target {
            None => cell.world == "air",
            Some(target) => cell.world == target,
        }
    }

    fn can_place(&self, at: [i32; 3]) -> bool {
        let cell = self.cell(at);
        cell.target.is_some() && cell.can_place && cell.ready
    }

    fn is_ready_to_place(&self, at: [i32; 3]) -> bool {
        self.cell(at).ready
    }

    fn requirements(&self, at: [i32; 3]) -> Vec<Stack> {
        self.cell(at).requirements.clone()
    }

    fn requires_fluid(&self, at: [i32; 3]) -> bool {
        self.cell(at).requires_fluid
    }

    fn hardness(&self, at: [i32; 3]) -> f32 {
        self.cell(at).hardness
    }

    fn break_denied(&self, at: [i32; 3]) -> bool {
        let cell = self.cell(at);
        cell.break_denied || cell.requires_fluid
    }

    fn place_denied(&self, at: [i32; 3]) -> bool {
        self.cell(at).place_denied
    }

    fn schematic_air(&self, at: [i32; 3]) -> bool {
        self.cell(at).target.is_none()
    }

    fn capture_block(&self, at: [i32; 3]) -> Self::Saved {
        self.cell(at).world
    }

    fn restore_block(&mut self, at: [i32; 3], saved: Self::Saved) {
        self.cell_mut(at).world = saved;
    }

    fn break_block(&mut self, at: [i32; 3]) -> bool {
        if self.cell(at).fail_break {
            return false;
        }
        self.cell_mut(at).world = "air";
        true
    }

    fn build_block(&mut self, at: [i32; 3]) -> bool {
        let cell = self.cell_mut(at);
        if cell.fail_build {
            if cell.partial_build {
                cell.world = "partial";
            }
            return false;
        }
        cell.world = cell.target.unwrap_or("air");
        true
    }
}

fn stack(item: &str, count: i32) -> Stack {
    Stack { item: item.into(), count, data: None }
}

#[test]
fn robot_energy_costs_match_balance_formulas() {
    assert_eq!(robot::placement_cost_100([0, 0, 0], [0, 0, 0]), 8);
    assert_eq!(robot::placement_cost_100([0, 0, 0], [1, 0, 0]), 10);
    assert_eq!(robot::placement_cost_100([0, 0, 0], [3, 4, 0]), 50);
    // floor(32 * (1.5 + 1)) = 80 MJ plus the 10-unit placement cost.
    assert_eq!(robot::breaking_cost_100([0, 0, 0], [1, 0, 0], 1.5, 1.0), 90);
    assert_eq!(robot::breaking_cost_100([0, 0, 0], [1, 0, 0], 0.5, 1.0), 58);
    // A huge hardness stops at the 10,000-unit extra cap.
    assert_eq!(robot::breaking_cost_100([0, 0, 0], [1, 0, 0], 500.0, 1.0), 10_010);
}

#[test]
fn robot_break_reservations_respect_zone_builder_busy_and_permissions() {
    let mut view = MockTarget::new([
        ([0, 0, 0], MockCell::place("air", "stone", vec![stack("minecraft:stone", 1)])),
        ([1, 0, 0], MockCell::debris("dirt", "stone", 0.5)),
        ([2, 0, 0], MockCell::debris("dirt", "stone", 0.5)),
        ([3, 0, 0], MockCell::debris("dirt", "stone", 0.5)),
        ([4, 0, 0], MockCell::debris("dirt", "stone", 0.5)),
    ]);
    view.break_order = vec![[0, 0, 0], [1, 0, 0], [2, 0, 0], [3, 0, 0], [4, 0, 0]];
    view.cell_mut([2, 0, 0]).break_denied = true;
    view.cell_mut([3, 0, 0]).busy = true;
    let zone = robot::Zone::new([0, 0, 0], [3, 0, 0]);
    let mut reservations = robot::Reservations::default();
    let tasks = robot::reserve_batch(&mut view, &mut reservations, 7, Some(zone), 4, 64, 128, 8);
    assert_eq!(tasks.len(), 1, "{tasks:?}");
    assert_eq!(tasks[0].target, [1, 0, 0]);
    assert_eq!(tasks[0].kind, robot::BuildKind::Break);
    assert_eq!(tasks[0].cost_100, 58);
    assert!(tasks[0].items.is_empty());
    assert_eq!(reservations.owner([1, 0, 0]), Some(7));
    assert_eq!(reservations.owner([2, 0, 0]), None);
    assert_eq!(reservations.owner([3, 0, 0]), None);
    assert_eq!(reservations.owner([4, 0, 0]), None);

    // Nothing can be reserved twice, by this robot or another one.
    assert!(robot::reserve_batch(&mut view, &mut reservations, 7, Some(zone), 4, 64, 128, 8).is_empty());
    assert!(robot::reserve_batch(&mut view, &mut reservations, 9, Some(zone), 4, 64, 128, 8).is_empty());
    reservations.release(7, Some([1, 0, 0]));
    let other = robot::reserve_batch(&mut view, &mut reservations, 9, Some(zone), 4, 64, 128, 8);
    assert_eq!(other.len(), 1);
    assert_eq!(other[0].target, [1, 0, 0]);
    assert_eq!(reservations.owner([1, 0, 0]), Some(9));
    reservations.release(9, None);
    assert!(reservations.is_empty());

    // With excavation off, break candidates are not requested at all.
    view.can_excavate = false;
    assert!(robot::reserve_batch(&mut view, &mut reservations, 7, Some(zone), 4, 64, 128, 8).is_empty());
}

#[test]
fn robot_place_batch_merges_requirements_and_enforces_stack_slots_and_items() {
    let fixture = || {
        let mut view = MockTarget::new([
            ([1, 0, 0], MockCell::place("air", "stone", vec![stack("minecraft:stone", 1), stack("minecraft:stone", 1)])),
            ([2, 0, 0], MockCell::place("air", "oak_planks", vec![stack("minecraft:oak_planks", 3)])),
            ([3, 0, 0], MockCell::place("air", "dirt", vec![stack("minecraft:dirt", 65)])),
            ([4, 0, 0], MockCell::place("air", "glass", vec![stack("minecraft:glass", 1)])),
            ([5, 0, 0], MockCell::place("air", "sand", vec![stack("minecraft:sand", 1)])),
            ([6, 0, 0], MockCell::place("air", "oak_log", vec![stack("minecraft:oak_log", 1)])),
            ([7, 0, 0], MockCell::place("air", "chest", vec![stack("minecraft:chest", 1), stack("minecraft:stone", 4)])),
        ]);
        view.can_excavate = false;
        view.cell_mut([4, 0, 0]).requires_fluid = true;
        view.cell_mut([5, 0, 0]).place_denied = true;
        view.cell_mut([6, 0, 0]).can_place = false;
        view
    };

    // Three slots fit stone(2) + planks(3) + chest(1) + stone(4) = three distinct stacks.
    let mut view = fixture();
    let mut reservations = robot::Reservations::default();
    let tasks = robot::reserve_batch(&mut view, &mut reservations, 1, None, 3, 64, 128, 8);
    assert_eq!(tasks.len(), 3, "{tasks:?}");
    assert_eq!(tasks[0].target, [1, 0, 0]);
    assert_eq!(tasks[0].items, vec![stack("minecraft:stone", 2)]);
    assert_eq!(tasks[0].cost_100, 10);
    assert_eq!(tasks[1].target, [2, 0, 0]);
    assert_eq!(tasks[1].items, vec![stack("minecraft:oak_planks", 3)]);
    assert_eq!(tasks[2].target, [7, 0, 0]);
    assert_eq!(
        tasks[2].items,
        vec![stack("minecraft:chest", 1), stack("minecraft:stone", 4)]
    );
    // Rejected cells were never reserved.
    for at in [[3, 0, 0], [4, 0, 0], [5, 0, 0], [6, 0, 0]] {
        assert_eq!(reservations.owner(at), None, "{at:?}");
    }

    // Two cargo slots cannot hold the three distinct stacks: the third task is released and the
    // batch stops at the prefix.
    let mut view = fixture();
    let mut reservations = robot::Reservations::default();
    let tasks = robot::reserve_batch(&mut view, &mut reservations, 1, None, 2, 64, 128, 8);
    assert_eq!(tasks.iter().map(|task| task.target).collect::<Vec<_>>(), vec![[1, 0, 0], [2, 0, 0]]);
    assert_eq!(reservations.owner([7, 0, 0]), None);

    // Four carried items stop after the two-stone task.
    let mut view = fixture();
    let mut reservations = robot::Reservations::default();
    let tasks = robot::reserve_batch(&mut view, &mut reservations, 1, None, 4, 64, 4, 8);
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].target, [1, 0, 0]);
    assert_eq!(reservations.owner([2, 0, 0]), None);

    // Even the first task respects max_items: a five-item cell with a four-item cap reserves
    // nothing and leaves no dangling claim.
    let mut view = MockTarget::new([
        ([1, 0, 0], MockCell::place("air", "stone", vec![stack("minecraft:stone", 5)])),
    ]);
    view.can_excavate = false;
    let mut reservations = robot::Reservations::default();
    assert!(robot::reserve_batch(&mut view, &mut reservations, 1, None, 4, 64, 4, 8).is_empty());
    assert!(reservations.is_empty());

    // A creative/no-material blueprint reserves the cell with no carried items.
    let mut view = fixture();
    view.need_material = false;
    let mut reservations = robot::Reservations::default();
    let tasks = robot::reserve_batch(&mut view, &mut reservations, 1, None, 1, 64, 1, 1);
    assert_eq!(tasks.len(), 1);
    assert!(tasks[0].items.is_empty());
}

#[test]
fn robot_execute_commits_noops_and_rejects_forged_tasks() {
    let mut view = MockTarget::new([
        ([1, 0, 0], MockCell::place("air", "glass", vec![stack("minecraft:glass", 2), stack("minecraft:stone", 1)])),
        ([2, 0, 0], MockCell::debris("dirt", "stone", 0.5)),
        ([3, 0, 0], MockCell::place("air", "stone", vec![stack("minecraft:stone", 1)])),
        ([4, 0, 0], MockCell::place("air", "stone", vec![stack("minecraft:stone", 1)])),
        ([5, 0, 0], MockCell::place("air", "stone", vec![stack("minecraft:stone", 1)])),
        ([6, 0, 0], MockCell::debris("dirt", "stone", 0.5)),
        ([7, 0, 0], MockCell::place("air", "stone", vec![stack("minecraft:stone", 1)])),
        ([8, 0, 0], MockCell::place("air", "diamond_block", vec![stack("minecraft:diamond", 1)])),
    ]);
    view.place_order = vec![[1, 0, 0], [3, 0, 0], [4, 0, 0], [5, 0, 0], [7, 0, 0], [8, 0, 0]];
    view.break_order = vec![[2, 0, 0], [6, 0, 0]];
    let mut reservations = robot::Reservations::default();
    let mut cargo = robot::Cargo::new(4, 64);
    cargo.contents[0] = Some(stack("minecraft:glass", 3));
    cargo.contents[1] = Some(stack("minecraft:stone", 5));

    // Place: committed, requirements consumed, claim released.
    // Excavation would come first in BCCE's batch, so keep it off while testing placement.
    view.can_excavate = false;
    let tasks = robot::reserve_batch(&mut view, &mut reservations, 1, None, 4, 64, 128, 1);
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].target, [1, 0, 0]);
    assert_eq!(robot::execute_task(&mut view, &mut reservations, 2, &tasks[0], &mut cargo), robot::Outcome::Failed);
    assert_eq!(reservations.owner([1, 0, 0]), Some(1));
    assert_eq!(view.cell([1, 0, 0]).world, "air");
    assert_eq!(robot::execute_task(&mut view, &mut reservations, 1, &tasks[0], &mut cargo), robot::Outcome::Committed);
    assert_eq!(view.cell([1, 0, 0]).world, "glass");
    assert_eq!(cargo.count(&stack("minecraft:glass", 1)), 1);
    assert_eq!(cargo.count(&stack("minecraft:stone", 1)), 4);
    assert!(reservations.is_empty());

    // Already built: Noop spends nothing and changes nothing.
    assert_eq!(robot::execute_task(&mut view, &mut reservations, 1, &tasks[0], &mut cargo), robot::Outcome::Noop);
    assert_eq!(cargo.count(&stack("minecraft:glass", 1)), 1);
    assert_eq!(cargo.count(&stack("minecraft:stone", 1)), 4);
    assert!(reservations.is_empty());

    // Break: committed, then a second run is a Noop because the target is already air.
    view.can_excavate = true;
    let breaks = robot::reserve_batch(&mut view, &mut reservations, 1, None, 4, 64, 128, 1);
    assert_eq!(breaks[0].kind, robot::BuildKind::Break);
    assert_eq!(breaks[0].target, [2, 0, 0]);
    assert_eq!(breaks[0].cost_100, 68);
    assert_eq!(robot::execute_task(&mut view, &mut reservations, 1, &breaks[0], &mut cargo), robot::Outcome::Committed);
    assert_eq!(view.cell([2, 0, 0]).world, "air");
    assert_eq!(robot::execute_task(&mut view, &mut reservations, 1, &breaks[0], &mut cargo), robot::Outcome::Noop);
    assert!(reservations.is_empty());

    // Forged requirements: Failed, no world change, no material taken, claim released.
    reservations.try_reserve(1, [3, 0, 0]);
    let mut forged = robot::RobotBuildTask {
        target: [3, 0, 0],
        kind: robot::BuildKind::Place,
        cost_100: 10,
        items: vec![stack("minecraft:stone", 2)],
        fluids: Vec::new(),
    };
    assert_eq!(robot::execute_task(&mut view, &mut reservations, 1, &forged, &mut cargo), robot::Outcome::Failed);
    assert_eq!(view.cell([3, 0, 0]).world, "air");
    assert_eq!(cargo.count(&stack("minecraft:stone", 1)), 4);
    assert!(reservations.is_empty());

    // Wrong energy cost: Failed as well.
    forged.items = vec![stack("minecraft:stone", 1)];
    forged.cost_100 += 1;
    reservations.try_reserve(1, [3, 0, 0]);
    assert_eq!(robot::execute_task(&mut view, &mut reservations, 1, &forged, &mut cargo), robot::Outcome::Failed);
    assert_eq!(view.cell([3, 0, 0]).world, "air");

    // The blueprint requirement changed after reservation: the live view wins.
    let stale = robot::RobotBuildTask {
        target: [4, 0, 0],
        kind: robot::BuildKind::Place,
        cost_100: 10,
        items: vec![stack("minecraft:stone", 1)],
        fluids: Vec::new(),
    };
    reservations.try_reserve(1, [4, 0, 0]);
    view.cell_mut([4, 0, 0]).requirements = vec![stack("minecraft:stone", 2)];
    assert_eq!(robot::execute_task(&mut view, &mut reservations, 1, &stale, &mut cargo), robot::Outcome::Failed);
    assert_eq!(view.cell([4, 0, 0]).world, "air");
    assert!(reservations.is_empty());

    // A moved or replaced blueprint makes a persisted task expired.
    reservations.try_reserve(1, [5, 0, 0]);
    view.cells.remove(&[5, 0, 0]);
    let expired = robot::RobotBuildTask { target: [5, 0, 0], ..stale.clone() };
    assert_eq!(robot::execute_task(&mut view, &mut reservations, 1, &expired, &mut cargo), robot::Outcome::Failed);
    assert!(reservations.is_empty());

    // Excavation permission revoked after reservation.
    let break_task = robot::RobotBuildTask {
        target: [6, 0, 0],
        kind: robot::BuildKind::Break,
        cost_100: 108,
        items: Vec::new(),
        fluids: Vec::new(),
    };
    reservations.try_reserve(1, [6, 0, 0]);
    view.cell_mut([6, 0, 0]).break_denied = true;
    assert_eq!(robot::execute_task(&mut view, &mut reservations, 1, &break_task, &mut cargo), robot::Outcome::Failed);
    assert_eq!(view.cell([6, 0, 0]).world, "dirt");
    assert!(reservations.is_empty());

    // Placement that mutates partway and fails is rolled back to the original block.
    reservations.try_reserve(1, [7, 0, 0]);
    view.cell_mut([7, 0, 0]).fail_build = true;
    view.cell_mut([7, 0, 0]).partial_build = true;
    let rollback = robot::RobotBuildTask {
        target: [7, 0, 0],
        kind: robot::BuildKind::Place,
        cost_100: 10,
        items: vec![stack("minecraft:stone", 1)],
        fluids: Vec::new(),
    };
    assert_eq!(robot::execute_task(&mut view, &mut reservations, 1, &rollback, &mut cargo), robot::Outcome::Failed);
    assert_eq!(view.cell([7, 0, 0]).world, "air");
    assert_eq!(cargo.count(&stack("minecraft:stone", 1)), 4);
    assert!(reservations.is_empty());

    // Missing cargo: Failed and no change.
    let missing = robot::RobotBuildTask {
        target: [8, 0, 0],
        kind: robot::BuildKind::Place,
        cost_100: 10,
        items: vec![stack("minecraft:diamond", 1)],
        fluids: Vec::new(),
    };
    reservations.try_reserve(1, [8, 0, 0]);
    assert_eq!(robot::execute_task(&mut view, &mut reservations, 1, &missing, &mut cargo), robot::Outcome::Failed);
    assert_eq!(view.cell([8, 0, 0]).world, "air");
    assert!(reservations.is_empty());
}

#[test]
fn robot_cargo_and_requirement_merging_handle_split_stacks() {
    let merged = robot::merge_requirements(&[
        stack("minecraft:stone", 2),
        stack("minecraft:dirt", 1),
        stack("minecraft:stone", 3),
    ]);
    assert_eq!(merged, vec![stack("minecraft:stone", 5), stack("minecraft:dirt", 1)]);
    assert_eq!(
        robot::split_requirements(&[stack("minecraft:stone", 70)], 64),
        vec![stack("minecraft:stone", 64), stack("minecraft:stone", 6)]
    );
    let mut cargo = robot::Cargo::from_contents(
        2,
        64,
        vec![Some(stack("minecraft:stone", 64)), Some(stack("minecraft:stone", 10))],
    );
    assert!(cargo.has(&[stack("minecraft:stone", 70)]));
    assert!(cargo.consume(&[stack("minecraft:stone", 70)]));
    assert_eq!(cargo.contents, vec![None, Some(stack("minecraft:stone", 4))]);
    assert!(!cargo.has(&[stack("minecraft:stone", 5)]));
    assert!(!cargo.consume(&[stack("minecraft:stone", 5)]));
    assert_eq!(cargo.contents, vec![None, Some(stack("minecraft:stone", 4))]);
}

#[test]
fn asymmetric_boxes_shift_past_builder_and_skip_overlapping_path_steps() {
    let low = [-7, 4, 9];
    let size = [4, 2, 7];
    let builder = [-6, 5, 13];
    assert_eq!(task::shift_off_builder(low, size, builder, [1, 0, 0]), [-5, 4, 9]);
    assert_eq!(task::shift_off_builder(low, size, builder, [0, 0, -1]), [-7, 4, 6]);
    assert_eq!(task::shift_off_builder(low, size, [-6, 6, 13], [0, 0, -1]), low);
    let boxes = [
        (low, [-4, 5, 15]),
        ([-4, 5, 15], [-1, 6, 21]),
        ([-5, 4, 16], [-2, 5, 22]),
        ([-4, 6, 18], [-1, 7, 24]),
    ];
    assert_eq!(task::next_disjoint_base(&boxes, 0), Some(2));
    assert_eq!(task::next_disjoint_base(&boxes, 1), None);
    assert_eq!(task::next_disjoint_base(&boxes, 2), Some(3));
    assert_eq!(task::next_disjoint_base(&boxes, 3), None);
}

#[test]
fn sliced_orders_match_full_sorts_and_emit_bounded_slices() {
    let mut positions = Vec::new();
    for y in 0..17 {
        for z in 0..29 {
            for x in 0..41 {
                positions.push([x + (y % 3), y, z - 7]);
            }
        }
    }
    assert!(positions.len() > task::ORDER_CHUNK);
    let center = [20.0, 8.5, 7.0];
    let builder = [3, 2, -4];
    let full = [
        task::sort_break_order(&positions, center, builder),
        task::sort_place_order(&positions, builder),
        task::sort_check_order(&positions, center),
    ];
    for kind in 0..3u8 {
        let mut state = task::OrderState::default();
        let mut steps = 0;
        let mut last = 0usize;
        loop {
            let done = state.step(&positions, kind, center, builder);
            steps += 1;
            let emitted = state.output.len() - last;
            last = state.output.len();
            assert!(emitted <= task::ORDER_MERGE_PER_TICK, "kind {kind} emitted {emitted}");
            if done {
                break;
            }
            assert!(steps < 100, "slice sort did not finish");
        }
        assert_eq!(state.output, full[kind as usize], "kind {kind}");
        assert!(steps > 1, "large order should take several ticks");
    }
}

#[allow(dead_code)]
#[path = "config_runtime.rs"]
mod config;

#[test]
fn configured_builder_accounts_for_real_energy_and_progress() {
    config::apply("buildcraft:balance/machine/use_config=true\n\
        buildcraft:balance/machine/buildcraftbuilders/builder/placement_energy_mj_per_block=1.5\n\
        buildcraft:balance/machine/buildcraftbuilders/builder/progress_per_mj=3\n\
        buildcraft:balance/machine/buildcraftbuilders/builder/max_work_mj_per_tick=20");
    assert_eq!(task::place_target([2, 1, 1], [6, 4, 1]), 7_500_000);
    assert_eq!(task::power_wanted(10), 4);
    assert_eq!(task::progress_from_extracted(10, 3), 9);
    assert_eq!(task::max_work_power(100_000_000, 100_000_000), 20_000_000);
}

#[test]
fn robot_work_settings_preserve_delay_order_and_cap_dig_cost() {
    let default = config::robot_work();
    assert_eq!((default.shear, default.hive, default.harvest, default.cast), (12, 13, 14, 12));
    config::apply("buildcraft:balance/robot/use_config=true\n\
        buildcraft:balance/robot/actions/beehive_delay_ticks=6\n\
        buildcraft:balance/robot/actions/plant_delay_ticks=5\n\
        buildcraft:balance/robot/actions/cast_windup_ticks=1\n\
        buildcraft:balance/robot/builder/placement_min_mj=0.15\n\
        buildcraft:balance/robot/builder/placement_mj_per_block=0.125\n\
        buildcraft:balance/robot/builder/breaking_energy_multiplier=2.0\n\
        buildcraft:balance/robot/builder/breaking_max_extra_mj=0.8");
    let c = config::robot_work();
    assert_eq!((c.hive, c.plant, c.cast), (7, 7, 1));
    assert_eq!(robot::placement_cost_100([0; 3], [1, 0, 0]), 15);
    assert_eq!(robot::placement_cost_100([0; 3], [3, 0, 0]), 38);
    assert_eq!(robot::breaking_cost_100([0; 3], [3, 0, 0], 0., 1.), 102);
    assert_eq!(robot::breaking_cost_100([0; 3], [3, 0, 0], 1., 1.), 118);
}
