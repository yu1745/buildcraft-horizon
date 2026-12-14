#!/usr/bin/env python3
"""Merges BCCE's builder rule files and adds the 1.21.1 registry ids that BCCE's old
selectors no longer name.

    tools/wp20_rules.py --source .build-bcce-src --output assets/buildcraftbuilders/horizon
"""
import argparse
import json
import pathlib

ROOT = "src/main/resources/assets/buildcraftbuilders/compat/buildcraft/builders"

WOODS = ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "mangrove", "cherry",
         "pale_oak", "bamboo", "crimson", "warped"]
COLORS = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray",
          "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"]


def modern_rules():
    rules = []

    def add(selectors, **fields):
        rule = {"selectors": selectors}
        rule.update(fields)
        rules.append(rule)

    # A barrel is a generic 27-slot container; chests already match BCCE's own selector.
    add(["minecraft:barrel"], requiredExtractors=[
        {"type": "item_from_block"},
        {"type": "items_list", "path": ["Items"]},
    ])

    # 1.21 split every sign and door into a block per wood.
    for wood in WOODS:
        sign = f"minecraft:{wood}_sign"
        add([sign, f"minecraft:{wood}_wall_sign"], requiredExtractors=[
            {"type": "constant", "items": [{"item": sign}]},
        ])
        hanging = f"minecraft:{wood}_hanging_sign"
        add([hanging, f"minecraft:{wood}_wall_hanging_sign"], requiredExtractors=[
            {"type": "constant", "items": [{"item": hanging}]},
        ])
        door = f"minecraft:{wood}_door"
        add([f"{door}[half=lower]"], requiredExtractors=[
            {"type": "constant", "items": [{"item": door}]},
        ])
        add([f"{door}[half=upper]"], requiredExtractors=[])
        add([f"{door}[half=upper]"], updateBlockOffsets=[])

    # Beds: one item places both halves; only the foot costs one.
    for color in COLORS:
        bed = f"minecraft:{color}_bed"
        add([f"{bed}[part=foot]"], requiredExtractors=[
            {"type": "constant", "items": [{"item": bed}]},
        ])
        add([f"{bed}[part=head]"], requiredExtractors=[])

    # 1.21 rails keep `shape` and `powered` as runtime state.
    add(["minecraft:rail", "minecraft:powered_rail", "minecraft:detector_rail",
         "minecraft:activator_rail"], ignoredProperties=["shape", "powered"])

    # Levers and buttons: the support is behind the wall face or below/above the other two.
    for face, offset in [("floor", [0, -1, 0]), ("ceiling", [0, 1, 0])]:
        add([f"minecraft:lever[face={face}]", f"minecraft:stone_button[face={face}]"],
            requiredBlockOffsets=[offset])
    for facing, offset in [("north", [0, 0, 1]), ("south", [0, 0, -1]),
                           ("west", [1, 0, 0]), ("east", [-1, 0, 0])]:
        add([f"minecraft:lever[face=wall,facing={facing}]",
             f"minecraft:stone_button[face=wall,facing={facing}]"],
            requiredBlockOffsets=[offset])
    for wood in WOODS:
        button = f"minecraft:{wood}_button"
        add([f"{button}[face=floor]"], requiredBlockOffsets=[[0, -1, 0]])
        add([f"{button}[face=ceiling]"], requiredBlockOffsets=[[0, 1, 0]])
        for facing, offset in [("north", [0, 0, 1]), ("south", [0, 0, -1]),
                               ("west", [1, 0, 0]), ("east", [-1, 0, 0])]:
            add([f"{button}[face=wall,facing={facing}]"], requiredBlockOffsets=[offset])

    # Wall torches are their own blocks in 1.21; the support is opposite `facing`.
    for torch in ["minecraft:wall_torch", "minecraft:redstone_wall_torch"]:
        for facing, offset in [("north", [0, 0, 1]), ("south", [0, 0, -1]),
                               ("west", [1, 0, 0]), ("east", [-1, 0, 0])]:
            add([f"{torch}[facing={facing}]"], requiredBlockOffsets=[offset])

    # The old unlit/lit block ids are states now.
    add(["minecraft:repeater"], requiredExtractors=[
        {"type": "constant", "items": [{"item": "minecraft:repeater"}]},
    ], placeBlock="minecraft:repeater",
        canBeReplacedWithBlocks=["minecraft:repeater"])
    add(["minecraft:comparator"], requiredExtractors=[
        {"type": "constant", "items": [{"item": "minecraft:comparator"}]},
    ], placeBlock="minecraft:comparator", ignoredProperties=["powered"],
        canBeReplacedWithBlocks=["minecraft:comparator"])
    add(["minecraft:redstone_ore", "minecraft:deepslate_redstone_ore"], requiredExtractors=[
        {"type": "constant", "items": [{"item": "minecraft:redstone_ore"}]},
    ], placeBlock="minecraft:redstone_ore",
        canBeReplacedWithBlocks=["minecraft:redstone_ore", "minecraft:deepslate_redstone_ore"])
    add(["minecraft:redstone_torch", "minecraft:redstone_wall_torch"], requiredExtractors=[
        {"type": "constant", "items": [{"item": "minecraft:redstone_torch"}]},
    ], placeBlock="minecraft:redstone_torch",
        canBeReplacedWithBlocks=["minecraft:redstone_torch", "minecraft:redstone_wall_torch"])
    add(["minecraft:redstone_lamp"], ignoredProperties=["lit"])
    add(["minecraft:furnace"], ignoredProperties=["lit"],
        canBeReplacedWithBlocks=["minecraft:furnace"])

    return rules


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--source", default=".build-bcce-src")
    parser.add_argument("--output", default="assets/buildcraftbuilders/horizon")
    args = parser.parse_args()
    base = pathlib.Path(args.source) / ROOT
    index = json.loads((base / "index.json").read_text(encoding="utf-8"))
    merged = []
    for name in index:
        merged.extend(json.loads((base / f"{name}.json").read_text(encoding="utf-8")))
    merged.extend(modern_rules())
    out = pathlib.Path(args.output)
    out.mkdir(parents=True, exist_ok=True)
    (out / "builders_rules.json").write_text(
        json.dumps(merged, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"wrote {len(merged)} rules to {out / 'builders_rules.json'}")


if __name__ == "__main__":
    main()
