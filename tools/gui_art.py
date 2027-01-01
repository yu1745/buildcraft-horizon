"""Keep the BuildCraft-owned regions of mixed GUI sheets."""
import io
from functools import cache
from pathlib import Path

from PIL import Image


def write_icons(source, target):
    with Image.open(source) as image:
        icons = image.convert("RGBA")
    for x in (0, 23):
        for y in (139, 152):
            icons.paste((0, 0, 0, 0), (x, y, x + 18, y + 10))
    target.parent.mkdir(parents=True, exist_ok=True)
    icons.save(target, optimize=True)


def pipe_mode_icons(content):
    """The four BCCE mode glyphs. The button faces are supplied by the game."""
    with Image.open(io.BytesIO(content)) as image:
        sheet = image.convert("RGBA")
    result = Image.new("RGBA", (90, 35))
    for x in (19, 37, 55, 73):
        result.paste(sheet.crop((x, 19, x + 16, 35)), (x, 19))
    buffer = io.BytesIO()
    result.save(buffer, format="PNG", optimize=True)
    return buffer.getvalue()


def imported_gui_art(target, content):
    """Strip areas supplied by the game when drawing an imported GUI."""
    parts = target.as_posix().rsplit("assets/", 1)
    if len(parts) != 2 or "/textures/gui/" not in parts[-1] or target.suffix != ".png":
        return content
    namespace, path = parts[-1].removesuffix(".png").split("/textures/", 1)
    sprite = f"{namespace}:{path}"
    if sprite == "buildcrafttransport:gui/pipe_emerald_button":
        return pipe_mode_icons(content)
    rows = panel_slots().get(sprite)
    if not rows:
        return content
    with Image.open(io.BytesIO(content)) as image:
        panel = image.convert("RGBA")
    for x, y, count in rows:
        panel.paste((198, 198, 198, 255), (x, y, x + count * 18, y + 18))
    # Clear RGB in invisible pixels too. Only the visible BuildCraft decorations are retained.
    clean = Image.new("RGBA", panel.size)
    clean.alpha_composite(panel)
    buffer = io.BytesIO()
    clean.save(buffer, format="PNG", optimize=True)
    return buffer.getvalue()


@cache
def panel_slots():
    source = Path(__file__).resolve().parents[1] / "src/gui/panel_slots.txt"
    panels = {}
    for line in source.read_text().splitlines():
        if line and not line.startswith("#"):
            key, *rows = line.split()
            panels[key] = [tuple(map(int, row.split(","))) for row in rows]
    return panels
