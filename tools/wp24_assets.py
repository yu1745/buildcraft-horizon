#!/usr/bin/env python3
"""Generates and imports work package 24's resources, recipes and declarations.

Everything comes from BCCE's materialised 1.21.1-neoforge tree (`.build-bcce-src/`):

 - the six silicon blocks (laser and the five laser tables): blockstates with `waterlogged` dropped,
   block/item models, textures, loot tables and the five block crafting recipes that do not need
   unported items;
 - all 85 static assembly recipes (`buildcraftsilicon` 84 + `buildcraftrobotics` 1), converted by
   `tools/import_resources.py`'s `recipe()` so normal ingredients are Horizon ids/#tags and
   `buildcraftlib:strict_nbt` keeps its raw SNBT string;
 - the 29 result items plus `plug/facade`, their item declarations, item models and textures
   (wires are already declared by WP08);
 - the two silicon advancements, the chosen language keys (appended only), the main/plugs creative
   tabs and the newly added pickaxe-mineable blocks.

Files written here are listed in `tools/manifests/bc-generated-wp24.json`; a rerun removes files no longer made and
does not change the result (the repository stays clean on a second run).
"""
import argparse
import json
from pathlib import Path
import subprocess
import sys

sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from import_resources import json_bytes, load_json, loot, recipe, variant_key, write, read_manifest  # noqa: E402

GENERATED = "tools/manifests/bc-generated-wp24.json"
NS = "buildcraftsilicon"
ROBO = "buildcraftrobotics"

BLOCKS = ("laser", "assembly_table", "charging_table", "integration_table",
          "advanced_crafting_table", "programming_table")
TABLES = BLOCKS[1:]

TABLE_SHAPES = {
    "assembly_table": [
        [0, 0, 0, 1, 0.0625, 1],
        [0.0625, 0.0625, 0.0625, 0.9375, 0.1875, 0.9375],
        [0, 0.1875, 0, 1, 0.5625, 1],
    ],
    "charging_table": [
        [0, 0, 0, 0.25, 0.375, 0.25],
        [0.75, 0, 0, 1, 0.375, 0.25],
        [0, 0, 0.75, 0.25, 0.375, 1],
        [0.75, 0, 0.75, 1, 0.375, 1],
        [0.25, 0, 0.25, 0.75, 0.375, 0.75],
        [0, 0.375, 0, 1, 0.5625, 1],
    ],
    "integration_table": [
        [0, 0, 0, 1, 0.0625, 1],
        [0.0625, 0.0625, 0.0625, 0.3125, 0.1875, 0.3125],
        [0.6875, 0.0625, 0.0625, 0.9375, 0.1875, 0.3125],
        [0.0625, 0.0625, 0.6875, 0.3125, 0.1875, 0.9375],
        [0.6875, 0.0625, 0.6875, 0.9375, 0.1875, 0.9375],
        [0, 0.1875, 0, 1, 0.5625, 1],
        [0.3125, 0.1875, 0.3125, 0.6875, 0.5, 0.6875],
    ],
    "advanced_crafting_table": [
        [0, 0, 0, 0.25, 0.1875, 0.25],
        [0.75, 0, 0, 1, 0.1875, 0.25],
        [0, 0, 0.75, 0.25, 0.1875, 1],
        [0.75, 0, 0.75, 1, 0.1875, 1],
        [0, 0.1875, 0, 1, 0.375, 1],
    ],
    "programming_table": [
        [0, 0, 0, 0.25, 0.1875, 0.25],
        [0.75, 0, 0, 1, 0.1875, 0.25],
        [0, 0, 0.75, 0.25, 0.1875, 1],
        [0.75, 0, 0.75, 1, 0.1875, 1],
        [0, 0.1875, 0, 1, 0.375, 1],
    ],
}
LASER_SHAPES = {
    "down": [[0, 0.75, 0, 1, 1, 1], [0.3125, 0.1875, 0.3125, 0.6875, 0.75, 0.6875]],
    "up": [[0, 0, 0, 1, 0.25, 1], [0.3125, 0.25, 0.3125, 0.6875, 0.8125, 0.6875]],
    "north": [[0, 0, 0.75, 1, 1, 1], [0.3125, 0.3125, 0.1875, 0.6875, 0.6875, 0.75]],
    "south": [[0, 0, 0, 1, 1, 0.25], [0.3125, 0.3125, 0.25, 0.6875, 0.6875, 0.8125]],
    "west": [[0.75, 0, 0, 1, 1, 1], [0.1875, 0.3125, 0.3125, 0.75, 0.6875, 0.6875]],
    "east": [[0, 0, 0, 0.25, 1, 1], [0.25, 0.3125, 0.3125, 0.8125, 0.6875, 0.6875]],
}

BLOCK_TEXTURES = (
    "blocks/laser/bottom", "blocks/laser/side", "blocks/laser/top",
    "blocks/table/assembly/bottom", "blocks/table/assembly/side", "blocks/table/assembly/top",
    "blocks/table/charging/bottom", "blocks/table/charging/middle", "blocks/table/charging/side", "blocks/table/charging/top",
    "blocks/table/integration/bottom", "blocks/table/integration/center", "blocks/table/integration/middle",
    "blocks/table/integration/side", "blocks/table/integration/top",
    "blocks/table/advanced_crafting/bottom", "blocks/table/advanced_crafting/middle",
    "blocks/table/advanced_crafting/side", "blocks/table/advanced_crafting/top",
    "blocks/table/programming/bottom", "blocks/table/programming/center", "blocks/table/programming/middle",
    "blocks/table/programming/side", "blocks/table/programming/top",
)

# id suffix -> (language key, optional max stack size)
NON_BLOCK_ITEMS = {
    "gate_copier": ("item.buildcraftsilicon.gate_copier", 1),
    "plug/gate": ("item.buildcraftsilicon.plug.gate", None),
    "plug/lens": ("item.buildcraftsilicon.plug.lens", None),
    "plug/facade": ("item.buildcraftsilicon.plug.facade", None),
    "plug/light_sensor": ("item.buildcraftsilicon.plug.light_sensor", None),
    "plug/pulsar": ("item.buildcraftsilicon.plug.pulsar", None),
    "plug/timer": ("item.buildcraftsilicon.plug.timer", None),
    "redstone_crystal": ("item.buildcraftsilicon.redstone_crystal", None),
    "redstone_chipset/red": ("item.buildcraftsilicon.redstone_red_chipset", 16),
    "redstone_chipset/iron": ("item.buildcraftsilicon.redstone_iron_chipset", 16),
    "redstone_chipset/gold": ("item.buildcraftsilicon.redstone_gold_chipset", 16),
    "redstone_chipset/quartz": ("item.buildcraftsilicon.redstone_quartz_chipset", 16),
    "redstone_chipset/diamond": ("item.buildcraftsilicon.redstone_diamond_chipset", 16),
}

WIRES = ("white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray",
         "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black")

MAIN_TAB_ITEMS = [
    f"{NS}:laser",
    f"{NS}:assembly_table",
    f"{NS}:advanced_crafting_table",
    f"{NS}:integration_table",
    f"{NS}:charging_table",
    f"{NS}:programming_table",
    *(f"{NS}:redstone_chipset/{c}" for c in ("red", "iron", "gold", "quartz", "diamond")),
    f"{NS}:redstone_crystal",
    f"{NS}:gate_copier",
]
PLUG_TAB_ITEMS = [
    f"{NS}:plug/gate",
    f"{NS}:plug/lens",
    f"{NS}:plug/pulsar",
    f"{NS}:plug/light_sensor",
    f"{NS}:plug/timer",
]

LANG_KEYS = [
    *(f"block.{NS}.{name}" for name in BLOCKS),
    *(key for key, _ in NON_BLOCK_ITEMS.values()),
    f"item.{ROBO}.hard_disk",
    "gui.assemblyCurrentRequired",
    "gui.assemblyRate",
    "buildcraft.help.assembly.ingredients.title",
    "buildcraft.help.assembly.ingredients.desc",
    "buildcraft.help.assembly.recipes.title",
    "buildcraft.help.assembly.recipes.desc",
    "buildcraft.help.silicon.progress.title",
    "buildcraft.help.silicon.progress.desc",
    "advancements.buildcraftsilicon.laser_power.title",
    "advancements.buildcraftsilicon.laser_power.description",
    "advancements.buildcraftsilicon.precision_crafting.title",
    "advancements.buildcraftsilicon.precision_crafting.description",
]


def localizations(source):
    folder = ROOT / ".build-localizations"
    commit = (ROOT.parent / "ui-baseline/bcce/localizations-commit.txt").read_text().strip()
    if not (folder / "buildcraft/lang/zh_cn.json").is_file():
        folder.mkdir(parents=True, exist_ok=True)
        if not (folder / ".git").is_dir():
            subprocess.run(["git", "init", "-q", str(folder)], check=True)
        subprocess.run(["git", "-C", str(folder), "fetch", "-q", "--depth=1",
                        "https://github.com/BCCE-team/Localizations.git", commit], check=True)
        subprocess.run(["git", "-C", str(folder), "checkout", "-q", "--detach", "FETCH_HEAD"], check=True)
    return {
        "en_us": load_json((source / "assets/buildcraft/lang/en_us.json").read_bytes()),
        "zh_cn": load_json((folder / "buildcraft/lang/zh_cn.json").read_bytes()),
    }


def normalize_model(doc):
    """Qualify unqualified parent and texture names so Horizon's pack resolves them."""
    def fix(value):
        if isinstance(value, str):
            if value.startswith("block/") or value.startswith("item/"):
                return "minecraft:" + value
            return value
        if isinstance(value, list):
            return [fix(item) for item in value]
        if isinstance(value, dict):
            return {key: fix(entry) for key, entry in value.items()}
        return value
    return fix(doc)


def block_declaration(name):
    base = {
        "template": "minecraft:stone",
        "item": False,
        "properties": {
            "occludes": False,
            "hardness": 5.0,
            "explosion_resistance": 10.0,
            "requires_tool": True,
        },
    }
    if name == "laser":
        base["state_properties"] = {
            "facing": {"type": "enum", "values": ["down", "up", "north", "south", "west", "east"]}
        }
        base["default_state"] = {"facing": "north"}
        base["shapes"] = {"properties": ["facing"], "values": LASER_SHAPES}
        base["collision_shapes"] = {"properties": ["facing"], "values": LASER_SHAPES}
    else:
        base["shapes"] = {"default": TABLE_SHAPES[name]}
        base["collision_shapes"] = {"default": TABLE_SHAPES[name]}
    return base


def item_declaration(item_id, template="minecraft:iron_ingot", *, block=None, key=None, max_stack=None):
    out = {"template": template}
    if block:
        out["block"] = block
    if max_stack:
        out["max_stack_size"] = max_stack
    if key:
        out["components"] = {"minecraft:item_name": {"translate": key}}
    return out


def generated_models():
    """Item models BCCE bakes in Java (gate, lens, facade, gate copier), as static item models."""
    return {
        "gate_copier": {
            "parent": "minecraft:item/generated",
            "textures": {"layer0": f"{NS}:items/gatecopier/empty"},
        },
        "plug/gate": {
            "parent": "minecraft:item/generated",
            "textures": {"layer0": f"{NS}:gates/gate_and"},
        },
        "plug/lens": {
            "parent": "minecraft:item/generated",
            "textures": {"layer0": f"{NS}:plugs/lens"},
        },
        "plug/facade": {
            "parent": "minecraft:item/generated",
            "textures": {"layer0": "minecraft:block/stone"},
        },
    }


def build(source):
    res = source / "src/main/resources"
    silicon_assets = res / "assets" / NS
    files = {}
    skipped = []

    # Blocks: blockstate (without waterlogged), model, textures, loot table, declaration.
    for name in BLOCKS:
        state_path = silicon_assets / "blockstates" / f"{name}.json"
        doc = load_json(state_path.read_bytes())
        doc["variants"] = {
            variant_key(key, ("waterlogged",)): value
            for key, value in doc["variants"].items()
        }
        files[Path("assets", NS, "blockstates", f"{name}.json")] = json_bytes(doc)
        files[Path("data", NS, "horizon/block", f"{name}.json")] = json_bytes(block_declaration(name))
        model_rel = f"models/block/{'laser' if name == 'laser' else 'table/' + {k: v for k, v in {
            'assembly_table': 'assembly', 'charging_table': 'charging', 'integration_table': 'integration',
            'advanced_crafting_table': 'advanced_crafting', 'programming_table': 'programming'}.items()}[name]}.json"
        files[Path("assets", NS, model_rel)] = json_bytes(normalize_model(load_json((silicon_assets / model_rel).read_bytes())))
        files[Path("data", NS, "loot_table/blocks", f"{name}.json")] = json_bytes(
            loot(load_json((res / "data" / NS / "loot_table/blocks" / f"{name}.json").read_bytes())))
        files[Path("assets", NS, "items", f"{name}.json")] = json_bytes(
            {"model": {"type": "minecraft:model", "model": f"{NS}:item/{name}"}})
        files[Path("data", NS, "horizon/item", f"{name}.json")] = json_bytes(
            item_declaration(f"{NS}:{name}", block=f"{NS}:{name}", key=f"block.{NS}.{name}"))
    files[Path("assets", NS, "models/block/table/programming/transparent.json")] = json_bytes(
        normalize_model(load_json((silicon_assets / "models/block/table/programming/transparent.json").read_bytes())))
    for rel in BLOCK_TEXTURES:
        path = silicon_assets / "textures" / f"{rel}.png"
        files[Path("assets", NS, "textures", f"{rel}.png")] = path.read_bytes()

    # Block item models (the item models BCCE ships).
    for name in BLOCKS:
        rel = f"models/item/{name}.json"
        files[Path("assets", NS, rel)] = json_bytes(normalize_model(load_json((silicon_assets / rel).read_bytes())))

    # Non-block item models and textures.
    for item_id, (key, max_stack) in NON_BLOCK_ITEMS.items():
        files[Path("data", NS, "horizon/item", f"{item_id}.json")] = json_bytes(
            item_declaration(f"{NS}:{item_id}", key=key, max_stack=max_stack))
    for item_id, model in generated_models().items():
        files[Path("assets", NS, "models/item", f"{item_id}.json")] = json_bytes(model)
    # Models that are plain copies (generated items use the `generated` parent).
    for item_id in ("redstone_crystal", "redstone_chipset/red", "redstone_chipset/iron",
                    "redstone_chipset/gold", "redstone_chipset/quartz", "redstone_chipset/diamond"):
        rel = f"models/item/{item_id}.json"
        files[Path("assets", NS, rel)] = json_bytes(normalize_model(load_json((silicon_assets / rel).read_bytes())))
    for item_id in ("plug/light_sensor", "plug/pulsar", "plug/timer"):
        rel = f"models/item/{item_id}.json"
        files[Path("assets", NS, rel)] = json_bytes(normalize_model(load_json((silicon_assets / rel).read_bytes())))
    for model in ("plugs/light_sensor", "plugs/pulsar_static", "plugs/timer"):
        rel = f"models/{model}.json"
        files[Path("assets", NS, rel)] = json_bytes(normalize_model(load_json((silicon_assets / rel).read_bytes())))
    for tex in ("items/redstone_crystal", "items/redstone_chipset/red", "items/redstone_chipset/iron",
                "items/redstone_chipset/gold", "items/redstone_chipset/quartz", "items/redstone_chipset/diamond",
                "items/gatecopier/empty", "items/gatecopier/full", "gates/gate_and", "gates/gate_or",
                "gates/gate_on", "gates/gate_off", "plugs/lens", "plugs/filter", "plugs/overlay_lens",
                "plugs/daylight_sensor", "plugs/pulsar_static", "plugs/pulsar_dynamic_on", "plugs/pulsar_dynamic_off",
                "plugs/timer"):
        files[Path("assets", NS, "textures", f"{tex}.png")] = (silicon_assets / "textures" / f"{tex}.png").read_bytes()
    for item_id in (*NON_BLOCK_ITEMS,):
        files[Path("assets", NS, "items", f"{item_id}.json")] = json_bytes(
            {"model": {"type": "minecraft:model", "model": f"{NS}:item/{item_id}"}})
    files[Path("assets", NS, "textures/gui/assembly_table.png")] = (
        silicon_assets / "textures/gui/assembly_table.png").read_bytes()
    atlas = Path("assets/minecraft/atlases/items.json")
    doc = load_json((ROOT / atlas).read_bytes()) if (ROOT / atlas).is_file() else {"sources": []}
    for source in ("items", "gates", "plugs"):
        entry = {"type": "minecraft:directory", "source": source, "prefix": source + "/"}
        if entry not in doc["sources"]:
            doc["sources"].append(entry)
    files[atlas] = json_bytes(doc)
    files[Path("data", NS, "horizon/menu/assembly_table.json")] = json_bytes({
        "slots": 12,
        "data_slots": 64,
    })

    # hard_disk (robotics result item).
    robo_assets = res / "assets" / ROBO
    files[Path("assets", ROBO, "models/item/hard_disk.json")] = json_bytes(
        normalize_model(load_json((robo_assets / "models/item/hard_disk.json").read_bytes())))
    files[Path("assets", ROBO, "textures/items/hard_disk.png")] = (robo_assets / "textures/items/hard_disk.png").read_bytes()
    files[Path("assets", ROBO, "items/hard_disk.json")] = json_bytes(
        {"model": {"type": "minecraft:model", "model": f"{ROBO}:item/hard_disk"}})
    files[Path("data", ROBO, "horizon/item/hard_disk.json")] = json_bytes(
        item_declaration(f"{ROBO}:hard_disk", key=f"item.{ROBO}.hard_disk"))

    # Wiring items are already declared by WP08; only add a guard entry for the docs/audit.
    # Static assembly recipes (85).
    for namespace in (NS, ROBO):
        base = res / "data" / namespace / "recipe/assembly"
        for path in sorted(base.rglob("*.json")):
            doc = load_json(path.read_bytes())
            rel = Path("data", namespace, "recipe", path.relative_to(res / "data" / namespace / "recipe"))
            files[rel] = json_bytes(recipe(doc))
    # Block crafting recipes whose ingredients are all ported.
    for name in ("laser", "assembly_table", "charging_table", "integration_table", "advanced_crafting_table"):
        path = res / "data" / NS / "recipe" / f"{name}.json"
        files[Path("data", NS, "recipe", f"{name}.json")] = json_bytes(recipe(load_json(path.read_bytes())))
    skipped.append({
        "file": "data/buildcraftsilicon/recipe/programming_table.json",
        "reason": "ingredients reference buildcraftrobotics:redstone_board, which is not ported yet",
    })

    # Advancements.
    for name in ("laser_power", "precision_crafting"):
        src = res / "data" / NS / "advancement" / f"{name}.json"
        files[Path("data", NS, "advancement", f"{name}.json")] = json_bytes(load_json(src.read_bytes()))

    # Language keys: append only if absent; keys missing in one language are simply not added.
    names = localizations(res)
    for language, table in names.items():
        path = Path("assets/buildcraft/lang", f"{language}.json")
        current = load_json((ROOT / path).read_bytes()) if (ROOT / path).is_file() else {}
        keys = list(LANG_KEYS)
        for prefix in ("item.lens.", "item.filter."):
            keys.extend(sorted(key for key in table if key.startswith(prefix)))
        for key in keys:
            if key in table and key not in current:
                current[key] = table[key]
        # Remove the placeholder language key the minimum link used before the import.
        current.pop("item.buildcraftsilicon.plug_lens", None)
        files[path] = json_bytes(current)

    # Creative tab appends (main and transport's plugs tab, as BCCE's silicon module does).
    main_path = Path("data/buildcraftcore/horizon/creative_tab/main.json")
    tab = load_json((ROOT / main_path).read_bytes()) if (ROOT / main_path).is_file() else {
        "title": "itemGroup.buildcraft.main", "icon": f"{NS}:laser", "items": []}
    for item_id in MAIN_TAB_ITEMS:
        if item_id not in tab["items"]:
            tab["items"].append(item_id)
    files[main_path] = json_bytes(tab)
    plugs_path = Path("data/buildcrafttransport/horizon/creative_tab/plugs.json")
    plugs = load_json((ROOT / plugs_path).read_bytes()) if (ROOT / plugs_path).is_file() else {
        "title": "itemGroup.buildcraft.plugs", "icon": "buildcrafttransport:plug_blocker", "items": []}
    for item_id in PLUG_TAB_ITEMS:
        if item_id not in plugs["items"]:
            plugs["items"].append(item_id)
    files[plugs_path] = json_bytes(plugs)

    # Pickaxe-mineable tag (BCCE lists every silicon block there).
    pick_path = Path("data/minecraft/tags/block/mineable/pickaxe.json")
    pick = load_json((ROOT / pick_path).read_bytes()) if (ROOT / pick_path).is_file() else {
        "replace": False, "values": []}
    for name in BLOCKS:
        block_id = f"{NS}:{name}"
        if block_id not in pick["values"]:
            pick["values"].append(block_id)
    files[pick_path] = json_bytes(pick)

    return files, skipped


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--source", type=Path, help="materialised BCCE tree (default: tools/bcce_source.py)")
    parser.add_argument("--output", type=Path, default=ROOT)
    args = parser.parse_args()
    if args.source is None:
        source = Path(subprocess.check_output([sys.executable, "-B", str(ROOT / "tools/bcce_source.py")], text=True).strip())
    else:
        source = args.source
    files, skipped = build(source)
    manifest = args.output / GENERATED
    previous = set(read_manifest(manifest))
    desired = {path.as_posix() for path in files}
    for path in previous - desired:
        (args.output / path).unlink(missing_ok=True)
    for rel, content in sorted(files.items()):
        write(args.output / rel, content)
    write(manifest, json_bytes(sorted(desired)))
    print(json.dumps({
        "source": str(source),
        "generated": len(files),
        "recipes": sum(1 for path in files if "/recipe/assembly/" in path.as_posix()),
        "skipped": skipped,
        "manifest": GENERATED,
    }, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
