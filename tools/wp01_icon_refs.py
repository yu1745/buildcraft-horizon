"""Pin the source textures used by tests/wp01.py, including the two WP12 gate sprites."""
import hashlib
import json
from pathlib import Path
import sys
import zipfile

import bcce_source

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tests"))
from wp01 import (GATE, ICON_HASHES, SHARD, VANILLA_MATERIALS, item_definition,
                  model_textures, named_models, port_items)

BCCE_SOURCE = bcce_source.ensure() / "src/main/resources"


def bcce_png(texture):
    """The BCCE PNG a texture id names, or None. BCCE's own assets use both the singular
    `textures/item` and the plural `textures/items`, and the models name the singular."""
    namespace, _, path = texture.partition(":")
    # BCCE's own tree holds the same picture under `textures/`, `textures/items/` and
    # `textures/blocks/`, and its models name it with a leading `item/` (sometimes twice).
    stems = [path]
    for prefix in ("item/", "block/"):
        while path.startswith(prefix) and path[len(prefix):] not in stems:
            path = path[len(prefix):]
            stems.append(path)
    for stem in stems:
        for base in ("textures", "textures/items", "textures/blocks"):
            found = BCCE_SOURCE / "assets" / namespace / base / (stem + ".png")
            if found.exists():
                return found
    return None


def bcce_texture(item):
    """The BCCE texture for `item`, from the materialised source tree, or None."""
    if item == SHARD:
        return bcce_png("buildcraftcore:items/fragile_fluid_shard_base")
    if item == "buildcraftrobotics:robot":
        return bcce_png("buildcraftrobotics:entities/robot_base")
    direct = bcce_png(item)
    if direct is not None:
        return direct
    # Follow the original item -> block model chain before trying port aliases.
    # WP23 relocates addons/filler_planner to block/filler_planner on import.
    namespace, path = item.split(":")
    for texture in model_textures(f"{namespace}:item/{path}", BCCE_SOURCE / "assets"):
        found = bcce_png(texture)
        if found is not None:
            return found
    # A gear's and a brush's texture name is not the item id: its model says which it is.
    for model in named_models(item_definition(item) or {})[0]:
        for texture in model_textures(model):
            found = bcce_png(texture)
            if found is not None:
                return found
    return None


def main():
    sources = {item: bcce_texture(item) for item in port_items()
               if item not in VANILLA_MATERIALS and item != "buildcraftcompat:propolis" and not item.startswith(GATE)}
    for logic in ("and", "or"):
        sources["gate_" + logic] = bcce_png("buildcraftsilicon:gates/gate_" + logic)
    # WP31 所用 Forestry 3.0.0-alpha9（tools/import-wp31 校验整包）的独立原图哈希。
    refs = {}
    if "buildcraftcompat:propolis" in port_items():
        src = "forestry/textures/item/propolis.0.png"
        digest = "a859f35dbc1ad07ca91dc02a7f84a3446901327efc0023b7c5ee22c931846443"
        jar = Path(__file__).resolve().parents[1] / ".build-test/f.jar"
        if jar.exists():
            if hashlib.sha256(jar.read_bytes()).hexdigest() != "ca8ff93615afc4b2c087c72f07e4996ac7fc59768c6a44f80a366f79dba0d11f":
                raise ValueError("Forestry 3.0.0-alpha9 整包散列不符")
            with zipfile.ZipFile(jar) as bundle:
                if hashlib.sha256(bundle.read("assets/" + src)).hexdigest() != digest:
                    raise ValueError("Forestry 蜂胶原图散列不符")
        refs["buildcraftcompat:propolis"] = {"source": src, "sha256": digest}
    for key, path in sources.items():
        if not path:
            raise ValueError(f"No BCCE source texture for {key}")
        refs[key] = {"source": str(path.relative_to(BCCE_SOURCE / "assets")),
                     "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}
    ICON_HASHES.write_text(json.dumps(refs, indent=1, sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
