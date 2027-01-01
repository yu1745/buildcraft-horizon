#!/usr/bin/env python3
"""Work package 19's assets and declarations.

The two marker blocks, their item forms, the marker connector and the volume box come from
BCCE's own models, textures and names. BCCE's blockstate is a `forge_marker` multipart; it is
written here as a Horizon `variants` table with the same six rotations. The volume box item model
is BCCE's twelve boxes with the laser texture moved to Horizon's atlas path.

The debug block `buildcraftcore:chunk_probe` is this package's acceptance machine: not in the
creative tab, no item, no recipe. Its block entity counts ticks so the test can prove a forced
chunk keeps ticking after the player walks away.
"""
import json
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from import_resources import load_json, recipe, write  # noqa: E402

SOURCE = ROOT / ".build-bcce-src" / "src" / "main" / "resources"
NS = "buildcraftcore"
GENERATED = "tools/manifests/bc-generated-wp19.json"
KEYS = (
    "block.buildcraftcore.marker_path",
    "block.buildcraftcore.marker_volume",
    "buildcraft.tooltip.volume_box.0",
    "buildcraft.tooltip.volume_box.1",
    "buildcraft.tooltip.volume_box.2",
    "item.buildcraftcore.marker_connector",
    "item.buildcraftcore.marker_path",
    "item.buildcraftcore.volume_box",
)


def put(path, value):
    write(ROOT / path, (json.dumps(value, indent=2, ensure_ascii=False) + "\n").encode())
    made.append(path)


def copy(src, dst):
    target = ROOT / dst
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(SOURCE / src, target)
    made.append(dst)


def lang():
    """Append the eight names, as import-wp08 does: en_us from BCCE, zh_cn from the pinned clone."""
    en = load_json((SOURCE / "assets/buildcraft/lang/en_us.json").read_bytes())
    folder = ROOT / ".build-localizations"
    commit = (ROOT.parent / "ui-baseline/bcce/localizations-commit.txt").read_text().strip()
    if not (folder / "buildcraft/lang/zh_cn.json").is_file():
        folder.mkdir(parents=True, exist_ok=True)
        if not (folder / ".git").is_dir():
            subprocess.run(["git", "init", "-q", str(folder)], check=True)
        subprocess.run(["git", "-C", str(folder), "fetch", "-q", "--depth=1",
                        "https://github.com/BCCE-team/Localizations.git", commit], check=True)
        subprocess.run(["git", "-C", str(folder), "checkout", "-q", "--detach", "FETCH_HEAD"], check=True)
    zh = load_json((folder / "buildcraft/lang/zh_cn.json").read_bytes())
    missing = [key for key in KEYS if key not in en]
    if missing:
        raise SystemExit("BCCE has no name for: " + ", ".join(missing))
    for language, table in (("en_us", en), ("zh_cn", zh)):
        path = f"assets/buildcraft/lang/{language}.json"
        merged = load_json((ROOT / path).read_bytes())
        for key in KEYS:
            if key in table:
                merged.setdefault(key, table[key])
        put(path, merged)


def blockstates():
    rotations = {
        "up": {},
        "down": {"x": 180},
        "north": {"x": 90},
        "south": {"x": 90, "y": 180},
        "west": {"x": 90, "y": 270},
        "east": {"x": 90, "y": 90},
    }
    for name in ("marker_path", "marker_volume"):
        variants = {}
        for facing, turn in rotations.items():
            model = {"model": f"{NS}:block/{name}"}
            model.update(turn)
            variants[f"facing={facing}"] = model
        put(f"assets/{NS}/blockstates/{name}.json", {"variants": variants})
        torch = {
            "textures": {"particle": "#all"},
            "elements": [
                {
                    "from": [7, 0, 7],
                    "to": [9, 9, 9],
                    "shade": False,
                    "faces": {
                        "east": {"uv": [2, 5, 4, 14], "texture": "#all"},
                        "north": {"uv": [4, 5, 6, 14], "texture": "#all"},
                        "west": {"uv": [6, 5, 8, 14], "texture": "#all"},
                        "south": {"uv": [0, 5, 2, 14], "texture": "#all"},
                        "down": {"uv": [0, 14, 2, 16], "texture": "#all"},
                        "up": {"uv": [0, 3, 2, 5], "texture": "#all"},
                    },
                }
            ],
        }
        torch["textures"]["all"] = f"{NS}:blocks/{name}"
        put(f"assets/{NS}/models/block/{name}.json", torch)


def item_models():
    for name, parent in (("marker_connector", "item/handheld"), ("marker_path", "item/generated"), ("marker_volume", "item/generated")):
        texture = f"{NS}:item/{name}"
        put(
            f"assets/{NS}/models/item/{name}.json",
            {"parent": parent, "textures": {"layer0": texture}},
        )
        put(f"assets/{NS}/items/{name}.json", {"model": {"type": "minecraft:model", "model": f"{NS}:item/{name}"}})
    box = load_json((SOURCE / "assets/buildcraftcore/models/item/volume_box.json").read_bytes())
    box["textures"]["main"] = f"{NS}:block/lasers/marker_volume_connected"
    box["textures"]["particle"] = box["textures"]["main"]
    put(f"assets/{NS}/models/item/volume_box.json", box)
    put(f"assets/{NS}/items/volume_box.json", {"model": {"type": "minecraft:model", "model": f"{NS}:item/volume_box"}})


SHAPES = {
    "up": [[0.4, 0.0, 0.4, 0.6, 0.65, 0.6]],
    "down": [[0.4, 0.35, 0.4, 0.6, 1.0, 0.6]],
    "north": [[0.4, 0.4, 0.35, 0.6, 0.6, 1.0]],
    "south": [[0.4, 0.4, 0.0, 0.6, 0.6, 0.65]],
    "west": [[0.35, 0.4, 0.4, 1.0, 0.6, 0.6]],
    "east": [[0.0, 0.4, 0.4, 0.65, 0.6, 0.6]],
}


def declarations():
    for name in ("marker_path", "marker_volume"):
        put(
            f"data/{NS}/horizon/block/{name}.json",
            {
                "template": "minecraft:iron_block",
                "properties": {
                    "occludes": False,
                    "hardness": 0.25,
                    "explosion_resistance": 0.0,
                    "requires_tool": False,
                },
                "state_properties": {"facing": {"type": "enum", "values": ["down", "up", "north", "south", "west", "east"]}},
                "default_state": {"facing": "up"},
                "shapes": {"properties": ["facing"], "values": SHAPES},
                "collision_shapes": {"default": []},
            },
        )
        table = load_json((SOURCE / f"data/buildcraftcore/loot_table/blocks/{name}.json").read_bytes())
        put(f"data/{NS}/loot_table/blocks/{name}.json", table)
    put(
        f"data/{NS}/horizon/block/chunk_probe.json",
        {
            "template": "minecraft:iron_block",
            "item": False,
            "properties": {
                "hardness": 0.5,
                "explosion_resistance": 6.0,
                "requires_tool": False,
            },
        },
    )
    put(
        f"assets/{NS}/blockstates/chunk_probe.json",
        {"variants": {"": {"model": f"{NS}:block/chunk_probe"}}},
    )
    put(
        f"assets/{NS}/models/block/chunk_probe.json",
        {
            "textures": {"all": "minecraft:block/redstone_block", "particle": "minecraft:block/redstone_block"},
            "elements": [
                {
                    "from": [0, 0, 0],
                    "to": [16, 16, 16],
                    "faces": {face: {"texture": "#all"} for face in ("down", "up", "north", "south", "west", "east")},
                }
            ],
        },
    )


def items():
    put(
        f"data/{NS}/horizon/item/marker_connector.json",
        {
            "template": "minecraft:iron_ingot",
            "components": {"minecraft:item_name": {"translate": "item.buildcraftcore.marker_connector"}},
            "max_stack_size": 1,
        },
    )
    put(
        f"data/{NS}/horizon/item/volume_box.json",
        {
            "template": "minecraft:iron_ingot",
            "components": {
                "minecraft:item_name": {"translate": "item.buildcraftcore.volume_box"},
                "minecraft:lore": [
                    {"translate": "buildcraft.tooltip.volume_box.0"},
                    {"translate": "buildcraft.tooltip.volume_box.1"},
                    {"translate": "buildcraft.tooltip.volume_box.2"},
                ],
            },
        },
    )


def recipes():
    for name in ("marker_connector", "marker_path", "marker_volume", "volume_box"):
        doc = recipe(load_json((SOURCE / f"data/buildcraftcore/recipe/{name}.json").read_bytes()))
        put(f"data/{NS}/recipe/{name}.json", doc)


def creative_tab():
    path = f"data/{NS}/horizon/creative_tab/main.json"
    tab = load_json((ROOT / path).read_bytes())
    ids = tab["items"]
    for index, name in enumerate(("marker_volume", "marker_path", "volume_box")):
        value = f"{NS}:{name}"
        if value in ids:
            ids.remove(value)
        ids.insert(index, value)
    connector = f"{NS}:marker_connector"
    if connector in ids:
        ids.remove(connector)
    after = ids.index(f"{NS}:map_location") if f"{NS}:map_location" in ids else len(ids) - 1
    ids.insert(after + 1, connector)
    put(path, tab)


def tags():
    path = "data/minecraft/tags/block/mineable/pickaxe.json"
    doc = load_json((ROOT / path).read_bytes())
    for value in (f"{NS}:marker_path", f"{NS}:marker_volume", f"{NS}:chunk_probe"):
        if value not in doc["values"]:
            doc["values"].append(value)
    put(path, doc)


made = []


def main():
    for name in ("marker_path", "marker_volume"):
        copy(f"assets/buildcraftcore/textures/blocks/{name}.png", f"assets/{NS}/textures/blocks/{name}.png")
        copy(f"assets/buildcraftcore/textures/items/{name}.png", f"assets/{NS}/textures/item/{name}.png")
    copy("assets/buildcraftcore/textures/items/marker_connector.png", f"assets/{NS}/textures/item/marker_connector.png")
    blockstates()
    item_models()
    declarations()
    items()
    recipes()
    lang()
    creative_tab()
    tags()
    write(ROOT / GENERATED, (json.dumps({"files": sorted(set(made))}, indent=2) + "\n").encode())
    print(f"wp19: wrote {len(set(made))} files")


if __name__ == "__main__":
    main()
