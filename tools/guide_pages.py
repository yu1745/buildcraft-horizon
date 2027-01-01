"""教程页、立体图、状态说明与物品索引。由 `tools/import-wp29` 调用。

`tools/guide-pages/*.guide` 每个文件一页，格式见 docs/guide.md。编译时核对每个方块状态、
物品、配方和链接，并要求两种语言的结构标签逐个相同。
"""

import json
import os
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RESOURCES = Path(os.environ.get("BC_HORIZON_HOME", Path.home() / "Desktop/mc/horizon")) / "resources"
LANGS = ("zh_cn", "en_us")
SIDES = {"d": "down", "u": "up", "n": "north", "s": "south", "w": "west", "e": "east"}
STEP = {"down": (0, -1, 0), "up": (0, 1, 0), "north": (0, 0, -1), "south": (0, 0, 1), "west": (-1, 0, 0), "east": (1, 0, 0)}
OPPOSITE = {"down": "up", "up": "down", "north": "south", "south": "north", "west": "east", "east": "west"}


class GuideError(RuntimeError):
    pass


def read(path):
    return json.loads(path.read_text())


def split(state):
    block, _, props = state.partition("[")
    return block, dict(p.split("=", 1) for p in props.rstrip("]").split(",") if p)


def check_state(state):
    """方块存在，写出的属性和取值都合法。"""
    block, props = split(state)
    ns, path = block.split(":", 1)
    if ns == "minecraft":
        file = RESOURCES / f"assets/minecraft/blockstates/{path}.json"
        if path not in ("water", "lava") and not file.exists():
            raise GuideError(f"未知方块 {state}")
        if props:
            text = file.read_text()
            for key, value in props.items():
                # multipart 与 variants 两种写法。箱子的朝向由方块实体绘制，不在资源里。
                if f'{key}={value}' not in text and not re.search(rf'"{key}":\s*"[^"]*\b{value}\b', text) and path != "chest":
                    raise GuideError(f"未知方块状态 {state}")
        return
    file = ROOT / f"data/{ns}/horizon/block/{path}.json"
    if not file.exists():
        raise GuideError(f"未知方块 {state}")
    declared = read(file).get("state_properties", {})
    for key, value in props.items():
        allowed = declared.get(key)
        if allowed is None or value not in allowed.get("values", ["true", "false"]):
            raise GuideError(f"未知方块状态 {state}：{key}={value}")


def numbers(words, count):
    if len(words) != count:
        raise GuideError("坐标数量不对：" + " ".join(words))
    return [float(w) for w in words]


def parse_scene(name, yaw, pitch, lines):
    blocks = {}
    notes = []

    def put(pos, state):
        check_state(state)
        blocks[tuple(pos)] = state

    for line in lines:
        kind, _, rest = line.partition(" ")
        words = rest.split()
        if kind == "block":
            put(map(int, words[:3]), words[3])
        elif kind == "fill":
            a, b = [int(w) for w in words[:3]], [int(w) for w in words[3:6]]
            for x in range(a[0], b[0] + 1):
                for y in range(a[1], b[1] + 1):
                    for z in range(a[2], b[2] + 1):
                        put((x, y, z), words[6])
        elif kind == "frame":
            lo, hi = [int(w) for w in words[:3]], [int(w) for w in words[3:6]]
            cells = {
                (x, y, z)
                for x in range(lo[0], hi[0] + 1)
                for y in range(lo[1], hi[1] + 1)
                for z in range(lo[2], hi[2] + 1)
                if sum(v in (a, b) for v, a, b in zip((x, y, z), lo, hi)) >= 2
            }
            for cell in cells:
                joined = [s for s, d in STEP.items() if tuple(c + v for c, v in zip(cell, d)) in cells]
                put(cell, "buildcraftbuilders:frame" + ("[" + ",".join(f"connected_{s}=true" for s in joined) + "]"))
        elif kind == "pipe":
            arms = [SIDES[c] for c in words[4]]
            put(map(int, words[:3]), f"buildcrafttransport:pipe_holder[kind={words[3]}," + ",".join(f"{a}=true" for a in arms) + "]")
        elif kind == "note":
            place, zh, en = (s.strip() for s in rest.split("|"))
            notes.append((numbers(place.split(), 6), {"zh_cn": zh, "en_us": en}))
        else:
            raise GuideError(f"场景 {name} 有未知指令 {kind}")
    for pos, state in blocks.items():
        block, props = split(state)
        if block != "buildcrafttransport:pipe_holder":
            continue
        for side in STEP:
            if props.get(side) != "true":
                continue
            other = blocks.get(tuple(a + b for a, b in zip(pos, STEP[side])))
            if other is None:
                continue
            known, other_props = split(other)
            if known == block and other_props.get(OPPOSITE[side]) != "true":
                raise GuideError(f"场景 {name} 的管道 {pos} 向 {side} 连接，对面没有接回来")
    if not blocks or not notes:
        raise GuideError(f"场景 {name} 没有方块或编号")
    for box, _ in notes:
        if any(a >= b for a, b in zip(box[:3], box[3:])):
            raise GuideError(f"场景 {name} 的编号范围为空 {box}")
    return name, float(yaw), float(pitch), blocks, notes


def parse(path):
    page = {"type": "guide", "group": "tutorial", "listed": True, "stack": "", "scenes": [], "title": {}, "body": {}}
    section, buffer = None, []

    def close():
        if section is None:
            return
        if section[0] == "scene":
            page["scenes"].append(parse_scene(*section[1:], [s for s in buffer if s.strip()]))
        else:
            page["body"][section[0]] = "\n".join(buffer).strip("\n")

    for line in path.read_text().splitlines():
        if line.startswith("@"):
            close()
            words = line[1:].split()
            section, buffer = words, []
            if words[0] not in LANGS and (words[0] != "scene" or len(words) != 4):
                raise GuideError(f"{path.name}: 未知段落 {line}")
        elif section is not None:
            buffer.append(line)
        elif line.strip():
            key, value = line.split(" ", 1)
            if key in LANGS:
                page["title"][key] = value.strip()
            elif key in ("id", "type", "group", "stack"):
                page[key] = value.strip()
            else:
                raise GuideError(f"{path.name}: 未知字段 {key}")
    close()
    for lang in LANGS:
        if lang not in page["title"] or not page["body"].get(lang):
            raise GuideError(f"{path.name}: 缺少 {lang}")
    return page


TAG = re.compile(r"<(link|scene|recipe_id|recipe|recipes|usages|recipes_usages|new_page)\b([^>]*)>")


def structure(body):
    tags = [(m[1], m[2].strip(" /")) for m in TAG.finditer(body)]
    return tags, sum(line.startswith("#") for line in body.splitlines())


def load():
    pages = []
    for path in sorted((ROOT / "tools/guide-pages").glob("*.guide"), key=lambda p: int(p.name.split("-")[0])):
        page = parse(path)
        if structure(page["body"]["zh_cn"]) != structure(page["body"]["en_us"]):
            raise GuideError(f"{path.name}: 两种语言的章节、链接、配方或场景不一致")
        pages.append(page)
    return pages


def status():
    """条目 id -> {语言: 说明}。"""
    result = {}
    for row in read(ROOT / "tools/guide_status.json"):
        for ident in row["entries"]:
            if ident in result:
                raise GuideError(f"状态说明重复 {ident}")
            result[ident] = {lang: row[lang] for lang in LANGS}
    return result


STATUS_TITLE = {"zh_cn": "本版状态", "en_us": "Port Status"}


def with_status(ident, body, lang, notes):
    note = notes.get(ident)
    if note is None:
        return body
    return f'<chapter name="{STATUS_TITLE[lang]}"/>\n{note[lang]}\n\n' + body


def scene_rows(pages):
    def num(v):
        return str(int(v)) if v == int(v) else str(v)

    seen = set()
    for page in pages:
        for name, yaw, pitch, blocks, notes in page["scenes"]:
            if name in seen:
                raise GuideError(f"场景重名 {name}")
            seen.add(name)
            yield [
                name,
                num(yaw),
                num(pitch),
                ";".join(" ".join(map(str, pos)) + " " + state for pos, state in sorted(blocks.items())),
                *("|".join(" ".join(map(num, box)) + " " + text[lang] for box, text in notes) for lang in ("en_us", "zh_cn")),
            ]


DEV = re.compile(r"buildcraftlib:(fluid_|gui_demo|inv_test|statement_demo)|buildcraftcore:(chunk_probe|laser_test)")
# 没有独立页面的物品和方块归到所属页面。左侧是完整匹配的正则。
FAMILIES = [
    (r"buildcraftcore:paintbrush/.*", "buildcraftcore:item/paintbrush"),
    (r"buildcrafttransport:wire/.*", "buildcrafttransport:item/wire"),
    (r"buildcraftsilicon:plug/gate/.*", "buildcraftsilicon:item/plug_gate"),
    (r"buildcraftcore:spring_oil|buildcraftcore:spring", "buildcraftenergy:item/oil"),
    (r"buildcraftenergy:spout_oil(/.*)?", "buildcraftenergy:item/oil"),
    (r"buildcraftcore:spring_water", "buildcraftfactory:block/pump"),
    (r"buildcraftcompat:propolis", "buildcraftcompat:pipe/forestry_propolis"),
    (r"buildcraftbuilders:quarry_drill_collision", "buildcraftbuilders:block/quarry"),
    (r"buildcraftfactory:tube", "buildcraftfactory:block/mining_well"),
    (r"buildcraftenergy:(oil|fuel)([a-z_]*?)(_heat_[12]|/(cool|hot|searing)_bucket)?", r"buildcraftenergy:item/\1\2"),
    # 菜单名与方块 id 不同的界面。
    (r"buildcraftsilicon:gate", "buildcraftsilicon:item/plug_gate"),
    (r"buildcrafttransport:pipe_diamond", "buildcrafttransport:pipe/diamond_item"),
    (r"buildcrafttransport:pipe_diamond_wood", "buildcrafttransport:pipe/diamond_wood_item"),
    (r"buildcrafttransport:pipe_emzuli", "buildcrafttransport:pipe/emzuli_item"),
    (r"buildcraftcompat:propolis_pipe", "buildcraftcompat:pipe/forestry_propolis"),
]
MENUS = ["buildcraftsilicon:gate", "buildcrafttransport:pipe_diamond", "buildcrafttransport:pipe_diamond_wood", "buildcrafttransport:pipe_emzuli", "buildcraftcompat:propolis_pipe"]
ENGINES = {"wood": "buildcraftcore:engine_redstone", "stone": "buildcraftenergy:engine_stone", "iron": "buildcraftenergy:engine_iron", "fe": "buildcraftenergy:engine_fe", "creative": "buildcraftcore:engine_creative"}


def declared(folder):
    return {
        f"{p.relative_to(ROOT / 'data').parts[0]}:{p.relative_to(ROOT / 'data' / p.relative_to(ROOT / 'data').parts[0] / 'horizon' / folder).with_suffix('')}"
        for p in (ROOT / "data").glob(f"*/horizon/{folder}/**/*.json")
    }


def bucket_item(stack):
    # BCCE names buckets after their texture directory. WorldFluid registers
    # the item as <fluid>_bucket, including the numeric heat suffix.
    for heat, suffix in (("cool", ""), ("hot", "_heat_1"), ("searing", "_heat_2")):
        if stack.startswith("buildcraftenergy:") and stack.endswith(f"/{heat}_bucket"):
            return stack.split("/")[0] + suffix + "_bucket"
    return stack


def topics(rows):
    """每个玩家能拿到或看到的 BuildCraft 物品、方块和界面对应的页面。缺页直接报错。"""
    ids = {row[0] for row in rows}
    by_item = {}
    for row in rows:
        if row[4]:
            by_item.setdefault(row[4], row[0])

    def find(key):
        if key in by_item:
            return by_item[key]
        for pattern, target in FAMILIES:
            match = re.fullmatch(pattern, key)
            if match and match.expand(target) in ids:
                return match.expand(target)
        return None

    result, missing = {}, []
    keys = declared("item") | declared("block") | declared("fluid") | set(MENUS)
    keys |= {f"{f}/{heat}_bucket" for f in declared("fluid") if "_heat_" not in f and f != "buildcraftenergy:spout_oil" for heat in ("cool", "hot", "searing")}
    for key in sorted(keys):
        if DEV.match(key) or key in ("buildcraftcore:engine", "buildcrafttransport:pipe_holder"):
            continue
        page = find(key)
        if page is None:
            missing.append(key)
        else:
            result[key] = page
    # Also resolve Horizon bucket ids on long G, retaining BCCE aliases.
    result.update({bucket_item(key): page for key, page in result.items()})
    for kind, item in ENGINES.items():
        result[f"buildcraftcore:engine[{kind}]"] = by_item[item]
    kinds = read(ROOT / "data/buildcrafttransport/horizon/block/pipe_holder.json")["state_properties"]["kind"]["values"]
    for kind in kinds:
        item = "buildcraftcompat:pipe_item_propolis" if kind == "forestry_propolis" else f"buildcrafttransport:{kind}"
        if item not in by_item:
            missing.append(f"pipe_holder[{kind}]")
        else:
            result[f"buildcrafttransport:pipe_holder[{kind}]"] = by_item[item]
    if missing:
        raise GuideError("这些内容没有指南页：" + "、".join(missing))
    return sorted(result.items())


def known_items():
    vanilla = {"minecraft:" + p.stem for p in (RESOURCES / "assets/minecraft/items").glob("*.json")}
    buckets = {f"{f}_bucket" for f in declared("fluid") if f != "buildcraftenergy:spout_oil"}
    # 方块没写 `"item": false` 时，Horizon 自动带同名物品。
    blocks = {b for b in declared("block") if read(ROOT / "data" / b.split(":")[0] / "horizon/block" / f"{b.split(':')[1]}.json").get("item", True) is not False}
    return vanilla | declared("item") | blocks | buckets


def boards():
    source = (ROOT / "src/robotics/core.rs").read_text()
    return {m[2]: (m[1], m[3], int(m[4])) for m in re.finditer(r'Board \{ id: "([^"]+)", key: "([^"]+)", color: "([^"]+)".*?energy_cost_mj: (\d+)', source) if m[2] != "empty"}


def check(rows, recipes, scenes, items):
    """生成后的整本书：链接、配方、场景和图标都能解析。"""
    ids = {row[0] for row in rows}
    recipe_ids = {row[0] for row in recipes}
    used = {part.split("*")[0] for row in recipes for part in row[3:] if part != "-"}
    shown = set()
    errors = []
    for row in rows:
        ident, icon, body = row[0], row[4], row[8]
        if icon and icon not in items:
            errors.append(f"{ident}: 未知图标 {icon}")
        for tag, rest in TAG.findall(body):
            value = re.search(r'(?:to|id|stack)="([^"]*)"', rest)
            value = value and value[1]
            if tag == "link" and 'type="item_stack"' not in rest and value not in ids and value not in items and value not in used:
                errors.append(f"{ident}: 链接失效 {value}")
            elif tag == "recipe_id" and value not in recipe_ids:
                errors.append(f"{ident}: 配方不存在 {value}")
            elif tag == "scene":
                shown.add(value)
                if value not in scenes:
                    errors.append(f"{ident}: 场景不存在 {value}")
        for target in re.findall(r"\]\(([^)#]+)\)", body):
            if target not in ids and ":" in target and not target.startswith("http") and "code" not in body:
                errors.append(f"{ident}: 链接失效 {target}")
    errors += [f"场景未使用 {name}" for name in scenes if name not in shown]
    for row in recipes:
        for part in row[3:]:
            name = part.split("*")[0]
            for item in name.split("|"):
                if part != "-" and not item.startswith("#") and item not in items and not item.startswith("buildcraftenergy:"):
                    errors.append(f"配方 {row[0]}: 未知物品 {item}")
    if errors:
        raise GuideError("指南校验失败：\n" + "\n".join(errors))
