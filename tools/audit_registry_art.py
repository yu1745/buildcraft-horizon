#!/usr/bin/env python3
"""Compare a release package with textures from an installed Horizon resource directory.

Checks whole images, detailed 8x8 GUI regions, and the luminance of every fluid
animation frame. Simple untextured borders are excluded from the GUI comparison.
Requires Pillow and NumPy. The reference images are only read, from disk.
"""
import argparse
from collections import defaultdict
import hashlib
import io
from pathlib import Path
import zipfile

import numpy as np
from PIL import Image

from gui_art import panel_slots
from import_resources import RUNTIME_GUI


def pixels(source):
    with Image.open(source) as image:
        rgba = np.array(image.convert("RGBA"))
    rgba[rgba[:, :, 3] == 0] = 0
    return rgba


def windows(image, size=8):
    """Fingerprint every square starting position, including non-tile-aligned regions."""
    if min(image.shape) < size:
        return np.empty((0, 0), dtype=np.uint64)
    rows = np.zeros((image.shape[0], image.shape[1] - size + 1), dtype=np.uint64)
    for dx in range(size):
        rows = rows * 1103515245 + image[:, dx:dx + rows.shape[1]]
    out = np.zeros((rows.shape[0] - size + 1, rows.shape[1]), dtype=np.uint64)
    for dy in range(size):
        out = out * 2654435761 + rows[dy:dy + out.shape[0], :]
    return out


def detailed_patches(image, candidates=None):
    fingerprints = windows(image)
    if not fingerprints.size:
        return {}
    values, offsets, counts = np.unique(fingerprints, return_index=True, return_counts=True)
    classic_gray = np.array([0, 0xff000000, 0xff373737, 0xff555555, 0xff8b8b8b,
                             0xffc6c6c6, 0xffffffff], dtype=np.uint32)
    result = {}
    for value, offset in zip(values[counts <= 20], offsets[counts <= 20]):
        if candidates is not None and int(value) not in candidates:
            continue
        y, x = divmod(int(offset), fingerprints.shape[1])
        patch = image[y:y + 8, x:x + 8]
        palette = np.unique(patch)
        if len(palette) >= 5 and np.count_nonzero(patch) >= 16 and not np.isin(palette, classic_gray).all():
            result[int(value)] = (x, y)
    return result


def normalized_frames(image):
    width = image.shape[1]
    frames = image[:, :, :3].reshape(-1, width * width, 3).astype(float)
    frames -= frames.mean(axis=1, keepdims=True)
    return frames / np.linalg.norm(frames, axis=1, keepdims=True).clip(min=1e-8)


def fluid_score(image, references):
    if image.shape[0] % image.shape[1]:
        raise ValueError(f"invalid fluid animation strip dimensions {image.shape[:2]}")
    for source in references:
        if source.shape[1] == image.shape[1] ** 2:
            frames = normalized_frames(image)
            return max(float(np.abs(channel @ source[:, :, 0].T).max())
                       for channel in np.moveaxis(frames, 2, 0))
    return 0.0


def audit(package, reference):
    exact = {}
    gui = defaultdict(list)
    water = [normalized_frames(pixels(reference / "block" / f"water_{mode}.png"))
             for mode in ("still", "flow")]
    with zipfile.ZipFile(package) as archive:
        sheets = {
            name: detailed_patches(pixels(io.BytesIO(archive.read(name))).view("<u4")[:, :, 0])
            for name in archive.namelist()
            if name.startswith("assets/") and "/textures/gui/" in name and name.endswith(".png")
        }
    candidates = set().union(*(patches.keys() for patches in sheets.values()))
    for path in reference.rglob("*.png"):
        name = path.relative_to(reference).as_posix()
        image = pixels(path)
        view = image.view("<u4")[:, :, 0]
        if np.unique(view).size >= 5:
            exact[image.shape, hashlib.sha256(image.tobytes()).digest()] = name
        if name.startswith(("gui/", "environment/celestial/moon/")) or name.startswith("block/redstone_torch"):
            for value, xy in detailed_patches(view, candidates).items():
                gui[value].append((name, xy))

    forbidden = RUNTIME_GUI - {"assets/buildcraftlib/textures/gui/guide/icons.png"}
    problems = []
    stats = dict(pngs=0, gui_sheets=0, strips=0, highest_water_correlation=0.0)
    with zipfile.ZipFile(package) as archive:
        files = set(archive.namelist())
        for name in sorted(files):
            if name in forbidden or name.startswith("assets/minecraft/textures/"):
                problems.append((name, "bundled runtime artwork", ""))
            if not name.startswith("assets/") or not name.endswith(".png"):
                continue
            image = pixels(io.BytesIO(archive.read(name)))
            stats["pngs"] += 1
            if match := exact.get((image.shape, hashlib.sha256(image.tobytes()).digest())):
                problems.append((name, "whole image", match))
            if name in sheets:
                stats["gui_sheets"] += 1
                hits = defaultdict(int)
                for value, (x, y) in sheets[name].items():
                    for source, (u, v) in gui.get(value, ()):
                        hits[source, x - u, y - v] += 1
                if hits:
                    (source, dx, dy), count = max(hits.items(), key=lambda entry: entry[1])
                    if count >= 4:
                        problems.append((name, f"{count} detailed subregions at offset {dx},{dy}", source))
            if name.startswith("assets/buildcraftenergy/textures/block/fluid/"):
                stats["strips"] += 1
                score = fluid_score(image, water)
                stats["highest_water_correlation"] = max(stats["highest_water_correlation"], score)
                if score >= 0.90:
                    problems.append((name, f"animation frame correlation {score:.3f}", "water"))

        for sprite, rows in panel_slots().items():
            namespace, path = sprite.split(":")
            name = f"assets/{namespace}/textures/{path}.png"
            image = pixels(io.BytesIO(archive.read(name)))
            for x, y, count in rows:
                if not (image[y:y + 18, x:x + count * 18] == [198, 198, 198, 255]).all():
                    problems.append((name, "embedded slot pixels", f"{x},{y},{count}"))
                    break
    return stats, problems


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    parser.add_argument("resources", type=Path, help="directory containing assets/minecraft/textures")
    args = parser.parse_args()
    stats, problems = audit(args.package, args.resources / "assets/minecraft/textures")
    for name, kind, reference in problems:
        print(f"{name}: {kind} {reference}")
    for name, value in stats.items():
        print(f"{name}: {value}")
    print(f"findings: {len(problems)}")
    raise SystemExit(bool(problems))


if __name__ == "__main__":
    main()
