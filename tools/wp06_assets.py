#!/usr/bin/env python3
"""Generates what work package 06 has no BCCE file for, and appends its shared declarations:

 - `buildcraftenergy:mj_dynamo`: the six-way blockstate turning the shell model (BCCE turns it
   with a dynamic model), the shell model itself (base plate and trunk, BCCE's `ModelEngine`
   replaces its JSON model with exactly these faces), the item and menu declarations, and the
   block's collision shapes. The GUI texture, item model, loot table and recipe come from
   `import-bcce`;
 - `buildcraftcompat:mj_converter`: a plain iron cube (new in this port; BCCE has no such block),
   its item, loot table and declarations;
 - the `mineable/pickaxe` tag members and the creative tab entries, appended only when missing;
 - the two new language keys, appended only when missing (`block.buildcraftcompat.mj_converter`
   is this port's; the MJ dynamo's BCCE keys are imported).

The imported language keys come from `import_resources.py`'s staged output (`--lang-source`);
this tool appends them to the project's shared language files, leaving every existing key alone.

Run it through tools/import-wp06.
"""
import argparse
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from import_resources import json_bytes, load_json, write  # noqa: E402

GENERATED = "tools/manifests/bc-generated-wp06.json"
DYNAMO = "buildcraftenergy:mj_dynamo"
CONVERTER = "buildcraftcompat:mj_converter"
FACES = ["down", "up", "north", "south", "west", "east"]
ROTATE = {
    "down": {"x": 180},
    "up": {},
    "north": {"x": 90},
    "south": {"x": 270},
    "west": {"x": 270, "y": 90},
    "east": {"x": 270, "y": 270},
}


def model(dynamo, name, textures, elements):
    return {"textures": {"particle": "#back", **textures}, "elements": elements}


def shell():
    """`buildcraftlib:block/engine_base` with the dynamo's own back and side; the chamber and
    moving head are drawn by the block entity (`RenderDynamoMJ`)."""
    faces = lambda texture, uv: {  # noqa: E731
        side: {"uv": uv, "texture": texture} for side in FACES
    }
    return {
        "textures": {
            "particle": "#back",
            "back": "buildcraftenergy:blocks/mj_dynamo/back",
            "side": "buildcraftenergy:blocks/mj_dynamo/side",
            "trunk": "buildcraftlib:blocks/engine/trunk_blue",
        },
        "elements": [
            {
                "from": [0, 0, 0],
                "to": [16, 4, 16],
                "faces": {
                    "down": {"uv": [0, 0, 16, 16], "texture": "#back"},
                    "up": {"uv": [0, 0, 16, 16], "texture": "#back"},
                    **{side: {"uv": [0, 0, 16, 4], "texture": "#side"} for side in ("north", "south", "west", "east")},
                },
            },
            {
                "from": [4, 4, 4],
                "to": [12, 16, 12],
                "faces": {
                    "down": {"uv": [0, 0, 8, 8], "texture": "#trunk"},
                    "up": {"uv": [0, 0, 8, 8], "texture": "#trunk"},
                    **{side: {"uv": [8, 0, 16, 12], "texture": "#trunk"} for side in ("north", "south", "west", "east")},
                },
            },
        ],
    }


def dynamo_shapes():
    """`BlockDynamoMJ`: the base plate and the 8-wide trunk, per facing."""
    base = {
        "up": [[0, 0, 0, 1, 0.25, 1]],
        "down": [[0, 0.75, 0, 1, 1, 1]],
        "north": [[0, 0, 0.75, 1, 1, 1]],
        "south": [[0, 0, 0, 1, 1, 0.25]],
        "west": [[0.75, 0, 0, 1, 1, 1]],
        "east": [[0, 0, 0, 0.25, 1, 1]],
    }
    trunk = {
        "up": [[0.25, 0.25, 0.25, 0.75, 1, 0.75]],
        "down": [[0.25, 0, 0.25, 0.75, 0.75, 0.75]],
        "north": [[0.25, 0.25, 0, 0.75, 0.75, 0.75]],
        "south": [[0.25, 0.25, 0.25, 0.75, 0.75, 1]],
        "west": [[0, 0.25, 0.25, 0.75, 0.75, 0.75]],
        "east": [[0.25, 0.25, 0.25, 1, 0.75, 0.75]],
    }
    return {side: base[side] + trunk[side] for side in FACES}


def generate():
    files = {}
    namespace, name = DYNAMO.split(":")
    files[Path("assets", namespace, "blockstates", f"{name}.json")] = json_bytes(
        {"variants": {f"facing={side}": {"model": f"{namespace}:block/{name}", **ROTATE[side]} for side in FACES}}
    )
    files[Path("assets", namespace, "models/block", f"{name}.json")] = json_bytes(shell())
    files[Path("assets", namespace, "items", f"{name}.json")] = json_bytes(
        {"model": {"type": "minecraft:model", "model": f"{namespace}:item/{name}"}}
    )
    files[Path("data", namespace, "horizon/block", f"{name}.json")] = json_bytes(
        {
            "template": "minecraft:stone",
            "item": False,
            "properties": {"occludes": False, "hardness": 5.0, "explosion_resistance": 10.0, "requires_tool": False},
            "state_properties": {"facing": {"type": "enum", "values": FACES}},
            "default_state": {"facing": "up"},
            "shapes": {"properties": ["facing"], "values": dynamo_shapes()},
            "collision_shapes": {"properties": ["facing"], "values": dynamo_shapes()},
        }
    )
    files[Path("data", namespace, "horizon/item", f"{name}.json")] = json_bytes(
        {
            "template": "minecraft:iron_ingot",
            "block": DYNAMO,
            "components": {"minecraft:item_name": {"translate": "block.buildcraftenergy.mj_dynamo"}},
        }
    )
    files[Path("data", namespace, "horizon/menu", f"{name}.json")] = json_bytes({"slots": 4, "data_slots": 16})

    namespace, name = CONVERTER.split(":")
    files[Path("assets", namespace, "blockstates", f"{name}.json")] = json_bytes(
        {"variants": {"": {"model": f"{namespace}:block/{name}"}}}
    )
    files[Path("assets", namespace, "models/block", f"{name}.json")] = json_bytes(
        {"parent": "minecraft:block/cube_all", "textures": {"all": "minecraft:block/iron_block"}}
    )
    files[Path("assets", namespace, "items", f"{name}.json")] = json_bytes(
        {"model": {"type": "minecraft:model", "model": f"{namespace}:block/{name}"}}
    )
    files[Path("data", namespace, "horizon/block", f"{name}.json")] = json_bytes(
        {
            "template": "minecraft:iron_block",
            "item": False,
            "properties": {"hardness": 5.0, "explosion_resistance": 10.0, "requires_tool": False},
        }
    )
    files[Path("data", namespace, "horizon/item", f"{name}.json")] = json_bytes(
        {
            "template": "minecraft:iron_ingot",
            "block": CONVERTER,
            "components": {"minecraft:item_name": {"translate": "block.buildcraftcompat.mj_converter"}},
        }
    )
    files[Path("data", namespace, "loot_table/blocks", f"{name}.json")] = json_bytes(
        {
            "type": "minecraft:block",
            "pools": [
                {
                    "rolls": 1,
                    "condition": {"type": "minecraft:survives_explosion"},
                    "entries": [{"type": "minecraft:item", "name": CONVERTER}],
                }
            ],
        }
    )
    return files


def append_creative(root):
    path = root / "data/buildcraftcore/horizon/creative_tab/main.json"
    if not path.exists():
        return
    tab = load_json(path.read_bytes())
    items = tab.setdefault("items", [])
    added = []
    for item in (DYNAMO, CONVERTER):
        if item not in items:
            items.append(item)
            added.append(item)
    if added:
        write(path, json_bytes(tab))


def append_tag(root):
    path = root / "data/minecraft/tags/block/mineable/pickaxe.json"
    tag = load_json(path.read_bytes()) if path.exists() else {"replace": False, "values": []}
    values = tag.setdefault("values", [])
    added = []
    for block in (DYNAMO, CONVERTER):
        if block not in values:
            values.append(block)
            added.append(block)
    if added:
        write(path, json_bytes(tag))


def append_language(root, keys):
    for locale, values in keys.items():
        path = root / "assets/buildcraft/lang" / f"{locale}.json"
        current = load_json(path.read_bytes()) if path.exists() else {}
        added = 0
        for key, value in values.items():
            if key not in current:
                current[key] = value
                added += 1
        write(path, json_bytes(current))
        print(f"lang {locale}: {added} keys added, {len(current)} in all")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--lang-source", type=Path, default=None,
                        help="an import_resources.py output whose lang files hold the BCCE keys")
    args = parser.parse_args()
    root = args.output.resolve()
    files = generate()
    for relative, content in files.items():
        write(root / relative, content)
    append_creative(root)
    append_tag(root)
    imports = {}
    if args.lang_source is not None:
        for locale in ("en_us", "zh_cn"):
            path = args.lang_source / "buildcraft/lang" / f"{locale}.json"
            if path.exists():
                imports[locale] = load_json(path.read_bytes())
    imports.setdefault("en_us", {})["block.buildcraftcompat.mj_converter"] = "MJ Converter"
    imports.setdefault("zh_cn", {})["block.buildcraftcompat.mj_converter"] = "MJ 转换器"
    append_language(
        root,
        imports,
    )
    write(root / GENERATED, json_bytes(sorted(str(path) for path in files)))
    print(f"wp06: {len(files)} files")


if __name__ == "__main__":
    main()
