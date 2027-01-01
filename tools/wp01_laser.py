#!/usr/bin/env python3
"""Imports the laser sprites work package 01 owns: BCCE's `lasers/` folder.

A laser is drawn as a beam of quads textured with one row of a sprite, so the sprites live under
`textures/block/lasers/`, which the block atlas already reads (its `blocks` source takes
`assets/*/textures/blocks/`; this port puts a mod's beam sprites under `textures/block/`, the same
place Horizon's own `block/...` sprites sit, and adds one atlas source for them).

 - the four power beams (`power_low`, `power_med`, `power_high`, `power_full`): 16x128, sixteen
   frames of a 16x16 sprite, with BCCE's `{"animation": {}}` beside each;
 - the marker and stripe sprites (`marker_volume_connected`, `marker_volume_possible`,
   `marker_volume_signal`, `marker_path_connected`, `marker_path_possible`,
   `marker_default_possible`, `stripes_read`, `stripes_write`, `stripes_write_direction`): 16x16,
   no animation.

What is written is listed in `tools/manifests/bc-generated-wp01-laser.json`; a file no longer made is removed.
Run it through `tools/import-wp01`, after `tools/import-slice1`.
"""
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
from import_resources import json_bytes, load_json, write, read_manifest  # noqa: E402

GENERATED = "tools/manifests/bc-generated-wp01-laser.json"
NS = "buildcraftcore"
# BCCE's `BCCoreSprites`: the beams that animate (sixteen frames) and the flat sprites.
BEAMS = ("power_low", "power_med", "power_high", "power_full")
FLAT = ("marker_volume_connected", "marker_volume_possible", "marker_volume_signal",
        "marker_path_connected", "marker_path_possible", "marker_default_possible",
        "stripes_read", "stripes_write", "stripes_write_direction")


def main():
    source = Path(subprocess.check_output([sys.executable, "-B", str(ROOT / "tools/bcce_source.py")],
                                          text=True).strip())
    lasers = source / "src/main/resources/assets" / NS / "textures" / "lasers"
    files = {}
    for name in BEAMS + FLAT:
        png = lasers / (name + ".png")
        if not png.is_file():
            raise SystemExit(f"BCCE has no laser sprite {name}")
        files[Path("assets", NS, "textures", "block", "lasers", name + ".png")] = png.read_bytes()
        meta = lasers / (name + ".png.mcmeta")
        if meta.is_file():
            files[Path("assets", NS, "textures", "block", "lasers", name + ".png.mcmeta")] = meta.read_bytes()
    # The block atlas reads a mod's `textures/block/` through one source of this port's own.
    atlas = Path("assets/minecraft/atlases/blocks.json")
    doc = load_json((ROOT / atlas).read_bytes()) if (ROOT / atlas).is_file() else {"sources": []}
    source_entry = {"type": "minecraft:directory", "source": "block", "prefix": "block/"}
    if source_entry not in doc["sources"]:
        doc["sources"].append(source_entry)
    files[atlas] = json_bytes(doc)
    manifest = ROOT / GENERATED
    previous = set(read_manifest(manifest))
    for path in previous - {path.as_posix() for path in files}:
        (ROOT / path).unlink(missing_ok=True)
    for path, content in sorted(files.items()):
        write(ROOT / path, content)
    write(manifest, json_bytes(sorted(path.as_posix() for path in files)))
    print(json.dumps({"sprites": len(BEAMS) + len(FLAT), "files": len(files)}, ensure_ascii=False))


if __name__ == "__main__":
    main()
