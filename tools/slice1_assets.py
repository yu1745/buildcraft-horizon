#!/usr/bin/env python3
"""Generates what the first slice needs and no BCCE file maps onto:

 - `buildcraftcore:engine`: the block, its 30-state blockstate and a shell model per engine type
   (the shell is `engine_base.json` baked by tools/bake_bcmodels; BCCE draws it with
   `builtin:rotate_facing`, here the blockstate turns the static model, as spike-03 recommends);
 - `buildcrafttransport:pipe_holder`, one block for every pipe kind. BCCE keeps a pipe's kind in its
   block entity and draws core and arms in code (`PipeBaseModelGenStandard`). Here the kind is a
   block-state property, fixed once so state ids never move, and the body is a multipart of static
   models computed with BCCE's own quad arithmetic (centre 0.25, arms reaching 0.375 out, the four
   strip UVs and `uvsRot`, inner faces at 0.75 brightness). Horizon samples a face's texture without
   mirroring it, so a face BCCE mirrors gets a mirrored copy of the texture;
 - the engine and pipe items (`items/*.json`; the pipe items place `pipe_holder`), the pipe loot
   table, the Stirling engine's menu, the creative tabs and the tag of inventories a pipe joins.

Run it through tools/import-slice1.
"""
import argparse
import io
import json
from pathlib import Path
import sys

from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))
from import_resources import json_bytes, load_json, sprite_path, write  # noqa: E402

DIRS = ("down", "up", "north", "south", "west", "east")
STEP = ((0, -1, 0), (0, 1, 0), (0, 0, -1), (0, 0, 1), (-1, 0, 0), (1, 0, 0))
AXIS = (1, 1, 2, 2, 0, 0)
OPPOSITE = (1, 0, 3, 2, 5, 4)
# The corners a face's four vertices sit on, in Horizon's `corners()` order (0 = from, 1 = to).
CORNERS = {
    "down": ((0, 0, 1), (0, 0, 0), (1, 0, 0), (1, 0, 1)),
    "up": ((0, 1, 0), (0, 1, 1), (1, 1, 1), (1, 1, 0)),
    "north": ((1, 1, 0), (1, 0, 0), (0, 0, 0), (0, 1, 0)),
    "south": ((0, 1, 1), (0, 0, 1), (1, 0, 1), (1, 1, 1)),
    "west": ((0, 1, 0), (0, 0, 0), (0, 0, 1), (0, 1, 1)),
    "east": ((1, 1, 1), (1, 0, 1), (1, 0, 0), (1, 1, 0)),
}
ENGINE_TYPES = ("wood", "stone", "iron", "creative", "fe")
# The file tools/bake_bcmodels writes an engine type's shell to, under `models/block/engine/`.
ENGINE_BAKED = {"wood": "redstone", "stone": "stone", "iron": "iron", "creative": "creative", "fe": "fe"}
ENGINE_ITEMS = {
    "wood": "buildcraftcore:engine_redstone",
    "stone": "buildcraftenergy:engine_stone",
    "iron": "buildcraftenergy:engine_iron",
    "creative": "buildcraftcore:engine_creative",
    "fe": "buildcraftenergy:engine_fe",
}
# The shell's back, sides and trunk for each engine type.
ENGINE_TEXTURES = {
    "wood": ("buildcraftcore:blocks/engine/wood/back", "buildcraftcore:blocks/engine/wood/side",
             "buildcraftcore:blocks/engine/trunk"),
    "creative": ("buildcraftcore:blocks/engine/creative/back", "buildcraftcore:blocks/engine/creative/side",
                 "buildcraftcore:blocks/engine/trunk"),
    "stone": ("buildcraftenergy:blocks/engine/stone/back", "buildcraftenergy:blocks/engine/stone/side",
              "buildcraftlib:blocks/engine/trunk_blue"),
    "iron": ("buildcraftenergy:blocks/engine/iron/back", "buildcraftenergy:blocks/engine/iron/side",
             "buildcraftlib:blocks/engine/trunk_blue"),
    "fe": ("buildcraftenergy:blocks/engine/fe/back", "buildcraftenergy:blocks/engine/fe/side",
           "buildcraftlib:blocks/engine/trunk_blue"),
}
# The shell model points up; these turn it (`RenderEngine_BC8.rotateToFacing`).
ENGINE_ROTATION = {"up": {}, "down": {"x": 180}, "north": {"x": 270}, "south": {"x": 90},
                   "west": {"x": 90, "z": 90}, "east": {"x": 90, "z": 270}}
# Every pipe kind BCCE registers, in `BCTransportPipes.preInit`'s order: the `kind` property's
# values. Never reorder or edit in place: saved state ids depend on the order.
PIPE_KINDS = (
    "structure",
    "wood_item", "wood_fluid", "wood_power",
    "stone_item", "stone_fluid", "stone_power",
    "cobblestone_item", "cobblestone_fluid", "cobblestone_power",
    "quartz_item", "quartz_fluid", "quartz_power",
    "gold_item", "gold_fluid", "gold_power",
    "sandstone_item", "sandstone_fluid", "sandstone_power",
    "iron_item", "iron_fluid",
    "diamond_item", "diamond_fluid",
    "iron_power", "diamond_power", "iron_fe", "diamond_fe",
    "diamond_wood_item", "diamond_wood_fluid", "diamond_wood_power", "diamond_wood_fe",
    "clay_item", "clay_fluid",
    "void_item", "void_fluid",
    "obsidian_item", "lapis_item", "daizuli_item", "emzuli_item", "stripes_item",
)
# A kind whose body is one plain sprite: `<prefix>`, or its `_clear` or first `_m0` variant.
PIPE_TEXTURE_SUFFIX = ("", "_clear", "_m0")
# Kinds R0 leaves without an item, a model or loot: see `generate`.
WITHOUT_BODY = ("lapis_item", "daizuli_item")
ARM_UV = ((4, 0, 12, 4), (4, 12, 12, 16), (0, 4, 4, 12), (12, 4, 16, 12))
ARM_UV_ROT = ((2, 0, 3, 3), (0, 2, 1, 1), (2, 0, 0, 2), (0, 2, 2, 0), (3, 3, 0, 2), (1, 1, 2, 0))
# Vanilla blocks with an inventory a pipe takes from and gives to.
PIPE_INVENTORIES = (
    "minecraft:chest", "minecraft:trapped_chest", "minecraft:barrel", "minecraft:hopper",
    "minecraft:dispenser", "minecraft:dropper", "minecraft:furnace", "minecraft:blast_furnace",
    "minecraft:smoker", "minecraft:brewing_stand", "minecraft:crafter",
)
# A plain item of no behaviour of its own, for the items that place a block.
ITEM_TEMPLATE = "minecraft:iron_ingot"
PIPE_BLOCK = "buildcrafttransport:pipe_holder"
# Sprites BCCE keeps under `icons/` that its GUI draws; Horizon's GUI atlas only holds what lies
# under a mod's `textures/gui/`, so they are copied there and named `<namespace>:gui/icons/...`.
GUI_SPRITES = tuple(f"buildcraftlib:icons/{name}" for name in (
    "ledger_left", "ledger_right", "help", "help_split", "lock", "engine_active", "engine_inactive",
    "engine_warm", "engine_overheat", "warning_minor"))
# Texture folders whose sprites block models and block entities draw (in vanilla's block atlas
# definition, which a mod's copy of `assets/minecraft/atlases/blocks.json` extends): the engines'
# and the pipes', a pluggable's (`pipes/plug`) and the pipe wires' (`wires/<colour>`).
ATLAS_FOLDERS = ("blocks", "pipes", "wires")
GENERATED = ".bc-generated.json"


def named(key):
    """An item's name as BCCE's gives it: `MultiBlockItem.getName` adds the engine's type to its
    item's key, and a pipe's key is its identifier."""
    return {"minecraft:item_name": {"translate": key}}


def add_or_negate(coord, u, v):
    """`ModelUtil.addOrNegate`: the corner of a face a `(u, v)` flag pair picks."""
    z_is_v = coord[0] != 0 and coord[1] == 0
    return (coord[0] * (1 if u else -1), coord[1] * (-1 if v else 1),
            coord[2] * ((-1 if v else 1) if z_is_v else (1 if u else -1)))


def quad(face, centre, radius, uv):
    """One quad as `ModelUtil.createFace(face, centre, radius, uv)`: `(position, (u, v))` in draw order.

    Positions in blocks, texture coordinates in texels.
    """
    index = DIRS.index(face)
    add = tuple(STEP[index][axis] * radius[axis] for axis in range(3))
    middle = tuple(centre[axis] + add[axis] for axis in range(3))
    reach = [radius[axis] - add[axis] if STEP[index][AXIS[index]] > 0 else radius[axis] + add[axis]
             for axis in range(3)]
    a, b, c, d = (tuple(middle[axis] + corner[axis] for axis in range(3))
                  for corner in (add_or_negate(reach, 0, 0), add_or_negate(reach, 0, 1),
                                 add_or_negate(reach, 1, 1), add_or_negate(reach, 1, 0)))
    u0, v0, u1, v1 = (value / 16 for value in uv)
    # Every corner keeps its texel whichever way round the quad is drawn.
    corners = ((a, (u0, v0)), (b, (u0, v1)), (c, (u1, v1)), (d, (u1, v0)))
    if face in ("down", "south", "west"):  # ModelUtil.shouldInvertForRender
        return list(corners)
    return [corners[3], corners[2], corners[1], corners[0]]


def box_of(face_quad):
    """The quad's element in model units: `[from, to]`."""
    return ([min(corner[axis] for corner, _ in face_quad) * 16 for axis in range(3)],
            [max(corner[axis] for corner, _ in face_quad) * 16 for axis in range(3)])


def face_uv(face_quad, face, box):
    """The `uv`, `rotation` and mirroring that make Horizon's face `face` of `box` sample `face_quad`.

    Horizon gives its i-th corner the i-th corner of the uv rectangle, turned by the face rotation,
    and never mirrors. So: find a mirroring of the texture after which the texels line up with a turn.
    """
    texels = {(corner[0] * 16, corner[1] * 16, corner[2] * 16): (u * 16, v * 16)
              for corner, (u, v) in face_quad}
    along = []
    for corner in CORNERS[face]:
        position = tuple((box[0] if corner[axis] == 0 else box[1])[axis] for axis in range(3))
        matches = [texel for place, texel in texels.items()
                   if all(abs(place[axis] - position[axis]) < 1e-4 for axis in range(3))]
        if len(matches) != 1:
            return None
        along.append(matches[0])
    for flip_u, flip_v in ((1, 1), (-1, 1), (1, -1), (-1, -1)):
        turned = [(16 - u if flip_u < 0 else u, 16 - v if flip_v < 0 else v) for u, v in along]
        left, right = min(u for u, _ in turned), max(u for u, _ in turned)
        top, bottom = min(v for _, v in turned), max(v for _, v in turned)
        place = {(left, top): 0, (left, bottom): 1, (right, bottom): 2, (right, top): 3}
        slots = [place[texel] for texel in turned]
        for rotation in range(4):
            if all(slot == (number + rotation) % 4 for number, slot in enumerate(slots)):
                return [left, top, right, bottom], rotation, flip_u, flip_v
    return None


class Sprites:
    """The sprites a pipe model names: BCCE's texture, and mirrored or darkened copies of it."""

    def __init__(self, source):
        self.source = source
        self.images = {}
        self.files = {}

    def copy(self, base, flip_u, flip_v, dark):
        """The sprite naming `base` seen mirrored by `flip_u`/`flip_v` (-1) and at 0.75 or 1 brightness."""
        path = sprite_path(base)
        if flip_u == 1 and flip_v == 1 and not dark:
            self.files[path] = (self.source / path).read_bytes()
            return base
        if base not in self.images:
            self.images[base] = Image.open(self.source / path).convert("RGBA")
        image = self.images[base]
        if flip_u < 0:
            image = image.transpose(Image.Transpose.FLIP_LEFT_RIGHT)
        if flip_v < 0:
            image = image.transpose(Image.Transpose.FLIP_TOP_BOTTOM)
        if dark:
            image = image.point(lambda value: value * 3 // 4)
        parts = ["gen", Path(base.split(":")[1]).name]
        if dark:
            parts.append("dark")
        if flip_u < 0:
            parts.append("flipu")
        if flip_v < 0:
            parts.append("flipv")
        namespace = base.split(":")[0]
        name = f"{namespace}:pipes/{'/'.join(parts)}"
        buffer = io.BytesIO()
        image.save(buffer, format="PNG", optimize=True)
        self.files[sprite_path(name)] = buffer.getvalue()
        return name


def pipe_model(sprites, base, quads):
    """One model of `(face, quad)`: each face of its own element, the dark inner face beside it."""
    textures, elements = {}, []

    def element(face, face_quad, dark):
        box = list(box_of(face_quad))
        flat = AXIS[DIRS.index(face)]
        if dark:
            # An element flat on the face's plane: its own face there points the other way.
            level = box[1][flat] if STEP[DIRS.index(face)][flat] > 0 else box[0][flat]
            box[0][flat] = box[1][flat] = level
            face = DIRS[OPPOSITE[DIRS.index(face)]]
        # The inner face keeps each corner's texel, so the un-inset quad still says where they are.
        uv, rotation, flip_u, flip_v = face_uv(face_quad, face, box)
        sprite = sprites.copy(base, flip_u, flip_v, dark)
        elements.append({"from": box[0], "to": box[1],
                         "faces": {face: {"uv": uv, "rotation": rotation * 90, "texture": f"#{textures.setdefault(sprite, str(len(textures)))}"}}})

    for face, face_quad in quads:
        element(face, face_quad, False)
        element(face, face_quad, True)
    return {"render_type": "minecraft:cutout",
            "textures": {value: key for key, value in textures.items()}, "elements": elements}


def core_quads():
    return [(face, quad(face, (0.5, 0.5, 0.5), (0.25, 0.25, 0.25), (4, 4, 12, 12))) for face in DIRS]


def arm_quads(side):
    """The four walls of the arm on `side`, each with its strip of the texture and its `uvsRot`."""
    centre = tuple(0.5 + STEP[side][axis] * 0.375 for axis in range(3))
    radius = tuple(0.125 if axis == AXIS[side] else 0.25 for axis in range(3))
    quads, strip = [], 0
    for number, face in enumerate(DIRS):
        if AXIS[number] == AXIS[side]:
            continue
        face_quad = quad(face, centre, radius, ARM_UV[strip])
        turns = ARM_UV_ROT[side][strip] & 3  # rotateTextureUp: corner n takes the texel n + turns had
        corners, texels = [corner for corner, _ in face_quad], [texel for _, texel in face_quad]
        quads.append((face, list(zip(corners, texels[turns:] + texels[:turns]))))
        strip += 1
    return quads


def shell_model(baked, kind):
    """`buildcraftlib:models/block/engine_base.json` as tools/bake_bcmodels baked it: the base plate
    and the trunk. The bake names a texture after the model's, `<namespace>:block/engine/<name>`;
    they go back to BCCE's own sprites, which the importer copies."""
    back, side, trunk = ENGINE_TEXTURES[kind]
    model = load_json(baked.joinpath("models/block/engine", f"{ENGINE_BAKED[kind]}.json").read_bytes())
    known = {"chamber": "buildcraftlib:blocks/engine/chamber_base", "trunk": trunk}
    for name, sprite in model["textures"].items():
        if not sprite.startswith("#"):
            short = sprite.rsplit("/", 1)[1]
            if short not in known:
                if not short.endswith(("_back", "_side")):
                    raise ValueError(f"{sprite} in the baked shell of the {kind} engine")
                known[short] = back if short.endswith("_back") else side
            model["textures"][name] = known[short]
    return model


def pipe_shapes():
    """Outline and collision boxes for each set of connected sides: the core, and an arm's box a side."""
    shapes = {}
    for number in range(64):
        boxes = [[0.25, 0.25, 0.25, 0.75, 0.75, 0.75]]
        for side in range(6):
            if number & (1 << side):
                box = [0.25, 0.25, 0.25, 0.75, 0.75, 0.75]
                axis = AXIS[side]
                box[axis + 3 if STEP[side][axis] > 0 else axis] = 1.0 if STEP[side][axis] > 0 else 0.0
                boxes.append(box)
        shapes[",".join("true" if number & (1 << side) else "false" for side in range(6))] = boxes
    return {"properties": list(DIRS), "values": shapes}


def pipe_part_boxes(joined, plug, wire):
    """The boxes of one pipe state: the core, an arm a joined side, and what the two booleans add."""
    fat = plug or wire
    reach = 0.1875 if wire else 0.25
    boxes = [[reach, reach, reach, 1 - reach, 1 - reach, 1 - reach]]
    for side in range(6):
        step, axis = STEP[side], AXIS[side]
        if joined & (1 << side):
            if fat:
                box = [0.1875] * 3 + [0.8125] * 3
                box[axis], box[axis + 3] = (0.8125, 1.0) if step[axis] > 0 else (0.0, 0.1875)
            else:
                # R0's arm box, to the number: its lower part lies inside the core.
                box = [0.25] * 3 + [0.75] * 3
                box[axis + 3 if step[axis] > 0 else axis] = 1.0 if step[axis] > 0 else 0.0
            boxes.append(box)
        elif plug:
            # The 2 px slab against the face itself, not the rest of the cell.
            box = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]
            box[axis if step[axis] > 0 else axis + 3] = 0.875 if step[axis] > 0 else 0.125
            boxes.append(box)
    return boxes


def pipe_part_shapes():
    """Outline and collision for each set of connected sides with the two booleans a pipe's parts
    need (`ARCHITECTURE.md` 3.2). Which face holds a pluggable and which corner a wire is the
    block entity's, which the host's tables cannot be told; the state says only whether there are
    any. Without either the boxes are R0's to the number. With `wire` the core and the arms are a
    pixel fatter (3..13), so every wire lies inside the outline: the 1 px cubes on the core's
    edges, the segments inside the block, and the ones that run along an arm's edge out to the
    face. With `plug` every face without an arm gets a panel 2 px deep over the whole face, and
    an arm a pixel more across: a facade is that panel, and every other pluggable of BCCE lies in
    what they cover, so it can be hit from the side. The panels are what a player collides with
    too: one only on a face that has no arm, where the core made the cell impassable already, so
    a player stands on a facade at the block's top and not a pixel lower. At most seven boxes a
    state."""
    shapes = {}
    for number in range(256):
        joined, plug, wire = number & 63, bool(number & 64), bool(number & 128)
        shapes[",".join("true" if number & (1 << bit) else "false" for bit in range(8))] = pipe_part_boxes(joined, plug, wire)
    return {"properties": list(DIRS) + ["plug", "wire"], "values": shapes}


def pipe_block():
    shapes = pipe_part_shapes()
    return {
        # The template is a metal block: BCCE's `SoundType.METAL` is its own sound.
        "template": "minecraft:iron_block", "item": False,
        # `strength(0.25f).explosionResistance(3.0f)` and no tool asked for: a pipe broken by
        # hand drops, with every part on it (the template alone would want a pickaxe).
        "properties": {"occludes": False, "hardness": 0.25, "explosion_resistance": 3.0, "requires_tool": False},
        # `kind`'s values and the six joins never move: state ids depend on their order. The two
        # booleans say whether the pipe holds any pluggable, any wire (10240 states; the engine
        # allows a block 65536, and six per-face bits would be 163840).
        "state_properties": {**{name: {"type": "boolean"} for name in DIRS},
                             "kind": {"type": "enum", "values": list(PIPE_KINDS)},
                             "plug": {"type": "boolean"}, "wire": {"type": "boolean"},
                             # A glowing fluid (lava) lights the pipe. BCCE's `getLightEmission`
                             # is up to 15; a 0..15 property would make 40*64*2*2*16 = 163840
                             # states, past the engine's 65536. Two values keep it at 20480 and
                             # make lava exact; a dimmer modded fluid is drawn as 15 (recorded in
                             # docs/wp10.md).
                             "light": {"type": "enum", "values": ["0", "15"]}},
        "state_light": {"properties": ["light"], "values": {"0": 0, "15": 15}},
        "default_state": {"kind": PIPE_KINDS[1], "plug": "false", "wire": "false", "light": "0"},
        "shapes": shapes, "collision_shapes": shapes,
    }


def pipe_loot(kinds):
    """What a pipe drops: the item of its kind (BCCE's pipe item, by the saved kind)."""
    return {"type": "minecraft:block", "pools": [{
        "rolls": 1, "condition": {"type": "minecraft:survives_explosion"},
        "entries": [{"type": "minecraft:item", "name": f"buildcrafttransport:{kind}",
                     "condition": {"type": "minecraft:block_state_property",
                                   "block": PIPE_BLOCK,
                                   "properties": {"kind": kind}}}
                    for kind in kinds],
    }]}


def generate(source, baked):
    """Every generated file, by path from the project root, and the numbers for the report."""
    files, without_body = {}, {}
    sprites = Sprites(source)
    states = {}
    for kind in ENGINE_ITEMS:
        files[Path("assets/buildcraftcore/models/block/engine", f"{kind}.json")] = json_bytes(shell_model(baked, kind))
        for facing in DIRS:
            states[f"type={kind},facing={facing}"] = {"model": f"buildcraftcore:block/engine/{kind}",
                                                      **ENGINE_ROTATION[facing]}
    files[Path("assets/buildcraftcore/blockstates/engine.json")] = json_bytes({"variants": states})
    files[Path("data/buildcraftcore/horizon/block/engine.json")] = json_bytes({
        "template": "minecraft:stone", "item": False,
        "properties": {"occludes": False, "hardness": 5.0, "explosion_resistance": 10.0, "requires_tool": True},
        "state_properties": {"type": {"type": "enum", "values": list(ENGINE_TYPES)},
                             "facing": {"type": "enum", "values": list(DIRS)}},
        "default_state": {"type": "wood", "facing": "up"},
    })
    for kind, item in ENGINE_ITEMS.items():
        namespace, name = item.split(":")
        files[Path("assets", namespace, "items", f"{name}.json")] = json_bytes(
            {"model": {"type": "minecraft:model", "model": f"{namespace}:item/{name}"}})
        files[Path("data", namespace, "horizon", "item", f"{name}.json")] = json_bytes(
            {"template": ITEM_TEMPLATE, "components": named(f"item.{namespace}.{name}_{kind}")})
    files[Path("data/buildcraftcore/horizon/creative_tab/main.json")] = json_bytes({
        "title": "itemGroup.buildcraft.main", "icon": "buildcraftcore:engine_redstone",
        "items": list(ENGINE_ITEMS.values())})
    files[Path("data/buildcraftenergy/horizon/menu/engine_stone.json")] = json_bytes({"slots": 1, "data_slots": 24})

    block, with_body, without_body = {"multipart": []}, [], {}
    models = Path("assets/buildcrafttransport")
    for kind in PIPE_KINDS:
        base = next((f"buildcrafttransport:pipes/{kind}{suffix}" for suffix in PIPE_TEXTURE_SUFFIX
                     if (source / sprite_path(f"buildcrafttransport:pipes/{kind}{suffix}")).is_file()), None)
        if base is None:
            # Coloured or multi-sprite kinds (lapis, daizuli) draw by their colour: the package that
            # ports them adds their models, items and loot entries. The `kind` values stay, so
            # state ids do not move when they do.
            without_body[kind] = "no single body sprite"
            continue
        with_body.append(kind)
        files[Path("data/buildcrafttransport/horizon/item", f"{kind}.json")] = json_bytes(
            {"template": ITEM_TEMPLATE, "block": PIPE_BLOCK, "components": named(f"pipe.buildcrafttransport.{kind}")})
        block["multipart"].append({"when": {"kind": kind},
                                   "apply": {"model": f"buildcrafttransport:block/pipe/{kind}_core"}})
        walls = core_quads()
        files[models / "models/block/pipe" / f"{kind}_core.json"] = json_bytes(pipe_model(sprites, base, core_quads()))
        for side in range(6):
            walls.extend(arm_quads(side))
            files[models / "models/block/pipe" / f"{kind}_{DIRS[side]}.json"] = json_bytes(
                pipe_model(sprites, base, arm_quads(side)))
            block["multipart"].append({"when": {"AND": [{"kind": kind}, {DIRS[side]: "true"}]},
                                       "apply": {"model": f"buildcrafttransport:block/pipe/{kind}_{DIRS[side]}"}})
        files[models / "models/item" / f"{kind}_all.json"] = json_bytes(
            {"parent": "minecraft:block/block", **pipe_model(sprites, base, walls)})
        files[models / "items" / f"{kind}.json"] = json_bytes(
            {"model": {"type": "minecraft:model", "model": f"buildcrafttransport:item/{kind}_all"}})
    files[models / "blockstates/pipe_holder.json"] = json_bytes(block)
    files[Path("data/buildcrafttransport/horizon/block/pipe_holder.json")] = json_bytes(pipe_block())
    files[Path("data/buildcrafttransport/loot_table/blocks/pipe_holder.json")] = json_bytes(pipe_loot(with_body))
    files[Path("data/buildcrafttransport/tags/block/pipe_connects/items.json")] = json_bytes(
        {"values": [*PIPE_INVENTORIES, "#minecraft:shulker_boxes"]})
    files[Path("data/buildcrafttransport/tags/block/pipe_connects/fluids.json")] = json_bytes(
        {"values": ["buildcraftfactory:tank"]})
    files[Path("data/buildcraftcore/horizon/creative_tab/pipes.json")] = json_bytes({
        "title": "itemGroup.buildcraft.pipes", "icon": "buildcrafttransport:wood_item",
        "items": [f"buildcrafttransport:{kind}" for kind in with_body]})
    # Sprites the GUI draws, where Horizon's GUI atlas finds a mod's: under `textures/gui/`.
    for sprite in GUI_SPRITES:
        files[Path("assets", sprite.split(":")[0], "textures/gui", sprite.split(":")[1] + ".png")] = (
            source / sprite_path(sprite)).read_bytes()
    # The item models draw the engines' and the pipes' textures, which BCCE keeps outside the
    # folders the GUI atlas walks (`block`, `item`, `gui`...): BCCE lists them in vanilla's block
    # atlas definition, and Horizon merges a mod's copy of it into vanilla's.
    files[Path("assets/minecraft/atlases/blocks.json")] = json_bytes({"sources": [
        {"type": "minecraft:directory", "source": folder, "prefix": f"{folder}/"}
        for folder in ATLAS_FOLDERS]})
    files.update(sprites.files)
    report = {"engine_states": len(states), "pipe_kinds": len(PIPE_KINDS),
              "pipe_kinds_with_body": with_body, "pipe_kinds_without_body": without_body,
              "generated_files": len(files),
              "derived_sprites": sorted(path.as_posix() for path in sprites.files if "gen" in path.parts)}
    return files, report


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--source", type=Path, required=True, help="BCCE's effective resource tree")
    parser.add_argument("--output", type=Path, required=True, help="project root")
    parser.add_argument("--baked", type=Path, required=True,
                        help="assets/<namespace> as tools/bake_bcmodels wrote it")
    parser.add_argument("--report", type=Path, help="the import report to add this step's numbers to")
    args = parser.parse_args()
    root, source = args.output.resolve(), args.source.resolve()
    files, report = generate(source, args.baked.resolve())
    manifest = root / GENERATED
    previous = set(load_json(manifest.read_bytes())) if manifest.exists() else set()
    for path in previous - set(files):
        (root / path).unlink(missing_ok=True)
        folder = (root / path).parent
        while folder != root and not any(folder.iterdir()):
            folder.rmdir()
            folder = folder.parent
    for path, content in sorted(files.items()):
        write(root / path, content)
    write(manifest, json_bytes(sorted(path.as_posix() for path in files)))
    if args.report:
        imported = load_json(args.report.read_bytes()) if args.report.exists() else {}
        imported["generated_by_slice1"] = report
        write(args.report, json_bytes(imported))
    print(json.dumps(report, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
