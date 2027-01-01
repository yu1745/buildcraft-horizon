#!/usr/bin/env python3
"""Generates declarations and converted recipe data for work package 17.

The BCCE recipe JSON uses serializers this engine does not know. The converted data under
`data/buildcraftfactory/refinery/recipe/` is read by `src/factory/recipe_host.rs`; disabled
entries stay in the files with their conditions intact.
"""
import argparse
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from import_resources import json_bytes, load_json, write  # noqa: E402

GENERATED = "tools/manifests/bc-generated-wp17.json"
DISTILLER = "buildcraftfactory:distiller"
HEAT_EXCHANGE = "buildcraftfactory:heat_exchange"


def fluid_amount(source, label):
    if not isinstance(source, dict):
        raise ValueError(f"{label} must be an object")
    fluid = source["fluid"]
    amount = int(source["amount_mb"])
    if not isinstance(fluid, str) or amount <= 0:
        raise ValueError(f"{label} needs a fluid and positive amount_mb")
    return {"fluid": fluid, "amount_mb": amount}


def optional_conditions(entry, source):
    for key in ("required_fluids", "absent_fluids"):
        if key in source:
            entry[key] = list(source[key])
    return entry


def distiller_recipes(source: Path):
    root = source / "data/buildcraftfactory/recipe/distiller"
    recipes = []
    for path in sorted(root.rglob("*.json")):
        relative = path.relative_to(root)
        raw = load_json(path.read_bytes())
        if raw.get("type") != "buildcraftfactory:distillation":
            continue
        path_id = relative.with_suffix("").as_posix()
        industry = "classic" if relative.name.startswith("classic_oil") else (
            "modern" if relative.parts[0] == "buildcraftenergy" else "any"
        )
        entry = {
            "id": f"buildcraftfactory:distiller/{path_id}",
            "source": relative.as_posix(),
            "industry": industry,
        }
        optional_conditions(entry, raw)
        entry["input"] = fluid_amount(raw["input"], f"{path_id}.input")
        outputs = raw.get("outputs", {})
        if "gas" in outputs:
            entry["gas"] = fluid_amount(outputs["gas"], f"{path_id}.gas")
        if "liquid" in outputs:
            entry["liquid"] = fluid_amount(outputs["liquid"], f"{path_id}.liquid")
        mj = raw["energy"]["mj"]
        entry["power_uj"] = int(round(float(mj) * 1_000_000))
        recipes.append(entry)
    return {"schema": 1, "recipes": recipes}


def heat_recipes(source: Path):
    root = source / "data/buildcraftfactory/recipe/heat_exchanger"
    recipes = []
    for path in sorted(root.rglob("*.json")):
        relative = path.relative_to(root)
        raw = load_json(path.read_bytes())
        if raw.get("type") != "buildcraftfactory:heat_exchange":
            continue
        path_id = relative.with_suffix("").as_posix()
        kind = relative.parts[0]
        if kind not in {"heating", "cooling"} or raw.get("mode") != kind:
            raise ValueError(f"{path_id}: kind and mode disagree")
        industry = "modern" if "buildcraftenergy" in relative.parts else "any"
        entry = {
            "id": f"buildcraftfactory:heat_exchanger/{path_id}",
            "source": relative.as_posix(),
            "kind": kind,
            "industry": industry,
        }
        optional_conditions(entry, raw)
        entry["input"] = fluid_amount(raw["input"], f"{path_id}.input")
        if "output" in raw:
            entry["output"] = fluid_amount(raw["output"], f"{path_id}.output")
        entry["heat_from"] = int(raw["heat_from"])
        entry["heat_to"] = int(raw["heat_to"])
        recipes.append(entry)
    return {"schema": 1, "recipes": recipes}


def bucket_id(fluid_path: str, heat: str) -> str:
    suffix = {"cool": "", "hot": "_heat_1", "searing": "_heat_2"}[heat]
    return f"buildcraftenergy:{fluid_path}{suffix}_bucket"


OLD_BUCKET = re.compile(r"^buildcraftenergy:([a-z_]+)/(cool|hot|searing)_bucket$")


def convert_bucket_ids(value):
    if isinstance(value, str):
        match = OLD_BUCKET.match(value)
        return bucket_id(match.group(1), match.group(2)) if match else value
    if isinstance(value, list):
        return [convert_bucket_ids(item) for item in value]
    if isinstance(value, dict):
        return {key: convert_bucket_ids(item) for key, item in value.items()}
    return value


def advancement(source, path):
    doc = convert_bucket_ids(load_json((source / path).read_bytes()))
    doc["parent"] = "buildcraftcore:root"
    return json_bytes(doc)


def generate(output: Path, source: Path):
    files = {}
    model = load_json((Path(__file__).resolve().parents[1] / "src/models/fixtures/distiller.json").read_bytes())
    for power in range(7):
        sprite = model["textures"][f"#power_{power}" if power else "#off"]
        left, top, right, bottom = sprite["uv"]
        faces = {}
        for side, face in model["elements"][0]["faces"].items():
            u0, v0, u1, v1 = face["uv"]
            faces[side] = {"texture": "#bar", "uv": [
                left + u0 * (right - left) / 16, top + v0 * (bottom - top) / 16,
                left + u1 * (right - left) / 16, top + v1 * (bottom - top) / 16,
            ]}
        files[Path(f"assets/buildcraftfactory/models/block/distiller_bar_{power}.json")] = json_bytes({
            "render_type": "cutout",
            "textures": {"bar": sprite["location"], "particle": "#bar"},
            "elements": [{"from": [0, 0, 0], "to": [8, 4, 4], "faces": faces}],
        })
    files[Path("assets/buildcraftfactory/blockstates/distiller.json")] = json_bytes({
        "variants": {
            "facing=north": {"model": "buildcraftfactory:block/distiller", "y": 90},
            "facing=east": {"model": "buildcraftfactory:block/distiller", "y": 180},
            "facing=south": {"model": "buildcraftfactory:block/distiller", "y": 270},
            "facing=west": {"model": "buildcraftfactory:block/distiller"},
        }
    })
    files[Path("data/buildcraftfactory/horizon/block/distiller.json")] = json_bytes({
        "template": "minecraft:iron_block",
        "item": False,
        "properties": {
            "hardness": 5.0,
            "explosion_resistance": 10.0,
            "occludes": False,
            "requires_tool": True,
        },
        "state_properties": {
            "facing": {"type": "enum", "values": ["north", "east", "south", "west"]}
        },
        "default_state": {"facing": "north"},
        "shapes": {"default": [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]},
        "collision_shapes": {"default": [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]},
    })
    files[Path("data/buildcraftfactory/horizon/block/heat_exchange.json")] = json_bytes({
        "template": "minecraft:iron_block",
        "item": False,
        "properties": {
            "hardness": 5.0,
            "explosion_resistance": 10.0,
            "occludes": False,
            "requires_tool": True,
        },
        "state_properties": {
            "facing": {"type": "enum", "values": ["north", "east", "south", "west"]},
            "part": {"type": "enum", "values": ["start", "middle", "end"]},
            "connected_y": {"type": "boolean"},
            "connected_left": {"type": "boolean"},
            "connected_right": {"type": "boolean"},
        },
        "default_state": {
            "facing": "north",
            "part": "middle",
            "connected_y": "false",
            "connected_left": "false",
            "connected_right": "false",
        },
        "shapes": {
            "properties": ["facing"],
            "values": {
                "north": [[0.0, 0.125, 0.125, 1.0, 0.875, 0.875]],
                "south": [[0.0, 0.125, 0.125, 1.0, 0.875, 0.875]],
                "west": [[0.125, 0.125, 0.0, 0.875, 0.875, 1.0]],
                "east": [[0.125, 0.125, 0.0, 0.875, 0.875, 1.0]],
            },
        },
        "collision_shapes": {
            "properties": ["facing"],
            "values": {
                "north": [[0.0, 0.125, 0.125, 1.0, 0.875, 0.875]],
                "south": [[0.0, 0.125, 0.125, 1.0, 0.875, 0.875]],
                "west": [[0.125, 0.125, 0.0, 0.875, 0.875, 1.0]],
                "east": [[0.125, 0.125, 0.0, 0.875, 0.875, 1.0]],
            },
        },
    })
    for block, item in ((DISTILLER, "distiller"), (HEAT_EXCHANGE, "heat_exchange")):
        files[Path(f"data/buildcraftfactory/horizon/item/{item}.json")] = json_bytes({
            "template": "minecraft:iron_block",
            "block": block,
            "components": {
                "minecraft:item_name": {"translate": f"block.buildcraftfactory.{item}"}
            },
        })
        files[Path(f"assets/buildcraftfactory/items/{item}.json")] = json_bytes({
            "model": {"type": "minecraft:model", "model": f"buildcraftfactory:item/{item}"}
        })
    files[Path("data/buildcraftfactory/horizon/menu/heat_exchange.json")] = json_bytes({
        "slots": 4,
        "data_slots": 57,
    })
    files[Path("data/buildcraftfactory/refinery/recipe/distiller.json")] = json_bytes(
        distiller_recipes(source)
    )
    files[Path("data/buildcraftfactory/refinery/recipe/heat_exchange.json")] = json_bytes(
        heat_recipes(source)
    )
    for path in (Path("data/buildcraftfactory/advancement/heating_and_distilling.json"),
                 Path("data/buildcraftenergy/advancement/refine_and_redefine.json")):
        files[path] = advancement(source, path)

    tab_path = Path("data/buildcraftcore/horizon/creative_tab/main.json")
    tab = load_json((output / tab_path).read_bytes()) if (output / tab_path).is_file() else {
        "title": "itemGroup.buildcraft.main",
        "icon": "buildcraftcore:wrench",
        "items": [],
    }
    for block in (DISTILLER, HEAT_EXCHANGE):
        if block not in tab["items"]:
            tab["items"].append(block)
    files[tab_path] = json_bytes(tab)

    tag_path = Path("data/minecraft/tags/block/mineable/pickaxe.json")
    tag = load_json((output / tag_path).read_bytes()) if (output / tag_path).is_file() else {
        "replace": False,
        "values": [],
    }
    for block in (DISTILLER, HEAT_EXCHANGE):
        if block not in tag["values"]:
            tag["values"].append(block)
    files[tag_path] = json_bytes(tag)
    return files


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True, help="BCCE resource root")
    parser.add_argument("--output", type=Path, required=True, help="project root")
    args = parser.parse_args()
    files = generate(args.output, args.source)
    for path, data in files.items():
        write(args.output / path, data)
    manifest = {"generated": sorted(path.as_posix() for path in files), "files": len(files)}
    write(args.output / GENERATED, json_bytes(manifest))
    print(json.dumps(manifest, indent=2))


if __name__ == "__main__":
    main()
