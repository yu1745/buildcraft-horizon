#!/usr/bin/env python3
"""Materialize BCCE's effective source tree for the reference target, without touching the clone.

BCCE keeps its sources in layers (shared, family, downport, platform, overlay) and preprocessor
directives. `reference/bcce/scripts` resolves them for one target; this runs that materializer
into a private cache directory, so reading Java and importing resources see the same tree the
1.21.1-neoforge build compiles.
"""
import argparse
import os
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
REFERENCE = ROOT.parent / "reference" / "bcce"
TARGET = "1.21.1-neoforge"
CACHE = ROOT / ".build-bcce-src"


def ensure(destination=CACHE, target=TARGET):
    destination = Path(destination).resolve()
    if not (destination / "Cargo.toml").is_file():
        sys.path.insert(0, str(REFERENCE / "scripts"))
        import source_layout

        source_layout.materialize_target(target, destination)
    return destination


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", default=TARGET)
    parser.add_argument("--destination", type=Path, default=CACHE)
    args = parser.parse_args()
    print(ensure(args.destination, args.target))


if __name__ == "__main__":
    sys.dont_write_bytecode = True
    os.environ["PYTHONDONTWRITEBYTECODE"] = "1"
    main()
