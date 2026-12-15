"""独立绘制木齿轮第一页参照图。只读取 BCCE 原始图集、基线封面和原版资源。
本地在 tools/import-wp29 后运行。只用于几何/文字对照，不能当作上游截图。
"""

from pathlib import Path
import os
from PIL import Image

root = Path(__file__).resolve().parents[1]
src = root / ".build-bcce-src/src/main/resources/assets"
mc = (
    Path(os.getenv("BC_HORIZON_HOME", Path.home() / "Desktop/mc/horizon"))
    / "resources/assets/minecraft/textures"
)
gui = src / "buildcraft/guide/gui"
icons = Image.open(gui / "icons.png").convert("RGBA")
font = Image.open(mc / "font/ascii.png").convert("RGBA")
window = Image.open(root.parent / "ui-baseline/bcce/guide/empty-window.png").convert(
    "RGBA"
)
# 书外不是比较区，移除封面特有的旧目录签。
window.paste((80, 80, 80, 255), (0, 112, 254, 608))
book = Image.new("RGBA", (458, 248))


def paste(img, x, y):
    book.alpha_composite(img.convert("RGBA"), (x + 72, y))


def glyph(c):
    x, y = ord(c) % 16 * 8, ord(c) // 16 * 8
    return font.crop((x, y, x + 8, y + 8)).getchannel("A")


def width(s):
    return sum((glyph(c).getbbox() or (0, 0, 3, 0))[2] + 1 for c in s)


def text(x, y, s, ink=0x2F251D, underline=False):
    col = tuple(bytes.fromhex(f"{ink:06x}"))
    if underline:
        book.paste(col, (72 + x - 1, y + 8, 72 + x + width(s), y + 9))
    for c in s:
        book.paste(col, (x + 72, y, x + 80, y + 8), glyph(c))
        x += width(c)


def bar(x, y, w, h, tint, tab=False):
    # GuiGuide.drawTintedNineSlice，左右边各 8，左签不画右边。
    right = 0 if tab else 8
    for u, du, dx, dw in [
        (0, 8, 0, 8),
        (8, 16, 8, w - 8 - right),
        (24, 8, w - right, right),
    ]:
        for v, dv, dy, dh in [(56, 8, 0, 8), (64, 16, 8, h - 16), (80, 8, h - 8, 8)]:
            if not dw or not dh:
                continue
            img = icons.crop((u, v, u + du, v + dv)).resize(
                (dw, dh), Image.Resampling.NEAREST
            )
            rgb = [
                channel.point(lambda p: round(p * (t / 255) ** 2))
                for channel, t in zip(img.split(), bytes.fromhex(tint))
            ]
            paste(Image.merge("RGBA", [*rgb, img.getchannel("A")]), x + dx, y + dy)


for x, page in [(0, "left_page_first"), (193, "right_page")]:
    paste(Image.open(gui / (page + ".png")).crop((0, 0, 193, 248)), x, 0)

# GuiGuide.DocumentLayout 从颜色下标 1 开始，自动合成章节换页。
title = "Wooden Gear"
colors = ["9dd5c0", "fac174", "27a4dd"]
for i, s in enumerate(["Contents", title, "Recipe", "Uses"]):
    y = 17 * (i + 1)
    bar(-width(s) - 1, y - 4, width(s) + 12, 16, colors[i % 3], True)
    text(5 - width(s), y, s, underline=True)
text(23 + (339 - width(title)) // 2, 10, title, 0x8F6D43)
for i, s in enumerate([title, "Recipe"]):
    x = 23 + i * 174
    bar(x + 7, 21, 144, 17, colors[i + 1])
    text(x + 12, 25, s, underline=True)
    number = f"{i + 1} / 4"
    text(x + (168 - width(number)) // 2, 221, number, 0x90816A)
line = ""
y = 43
for word in "Every machine starts somewhere. Yours starts with a couple of sticks and a gear that probably won't survive much strain.".split():
    if width(line + " " + word) > 168:
        text(23, y, line)
        y += 10
        line = ""
    line = (line + " " + word).strip()
text(23, y, line)
# renderCraftingRecipe，木齿轮的十字配方。
paste(icons.crop((119, 0, 235, 54)), 223, 43)
for col, row in [(1, 0), (0, 1), (2, 1), (1, 2)]:
    paste(Image.open(mc / "item/stick.png"), 224 + 18 * col, 44 + 18 * row)
paste(Image.open(src / "buildcraftcore/textures/items/gear/gear_wood.png"), 318, 62)
paste(icons.crop((0, 139, 18, 149)), 347, 215)
paste(icons.crop((48, 139, 65, 148)), 184, 237)
window.alpha_composite(book.resize((916, 496), Image.Resampling.NEAREST), (110, 112))
window.convert("RGB").save(root / "tests/wp29-wood.png")
