#!/usr/bin/env python3
"""Generates declarations and block states for work package 21."""
import argparse
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from import_resources import json_bytes, load_json, write  # noqa: E402

GENERATED = ".bc-generated-wp21.json"
BUILDER = "buildcraftbuilders:builder"
FACINGS = ["north", "east", "south", "west"]


def builder_block():
    return {
        "template": "minecraft:iron_block",
        "item": False,
        "properties": {
            "hardness": 2.0,
            "explosion_resistance": 10.0,
            "occludes": False,
            "requires_tool": False,
        },
        "state_properties": {
            "facing": {"type": "enum", "values": FACINGS},
            "snapshot_type": {"type": "enum", "values": ["none", "blueprint", "template"]},
            "redstone_module": {"type": "boolean"},
        },
        "default_state": {
            "facing": "north",
            "snapshot_type": "none",
            "redstone_module": "false",
        },
        "shapes": {"default": [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]},
        "collision_shapes": {"default": [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]},
    }


def builder_blockstate():
    variants = {}
    for index, facing in enumerate(FACINGS):
        y = {0: 0, 1: 90, 2: 180, 3: 270}[index]
        for redstone in ("false", "true"):
            for snapshot in ("none", "blueprint", "template"):
                key = f"facing={facing},redstone_module={redstone},snapshot_type={snapshot}"
                variants[key] = {
                    "model": "buildcraftbuilders:block/builder/main"
                    if redstone == "false"
                    else "buildcraftbuilders:block/builder/main_redstone",
                    "y": y,
                }
    return {"variants": variants}


def generate(output: Path):
    files = {}
    files[Path("data/buildcraftbuilders/horizon/block/builder.json")] = json_bytes(builder_block())
    files[Path("assets/buildcraftbuilders/blockstates/builder.json")] = json_bytes(builder_blockstate())
    files[Path("data/buildcraftbuilders/horizon/item/builder.json")] = json_bytes({
        "template": "minecraft:iron_block",
        "block": BUILDER,
        "components": {"minecraft:item_name": {"translate": "block.buildcraftbuilders.builder"}},
    })
    files[Path("assets/buildcraftbuilders/items/builder.json")] = json_bytes({
        "model": {"type": "minecraft:model", "model": "buildcraftbuilders:item/builder"}
    })
    files[Path("data/buildcraftbuilders/horizon/menu/builder.json")] = json_bytes({
        "slots": 28,
        "data_slots": 205,
    })
    files[Path("assets/buildcraftbuilders/models/block/ghost.json")] = json_bytes({
        "parent": "minecraft:block/cube_all",
        "textures": {"all": "buildcraftbuilders:blocks/builder/side"},
    })
    files[Path("assets/buildcraftbuilders/shaders/pipeline/ghost.wgsl")] = (
        "// The builder's translucent ghost: one atlas sprite, tinted by the quad.\n"
        "fn pipeline_fragment(input: PipelineInput) -> vec4<f32> {\n"
        "    return pipeline_texture(input.uv) * input.color;\n"
        "}\n"
    ).encode()
    tab = Path("data/buildcraftcore/horizon/creative_tab/main.json")
    table = load_json((output / tab).read_bytes()) if (output / tab).is_file() else {
        "title": "itemGroup.buildcraft.main", "icon": BUILDER, "items": [],
    }
    if BUILDER not in table["items"]:
        table["items"].append(BUILDER)
    files[tab] = json_bytes(table)
    return files


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    files = generate(args.output)
    for path, data in files.items():
        write(args.output / path, data)
    manifest = {"generated": sorted(path.as_posix() for path in files), "files": len(files)}
    write(args.output / GENERATED, json_bytes(manifest))
    print(json.dumps(manifest, indent=2))


if __name__ == "__main__":
    main()
