#!/usr/bin/env python3
"""Generates work package 05 assets: BCCE fluid sprites, the look of every fluid, the bucket of
each, and the four debug blocks the acceptance script drives the fluid code with.

 - For each of BCCE fluids (BCEnergyFluids: ten products at three heats, and the spout oil) the
   still and flowing sprites are copied to assets/buildcraftenergy/textures/block/fluid/
   <path>_still.png and _flow.png, animation metadata and all, and a half-alpha copy of the still
   sprite is drawn beside it (_still_half): the host forces a quad vertex alpha to 255, so the
   sprite alpha is the only transparency a fluid surface has, and the half copy is what
   /bc fluid alpha half draws and the acceptance screenshot measures.
 - data/buildcraftenergy/horizon/fluid/<path>.json names the still sprite as the fluid look.
   The world fluid itself is declared in code (fluid::declare), which is where its flow
   parameters are.
 - The filled bucket of each fluid is the item the world fluid brings (<fluid>_bucket): an item
   definition and a neoforge:fluid_container model, BCCE own model with the fluid key.
 - Four debug blocks (buildcraftlib:fluid_tank, _small, _port, _partial) with a texture each,
   block and item declarations, models and a loot table. No creative tab, no recipe: /setblock
   puts one down.

Language keys are only appended, for en_us and zh_cn, and only where BCCE has the name (its own
keys, e.g. item.buildcraftenergy.oil.cool_bucket, are copied to the id we register). Chinese names
come from the BCCE localizations checkout (.build-localizations), which tools/import-bcce fetches;
a name missing there is left in English and noted in the run report.

Run it through tools/import-wp05. The files are recorded in .bc-generated-wp05.json, which is this
package own list: tools/import_resources.py replaces .bc-import-manifest.json on every run, and
tools/slice1_assets.py deletes what .bc-generated.json lists and it no longer makes.
"""
import argparse
import io
import json
from pathlib import Path
import sys

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))
from import_resources import json_bytes, load_json, write  # noqa: E402

GENERATED = ".bc-generated-wp05.json"

# The engine's own resource tree, for the sprites it has and BCCE has not: the still sprites of
# vanilla's water and lava, whose half-alpha copies this package draws (/bc fluid alpha half).
# BC_HORIZON_HOME is what scripts/env.sh reads too; ~/Desktop/mc/horizon is the default.
VANILLA_RESOURCES = Path(__import__("os").environ.get("BC_HORIZON_HOME", Path.home() / "Desktop/mc/horizon")) / "resources"
NS = "buildcraftenergy"
NAMES = [
    "oil", "oil_residue", "oil_heavy", "oil_dense", "oil_distilled",
    "fuel_dense", "fuel_mixed_heavy", "fuel_light", "fuel_mixed_light", "fuel_gaseous",
]
HEATS = ["cool", "hot", "searing"]
SPOUT = "spout_oil"

# The four debug blocks: id, texture colour (r, g, b), the name they show.
DEBUG = {
    "fluid_tank": ((176, 176, 176), "Fluid tank (debug)"),
    "fluid_small": ((150, 170, 190), "Small fluid tank (debug)"),
    "fluid_port": ((176, 150, 110), "Fluid tank, two faces open (debug)"),
    "fluid_partial": ((196, 120, 120), "Fluid tank, takes a little at a time (debug)"),
    "fluid_totalcap": ((120, 150, 196), "Fluid tank, capacity is its total (debug)"),
}
DEBUG_ZH = {
    "fluid_tank": "流体储罐（调试）",
    "fluid_small": "小流体储罐（调试）",
    "fluid_port": "只有两面开放的流体储罐（调试）",
    "fluid_partial": "每次只收一点的流体储罐（调试）",
    "fluid_totalcap": "容量报总量的流体储罐（调试）",
}

# Fallbacks when the localizations checkout has no key for a fluid.
ZH_PRODUCTS = {
    "oil": "原油", "oil_residue": "残渣", "oil_heavy": "重油", "oil_dense": "稠油",
    "oil_distilled": "蒸馏油", "fuel_dense": "稠密燃料", "fuel_mixed_heavy": "混合重燃料",
    "fuel_light": "轻燃料", "fuel_mixed_light": "混合轻燃料", "fuel_gaseous": "气态燃料",
}
ZH_HEATS = {"cool": "低温", "hot": "高温", "searing": "炽热"}


def path_of(name, heat):
    return name if heat == 0 else f"{name}_heat_{heat}"


def fluids():
    """(path, product, heat, is_spout) for every fluid, in BCCE order."""
    out = [(path_of(name, heat), name, heat, False) for name in NAMES for heat in range(3)]
    out.append((SPOUT, "oil", 0, True))
    return out


def halve_alpha(data):
    image = Image.open(io.BytesIO(data)).convert("RGBA")
    alpha = image.getchannel("A").point(lambda value: value // 2)
    image.putalpha(alpha)
    buffer = io.BytesIO()
    image.save(buffer, format="PNG", optimize=True)
    return buffer.getvalue()


def debug_texture(colour):
    """A 16 by 16 panel: the colour, a lighter top-left edge and a darker bottom-right one, so the
    four blocks are told apart in a screenshot, and a window in the middle."""
    image = Image.new("RGBA", (16, 16), colour + (255,))
    light = tuple(min(255, value + 30) for value in colour) + (255,)
    dark = tuple(max(0, value - 40) for value in colour) + (255,)
    for x in range(16):
        image.putpixel((x, 0), light)
        image.putpixel((0, x), light)
        image.putpixel((x, 15), dark)
        image.putpixel((15, x), dark)
    for y in range(4, 12):
        for x in range(4, 12):
            image.putpixel((x, y), (0, 0, 0, 0))
    buffer = io.BytesIO()
    image.save(buffer, format="PNG", optimize=True)
    return buffer.getvalue()


# The pixels the canister's fluid shows through: inside its body, below the rim and above the
# foot (the body is x 4..11, y 3..15, with the band at y 8).
CANISTER_WINDOW = {(x, y) for y in range(5, 14) for x in range(5, 11)}


def bucket_window():
    """The pixels a bucket's fluid shows through: a set of (x, y), the inside of the bucket's body
    below the rim and above the foot."""
    out = set()
    for y in range(6, 14):
        # The bucket narrows towards its foot: a pixel in at the sides below the rim.
        inset = 3 if y < 12 else 4
        for x in range(2 + inset, 14 - inset):
            out.add((x, y))
    return out


def bucket_mask():
    """Where a bucket's fluid shows: a 16 by 16 mask, white inside the bucket's body and clear
    outside it (the engine draws the fluid's still sprite through this)."""
    image = Image.new("RGBA", (16, 16), (0, 0, 0, 0))
    for x, y in bucket_window():
        image.putpixel((x, y), (255, 255, 255, 255))
    buffer = io.BytesIO()
    image.save(buffer, format="PNG", optimize=True)
    return buffer.getvalue()


def bucket_cover():
    """The bucket drawn again over the fluid: vanilla's bucket sprite, with the fluid's window cut
    out of it. A `cover_is_mask` cover is a mask over `base`, so an opaque pixel keeps the bucket
    there and a clear one lets the fluid below show. Vanilla's own sprite is opaque over the whole
    body, so without the cut nothing of the fluid would be seen (measured: four fluids drew the
    same empty bucket)."""
    sprite = VANILLA_RESOURCES / "assets/minecraft/textures/item/bucket.png"
    if not sprite.exists():
        return None
    image = Image.open(io.BytesIO(sprite.read_bytes())).convert("RGBA")
    if image.size != (16, 16):
        return None
    window = bucket_window()
    for x, y in window:
        image.putpixel((x, y), (0, 0, 0, 0))
    buffer = io.BytesIO()
    image.save(buffer, format="PNG", optimize=True)
    return buffer.getvalue()


def canister_window(kind):
    """The canister's fluid window, as a mask (opaque inside it) or as the cover (the canister's
    own sprite with the window cut out, so the fluid below shows through)."""
    if kind == "mask":
        image = Image.new("RGBA", (16, 16), (0, 0, 0, 0))
        for x, y in CANISTER_WINDOW:
            image.putpixel((x, y), (255, 255, 255, 255))
    else:
        image = Image.open(io.BytesIO(canister_texture())).convert("RGBA")
        for x, y in CANISTER_WINDOW:
            image.putpixel((x, y), (0, 0, 0, 0))
    buffer = io.BytesIO()
    image.save(buffer, format="PNG", optimize=True)
    return buffer.getvalue()


def canister_texture():
    """A small can (the debug fluid container): grey body, a lighter band and a dark rim."""
    image = Image.new("RGBA", (16, 16), (0, 0, 0, 0))
    body, edge, band = (150, 152, 156, 255), (92, 94, 98, 255), (196, 198, 204, 255)
    for y in range(3, 16):
        for x in range(4, 12):
            image.putpixel((x, y), body)
    for y in range(3, 16):
        image.putpixel((4, y), edge)
        image.putpixel((11, y), edge)
    for x in range(4, 12):
        image.putpixel((x, 3), edge)
        image.putpixel((x, 8), band)
    image.putpixel((6, 1), edge)
    image.putpixel((6, 2), edge)
    image.putpixel((7, 1), edge)
    image.putpixel((7, 2), edge)
    buffer = io.BytesIO()
    image.save(buffer, format="PNG", optimize=True)
    return buffer.getvalue()


def tank_model(sprite):
    """An open frame: a floor, four corner posts and a rim round the top, so a fluid drawn inside
    is seen from every side. BCCE's tank block model is the same idea at 12 by 16 by 12 with glass
    in the openings."""
    def element(start, end):
        faces = {face: {"texture": "#all"} for face in ("down", "up", "north", "south", "west", "east")}
        return {"from": list(start), "to": list(end), "faces": faces}
    return {
        "textures": {"all": sprite},
        "elements": [
            element((0, 0, 0), (16, 1, 16)),
            element((0, 1, 0), (1, 16, 1)),
            element((15, 1, 0), (16, 16, 1)),
            element((0, 1, 15), (1, 16, 16)),
            element((15, 1, 15), (16, 16, 16)),
            element((0, 15, 0), (16, 16, 1)),
            element((0, 15, 15), (16, 16, 16)),
            element((0, 15, 1), (1, 16, 15)),
            element((15, 15, 1), (16, 16, 15)),
        ],
    }


def language(lang, zh, report):
    """The keys this package adds, in en_us and zh_cn."""
    def chinese(*keys, fallback=None):
        for key in keys:
            if key in zh:
                return zh[key]
        return fallback

    en, cn = {}, {}
    for path, name, heat, spout in fluids():
        key = f"fluid_type.{NS}.{path}"
        if spout:
            en[key] = lang.get(key, "Crude Oil (spout)")
            cn[key] = chinese(key, f"fluid_type.{NS}.oil", fallback="溢出原油")
            continue
        product_en = lang.get(key)
        if product_en is None:
            report.append(f"no BCCE name for {key}")
            product_en = f"{name} ({HEATS[heat]})"
        en[key] = product_en
        cn[key] = chinese(key, fallback=f"{ZH_PRODUCTS[name]}（{ZH_HEATS[HEATS[heat]]}）")
        item_key = f"item.{NS}.{path}_bucket"
        bcce_key = f"item.{NS}.{name}.{HEATS[heat]}_bucket"
        bucket_en = lang.get(bcce_key)
        if bucket_en is None:
            report.append(f"no BCCE name for {bcce_key}")
            bucket_en = f"{name} ({HEATS[heat]}) Bucket"
        en[item_key] = bucket_en
        cn[item_key] = chinese(bcce_key, fallback=f"{ZH_PRODUCTS[name]}（{ZH_HEATS[HEATS[heat]]}）桶")
    for block, (_, name) in DEBUG.items():
        en[f"block.buildcraftlib.{block}"] = name
        cn[f"block.buildcraftlib.{block}"] = DEBUG_ZH[block]
        en[f"item.buildcraftlib.{block}"] = name
        cn[f"item.buildcraftlib.{block}"] = DEBUG_ZH[block]
    return en, cn


def generate(source, report):
    """Every generated or copied file, by path from the project root."""
    files = {}
    for path, name, heat, spout in fluids():
        folder = source / "assets" / NS / "textures/blocks/fluids" / name
        for kind in ("still", "flow"):
            files[Path("assets", NS, "textures/block/fluid", f"{path}_{kind}.png")] = (folder / f"{HEATS[heat]}_{kind}.png").read_bytes()
            meta = folder / f"{HEATS[heat]}_{kind}.png.mcmeta"
            if meta.exists():
                files[Path("assets", NS, "textures/block/fluid", f"{path}_{kind}.png.mcmeta")] = meta.read_bytes()
        half = Path("assets", NS, "textures/block/fluid", f"{path}_still_half.png")
        files[half] = halve_alpha((folder / f"{HEATS[heat]}_still.png").read_bytes())
        meta = folder / f"{HEATS[heat]}_still.png.mcmeta"
        if meta.exists():
            files[Path(str(half) + ".mcmeta")] = meta.read_bytes()
        files[Path("data", NS, "horizon/fluid", f"{path}.json")] = json_bytes(
            {"sprite": f"{NS}:block/fluid/{path}_still"})
    # Vanilla's water and lava: the half-alpha copies of the engine's own still sprites, so
    # `/bc fluid alpha half` has something to draw for them too (`render::look` names these).
    vanilla_root = VANILLA_RESOURCES
    for vanilla in ("water", "lava"):
        still = vanilla_root / "assets" / "minecraft" / "textures" / "block" / f"{vanilla}_still.png"
        if not still.exists():
            report.append(f"no vanilla {vanilla} still sprite at {still}: alpha half draws nothing for it")
            continue
        files[Path("assets", "buildcraftlib", "textures/block/fluid", f"{vanilla}_still_half.png")] = halve_alpha(still.read_bytes())
    for path, name, heat, spout in fluids():
        if spout:
            continue
        # The fluid container is an item model *definition*, so it belongs in items/, not in a
        # models/item file (which holds parent and textures, not a "type"). BCCE's own model is
        # this type with the bucket from neoforge's namespace as its parent; the engine's
        # resources carry no neoforge models, so the layers are vanilla's bucket and the fluid
        # mask drawn below.
        files[Path("assets", NS, "items", f"{path}_bucket.json")] = json_bytes({
            "model": {
                "type": "neoforge:fluid_container",
                "fluid": f"{NS}:{path}",
                "cover_is_mask": True,
                # BCCE has this true on every one of its thirty bucket models.
                "flip_gas": True,
                "textures": {
                    "particle": "minecraft:item/bucket",
                    "base": "minecraft:item/bucket",
                    "fluid": f"{NS}:item/bucket_fluid_mask",
                    "cover": f"{NS}:item/bucket_cover",
                },
            },
        })
    files[Path("assets", NS, "textures/item/bucket_fluid_mask.png")] = bucket_mask()
    cover = bucket_cover()
    if cover is None:
        report.append("no vanilla bucket sprite: the buckets draw no fluid (the cover would hide it)")
    else:
        files[Path("assets", NS, "textures/item/bucket_cover.png")] = cover
    # The debug fluid container: a can holding up to 16000 mB (src/fluid/items.rs).
    files[Path("assets/buildcraftlib/textures/item/fluid_canister.png")] = canister_texture()
    # The canister draws the fluid it holds through the same container model the buckets use: its
    # `contained_fluid` part (`src/fluid/items.rs`, `FluidItem`) answers what the stack holds, so
    # the fluid layer is that fluid's still sprite, tinted with its own colour.
    files[Path("assets/buildcraftlib/items/fluid_canister.json")] = json_bytes({
        "model": {
            "type": "neoforge:fluid_container",
            "fluid": "minecraft:empty",
            "cover_is_mask": True,
            "textures": {
                "particle": "buildcraftlib:item/fluid_canister",
                "base": "buildcraftlib:item/fluid_canister",
                "fluid": "buildcraftlib:item/fluid_canister_mask",
                "cover": "buildcraftlib:item/fluid_canister_cover",
            },
        },
    })
    files[Path("assets/buildcraftlib/textures/item/fluid_canister_mask.png")] = canister_window(kind="mask")
    files[Path("assets/buildcraftlib/textures/item/fluid_canister_cover.png")] = canister_window(kind="cover")
    files[Path("data/buildcraftlib/horizon/item/fluid_canister.json")] = json_bytes(
        {"template": "minecraft:iron_ingot"})
    for block, (colour, _) in DEBUG.items():
        sprite = f"buildcraftlib:block/{block}"
        files[Path("assets/buildcraftlib/textures/block", f"{block}.png")] = debug_texture(colour)
        files[Path("assets/buildcraftlib/models/block", f"{block}.json")] = json_bytes(
            tank_model(sprite))
        files[Path("assets/buildcraftlib/blockstates", f"{block}.json")] = json_bytes(
            {"variants": {"": {"model": f"buildcraftlib:block/{block}"}}})
        files[Path("assets/buildcraftlib/items", f"{block}.json")] = json_bytes(
            {"model": {"type": "minecraft:model", "model": f"buildcraftlib:block/{block}"}})
        files[Path("data/buildcraftlib/horizon/block", f"{block}.json")] = json_bytes({
            "template": "minecraft:iron_block",
            "item": False,
            "properties": {
                "hardness": 1.5,
                "explosion_resistance": 6.0,
                "occludes": False,
            },
        })
        files[Path("data/buildcraftlib/horizon/item", f"{block}.json")] = json_bytes({
            "template": "minecraft:iron_ingot",
            "block": f"buildcraftlib:{block}",
        })
        files[Path("data/buildcraftlib/loot_table/blocks", f"{block}.json")] = json_bytes({
            "type": "minecraft:block",
            "pools": [{
                "rolls": 1,
                "condition": {"type": "minecraft:survives_explosion"},
                "entries": [{"type": "minecraft:item", "name": f"buildcraftlib:{block}"}],
            }],
        })
    return files


def append_language(root, en, cn):
    """Append the keys to the shared language files, leaving every existing key as it is."""
    for locale, values in (("en_us", en), ("zh_cn", cn)):
        target = root / "assets/buildcraft/lang" / f"{locale}.json"
        current = load_json(target.read_bytes()) if target.exists() else {}
        added = 0
        for key, value in values.items():
            if key not in current:
                current[key] = value
                added += 1
        write(target, json_bytes(current))
        print(f"lang {locale}: {added} keys added, {len(current)} in all")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--source", type=Path, required=True, help="BCCE effective resource tree")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--localizations", type=Path, default=None, help="the BCCE localizations checkout")
    args = parser.parse_args()
    root = args.output.resolve()
    report = []
    lang = load_json((args.source / "assets/buildcraft/lang/en_us.json").read_bytes())
    localizations = args.localizations or (root / ".build-localizations")
    zh_file = localizations / "buildcraft/lang/zh_cn.json"
    zh = load_json(zh_file.read_bytes()) if zh_file.exists() else {}
    if not zh:
        report.append(f"no Chinese names: {zh_file} is absent, the fallback names are used")
    files = generate(args.source, report)
    for relative, content in files.items():
        write(root / relative, content)
    en, cn = language(lang, zh, report)
    append_language(root, en, cn)
    write(root / GENERATED, json_bytes(sorted(str(path) for path in files)))
    print(f"wp05: {len(files)} files")
    for line in report:
        print(f"note: {line}")


if __name__ == "__main__":
    sys.dont_write_bytecode = True
    main()
