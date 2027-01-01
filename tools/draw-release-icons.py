#!/usr/bin/env python3
"""Draw the BuildCraft replacement icons without loading any external textures."""
from pathlib import Path
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[1] / "assets"
ICONS = {
    "sapling": ROOT / "buildcraftcompat/textures/gui/tree_sapling.png",
    "propolis": ROOT / "buildcraftcompat/textures/item/propolis.png",
    "redstone": ROOT / "buildcraftcore/textures/gui/triggers/trigger_redstoneinput_inactive.png",
}


def icon(name):
    canvas = Image.new("RGBA", (16, 16))
    draw = ImageDraw.Draw(canvas)
    if name == "sapling":
        draw.rounded_rectangle((4, 10, 11, 14), radius=1, fill="#94583b")
        draw.line([(7, 11), (7, 4), (9, 2)], fill="#68472d", width=2)
        draw.polygon([(7, 8), (2, 6), (2, 3), (6, 4)], fill="#69a848")
        draw.polygon([(8, 7), (10, 3), (14, 3), (13, 6)], fill="#8ac65a")
    elif name == "propolis":
        draw.polygon([(1, 8), (5, 3), (11, 2), (14, 6), (13, 11), (9, 14), (3, 12)],
                     fill="#653631")
        draw.polygon([(2, 8), (6, 4), (11, 3), (13, 6), (11, 10), (6, 12), (3, 11)],
                     fill="#b96c36")
        draw.line([(5, 7), (8, 5), (10, 5)], fill="#eaaa54", width=2)
        draw.point((10, 9), fill="#dc9546")
    elif name == "redstone":
        draw.rounded_rectangle((1, 2, 14, 13), radius=2, fill="#29262a", outline="#72666a")
        draw.rectangle((4, 7, 11, 8), fill="#b98185")
    else:
        raise ValueError(f"Unknown icon: {name}")
    return canvas


if __name__ == "__main__":
    for key, path in ICONS.items():
        icon(key).save(path)
