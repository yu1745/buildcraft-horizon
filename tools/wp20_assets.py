#!/usr/bin/env python3
"""Generates the declarations work package 20 needs and no BCCE file maps onto.

 - `buildcraftbuilders:architect` and `:library`: their block states (BCCE carries a
   `waterlogged` property the block does not define), block/item declarations and the two menus;
 - the blueprint/template/schematic item models, a `buildcraftbuilders:used` range dispatch
   where BCCE uses item predicates (Horizon item models are range-dispatched);
 - the five creative-tab entries.

Run it through tools/import-wp20. Its files are listed in tools/manifests/bc-generated-wp20.json.
"""
import argparse
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from import_resources import json_bytes, load_json, write  # noqa: E402

GENERATED = "tools/manifests/bc-generated-wp20.json"
ARCHITECT = "buildcraftbuilders:architect"
LIBRARY = "buildcraftbuilders:library"
BLUEPRINT = "buildcraftbuilders:blueprint"
TEMPLATE = "buildcraftbuilders:template"
SCHEMATIC = "buildcraftbuilders:schematic_single"
FACINGS = ["north", "east", "south", "west"]


def block(facing_only: bool, valid: bool = False):
    properties = {
        "facing": {"type": "enum", "values": FACINGS},
    }
    default = {"facing": "north"}
    if valid:
        properties["valid"] = {"type": "boolean"}
        default["valid"] = "true"
    doc = {
        "template": "minecraft:iron_block",
        "item": False,
        "properties": {
            "hardness": 0.3,
            "explosion_resistance": 10.0,
            "occludes": False,
            "requires_tool": False,
        },
        "state_properties": properties,
        "default_state": default,
        "shapes": {"default": [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]},
        "collision_shapes": {"default": [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]},
    }
    return doc


def blockstate(model: str, valid: bool = False):
    variants = {}
    for index, facing in enumerate(FACINGS):
        y = {0: 0, 1: 90, 2: 180, 3: 270}[index]
        for flag in ([True, False] if valid else [None]):
            key = f"facing={facing}"
            if valid:
                key += f",valid={'true' if flag else 'false'}"
            apply = {"model": model}
            if y:
                apply["y"] = y
            variants[key] = apply
    return {"variants": variants}


def recipe_model(name: str, clean: str, used: str):
    return {
        "model": {
            "type": "minecraft:range_dispatch",
            "property": "buildcraftbuilders:used",
            "entries": [
                {"threshold": 0.5, "model": {"type": "minecraft:model", "model": used}},
            ],
            "fallback": {"type": "minecraft:model", "model": clean},
        }
    }


def generate(output: Path):
    files = {}
    files[Path("data/buildcraftbuilders/horizon/block/architect.json")] = json_bytes(block(True, True))
    files[Path("data/buildcraftbuilders/horizon/block/library.json")] = json_bytes(block(True))
    files[Path("assets/buildcraftbuilders/blockstates/architect.json")] = json_bytes(
        blockstate("buildcraftbuilders:block/architect_on", True)
    )
    files[Path("assets/buildcraftbuilders/blockstates/library.json")] = json_bytes(
        {"multipart": [
            {"when": {"facing": "north"}, "apply": {"model": "buildcraftbuilders:block/library"}},
            {"when": {"facing": "east"}, "apply": {"model": "buildcraftbuilders:block/library", "y": 90}},
            {"when": {"facing": "south"}, "apply": {"model": "buildcraftbuilders:block/library", "y": 180}},
            {"when": {"facing": "west"}, "apply": {"model": "buildcraftbuilders:block/library", "y": 270}},
        ]}
    )
    # The `_off` model is kept for the invalid state's look; the blockstate above is the one the
    # host loads, so swap it per state below in one file.
    variants = json.loads(files[Path("assets/buildcraftbuilders/blockstates/architect.json")])
    for key, apply in variants["variants"].items():
        apply["model"] = (
            "buildcraftbuilders:block/architect_on"
            if "valid=true" in key
            else "buildcraftbuilders:block/architect_off"
        )
    files[Path("assets/buildcraftbuilders/blockstates/architect.json")] = json_bytes(variants)

    for name in (ARCHITECT, LIBRARY):
        short = name.split(":")[1]
        files[Path(f"data/buildcraftbuilders/horizon/item/{short}.json")] = json_bytes({
            "template": "minecraft:iron_block",
            "block": name,
            "components": {"minecraft:item_name": {"translate": f"block.buildcraftbuilders.{short}"}},
        })
        files[Path(f"assets/buildcraftbuilders/items/{short}.json")] = json_bytes({
            "model": {"type": "minecraft:model", "model": f"buildcraftbuilders:item/{short}"}
        })
    files[Path("data/buildcraftbuilders/horizon/menu/architect.json")] = json_bytes({
        "slots": 2, "data_slots": 36,
    })
    files[Path("data/buildcraftbuilders/horizon/menu/library.json")] = json_bytes({
        "slots": 4, "data_slots": 4,
    })

    for name, clean, used in [
        (BLUEPRINT, "buildcraftbuilders:item/snapshot/blueprint_clean", "buildcraftbuilders:item/snapshot/blueprint_used"),
        (TEMPLATE, "buildcraftbuilders:item/snapshot/template_clean", "buildcraftbuilders:item/snapshot/template_used"),
        (SCHEMATIC, "buildcraftbuilders:item/schematic_single/clean", "buildcraftbuilders:item/schematic_single/used"),
    ]:
        short = name.split(":")[1]
        files[Path(f"data/buildcraftbuilders/horizon/item/{short}.json")] = json_bytes({
            "template": "minecraft:paper",
            "components": {"minecraft:item_name": {"translate": f"item.buildcraftbuilders.{short}"}},
        })
        files[Path(f"assets/buildcraftbuilders/items/{short}.json")] = json_bytes(
            recipe_model(short, clean, used)
        )
    # `import_resources` drops a model's `item/generated` parent (the 26.3 item definition needs
    # none), but Horizon's renderer still builds a generated item from it: write the six icons
    # back with the parent BCCE has.
    for name, texture in [
        ("snapshot/blueprint_clean", "items/blueprint/clean"),
        ("snapshot/blueprint_used", "items/blueprint/used"),
        ("snapshot/template_clean", "items/template/clean"),
        ("snapshot/template_used", "items/template/used"),
        ("schematic_single/clean", "items/schematic_single/clean"),
        ("schematic_single/used", "items/schematic_single/used"),
    ]:
        files[Path(f"assets/buildcraftbuilders/models/item/{name}.json")] = json_bytes({
            "parent": "minecraft:item/generated",
            "textures": {"layer0": f"buildcraftbuilders:{texture}"},
        })

    tab = Path("data/buildcraftcore/horizon/creative_tab/main.json")
    table = load_json((output / tab).read_bytes()) if (output / tab).is_file() else {
        "title": "itemGroup.buildcraft.main", "icon": ARCHITECT, "items": [],
    }
    for item in (ARCHITECT, LIBRARY, BLUEPRINT, TEMPLATE, SCHEMATIC):
        if item not in table["items"]:
            table["items"].append(item)
    files[tab] = json_bytes(table)
    return files


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--output", type=Path, required=True, help="project root")
    args = parser.parse_args()
    files = generate(args.output)
    for path, data in files.items():
        write(args.output / path, data)
    manifest = {"generated": sorted(path.as_posix() for path in files), "files": len(files)}
    write(args.output / GENERATED, json_bytes(manifest))
    print(json.dumps(manifest, indent=2))


if __name__ == "__main__":
    main()
