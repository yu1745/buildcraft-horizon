#!/usr/bin/env python3
"""Imports and generates what work package 01 (materials and basic items) needs from BCCE.

The items: the wrench, the five gears, the paintbrush and its sixteen coloured forms, the map
location, the redstone controlling module and the fragile fluid shard. For each one:

 - its BCCE model, with its texture references rewritten to textures/item/, where Horizon's item
   atlas already looks (BCCE keeps them under textures/items/, which no atlas source reads);
 - its texture, copied to that path;
 - its Horizon item definition (assets/<ns>/items/<name>.json);
 - its item declaration (data/<ns>/horizon/item/<name>.json) with BCCE's stack size and, where
   BCCE gives one, its durability;
 - its name in en_us and zh_cn, copied from BCCE's language files (zh_cn from
   BCCE-team/Localizations, the pinned commit, as tools/import-bcce fetches it).

Two item definitions are written by hand because 26.3 models differ from BCCE's:

 - the map location picks its picture from the stack's own kind data through a
   minecraft:range_dispatch on the property buildcraftcore:map_type (BCCE uses the damage value
   and item model overrides; Horizon has neither for this item). src/core/map_location.rs answers
   the property with (8 - kind) / 8, exactly BCCE's predicate;
 - the fragile fluid shard uses neoforge:fluid_container, which draws the base, the fluid through
   the mask and no cover - the layer order BCCE's own loader draws.

The main creative tab is written here too: its icon becomes the wrench and its entries are BCCE's
CreativeTabManager order restricted to the items that exist so far (docs/wp01-registry.json lists
that order). The tab keeps the id it already has (buildcraftcore:main); BCCE calls it
buildcraft:main because its mod id is buildcraft, and tools/registry_audit.py maps the two.

Run it through tools/import-wp01, after tools/import-slice1 (that writes the shared language files
and the other tabs first). What this wrote is listed in tools/manifests/bc-generated-wp01.json: a file no longer
made is removed.
"""
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from import_resources import json_bytes, load_json, write, read_manifest  # noqa: E402

GENERATED = "tools/manifests/bc-generated-wp01.json"
NS = "buildcraftcore"
DYES = ("white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray",
        "cyan", "purple", "blue", "brown", "green", "red", "black")
GEARS = ("wood", "stone", "iron", "gold", "diamond")
# The order the sixteen paintbrushes show in BCCE's main tab, which is neither the registration
# order (DyeColor.values()) nor the colour names' order: CreativeTabManager's stable sort by
# createItemOrders leaves them in this order (docs/wp01-registry.json, BCCE main tab 20-35).
TAB_DYES = ("black", "red", "green", "brown", "blue", "purple", "cyan", "light_gray", "gray", "pink",
            "lime", "yellow", "light_blue", "magenta", "orange", "white")

# BCCE's buildcraft:main order (CreativeTabManager). The engines are listed where BCCE puts them.
BCCE_MAIN_ORDER = [
    "buildcraftlib:guide", "buildcraftcore:wrench", "buildcraftcore:marker_connector",
    "buildcraftsilicon:gate_copier", "buildcraftcore:marker_volume", "buildcraftcore:marker_path",
    "buildcraftbuilders:marker_construction", "buildcraftcore:engine_redstone",
    "buildcraftenergy:engine_stone", "buildcraftenergy:engine_iron", "buildcraftcore:engine_creative",
    "buildcraftenergy:engine_fe", "buildcraftenergy:mj_dynamo",
    "buildcraftcore:gears/gear_wood", "buildcraftcore:gears/gear_stone", "buildcraftcore:gears/gear_iron",
    "buildcraftcore:gears/gear_gold", "buildcraftcore:gears/gear_diamond",
    "buildcraftcore:paintbrush/clean",
    *[f"buildcraftcore:paintbrush/{dye}" for dye in TAB_DYES],
    "buildcraftcore:list", "buildcraftcore:map_location", "buildcraftcore:redstone_control_module",
]


def item_plan():
    """id -> (name key, BCCE model, BCCE textures, parent, stack size, max damage)."""
    plan = {}
    plan["wrench"] = ("item.buildcraftcore.wrench", "item/wrench", ["items/wrench"], "item/handheld", 1, None)
    for gear in GEARS:
        plan[f"gears/gear_{gear}"] = (f"item.buildcraftcore.gears.gear_{gear}", f"item/gears/gear_{gear}",
                                      [f"items/gear/gear_{gear}"], "item/generated", 64, None)
    plan["paintbrush/clean"] = ("item.buildcraftcore.paintbrush.clean", "item/paintbrush/clean",
                                ["items/paintbrush/clean"], "item/handheld", 64, None)
    for dye in DYES:
        plan[f"paintbrush/{dye}"] = (f"item.buildcraftcore.paintbrush.{dye}", f"item/paintbrush/{dye}",
                                     [f"items/paintbrush/{dye}"], "item/handheld", 1, 64)
    plan["map_location"] = ("item.buildcraftcore.map_location", None, [], None, 16, None)
    plan["redstone_control_module"] = ("item.buildcraftcore.redstone_control_module",
                                       "item/redstone_control_module", ["item/redstone_control_module"],
                                       "item/generated", 64, None)
    plan["fragile_fluid_shard"] = ("item.fragile_fluid_shard", None, [], None, 1, None)
    return plan


MAP_TYPES = (("path_repeating", 0.375), ("zone", 0.5), ("path", 0.625), ("area", 0.75),
             ("spot", 0.875), ("clean", 1.0))
MAP_TEXTURES = ("clean", "spot", "area", "path", "path_repeating", "zone")


def localizations(source):
    """zh_cn as tools/import-bcce fetches it: the pinned commit of BCCE-team/Localizations."""
    folder = ROOT / ".build-localizations"
    commit = (ROOT.parent / "ui-baseline/bcce/localizations-commit.txt").read_text().strip()
    if not (folder / "buildcraft/lang/zh_cn.json").is_file():
        folder.mkdir(parents=True, exist_ok=True)
        if not (folder / ".git").is_dir():
            subprocess.run(["git", "init", "-q", str(folder)], check=True)
        subprocess.run(["git", "-C", str(folder), "fetch", "-q", "--depth=1",
                        "https://github.com/BCCE-team/Localizations.git", commit], check=True)
        subprocess.run(["git", "-C", str(folder), "checkout", "-q", "--detach", "FETCH_HEAD"], check=True)
    return {"en_us": load_json((source / "assets/buildcraft/lang/en_us.json").read_bytes()),
            "zh_cn": load_json((folder / "buildcraft/lang/zh_cn.json").read_bytes())}


def item_texture(path):
    """Where a BCCE item texture goes: textures/item/... in place of textures/items/..."""
    return "item/" + path.removeprefix("items/")


def generate(resources):
    source = resources / "assets" / NS
    files = {}
    plan = item_plan()
    for name, (key, model, textures, parent, stack, damage) in plan.items():
        for texture in textures:
            files[Path("assets", NS, "textures", item_texture(texture) + ".png")] = (
                source / "textures" / (texture + ".png")).read_bytes()
        if model is None:
            continue
        doc = load_json((source / "models" / (model + ".json")).read_bytes())
        doc["parent"] = parent if parent == "item/handheld" else "minecraft:" + parent
        doc["textures"] = {slot: f"{NS}:{item_texture(texture)}"
                           for slot, texture in zip(doc.get("textures", {}), textures)}
        files[Path("assets", NS, "models", model + ".json")] = json_bytes(doc)
    # The map location's six pictures, in the same way.
    for kind in MAP_TEXTURES:
        files[Path("assets", NS, "textures/item/map", kind + ".png")] = (
            source / "textures/items/map" / (kind + ".png")).read_bytes()
        files[Path("assets", NS, "models/item/map_location", kind + ".json")] = json_bytes(
            {"parent": "minecraft:item/generated",
             "textures": {"layer0": f"{NS}:item/map/{kind}"}})
    # The fragile shard's two textures.
    for piece in ("base", "fluid"):
        files[Path("assets", NS, "textures/item/fragile", f"fluid_shard_{piece}.png")] = (
            source / f"textures/items/fragile_fluid_shard_{piece}.png").read_bytes()

    # The item definitions Horizon 26.3 reads.
    for name, (key, model, textures, parent, stack, damage) in plan.items():
        if name == "map_location":
            entries = [{"threshold": threshold,
                        "model": {"type": "minecraft:model", "model": f"{NS}:item/map_location/{kind}"}}
                       for kind, threshold in MAP_TYPES]
            definition = {"model": {"type": "minecraft:range_dispatch",
                                    "property": f"{NS}:map_type", "entries": entries,
                                    "fallback": {"type": "minecraft:model",
                                                 "model": f"{NS}:item/map_location/clean"}}}
        elif name == "fragile_fluid_shard":
            definition = {"model": {"type": "neoforge:fluid_container", "fluid": "minecraft:empty",
                                    "cover_is_mask": False,
                                    "textures": {"base": f"{NS}:item/fragile/fluid_shard_base",
                                                 "fluid": f"{NS}:item/fragile/fluid_shard_fluid"}}}
        else:
            definition = {"model": {"type": "minecraft:model", "model": f"{NS}:{model}"}}
        files[Path("assets", NS, "items", name + ".json")] = json_bytes(definition)

    # The item declarations.
    for name, (key, model, textures, parent, stack, damage) in plan.items():
        decl = {"template": "minecraft:iron_ingot",
                "components": {"minecraft:item_name": {"translate": key}}}
        if stack != 64:
            decl["max_stack_size"] = stack
        if damage is not None:
            decl["components"]["minecraft:max_damage"] = damage
        files[Path("data", NS, "horizon/item", name + ".json")] = json_bytes(decl)
    return files


def main():
    source = Path(subprocess.check_output([sys.executable, "-B", str(ROOT / "tools/bcce_source.py")],
                                          text=True).strip())
    resources = source / "src/main/resources"
    files = generate(resources)
    # BCCE's names, and the "shift-right click" line the map location shows while it holds a place.
    names = localizations(resources)
    keys = [entry[0] for entry in item_plan().values()] + [
        "buildcraft.item.nonclean.usage", "buildcraft.fluid.static.cap.milli.short",
        "itemGroup.buildcraft.main"]
    missing = []
    for language, table in names.items():
        path = Path("assets/buildcraft/lang", f"{language}.json")
        merged = dict(load_json((ROOT / path).read_bytes())) if (ROOT / path).is_file() else {}
        for key in keys:
            if key in table:
                merged.setdefault(key, table[key])
            elif language == "en_us":
                missing.append(key)
        files[path] = json_bytes(merged)
    if missing:
        raise SystemExit("BCCE has no name for: " + ", ".join(missing))
    # The main creative tab, in BCCE's order, over the items that exist now.
    existing = {f"{NS}:{name}" for name in item_plan()}
    existing |= {"buildcraftcore:engine_redstone", "buildcraftenergy:engine_stone",
                 "buildcraftenergy:engine_iron", "buildcraftcore:engine_creative",
                 "buildcraftenergy:engine_fe"}
    order = [row for row in BCCE_MAIN_ORDER if row in existing]
    files[Path("data", NS, "horizon/creative_tab/main.json")] = json_bytes({
        "title": "itemGroup.buildcraft.main", "icon": f"{NS}:wrench", "items": order})
    manifest = ROOT / GENERATED
    previous = set(read_manifest(manifest))
    for path in previous - {path.as_posix() for path in files}:
        (ROOT / path).unlink(missing_ok=True)
    for path, content in sorted(files.items()):
        write(ROOT / path, content)
    write(manifest, json_bytes(sorted(path.as_posix() for path in files)))
    print(json.dumps({"files": len(files), "items": len(item_plan()),
                      "tab_items": len(order)}, ensure_ascii=False))


if __name__ == "__main__":
    main()
