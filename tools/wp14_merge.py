#!/usr/bin/env python3
"""Merges this package's BCCE import into the project without disturbing earlier packages.

`tools/import_resources.py` treats `tools/manifests/bc-import-manifest.json` as the complete set of files it
manages and deletes anything an earlier run wrote. Later packages cannot select every earlier
file again (the language files would lose their keys too), so `tools/import-wp14` imports into a
temporary tree and this script merges it:

 - every non-language file is copied over the project's copy;
 - language files keep their existing keys and gain the imported ones;
 - the project's import manifest becomes the union of the old and imported manifests.
"""
import argparse
import json
from pathlib import Path

from import_resources import read_manifest, write


def json_bytes(value):
    return (json.dumps(value, ensure_ascii=False, indent=2) + "\n").encode()


def load(content):
    return json.loads(content)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, required=True, help="temporary import directory")
    parser.add_argument("--output", type=Path, required=True, help="project root")
    args = parser.parse_args()

    for group in ("assets", "data"):
        root = args.source / group
        if not root.is_dir():
            continue
        for path in sorted(root.glob("*/*/**/*")):
            if not path.is_file():
                continue
            relative = path.relative_to(args.source)
            parts = relative.parts
            target = args.output / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            if parts[0] == "assets" and parts[2] == "lang":
                existing = load(target.read_bytes()) if target.is_file() else {}
                existing.update(load(path.read_bytes()))
                target.write_bytes(json_bytes(existing))
            else:
                target.write_bytes(path.read_bytes())

    manifest = args.output / "tools/manifests/bc-import-manifest.json"
    source_manifest = args.source / "tools/manifests/bc-import-manifest.json"
    previous = set(read_manifest(manifest))
    imported = set(read_manifest(source_manifest))
    write(manifest, json_bytes(sorted(previous | imported)))


if __name__ == "__main__":
    main()
