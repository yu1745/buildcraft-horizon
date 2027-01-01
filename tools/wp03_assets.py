#!/usr/bin/env python3
"""Generates the GUI framework's debug block (`buildcraftlib:gui_demo`, `src/gui/demo.rs`) and
copies the two GUI sheets its buttons draw from:

 - the panel texture `buildcraftlib:gui/gui_demo` (268 by 236, drawn here: a plain panel, a gauge
   bar and an arrow in the strip right of it), its blockstate, block and item models, the block, item and
  menu declarations and a loot table. No `mineable` tag: it is a file of the game's own namespace
  that the other work packages' imports fill too, and this tool writes its files unconditionally;
 - `buildcraftlib:gui/buttons` (BCCE's `StandardSpriteButtons`) and `buildcraftcore:gui/list_new`
   (the list's image buttons), copied from BCCE as they are: they already lie under `textures/gui/`.

The block is in no creative tab and has no recipe: `/give buildcraftlib:gui_demo` makes one.
Run it through tools/import-wp03. The files are recorded in `tools/manifests/bc-generated-wp03.json` of their
own: `tools/slice1_assets.py` deletes whatever `tools/manifests/bc-generated.json` lists and it no longer makes.
"""
import argparse
import io
import json
from pathlib import Path
import sys

from PIL import Image, ImageDraw

sys.path.insert(0, str(Path(__file__).resolve().parent))
from import_resources import json_bytes, load_json, sprite_path, write, read_manifest  # noqa: E402

GENERATED = "tools/manifests/bc-generated-wp03.json"
BLOCK = "buildcraftlib:gui_demo"
COPIED = ("buildcraftlib:gui/buttons", "buildcraftcore:gui/list_new")
PANEL_SIZE = (268, 236)
BODY = (198, 198, 198, 255)
LIGHT = (255, 255, 255, 255)
DARK = (85, 85, 85, 255)
GAUGE = (216, 108, 31, 255)
GAUGE_TIP = (255, 170, 60, 255)


def panel():
    """`buildcraftlib:gui/gui_demo`, 320 by 280: the panel at the top left, the gauge bar (8 by 32)
    and the arrow (24 by 16) in the strip right of it."""
    image = Image.new("RGBA", (320, 280), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    draw.rectangle((0, 0, PANEL_SIZE[0] - 1, PANEL_SIZE[1] - 1), fill=BODY)
    draw.line((0, 0, PANEL_SIZE[0] - 1, 0), fill=LIGHT)
    draw.line((0, 0, 0, PANEL_SIZE[1] - 1), fill=LIGHT)
    draw.line((0, PANEL_SIZE[1] - 1, PANEL_SIZE[0] - 1, PANEL_SIZE[1] - 1), fill=DARK)
    draw.line((PANEL_SIZE[0] - 1, 0, PANEL_SIZE[0] - 1, PANEL_SIZE[1] - 1), fill=DARK)
    draw.rectangle((272, 0, 279, 31), fill=GAUGE)
    draw.rectangle((272, 0, 279, 3), fill=GAUGE_TIP)
    # An arrow pointing right: a 10 by 8 shaft and a head.
    draw.rectangle((272, 45, 285, 54), fill=DARK)
    draw.polygon([(285, 42), (295, 50), (285, 57)], fill=DARK)
    buffer = io.BytesIO()
    image.save(buffer, format="PNG", optimize=True)
    return buffer.getvalue()


def generate(source):
    """Every generated or copied file, by path from the project root."""
    namespace, name = BLOCK.split(":")
    files = {
        Path("assets", namespace, "textures/gui/gui_demo.png"): panel(),
        Path("assets", namespace, "blockstates/gui_demo.json"): json_bytes({"variants": {"": {"model": f"{namespace}:block/{name}"}}}),
        Path("assets", namespace, "models/block/gui_demo.json"): json_bytes(
            {"parent": "minecraft:block/cube_all", "textures": {"all": "minecraft:block/iron_block"}}),
        Path("assets", namespace, "items/gui_demo.json"): json_bytes(
            {"model": {"type": "minecraft:model", "model": f"{namespace}:block/{name}"}}),
        Path("data", namespace, "horizon/block/gui_demo.json"): json_bytes(
            {"template": "minecraft:iron_block", "item": False,
             "properties": {"hardness": 1.0, "explosion_resistance": 6.0}}),
        Path("data", namespace, "horizon/item/gui_demo.json"): json_bytes(
            {"template": "minecraft:iron_ingot", "block": BLOCK,
             "components": {"minecraft:item_name": {"text": "GUI control demo (debug)"}}}),
        # Four container slots (a slot, an output slot, a fixed slot and a record slot) and the data
        # slots of `demo.rs`.
        Path("data", namespace, "horizon/menu/gui_demo.json"): json_bytes({"slots": 4, "data_slots": 32}),
        Path("data", namespace, "loot_table/blocks/gui_demo.json"): json_bytes(
            {"type": "minecraft:block", "pools": [{
                "rolls": 1, "condition": {"type": "minecraft:survives_explosion"},
                "entries": [{"type": "minecraft:item", "name": BLOCK}]}]}),
    }
    for sprite in COPIED:
        path = sprite_path(sprite)
        files[path] = (source / path).read_bytes()
    return files


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--source", type=Path, required=True, help="BCCE's effective resource tree")
    parser.add_argument("--output", type=Path, required=True, help="project root")
    args = parser.parse_args()
    root, source = args.output.resolve(), args.source.resolve()
    files = generate(source)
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
