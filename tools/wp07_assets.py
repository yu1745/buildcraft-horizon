#!/usr/bin/env python3
"""Appends the engine package's imported language keys and corrects the engine block declaration.

The textures and advancement JSON are copied by tools/import-wp07; the language files are merged
here, keeping every earlier package's key. `BlockEngineBase_BC8` declares `strength(5.0)`,
`explosionResistance(10.0)` and `requiresCorrectToolForDrops()`, which the R0 slice had as
2.0/6.0 with the stone template's default tool rule.
"""
import argparse
import json
from pathlib import Path
import sys

sys.dont_write_bytecode = True

from import_resources import json_bytes, write

GENERATED = "tools/manifests/bc-generated-wp07.json"


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--lang-source", type=Path, required=True)
    args = parser.parse_args()

    generated = []
    for language in ("en_us", "zh_cn"):
        staged = args.lang_source / "buildcraft" / "lang" / f"{language}.json"
        if not staged.is_file():
            continue
        target = args.output / "assets" / "buildcraft" / "lang" / f"{language}.json"
        target.parent.mkdir(parents=True, exist_ok=True)
        existing = json.loads(target.read_text()) if target.is_file() else {}
        incoming = json.loads(staged.read_text())
        before = dict(existing)
        existing.update(incoming)
        if existing != before:
            target.write_text(json.dumps(existing, ensure_ascii=False, indent=2) + "\n")
            generated.append(str(target.relative_to(args.output)))

    block = args.output / "data" / "buildcraftcore" / "horizon" / "block" / "engine.json"
    declaration = json.loads(block.read_text())
    properties = declaration.setdefault("properties", {})
    properties.update({"hardness": 5.0, "explosion_resistance": 10.0, "requires_tool": True})
    block.write_text(json.dumps(declaration, ensure_ascii=False, indent=2) + "\n")

    write(args.output / GENERATED, json_bytes({"files": generated}))


if __name__ == "__main__":
    main()
