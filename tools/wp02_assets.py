#!/usr/bin/env python3
"""Generates the inventory test block (`buildcraftlib:inv_test`, `src/inventory/debug.rs`): its
blockstate, block and item models, the block and item declarations and a loot table. It has no
menu of its own (its container is declared in code, `Layout::container`) and no `mineable` tag:
that is a file of the game's own namespace that the other work packages' imports fill too, and
this tool writes its files unconditionally.

The block is in no creative tab and has no recipe: `setblock` or `/give buildcraftlib:inv_test`
makes one. Run it through tools/import-wp02. The files are recorded in `tools/manifests/bc-generated-wp02.json`
of their own: `tools/slice1_assets.py` deletes whatever `tools/manifests/bc-generated.json` lists and it no
longer makes, and the other packages' imports leave this list alone.
"""
import argparse
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from import_resources import json_bytes, load_json, write, read_manifest  # noqa: E402

GENERATED = "tools/manifests/bc-generated-wp02.json"
BLOCK = "buildcraftlib:inv_test"


def generate():
    """Every generated file, by path from the project root."""
    namespace, name = BLOCK.split(":")
    return {
        Path("assets", namespace, "blockstates/inv_test.json"): json_bytes(
            {"variants": {"": {"model": f"{namespace}:block/{name}"}}}),
        Path("assets", namespace, "models/block/inv_test.json"): json_bytes(
            {"parent": "minecraft:block/cube_all", "textures": {"all": "minecraft:block/gold_block"}}),
        Path("assets", namespace, "items/inv_test.json"): json_bytes(
            {"model": {"type": "minecraft:model", "model": f"{namespace}:block/{name}"}}),
        Path("data", namespace, "horizon/block/inv_test.json"): json_bytes(
            {"template": "minecraft:iron_block", "item": False,
             "properties": {"hardness": 1.0, "explosion_resistance": 6.0}}),
        Path("data", namespace, "horizon/item/inv_test.json"): json_bytes(
            {"template": "minecraft:iron_ingot", "block": BLOCK,
             "components": {"minecraft:item_name": {"text": "Inventory test block (debug)"}}}),
        Path("data", namespace, "loot_table/blocks/inv_test.json"): json_bytes(
            {"type": "minecraft:block", "pools": [{
                "rolls": 1, "condition": {"type": "minecraft:survives_explosion"},
                "entries": [{"type": "minecraft:item", "name": BLOCK}]}]}),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--output", type=Path, required=True, help="project root")
    args = parser.parse_args()
    root = args.output.resolve()
    files = generate()
    manifest = root / GENERATED
    previous = set(read_manifest(manifest))
    for path in previous - set(files):
        (root / path).unlink(missing_ok=True)
        folder = (root / path).parent
        while folder != root and folder.is_dir() and not any(folder.iterdir()):
            folder.rmdir()
            folder = folder.parent
    for path, content in sorted(files.items()):
        write(root / path, content)
    write(manifest, json_bytes(sorted(path.as_posix() for path in files)))
    print(json.dumps({"files": len(files), "manifest": GENERATED}, ensure_ascii=False))


if __name__ == "__main__":
    main()
