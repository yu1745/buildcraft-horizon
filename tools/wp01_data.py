#!/usr/bin/env python3
"""Imports work package 01's recipes and item tags from BCCE.

The recipes this package owes are the ones the task brief names: everything in
data/buildcraftcore that no machine makes, plus the crafting-table recipes of the engines and
item pipes that already exist here. Every one is converted by tools/import_resources.py's own
recipe(), so a recipe keeps BCCE's pattern, key, group and result count exactly, and a
buildcrafttransport:pipe base recipe keeps its three-column shape (the middle column is a list
of any stained glass, as BCCE writes it).

Two lists decide what is written, and both are recomputed on every run from what this tree
already declares, never from a snapshot:

 - a recipe is written when its result is an item or a block this tree declares (data/*/horizon/)
   and every ingredient that is not vanilla is declared too. A recipe whose result or ingredient
   another package still owes is left out, and tools/registry_audit.py lists it as waiting;
 - a tag is written with only the members this tree declares, so a tag naming another package's
   item stays loadable and grows when that package lands.

What is written is listed in tools/manifests/bc-generated-wp01-data.json (its own list, because
tools/import_resources.py replaces tools/manifests/bc-import-manifest.json on every run and
tools/wp01_assets.py owns tools/manifests/bc-generated-wp01.json); a file no longer made is removed.

Run it through tools/import-wp01, after tools/import-slice1.
"""
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from import_resources import json_bytes, load_json, recipe, write, read_manifest  # noqa: E402

GENERATED = "tools/manifests/bc-generated-wp01-data.json"
NS = "buildcraftcore"
# The engines and item pipes the tree already has: their crafting-table recipes are this
# package's to import (the task brief), the machines themselves are not.
ENGINE_AND_PIPE = (
    "buildcraftcore/recipe/engine_redstone",
    "buildcraftenergy/recipe/stirling_engine",
    "buildcraftenergy/recipe/combustion_engine",
    "buildcraftenergy/recipe/fe_engine",
    "buildcrafttransport/recipe/wood_item",
    "buildcrafttransport/recipe/stone_item",
    "buildcrafttransport/recipe/cobblestone_item",
    "buildcrafttransport/recipe/quartz_item",
    "buildcrafttransport/recipe/gold_item",
    "buildcrafttransport/recipe/sandstone_item",
    "buildcrafttransport/recipe/iron_item",
    "buildcrafttransport/recipe/diamond_item",
    "buildcrafttransport/recipe/diamond_wood_item",
    "buildcrafttransport/recipe/clay_item",
    "buildcrafttransport/recipe/void_item",
    "buildcrafttransport/recipe/obsidian_item",
    "buildcrafttransport/recipe/stripes_item",
)
# The tags this package owns: BCCE's gear family and the wrench's tool tag.
TAGS = (
    "c/tags/item/gears",
    "c/tags/item/gears/wood",
    "c/tags/item/gears/wooden",
    "c/tags/item/gears/stone",
    "c/tags/item/gears/iron",
    "c/tags/item/gears/gold",
    "c/tags/item/gears/diamond",
    "c/tags/item/tools/wrench",
)


def declared():
    """The items and blocks this tree declares, as namespace:path."""
    items, blocks = set(), set()
    for group, into in (("item", items), ("block", blocks)):
        for path in ROOT.glob(f"data/*/horizon/{group}/**/*.json"):
            parts = path.relative_to(ROOT / "data").parts
            into.add(f"{parts[0]}:" + "/".join(parts[3:]).removesuffix(".json"))
    return items, blocks


def ingredients(doc):
    """Every ingredient id a converted recipe names, # kept for tags."""
    found = []

    def walk(value):
        if isinstance(value, list):
            for entry in value:
                walk(entry)
        elif isinstance(value, str):
            found.append(value)

    if doc["type"] == "minecraft:crafting_shaped":
        for value in doc["key"].values():
            walk(value)
    elif doc["type"] == "minecraft:crafting_shapeless":
        walk(doc["ingredients"])
    return found


def tag_members(values, items):
    """A tag's values with the members this tree has: a tag reference stays, an item must exist."""
    kept = []
    for value in values:
        if isinstance(value, str):
            if value.startswith("#") or value in items:
                kept.append(value)
        elif isinstance(value, dict) and isinstance(value.get("id"), str):
            if value["id"].startswith("#") or value["id"] in items:
                kept.append(value)
    return kept


def convert(path, items, blocks):
    """A converted recipe, or the reason it cannot be written yet."""
    doc = recipe(load_json(path.read_bytes()))
    result = doc["result"]["id"]
    if result not in items and result not in blocks:
        return None, f"result {result} is not declared yet"
    missing = sorted({name for name in ingredients(doc)
                      if not name.startswith(("#", "minecraft:")) and name not in items})
    if missing:
        return None, "missing " + ", ".join(missing)
    return doc, None


def wanted(resources):
    """The recipes this package writes: all of data/buildcraftcore that no machine makes, and
    the crafting-table recipes of the engines and item pipes the tree already has.

    BCCE's other namespaces are left to their own packages: buildcrafttransport's fluid and
    power pipes and its plug recipes (09, 08), buildcraftenergy's machines (07), and every
    machine-gated recipe, whose serializer no crafting table reads.
    """
    for path in sorted((resources / "data" / NS / "recipe").glob("**/*.json")):
        relative = f"{NS}/recipe/" + path.relative_to(resources / "data" / NS / "recipe").as_posix().removesuffix(".json")
        yield relative, path
    for relative in ENGINE_AND_PIPE:
        yield relative, resources / "data" / (relative + ".json")


def main():
    source = Path(subprocess.check_output([sys.executable, "-B", str(ROOT / "tools/bcce_source.py")],
                                          text=True).strip())
    resources = source / "src/main/resources"
    items, blocks = declared()
    files, skipped = {}, []
    for relative, path in wanted(resources):
        namespace, _, name = relative.partition("/recipe/")
        try:
            doc, reason = convert(path, items, blocks)
        except ValueError as error:
            skipped.append((relative, str(error)))
            continue
        if doc is None:
            skipped.append((relative, reason))
            continue
        files[Path("data", namespace, "recipe", name + ".json")] = json_bytes(doc)
    for relative in TAGS:
        doc = load_json((resources / "data" / (relative + ".json")).read_bytes())
        values = tag_members(doc.get("values", []), items)
        files[Path("data", relative + ".json")] = json_bytes({"replace": False, "values": values})
    manifest = ROOT / GENERATED
    previous = set(read_manifest(manifest))
    for path in previous - {path.as_posix() for path in files}:
        (ROOT / path).unlink(missing_ok=True)
    for path, content in sorted(files.items()):
        write(ROOT / path, content)
    write(manifest, json_bytes(sorted(path.as_posix() for path in files)))
    print(json.dumps({"files": len(files),
                      "recipes": sum(1 for path in files if "recipe" in path.parts),
                      "tags": sum(1 for path in files if "tags" in path.parts),
                      "skipped": len(skipped)}, ensure_ascii=False))


if __name__ == "__main__":
    main()
