#!/usr/bin/env python3
"""Imports and generates what the power pipes (WP 11) need from BCCE.

 - the six missing FE pipe items (wood/stone/cobblestone/quartz/gold/sandstone), their models,
   blockstate entries, loot entries, creative tab entries and names;
 - every power/fe pipe texture, including the seven limiter variants (`_m0` .. `_m128`), the
   wooden filled arms and the three flow sprites;
 - models for the limiter variants (`<kind>_m<value>_core` / arms) and the wooden filled arms;
 - the 36 upgrade/undo recipes as vanilla shapeless crafting;
 - the power tooltip keys and the FE/MJ limit messages.

Run after tools/import-slice1 and tools/import-wp10. What this wrote is listed in
`.bc-generated-wp11.json`; re-running it leaves every file byte-identical.
"""
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from import_resources import json_bytes, load_json, recipe, sprite_path, write  # noqa: E402
import slice1_assets as s1  # noqa: E402

NS = "buildcrafttransport"
GENERATED = ".bc-generated-wp11.json"
FE_KINDS = ("wood_fe", "stone_fe", "cobblestone_fe", "quartz_fe", "gold_fe", "sandstone_fe")
POWER_KINDS = (
    "wood_power", "cobblestone_power", "stone_power", "sandstone_power", "quartz_power",
    "iron_power", "gold_power", "diamond_power", "diamond_wood_power",
)
ALL_POWER_KINDS = POWER_KINDS + (
    "wood_fe", "cobblestone_fe", "stone_fe", "sandstone_fe", "quartz_fe",
    "iron_fe", "gold_fe", "diamond_fe", "diamond_wood_fe",
)
LIMITERS = ("iron_power", "diamond_power", "iron_fe", "diamond_fe")
LIMIT_VALUES = (128, 64, 32, 16, 8, 4, 0)
WOODS = ("wood_power", "wood_fe", "diamond_wood_power", "diamond_wood_fe")
FLOW_SPRITES = ("pipes/power_flow", "pipes/fe_flow", "pipes/power_flow_overload")
UPGRADES = [
    (f"{family}_item", f"{family}_power", "minecraft:redstone")
    for family in ("wood", "stone", "cobblestone", "quartz", "gold", "sandstone", "iron", "diamond", "diamond_wood")
] + [
    (f"{family}_power", f"{family}_fe", "minecraft:redstone")
    for family in ("wood", "stone", "cobblestone", "quartz", "gold", "sandstone", "iron", "diamond", "diamond_wood")
]
LANG_KEYS = (
    "tip.pipe.energy_loss", "tip.pipe.buildcrafttransport.cobblestone_fe",
    "tip.pipe.buildcrafttransport.cobblestone_power", "tip.pipe.buildcrafttransport.diamond_fe",
    "tip.pipe.buildcrafttransport.diamond_power", "tip.pipe.buildcrafttransport.diamond_wood_fe",
    "tip.pipe.buildcrafttransport.diamond_wood_power", "tip.pipe.buildcrafttransport.gold_fe",
    "tip.pipe.buildcrafttransport.gold_power", "tip.pipe.buildcrafttransport.iron_fe",
    "tip.pipe.buildcrafttransport.iron_power", "tip.pipe.buildcrafttransport.sandstone_item",
    "tip.pipe.buildcrafttransport.wood_item",
    "buildcraft.fe.flow.short", "buildcraft.fe.flow.long",
    "buildcraft.mj.flow.short", "buildcraft.mj.flow.long",
    "chat.pipe.power.iron.mode", "chat.pipe.fe.iron.mode",
    "gate.action.pipe.power_limit", "gate.action.pipe.fe_limit",
    *(f"pipe.buildcrafttransport.{kind}" for kind in ALL_POWER_KINDS),
    *(f"tip.pipe.buildcrafttransport.{kind}" for kind in ALL_POWER_KINDS),
    *(f"advancements.buildcrafttransport.{name}.{field}"
      for name in ("pipe_dream", "pipe_diversification", "pipe_fanatic") for field in ("title", "description")),
)


def base_sprite(resources, kind, suffixes=("", "_clear", "_m0")):
    for suffix in suffixes:
        sprite = f"{NS}:pipes/{kind}{suffix}"
        if (resources / sprite_path(sprite)).is_file():
            return sprite
    return None


def main():
    source = Path(subprocess.check_output(
        [sys.executable, "-B", str(ROOT / "tools/bcce_source.py")], text=True).strip())
    resources = source / "src/main/resources"
    files = {}

    # Every texture the power pipes use.
    pipe_textures = resources / "assets" / NS / "textures/pipes"
    for kind in ALL_POWER_KINDS:
        for path in sorted(pipe_textures.glob(f"{kind}*.png")):
            files[Path("assets", NS, "textures/pipes", path.name)] = path.read_bytes()
    for sprite in FLOW_SPRITES:
        path = resources / "assets" / NS / "textures" / f"{sprite}.png"
        files[Path("assets", NS, "textures", f"{sprite}.png")] = path.read_bytes()

    for medium, sprite in (("mj", "power_flow"), ("fe", "fe_flow")):
        for phase in range(32):
            start = phase / 4
            end = start + 8
            faces = {
                "down": [start, 10.016, end, 13.984],
                "up": [start, 5.984, end, 2.016],
                "north": [16 - start, 10.016, 16 - end, 13.984],
                "south": [start, 10.016, end, 13.984],
                "west": [2.016, 10.016, 5.984, 13.984],
                "east": [13.984, 10.016, 10.016, 13.984],
            }
            files[Path("assets", NS, "models/block/pipe", f"flow_{medium}_{phase}.json")] = json_bytes({
                "render_type": "minecraft:cutout", "ambientocclusion": False,
                "textures": {"flow": f"{NS}:pipes/{sprite}"},
                "elements": [{"from": [0, 0, 0], "to": [16, 16, 16], "shade": False,
                              "faces": {face: {"texture": "#flow", "uv": uv} for face, uv in faces.items()}}],
            })

    sprites = s1.Sprites(resources)
    block = load_json((ROOT / "assets" / NS / "blockstates/pipe_holder.json").read_bytes())
    kinds_now = [entry["when"].get("kind") for entry in block["multipart"] if isinstance(entry.get("when"), dict)]
    models = Path("assets", NS)

    def add_models(kind, base, prefix=None):
        name = prefix or kind
        files[models / "models/block/pipe" / f"{name}_core.json"] = json_bytes(
            s1.pipe_model(sprites, base, s1.core_quads()))
        walls = s1.core_quads()
        for side in range(6):
            walls.extend(s1.arm_quads(side))
            files[models / "models/block/pipe" / f"{name}_{s1.DIRS[side]}.json"] = json_bytes(
                s1.pipe_model(sprites, base, s1.arm_quads(side)))
        return walls

    # The six FE kinds: the same models and blockstate entries the slice generated for the rest.
    for kind in FE_KINDS:
        base = base_sprite(resources, kind)
        if base is None:
            raise SystemExit(f"no sprite for {kind}")
        walls = add_models(kind, base)
        files[models / "models/item" / f"{kind}_all.json"] = json_bytes(
            {"parent": "minecraft:block/block", **s1.pipe_model(sprites, base, walls)})
        files[models / "items" / f"{kind}.json"] = json_bytes(
            {"model": {"type": "minecraft:model", "model": f"buildcrafttransport:item/{kind}_all"}})
        files[Path("data", NS, "horizon", "item", f"{kind}.json")] = json_bytes(
            {"template": s1.ITEM_TEMPLATE, "block": s1.PIPE_BLOCK,
             "components": s1.named(f"pipe.buildcrafttransport.{kind}")})
        if not any(entry["when"].get("kind") == kind for entry in block["multipart"] if isinstance(entry.get("when"), dict)):
            block["multipart"].append({"when": {"kind": kind},
                                       "apply": {"model": f"buildcrafttransport:block/pipe/{kind}_core"}})
            for side in range(6):
                block["multipart"].append({"when": {"AND": [{"kind": kind}, {s1.DIRS[side]: "true"}]},
                                           "apply": {"model": f"buildcrafttransport:block/pipe/{kind}_{s1.DIRS[side]}"}})

    # Limiter pipes: the static model is the full-throughput texture (`_m128`); the body draws the
    # shift's texture over it. The base S_CORE/S_ARM models stay in place for the blockstate.
    for kind in LIMITERS:
        base = f"{NS}:pipes/{kind}_m128"
        if not (resources / sprite_path(base)).is_file():
            raise SystemExit(f"no sprite for {base}")
        add_models(kind, base)
        for value in LIMIT_VALUES:
            variant = f"{NS}:pipes/{kind}_m{value}"
            if (resources / sprite_path(variant)).is_file():
                add_models(kind, variant, prefix=f"{kind}_m{value}")

    # Wooden power pipes: the filled arm over the clear body.
    for kind in WOODS:
        filled = f"{NS}:pipes/{kind}_filled"
        if not (resources / sprite_path(filled)).is_file():
            continue
        for side in range(6):
            files[models / "models/block/pipe" / f"{kind}_{s1.DIRS[side]}_filled.json"] = json_bytes(
                s1.pipe_model(sprites, filled, s1.arm_quads(side)))

    # The missing kinds in the block's property enum: appended so existing state ids never move.
    block_def_path = Path("data", NS, "horizon/block/pipe_holder.json")
    block_def = load_json((ROOT / block_def_path).read_bytes())
    values = block_def["state_properties"]["kind"]["values"]
    for kind in FE_KINDS:
        if kind not in values:
            values.append(kind)
    files[block_def_path] = json_bytes(block_def)
    files[models / "blockstates/pipe_holder.json"] = json_bytes(block)

    # Loot and the creative tab.
    loot_path = Path("data", NS, "loot_table/blocks/pipe_holder.json")
    loot = load_json((ROOT / loot_path).read_bytes())
    entries = loot["pools"][0]["entries"]
    present = {entry["name"] for entry in entries}
    for kind in FE_KINDS:
        if f"{NS}:{kind}" not in present:
            entries.append({"type": "minecraft:item", "name": f"{NS}:{kind}",
                            "condition": {"type": "minecraft:block_state_property", "block": s1.PIPE_BLOCK,
                                          "properties": {"kind": kind}}})
    files[loot_path] = json_bytes(loot)
    tab_path = Path("data/buildcraftcore/horizon/creative_tab/pipes.json")
    tab = load_json((ROOT / tab_path).read_bytes())
    for kind in FE_KINDS:
        if f"{NS}:{kind}" not in tab["items"]:
            tab["items"].append(f"{NS}:{kind}")
    files[tab_path] = json_bytes(tab)

    # The 36 upgrade and undo recipes, as shapeless crafting.
    for source_kind, target_kind, additional in UPGRADES:
        doc = recipe({
            "type": "minecraft:crafting_shapeless",
            "group": "buildcrafttransport:pipe_upgrades",
            "ingredients": [f"{NS}:{source_kind}", additional],
            "result": {"item": f"{NS}:{target_kind}"},
        })
        files[Path("data", NS, "recipe", f"{target_kind}.json")] = json_bytes(doc)
        undo = recipe({
            "type": "minecraft:crafting_shapeless",
            "group": "buildcrafttransport:pipe_upgrades",
            "ingredients": [f"{NS}:{target_kind}"],
            "result": {"item": f"{NS}:{source_kind}"},
        })
        files[Path("data", NS, "recipe", f"{target_kind}_undo.json")] = json_bytes(undo)

    advancements = Path("data", NS, "advancement")
    for name in ("pipe_dream", "pipe_diversification", "pipe_fanatic"):
        path = advancements / f"{name}.json"
        document = load_json((resources / path).read_bytes())
        if name == "pipe_dream":
            document["criteria"]["code_trigger"]["trigger"] = f"{NS}:pipe_placed"
        files[path] = json_bytes(document)
    for kind in POWER_KINDS:
        path = advancements / "recipe/buildcraft.pipes" / f"{kind}.json"
        files[path] = (resources / path).read_bytes()

    for language, source_path in (
        ("en_us", resources / "assets/buildcraft/lang/en_us.json"),
        ("zh_cn", ROOT / ".build-localizations/buildcraft/lang/zh_cn.json"),
    ):
        translations = load_json(source_path.read_bytes())
        path = Path("assets/buildcraft/lang", f"{language}.json")
        merged = load_json((ROOT / path).read_bytes()) if (ROOT / path).is_file() else {}
        for key in LANG_KEYS:
            if key in translations:
                merged.setdefault(key, translations[key])
        files[path] = json_bytes(merged)

    files.update(sprites.files)
    manifest = ROOT / GENERATED
    previous = set(load_json(manifest.read_bytes())) if manifest.is_file() else set()
    for path in previous - {path.as_posix() for path in files}:
        (ROOT / path).unlink(missing_ok=True)
    for path, content in sorted(files.items()):
        write(ROOT / path, content)
    write(manifest, json_bytes(sorted(path.as_posix() for path in files)))
    print(json.dumps({"files": len(files), "fe_kinds": len(FE_KINDS),
                      "recipes": len(UPGRADES) * 2}, ensure_ascii=False))


if __name__ == "__main__":
    main()
