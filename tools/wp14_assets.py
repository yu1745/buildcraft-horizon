#!/usr/bin/env python3
"""Generates the declarations work package 14 needs and no BCCE file maps onto.

 - `buildcraftfactory:tank`'s block declaration: BCCE's `joined_below` state, its 2/16..14/16
   outline and collision, `occludes:false`, strength 0.3 / resistance 10, and `requires_tool:false`
   (BCCE's tank is not in a mineable tag and does not need a tool);
 - its two-variant blockstate (BCCE also carries a `waterlogged` variant of a state its block does
   not define; this block has no waterlogging);
 - the block item, its model definition, and the `tank` menu (`slots: 1`, `data_slots: 54`);
 - `buildcraftfactory:fluid_storage`, whose criterion is `buildcraftfactory:fluid_stored` rather
   than BCCE's `minecraft:impossible` + direct `PlayerAdvancements.award`: Horizon has no
   direct-award API, so the code fires its own criterion (see docs/wp14.md §8);
 - appends the tank to the main creative tab, after the packages that already built it.

Run it through tools/import-wp14. Its files are listed in tools/manifests/bc-generated-wp14.json.
"""
import argparse
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from import_resources import json_bytes, load_json, write  # noqa: E402

GENERATED = "tools/manifests/bc-generated-wp14.json"
BLOCK = "buildcraftfactory:tank"
OUTLINE = [[0.125, 0.0, 0.125, 0.875, 1.0, 0.875]]


# What the tank's fluid gives off (`BlockTank.getLightEmission`), as a state of the block.
LEVELS = [str(level) for level in range(16)]


def generate(output: Path):
    files = {}
    files[Path("assets/buildcraftfactory/blockstates/tank.json")] = json_bytes({
        "variants": {
            "joined_below=false": {"model": "buildcraftfactory:block/tank"},
            "joined_below=true": {"model": "buildcraftfactory:block/tank_joined_below"},
        }
    })
    files[Path("data/buildcraftfactory/horizon/block/tank.json")] = json_bytes({
        "template": "minecraft:iron_block",
        "item": False,
        "properties": {
            "hardness": 0.3,
            "explosion_resistance": 10.0,
            "occludes": False,
            "requires_tool": False,
        },
        "state_properties": {
            "joined_below": {"type": "boolean"},
            "light": {"type": "enum", "values": LEVELS},
        },
        "default_state": {"joined_below": "false", "light": "0"},
        "state_light": {"properties": ["light"], "values": {level: int(level) for level in LEVELS}},
        "shapes": {"default": OUTLINE},
        "collision_shapes": {"default": OUTLINE},
    })
    # BCCE's model names `block/block` without a namespace. Minecraft resolves that to
    # `minecraft:block/block`; the registry audit follows an unqualified parent in the project's
    # own assets and would report a broken model, so name the namespace explicitly.
    model = Path("assets/buildcraftfactory/models/block/tank.json")
    if (output / model).is_file():
        doc = load_json((output / model).read_bytes())
        if doc.get("parent") == "block/block":
            doc["parent"] = "minecraft:block/block"
            files[model] = json_bytes(doc)
    files[Path("data/buildcraftfactory/horizon/item/tank.json")] = json_bytes({
        "template": "minecraft:glass",
        "block": BLOCK,
        "components": {"minecraft:item_name": {"translate": "block.buildcraftfactory.tank"}},
    })
    files[Path("assets/buildcraftfactory/items/tank.json")] = json_bytes({
        "model": {"type": "minecraft:model", "model": "buildcraftfactory:item/tank"}
    })
    files[Path("data/buildcraftfactory/horizon/menu/tank.json")] = json_bytes({
        "slots": 1,
        "data_slots": 54,
    })
    files[Path("data/buildcraftfactory/advancement/fluid_storage.json")] = json_bytes({
        "display": {
            "icon": {"id": BLOCK},
            "title": {"translate": "advancements.buildcraftfactory.fluid_storage.title"},
            "description": {"translate": "advancements.buildcraftfactory.fluid_storage.description"},
        },
        "parent": "buildcraftcore:root",
        "criteria": {"code_trigger": {"trigger": "buildcraftfactory:fluid_stored"}},
    })

    tab = Path("data/buildcraftcore/horizon/creative_tab/main.json")
    table = load_json((output / tab).read_bytes()) if (output / tab).is_file() else {
        "title": "itemGroup.buildcraft.main",
        "icon": BLOCK,
        "items": [],
    }
    if BLOCK not in table["items"]:
        table["items"].append(BLOCK)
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
