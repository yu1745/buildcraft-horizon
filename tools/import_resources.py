#!/usr/bin/env python3
"""Convert BCCE 1.21.1-neoforge pack files into a Horizon 26.3 tree.

The sources are resource roots (`assets/`, `data/`); a later `--source` overlays the earlier
ones. `tools/import-bcce` materializes BCCE's layered tree for the target first. Without a
selection every convertible file is imported; with one, only what it names and the static model
and texture references it leads to.
"""
import argparse
from collections import Counter, defaultdict
import fcntl
import json
from pathlib import Path
import re
import tempfile

from gui_art import imported_gui_art

ASSET_FOLDERS = {"blockstates", "models", "textures", "lang", "items", "gui", "atlases"}
RUNTIME_GUI = {
    "assets/buildcraftcompat/textures/gui/nocturnal.png",
    "assets/buildcraftcompat/textures/gui/pure_nocturnal.png",
    "assets/buildcraftcore/textures/triggers/action_redstoneoutput.png",
    "assets/buildcraftcore/textures/triggers/trigger_redstoneinput_active.png",
    "assets/buildcraftcore/textures/gui/triggers/action_redstoneoutput.png",
    "assets/buildcraftcore/textures/gui/triggers/trigger_redstoneinput_active.png",
    "assets/buildcraftenergy/textures/gui/steam_engine_gui.png",
    "assets/buildcraftfactory/textures/gui/autobench_item.png",
    "assets/buildcraftlib/textures/gui/buttons.png",
    "assets/buildcraftlib/textures/gui/guide/icons.png",
    "assets/buildcraftsilicon/textures/gui/charging_table.png",
}

LOCALES = ("en_us", "zh_cn")
DYES = ("white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan",
        "purple", "blue", "brown", "green", "red", "black")
# NeoForge 的公共标签（`c:`）在 Horizon 里没有。配方引用它们的地方换成各标签在原版里的那个成员：
# `c:ingots/iron` 等只多收别的模组的锭，`c:dyes/<颜色>` 只有那一种染料（`TagsItems.DYES`）。
# 导入的配方因此只认原版的这些物品，别的模组加进公共标签的东西不算（`docs/wp01.md`「与原版差异」）。
TAG_ALIASES = {
    "c:dusts/redstone": "minecraft:redstone",
    "c:gems/diamond": "minecraft:diamond",
    "c:gems/lapis": "minecraft:lapis_lazuli",
    "c:gems/quartz": "minecraft:quartz",
    "c:ingots/gold": "minecraft:gold_ingot",
    "c:ingots/iron": "minecraft:iron_ingot",
    **{f"c:dyes/{dye}": f"minecraft:{dye}_dye" for dye in DYES},
}


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode()


def load_json(content):
    def unique(pairs):
        out = {}
        for key, value in pairs:
            out.setdefault(key, value)
        return out
    return json.loads(content, object_pairs_hook=unique)


def ingredient(value):
    """A 1.21.1 ingredient as Horizon writes it: an id, `#tag`, or a list of alternatives."""
    if isinstance(value, list):
        return [ingredient(member) for member in value]
    if isinstance(value, str):
        return value
    if isinstance(value, dict) and len(value) == 1:
        if isinstance(value.get("item"), str):
            return value["item"]
        if isinstance(value.get("tag"), str):
            return TAG_ALIASES.get(value["tag"], "#" + value["tag"])
    raise ValueError("non-vanilla ingredient")


def recipe(doc):
    kind = doc["type"]
    conditions = doc.get("neoforge:conditions", [])
    if any(not isinstance(term, dict) or term.get("type") != "neoforge:false" for term in conditions):
        raise ValueError("recipe load conditions need a translation")
    doc = {key: value for key, value in doc.items() if key != "neoforge:conditions"}
    if kind == "buildcraftsilicon:assembly":
        # Assembly recipes are read by the mod's own raw serializer. Normal ingredients use
        # Horizon's id / `#tag` spelling; `buildcraftlib:strict_nbt` stays a custom ingredient
        # carrying its original SNBT string, because converting SNBT through JSON would lose
        # byte/int tag widths (gate logic/material/modifier are bytes).
        counts = doc.get("ingredient_counts", [])
        ingredients = []
        for index, value in enumerate(doc["ingredients"]):
            if isinstance(value, dict) and value.get("type") == "buildcraftlib:strict_nbt":
                entry = {
                    "type": "buildcraftlib:strict_nbt",
                    "item": value["item"],
                    "count": value.get("count", counts[index] if index < len(counts) else 1),
                }
                if value.get("nbt"):
                    entry["nbt"] = value["nbt"]
                ingredients.append(entry)
            else:
                ingredients.append(ingredient(value))
        result = doc["result"]
        converted = {"id": result["item"]}
        if "count" in result:
            converted["count"] = result["count"]
        if result.get("nbt"):
            # Keep the legacy SNBT text verbatim so the runtime can parse it with the game's
            # typed NBT reader.
            converted["nbt"] = result["nbt"]
        out = {
            "type": "buildcraftsilicon:assembly",
            "MJ": doc["MJ"],
            "ingredient_counts": doc["ingredient_counts"],
            "ingredients": ingredients,
            "result": converted,
        }
        if "group" in doc:
            out["group"] = doc["group"]
        return out
    if kind == "buildcrafttransport:pipe":
        if doc.get("mode") != "base":
            raise ValueError("pipe recipe mode needs the pipe colour/waterproof recipe")
        # BCCE's `PipeRecipe.findBaseMatch` takes the three slots side by side in one row
        # (`startX` to `startX + 3`), either way round, so the pattern is one row of three and
        # not a column: a column would need the ingredients stacked, which BCCE refuses.
        doc = {
            "type": "minecraft:crafting_shaped",
            "group": doc.get("group"),
            "pattern": ["LMR"],
            "key": {"L": ingredient(doc["left"]), "M": ingredient(doc["middle"]), "R": ingredient(doc["right"])},
            "result": doc["result"],
        }
        kind = doc["type"]
    if kind == "minecraft:crafting_shaped":
        doc["key"] = {key: ingredient(value) for key, value in doc["key"].items()}
    elif kind == "minecraft:crafting_shapeless":
        doc["ingredients"] = [ingredient(value) for value in doc["ingredients"]]
    elif kind in {"minecraft:smelting", "minecraft:blasting", "minecraft:smoking",
                  "minecraft:campfire_cooking", "minecraft:stonecutting"}:
        doc["ingredient"] = ingredient(doc["ingredient"])
    else:
        raise ValueError(f"serializer {kind} needs an implementation")
    result = doc["result"]
    if not isinstance(result, dict) or ("item" in result) == ("id" in result):
        raise ValueError("recipe result needs component conversion")
    doc["result"] = {"id": result.get("id", result.get("item")),
                     **{key: result[key] for key in ("count", "components") if key in result}}
    return doc


def loot(value):
    """A 1.21.1 loot table as 26.3 writes it: one `condition` object where a list stood."""
    if isinstance(value, list):
        return [loot(part) for part in value]
    if not isinstance(value, dict):
        return value
    out = {key: loot(part) for key, part in value.items()}
    for old in ("condition", "function"):
        if isinstance(value.get(old), str) and "type" not in value:
            out["type"] = out.pop(old)
    if "conditions" in out:
        terms = loot(out.pop("conditions"))
        for term in terms:
            if not term.get("type", "minecraft:x").startswith("minecraft:"):
                raise ValueError("custom loot codec")
        if terms:
            out["condition"] = terms[0] if len(terms) == 1 else {"type": "minecraft:all_of", "terms": terms}
    if "functions" in out and not any(str(key).startswith("neoforge:") for key in out):
        # 26.3 names a pool's or entry's function list `modifier` entries; block tables of this
        # port carry none, so a table with any is left for review.
        if out["functions"]:
            raise ValueError("loot functions need a 26.3 translation")
        out.pop("functions")
    return out


def variant_key(key, dropped):
    parts = [part for part in key.split(",") if part and part.split("=")[0] not in dropped]
    return ",".join(parts)


def plan(roots, languages, report):
    sources = {}
    for root in roots:
        for group in ("assets", "data"):
            if not (root / group).is_dir():
                continue
            for path in sorted((root / group).glob("*/*/**/*")):
                if path.is_file():
                    sources[path.relative_to(root).as_posix()] = path
    files, manual = {}, {}
    counts = report["counts"]
    for relative, source in sources.items():
        group, ns, folder, *tail = relative.split("/")
        if group == "assets":
            if folder not in ASSET_FOLDERS:
                counts[folder]["not_pack_content"] += 1
                continue
            if folder == "lang" and Path(relative).stem not in languages:
                continue
            if folder == "textures":
                if Path(relative).suffix not in {".png", ".mcmeta"}:
                    counts[folder]["not_pack_content"] += 1
                    continue
                if (relative.removesuffix(".mcmeta") in RUNTIME_GUI
                        or relative.startswith("assets/buildcraftenergy/textures/blocks/fluids/")):
                    counts[folder]["runtime_or_generated"] += 1
                    continue
                files[Path(relative)] = source.read_bytes()
                counts[folder]["automatic"] += 1
                continue
            if Path(relative).suffix != ".json":
                counts[folder]["not_pack_content"] += 1
                continue
        elif folder not in {"recipe", "recipes", "loot_table", "loot_tables", "tags",
                            "advancement", "neoforge", "worldgen"}:
            counts[folder]["not_pack_content"] += 1
            continue
        try:
            doc = load_json(source.read_bytes())
            if not isinstance(doc, dict):
                raise ValueError("expected a JSON object")
            dest = Path(relative)
            content = source.read_bytes()
            if group == "data" and folder in {"recipe", "recipes"}:
                dest, content = Path(group, ns, "recipe", *tail), json_bytes(recipe(doc))
            elif group == "data" and folder in {"loot_table", "loot_tables"}:
                dest, content = Path(group, ns, "loot_table", *tail), json_bytes(loot(doc))
            elif group == "assets" and folder == "models":
                if doc.get("loader") or "overrides" in doc or "variants" in doc:
                    raise ValueError("custom loader or item model overrides need a 26.3 item definition")
                if str(doc.get("parent", "")).split(":")[-1] in {"builtin/generated", "item/generated",
                                                                 "builtin/entity"}:
                    doc.pop("parent")
                    if "display" in doc:
                        doc.pop("display")
                    content = json_bytes(doc)
            elif group == "assets" and folder == "blockstates":
                if "variants" in doc:
                    merged = {}
                    for key, variant in doc["variants"].items():
                        merged.setdefault(variant_key(key, ()), variant)
                    doc["variants"] = merged
                    content = json_bytes(doc)
                elif "multipart" not in doc:
                    raise ValueError("dynamic blockstate needs a model generator")
            files[dest] = content
            counts[folder]["automatic"] += 1
        except (ValueError, KeyError, TypeError, IndexError, json.JSONDecodeError) as error:
            counts[folder]["manual"] += 1
            manual[relative] = str(error)
    report["manual_files"] = manual
    return files


def model_path(model):
    namespace, _, path = model.partition(":")
    return Path("assets", namespace or "minecraft", "models", (path or namespace) + ".json")


def sprite_path(sprite, suffix=".png"):
    namespace, _, path = sprite.partition(":")
    return Path("assets", namespace or "minecraft", "textures", (path or namespace) + suffix)


def select(files, items, blocks, models, textures, includes, lang_keys, drop_properties,
           tag_members, report):
    """The selected converted resources, following static model and texture references."""
    chosen, missing = {}, set()

    def reference(owner, resource, kind):
        path = model_path(resource) if kind == "models" else sprite_path(resource)
        if path in files:
            include(path, owner)
        else:
            missing.add(f"{path.as_posix()} (from {owner})")

    def visit(owner, value):
        if isinstance(value, list):
            for entry in value:
                visit(owner, entry)
        elif isinstance(value, dict):
            for key, entry in value.items():
                if key == "model" and isinstance(entry, str):
                    reference(owner, entry, "models")
                elif key != "textures":
                    visit(owner, entry)

    def include(path, owner=None):
        path = Path(path)
        if path in chosen:
            return
        if path not in files:
            missing.add(path.as_posix() + (f" (from {owner})" if owner else ""))
            return
        chosen[path] = files[path]
        parts = path.parts
        if parts[0] != "assets":
            return
        if parts[2] == "models":
            doc = load_json(chosen[path])
            if parent := doc.get("parent"):
                reference(path, parent, "models")
            for texture in doc.get("textures", {}).values():
                if isinstance(texture, str) and texture and not texture.startswith(("#", "_")):
                    reference(path, texture, "textures")
        elif parts[2] in {"blockstates", "items"}:
            visit(path, load_json(chosen[path]))
        elif parts[2] == "textures" and path.suffix == ".png":
            meta = path.with_name(path.name + ".mcmeta")
            if meta in files:
                include(meta, path)

    def by_id(id_, group, category):
        if not re.fullmatch(r"[a-z0-9._-]+:[a-z0-9._/-]+", id_):
            raise ValueError(f"expected a namespaced resource ID: {id_!r}")
        namespace, name = id_.split(":", 1)
        return Path(group, namespace, category, name + ".json")

    for id_ in items:
        namespace, name = id_.split(":", 1)
        path = by_id(id_, "assets", "models/item")
        if path not in files:
            raise ValueError(f"no item model for {id_}")
        include(path)
        # 26.3 reads an item's look from `items/`, which names its model.
        entry = Path("assets", namespace, "items", name + ".json")
        chosen[entry] = json_bytes({"model": {"type": "minecraft:model", "model": f"{namespace}:item/{name}"}})
        report["generated"].append(entry.as_posix())
    for id_ in blocks:
        path = by_id(id_, "assets", "blockstates")
        if path not in files:
            raise ValueError(f"no blockstate for {id_}")
        if drop_properties:
            doc = load_json(files[path])
            if "variants" in doc:
                doc["variants"] = {variant_key(key, drop_properties): value
                                   for key, value in doc["variants"].items()}
            chosen[path] = json_bytes(doc)
        include(path)
        loot_path = by_id(id_, "data", "loot_table/blocks")
        if loot_path in files:
            include(loot_path)
    for id_ in models:
        include(by_id(id_, "assets", "models") if ":" in id_ and "/" not in id_.split(":", 1)[1]
                else model_path(id_))
    for id_ in textures:
        path = Path(id_) if id_.startswith("assets/") else sprite_path(id_)
        include(path)
    for relative in includes:
        path = Path(relative)
        if path not in files:
            manual = report["manual_files"]
            if relative in manual:
                raise ValueError(f"{relative} needs manual conversion: {manual[relative]}")
            raise ValueError(f"no converted resource {relative}")
        include(path)

    # Every language's file holds the selected keys it has; a key no file has is an error.
    translated = set()
    for path, content in sorted(files.items()):
        parts = Path(path).parts
        if path in chosen or Path(path).parts[0] != "assets" or parts[2] != "lang":
            continue
        names = load_json(content)
        wanted = sorted(key for key in lang_keys if key in names)
        translated.update(wanted)
        if wanted or Path(path).stem == LOCALES[0]:
            chosen[Path(path)] = json_bytes({key: names[key] for key in wanted})
    pending = set(lang_keys) - translated
    if pending:
        raise ValueError("untranslated keys: " + ", ".join(sorted(pending)))
    for path, content in sorted(files.items()):
        parts = Path(path).parts
        if (parts[0] == "data" and parts[2] == "tags" and parts[1] in tag_members
                and Path(path) not in chosen):
            registry = parts[3]
            members = tag_members[parts[1]].get(registry, ())
            if not members:
                continue
            doc = load_json(content)
            values = [value for value in doc.get("values", [])
                      if (value["id"] if isinstance(value, dict) else value) in members]
            if values:
                chosen[Path(path)] = json_bytes({"replace": False, "values": values})
    report["missing_references"] = sorted(missing)
    return chosen


def read_manifest(path):
    """Read the current manifest or one left by an older importer."""
    if not path.is_file():
        path = path.parents[2] / ("." + path.name)
    return load_json(path.read_bytes()) if path.is_file() else []


def publish(output, files, report, force):
    generated = output / "tools/manifests/bc-import-manifest.json"
    previous = set(read_manifest(generated))
    desired = {path.as_posix() for path in files}
    for path in previous | desired:
        rel = Path(path)
        if rel.is_absolute() or ".." in rel.parts or rel.parts[0] not in {"assets", "data"}:
            raise ValueError(f"unexpected manifest path {path!r}")
        target = output / rel
        if path not in previous and target.exists() and not force:
            raise ValueError(f"existing unmanaged file: {target}")
    write(generated, json_bytes(sorted(previous | desired)))
    for path, content in sorted(files.items()):
        write(output / path, content)
    for path in previous - desired:
        (output / path).unlink(missing_ok=True)
    write(output / "tools/manifests/import-report.json", json_bytes(report))
    write(generated, json_bytes(sorted(desired)))


def write(target, content):
    content = imported_gui_art(target, content)
    target.parent.mkdir(parents=True, exist_ok=True)
    if target.exists() and target.read_bytes() == content:
        return
    with tempfile.NamedTemporaryFile(dir=target.parent, delete=False) as handle:
        temporary = Path(handle.name)
        try:
            handle.write(content)
            handle.close()
            temporary.replace(target)
        finally:
            temporary.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--source", type=Path, action="append", required=True,
                        help="resource root; repeat for overlays, the last wins")
    parser.add_argument("--output", type=Path, required=True, help="project root or a dedicated directory")
    parser.add_argument("--item", action="append", default=[], metavar="ID")
    parser.add_argument("--block", action="append", default=[], metavar="ID")
    parser.add_argument("--model", action="append", default=[], metavar="ID",
                        help="a model by namespaced id, e.g. buildcraftlib:item/engine_base")
    parser.add_argument("--texture", action="append", default=[], metavar="ID|PATH")
    parser.add_argument("--include", action="append", default=[], metavar="CONVERTED_PATH")
    parser.add_argument("--lang-key", action="append", default=[], metavar="KEY")
    parser.add_argument("--language", action="append", default=[], metavar="LOCALE")
    parser.add_argument("--drop-property", action="append", default=[], metavar="NAME",
                        help="a blockstate property the Horizon block does not declare")
    parser.add_argument("--tag-member", action="append", default=[], metavar="REGISTRY=ID")
    parser.add_argument("--report", type=Path, help="write the import report here as well")
    parser.add_argument("--force", action="store_true", help="replace files an earlier import did not write")
    args = parser.parse_args()
    output = args.output.resolve()
    for source in args.source:
        source = source.resolve()
        # A source inside the output is fine (a staged overlay in the project's own scratch space);
        # writing into a source is not.
        if output == source or output.is_relative_to(source):
            parser.error("the output must not be inside a resource root")
    languages = tuple(args.language or LOCALES)
    report = {"counts": defaultdict(Counter), "manual_files": {}, "generated": []}
    files = plan(args.source, languages, report)
    selecting = args.item or args.block or args.model or args.texture or args.include or args.lang_key
    if selecting:
        tag_members = defaultdict(dict)
        for selection in args.tag_member:
            registry, separator, id_ = selection.partition("=")
            if not separator or ":" not in id_:
                parser.error("--tag-member expects REGISTRY=ID")
            namespace = id_.split(":", 1)[0]
            tag_members[namespace].setdefault(registry, []).append(id_)
        translations = set(args.lang_key)
        translations.update("block." + id_.replace(":", ".").replace("/", ".") for id_ in args.block)
        translations.update("item." + id_.replace(":", ".").replace("/", ".") for id_ in args.item)
        try:
            files = select(files, args.item, args.block, args.model, args.texture, args.include,
                           translations, set(args.drop_property), tag_members, report)
        except ValueError as error:
            parser.error(str(error))
    report["counts"] = {folder: dict(counter) for folder, counter in sorted(report["counts"].items())}
    report["output_files"] = len(files)
    report["languages"] = list(languages)
    output.mkdir(parents=True, exist_ok=True)
    with (output / ".bc-import.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        publish(output, files, report, args.force)
    if args.report:
        args.report.parent.mkdir(parents=True, exist_ok=True)
        args.report.write_bytes(json_bytes(report))
    print(json.dumps(report["counts"], ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
